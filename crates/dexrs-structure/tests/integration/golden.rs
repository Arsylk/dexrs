//! Golden files of structured fixture methods: `fixtures/ast/<fixture>/<class>/<method>.java`
//! holds the method printed as Java, alone in its class, with the tier it reached and what
//! `dexrs_ast::verify` says. `UPDATE_GOLDEN=1 cargo test` rewrites them; otherwise the test
//! diffs. The methods cover the structuring rules of `docs/STRUCTURE.md` §2: conditions and
//! short circuits, loops with several exits, switches, synchronized blocks, try regions,
//! NaN comparisons, constructors, Kotlin state machines and hand-written smali.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::indexing_slicing,
    clippy::print_stderr,
    reason = "tests fail by panicking on the inputs they chose"
)]

use super::common;

use std::fmt::Write as _;
use std::path::Path;

use dexrs_ast::Tier;
use dexrs_ir::Fuel;
use dexrs_structure::{OutputTarget, Typing, structure_tier};
use dexrs_types::{DeclaredTypes, UnitSignatures, infer};

/// (fixture, method descriptor) pairs.
const METHODS: &[(&str, &str)] = &[
    ("java-arith", "Lfx/java/arith/Arith;->compareDouble(DD)I"),
    ("java-arith", "Lfx/java/arith/Arith;->compareFloat(FF)I"),
    ("java-arith", "Lfx/java/arith/Arith;->compareLong(JJ)I"),
    (
        "java-arith",
        "Lfx/java/arith/Arith;->comparisonsAsValues(JJFFDD)[Z",
    ),
    ("java-arith", "Lfx/java/arith/Arith;->mixedWidths(IJFD)D"),
    (
        "java-conditions",
        "Lfx/java/conditions/Conditions;->max(II)I",
    ),
    (
        "java-conditions",
        "Lfx/java/conditions/Conditions;->mixed(ZZZ)I",
    ),
    (
        "java-conditions",
        "Lfx/java/conditions/Conditions;->isNull(Ljava/lang/Object;)Z",
    ),
    (
        "java-conditions",
        "Lfx/java/conditions/Conditions;->ternaryWide(ZJJ)J",
    ),
    (
        "java-conditions",
        "Lfx/java/conditions/Conditions;->and(II)Z",
    ),
    (
        "java-conditions",
        "Lfx/java/conditions/Conditions;->guarded(Ljava/lang/String;I)I",
    ),
    ("java-loops", "Lfx/java/loops/Loops;->sumTo(I)I"),
    ("java-loops", "Lfx/java/loops/Loops;->collatz(I)I"),
    ("java-loops", "Lfx/java/loops/Loops;->findPair([[II)I"),
    ("java-loops", "Lfx/java/loops/Loops;->doWhileExits(I)I"),
    ("java-loops", "Lfx/java/loops/Loops;->breakInMiddle([I)I"),
    ("java-loops", "Lfx/java/loops/Loops;->totalLongs([J)J"),
    ("java-switches", "Lfx/java/switches/Switches;->packed(I)I"),
    ("java-switches", "Lfx/java/switches/Switches;->sparse(I)I"),
    (
        "java-switches",
        "Lfx/java/switches/Switches;->fallthrough(I)I",
    ),
    ("java-switches", "Lfx/java/switches/Switches;->inLoop([I)I"),
    (
        "java-switches",
        "Lfx/java/switches/Switches;->onString(Ljava/lang/String;)I",
    ),
    (
        "java-switches.release",
        "Lfx/java/switches/Switches;->packed(I)I",
    ),
    (
        "java-synchronize",
        "Lfx/java/synchronize/Synchronize;->block()V",
    ),
    (
        "java-synchronize",
        "Lfx/java/synchronize/Synchronize;->nested(Ljava/lang/Object;Ljava/lang/Object;)V",
    ),
    (
        "java-synchronize",
        "Lfx/java/synchronize/Synchronize;->returnInside(I)I",
    ),
    (
        "java-synchronize",
        "Lfx/java/synchronize/Synchronize;->blockWithTry(Ljava/lang/String;)I",
    ),
    (
        "java-synchronize",
        "Lfx/java/synchronize/Synchronize;->waitNotify()V",
    ),
    (
        "java-synchronize",
        "Lfx/java/synchronize/Synchronize;->staticMethod(I)I",
    ),
    (
        "java-synchronize",
        "Lfx/java/synchronize/Synchronize;->onExpression(Lfx/java/synchronize/Synchronize;)V",
    ),
    (
        "java-synchronize.r8",
        "Lfx/java/synchronize/Synchronize;->blockWithTry(Ljava/lang/String;)I",
    ),
    (
        "java-synchronize",
        "Lfx/java/synchronize/Synchronize;->tryAroundBlock(Ljava/lang/Runnable;)V",
    ),
    (
        "java-synchronize.r8",
        "Lfx/java/synchronize/Synchronize;->tryAroundBlock(Ljava/lang/Runnable;)V",
    ),
    (
        "java-trycatch.r8",
        "Lfx/java/trycatch/TryCatch;->finallyWithException(Ljava/lang/String;)I",
    ),
    (
        "java-java17",
        "Lfx/java/java17/Records;->localRecord(II)Ljava/lang/String;",
    ),
    (
        "java-java17.release",
        "Lfx/java/java17/Records;->localRecord(II)Ljava/lang/String;",
    ),
    (
        "java-java17.r8",
        "Lfx/java/java17/Records;->localRecord(II)Ljava/lang/String;",
    ),
    (
        "kotlin-special",
        "Lfx/kotlin/special/Greeter;-><init>(Ljava/lang/String;IILkotlin/jvm/internal/DefaultConstructorMarker;)V",
    ),
    ("java-loops", "Lfx/java/loops/Loops;->countDown(I)I"),
    ("java-debuginfo", "Lfx/java/debuginfo/DebugInfo;->reuse(I)I"),
    ("java-debuginfo", "Lfx/java/debuginfo/DebugInfo;->loops(I)I"),
    (
        "java-trycatch",
        "Lfx/java/trycatch/TryCatch;->simple(Ljava/lang/String;)I",
    ),
    (
        "java-trycatch",
        "Lfx/java/trycatch/TryCatch;->nested(Ljava/lang/String;)I",
    ),
    (
        "java-trycatch",
        "Lfx/java/trycatch/TryCatch;->finallyWithException(Ljava/lang/String;)I",
    ),
    (
        "java-trycatch",
        "Lfx/java/trycatch/TryCatch;->multiCatch(Ljava/lang/String;)I",
    ),
    (
        "java-trycatch",
        "Lfx/java/trycatch/TryCatch;->sharedHandlers(Ljava/lang/String;Ljava/lang/String;)I",
    ),
    (
        "java-trycatch",
        "Lfx/java/trycatch/TryCatch;->tryInsideLoop([Ljava/lang/String;)I",
    ),
    (
        "java-trycatch",
        "Lfx/java/trycatch/TryCatch;->oneResource(Lfx/java/trycatch/TryCatch$Res;)I",
    ),
    (
        "java-trycatch",
        "Lfx/java/trycatch/TryCatch;->nestedFinally(Lfx/java/trycatch/TryCatch$Res;)I",
    ),
    (
        "java-trycatch",
        "Lfx/java/trycatch/TryCatch;->handlerThrows(Ljava/lang/String;)I",
    ),
    (
        "java-strings",
        "Lfx/java/strings/Strings;->builder(Ljava/lang/String;[C)Ljava/lang/String;",
    ),
    (
        "java-strings",
        "Lfx/java/strings/Strings;->onString(Ljava/lang/String;)I",
    ),
    (
        "java-inner",
        "Lfx/java/inner/Inner$In;-><init>(Lfx/java/inner/Inner;)V",
    ),
    (
        "java-inner",
        "Lfx/java/inner/Inner$1;-><init>(Lfx/java/inner/Inner;I)V",
    ),
    (
        "java-invokedynamic",
        "Lfx/java/invokedynamic/InvokeDynamic;->multiCapture(IJDLjava/lang/String;)Ljava/util/function/Supplier;",
    ),
    ("java-arrays", "Lfx/java/arrays/Arrays;->fillShorts()[S"),
    ("java-arrays", "Lfx/java/arrays/Arrays;->fillBooleans()[Z"),
    ("java-arrays", "Lfx/java/arrays/Arrays;->fillBytes()[B"),
    ("java-arrays", "Lfx/java/arrays/Arrays;->fillChars()[C"),
    ("java-arrays", "Lfx/java/arrays/Arrays;->fillInts()[I"),
    ("java-arrays", "Lfx/java/arrays/Arrays;->fillFloats()[F"),
    ("java-arrays", "Lfx/java/arrays/Arrays;->fillLongs()[J"),
    ("java-arrays", "Lfx/java/arrays/Arrays;->fillDoubles()[D"),
    ("java-arrays", "Lfx/java/arrays/Arrays;->multi(II)[[I"),
    (
        "kotlin-control",
        "Lfx/kotlin/control/ControlKt;->classify(I)Ljava/lang/String;",
    ),
    (
        "kotlin-control",
        "Lfx/kotlin/control/ControlKt;->whileLoops(I)I",
    ),
    (
        "kotlin-control.r8",
        "Lfx/kotlin/control/ControlKt;->labeled([[I)I",
    ),
    (
        "kotlin-coroutines",
        "Lfx/kotlin/coroutines/CoroutinesKt;->twoSteps(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    ),
    ("smali-control", "Lfx/smali/control/Control;->gotos(I)I"),
    (
        "smali-control",
        "Lfx/smali/control/Control;->jumpIntoTry(I)I",
    ),
    ("smali-control", "Lfx/smali/control/Control;->spinThrow(I)V"),
    ("smali-control", "Lfx/smali/control/Control;->emptyIf(II)I"),
    (
        "smali-payloads",
        "Lfx/smali/payloads/Payloads;->interleaved(I)I",
    ),
    (
        "smali-payloads",
        "Lfx/smali/payloads/Payloads;->wideTable()[J",
    ),
    (
        "smali-trycatch",
        "Lfx/smali/trycatch/TryCatch;->handlerInTry(I)I",
    ),
    (
        "smali-trycatch",
        "Lfx/smali/trycatch/TryCatch;->adjacent(I)I",
    ),
    (
        "smali-trycatch",
        "Lfx/smali/trycatch/TryCatch;->shared(II)I",
    ),
];

fn file_name(desc: &str) -> String {
    // Lfx/java/loops/Loops;->sumTo(I)I -> fx.java.loops.Loops/sumTo(I)I.java
    let (class, rest) = desc.split_once(";->").unwrap();
    let class = class.trim_start_matches('L').replace('/', ".");
    let rest = rest.replace('/', ".").replace(';', "");
    format!("{class}/{rest}.java")
}

fn render(fixture: &str, desc: &str) -> String {
    let set = common::class_set();
    let path = dexrs_testkit::fixtures_dir().join(format!("{fixture}.dex"));
    let artifact = common::open(&path);
    let entries = common::entries(&artifact);
    let program = common::program(&entries, set);
    let m = program
        .symbols()
        .lookup_method_desc(desc)
        .unwrap_or_else(|| panic!("{fixture}: no method {desc}"));
    let (class, _) = program.method_def(m).unwrap();
    let mut irs = Vec::new();
    for def in &class.methods {
        if def.code.is_some() {
            // Some hand-written smali methods are bytecode ART rejects; they do not lift.
            if let Ok(ir) = dexrs_lift::lift_method(&program, def.id, &mut Fuel::new(50_000_000)) {
                irs.push(ir);
            }
        }
    }
    let sigs = UnitSignatures::of_irs(&program, irs.iter());
    let ir = irs.iter().find(|ir| ir.method == m).unwrap();
    let decl = DeclaredTypes::of_method(ir, &program, &sigs);
    let table = infer(ir, &program, &decl, &sigs, &mut Fuel::new(10_000_000));
    let types = Typing {
        table: &table,
        sigs: &sigs,
    };
    let mut out = String::new();
    let _ = writeln!(out, "// {fixture} {desc}");
    for tier in [Tier::Expression, Tier::Statement] {
        match structure_tier(
            ir,
            &types,
            &program,
            OutputTarget::Java,
            tier,
            &mut Fuel::new(common::FUEL),
        ) {
            Ok(s) => {
                let kind = common::method_kind(&program, ir);
                let verify = match dexrs_ast::verify(&s.body, kind) {
                    Ok(()) => "ok".to_owned(),
                    Err(e) => common::verify_class(&e, &s.body),
                };
                let _ = writeln!(out, "// {tier}; verify: {verify}");
                out.push_str(&common::java_of(&program, ir, &s));
                return out;
            }
            Err(e) => {
                let _ = writeln!(out, "// {tier} failed: {e}");
            }
        }
    }
    out
}

#[test]
fn golden_methods() {
    let root = dexrs_testkit::workspace_root().join("fixtures/ast");
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    let mut failures = Vec::new();
    for &(fixture, desc) in METHODS {
        let text = render(fixture, desc);
        let path = root.join(fixture).join(file_name(desc));
        if update {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &text).unwrap();
            continue;
        }
        match std::fs::read_to_string(&path) {
            Ok(expected) if expected == text => {}
            Ok(expected) => {
                let line = expected
                    .lines()
                    .zip(text.lines())
                    .position(|(a, b)| a != b)
                    .unwrap_or_else(|| expected.lines().count().min(text.lines().count()));
                failures.push(format!(
                    "{} differs from line {}:\n  expected: {:?}\n  actual:   {:?}",
                    rel(&path),
                    line + 1,
                    expected.lines().nth(line),
                    text.lines().nth(line)
                ));
            }
            Err(e) => failures.push(format!("{}: {e} (run with UPDATE_GOLDEN=1)", rel(&path))),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn rel(p: &Path) -> String {
    p.strip_prefix(dexrs_testkit::workspace_root())
        .unwrap_or(p)
        .display()
        .to_string()
}
