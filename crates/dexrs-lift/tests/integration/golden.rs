//! Golden listings of a curated set of methods: control flow, exceptions, switches and
//! wide values from the java-, kotlin- and smali- fixtures, printed with
//! `dexrs_ir::print` and compared with `fixtures/ir/<fixture>/<class>/<method>.ir`.
//!
//! `UPDATE_GOLDEN=1 cargo test -p dexrs-lift --test golden` rewrites the listings (and
//! removes the ones no longer listed here); otherwise a listing that differs, is missing
//! or is no longer listed fails the test with the first line that differs.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "tests fail by panicking on the inputs they chose"
)]

use super::common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// `(fixture, method)`: the methods with golden listings.
const GOLDEN: &[(&str, &str)] = &[
    // Conditions and phis, narrow and wide.
    (
        "java-conditions",
        "Lfx/java/conditions/Conditions;->max(II)I",
    ),
    (
        "java-conditions",
        "Lfx/java/conditions/Conditions;->ternaryWide(ZJJ)J",
    ),
    (
        "java-conditions",
        "Lfx/java/conditions/Conditions;->mixed(ZZZ)I",
    ),
    (
        "java-conditions",
        "Lfx/java/conditions/Conditions;->isNull(Ljava/lang/Object;)Z",
    ),
    // Loops.
    ("java-loops", "Lfx/java/loops/Loops;->sumTo(I)I"),
    ("java-loops", "Lfx/java/loops/Loops;->collatz(I)I"),
    ("java-loops", "Lfx/java/loops/Loops;->findPair([[II)I"),
    ("java-loops", "Lfx/java/loops/Loops;->totalLongs([J)J"),
    ("java-loops", "Lfx/java/loops/Loops;->doWhileExits(I)I"),
    // Switches.
    ("java-switches", "Lfx/java/switches/Switches;->packed(I)I"),
    ("java-switches", "Lfx/java/switches/Switches;->sparse(I)I"),
    (
        "java-switches",
        "Lfx/java/switches/Switches;->onString(Ljava/lang/String;)I",
    ),
    (
        "java-switches",
        "Lfx/java/switches/Switches;->fallthrough(I)I",
    ),
    ("java-switches", "Lfx/java/switches/Switches;->inLoop([I)I"),
    (
        "java-switches.release",
        "Lfx/java/switches/Switches;->packed(I)I",
    ),
    // Exceptions.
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
        "java-synchronize",
        "Lfx/java/synchronize/Synchronize;->block()V",
    ),
    (
        "java-synchronize",
        "Lfx/java/synchronize/Synchronize;->nested(Ljava/lang/Object;Ljava/lang/Object;)V",
    ),
    // Wide arithmetic and compares.
    ("java-arith", "Lfx/java/arith/Arith;->longBinary(JJI)J"),
    ("java-arith", "Lfx/java/arith/Arith;->compareDouble(DD)I"),
    ("java-arith", "Lfx/java/arith/Arith;->mixedWidths(IJFD)D"),
    // invoke-custom with wide captures.
    (
        "java-invokedynamic",
        "Lfx/java/invokedynamic/InvokeDynamic;->multiCapture(IJDLjava/lang/String;)Ljava/util/function/Supplier;",
    ),
    // Kotlin, debug and R8.
    (
        "kotlin-control",
        "Lfx/kotlin/control/ControlKt;->classify(I)Ljava/lang/String;",
    ),
    (
        "kotlin-control",
        "Lfx/kotlin/control/ControlKt;->parse(Ljava/lang/String;)I",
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
    (
        "kotlin-coroutines.r8",
        "Lfx/kotlin/coroutines/CoroutinesKt;->twoSteps(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    ),
    // Debug locals and their bindings (docs/IR.md §6): ranges ended at the defining
    // write, a local starting late, one register reused with three types, many live
    // locals, nested scopes over loops and wide values.
    (
        "java-debuginfo",
        "Lfx/java/debuginfo/DebugInfo;->earlyEnd(I)I",
    ),
    (
        "java-debuginfo",
        "Lfx/java/debuginfo/DebugInfo;->lateStart(I)I",
    ),
    ("java-debuginfo", "Lfx/java/debuginfo/DebugInfo;->reuse(I)I"),
    (
        "java-debuginfo",
        "Lfx/java/debuginfo/DebugInfo;->manyLocals(I)J",
    ),
    (
        "java-debuginfo",
        "Lfx/java/debuginfo/DebugInfo;->compute(IJLjava/lang/String;)I",
    ),
    (
        "java-debuginfo.release",
        "Lfx/java/debuginfo/DebugInfo;->compute(IJLjava/lang/String;)I",
    ),
    (
        "smali-debug",
        "Lfx/smali/debug/Debug;->compute(ILjava/lang/String;Ljava/util/List;)I",
    ),
    ("smali-debug", "Lfx/smali/debug/Debug;->reuse(I)I"),
    ("smali-debug", "Lfx/smali/debug/Debug;->params(I)I"),
    // Hand-written edge cases.
    ("smali-control", "Lfx/smali/control/Control;->gotos(I)I"),
    (
        "smali-control",
        "Lfx/smali/control/Control;->unreachable(I)I",
    ),
    (
        "smali-control",
        "Lfx/smali/control/Control;->jumpIntoTry(I)I",
    ),
    ("smali-control", "Lfx/smali/control/Control;->spinThrow(I)V"),
    ("smali-control", "Lfx/smali/control/Control;->emptyIf(II)I"),
    (
        "smali-trycatch",
        "Lfx/smali/trycatch/TryCatch;->handlerInTry(I)I",
    ),
    (
        "smali-trycatch",
        "Lfx/smali/trycatch/TryCatch;->endsAtPayload(I)[I",
    ),
    (
        "smali-trycatch",
        "Lfx/smali/trycatch/TryCatch;->adjacent(I)I",
    ),
    (
        "smali-trycatch",
        "Lfx/smali/trycatch/TryCatch;->shared(II)I",
    ),
    (
        "smali-payloads",
        "Lfx/smali/payloads/Payloads;->packedNegative(I)I",
    ),
    (
        "smali-payloads",
        "Lfx/smali/payloads/Payloads;->interleaved(I)I",
    ),
    (
        "smali-payloads",
        "Lfx/smali/payloads/Payloads;->wideTable()[J",
    ),
];

fn golden_dir() -> PathBuf {
    dexrs_testkit::workspace_root().join("fixtures").join("ir")
}

/// `fixtures/ir/<fixture>/<class>/<method>.ir`, with the class as its Java name and the
/// method as its name and prototype, `/` turned into `.` and `;`, `<` and `>` dropped.
fn path_of(fixture: &str, method: &str) -> PathBuf {
    let (class, member) = method.split_once("->").unwrap();
    let class = class
        .trim_start_matches('L')
        .trim_end_matches(';')
        .replace('/', ".");
    let member: String = member
        .replace('/', ".")
        .chars()
        .filter(|c| !matches!(c, ';' | '<' | '>'))
        .collect();
    golden_dir()
        .join(fixture)
        .join(class)
        .join(format!("{member}.ir"))
}

fn first_difference(want: &str, have: &str) -> String {
    for (n, (w, h)) in want.lines().zip(have.lines()).enumerate() {
        if w != h {
            return format!("line {}:\n  golden: {w}\n  lifted: {h}", n + 1);
        }
    }
    format!(
        "{} lines in the golden listing, {} lifted",
        want.lines().count(),
        have.lines().count()
    )
}

fn listed_files(dir: &Path, out: &mut BTreeSet<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            listed_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "ir") {
            out.insert(path);
        }
    }
}

#[test]
fn curated_methods_match_their_golden_listings() {
    let update = std::env::var_os("UPDATE_GOLDEN").is_some_and(|v| v == "1");
    let fixtures: BTreeMap<String, dexrs_testkit::Fixture> = dexrs_testkit::require_fixtures()
        .into_iter()
        .map(|f| (f.name.clone(), f))
        .collect();
    let mut by_fixture: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for &(fixture, method) in GOLDEN {
        by_fixture.entry(fixture).or_default().push(method);
    }
    let mut failures = Vec::new();
    let mut expected = BTreeSet::new();
    for (fixture, methods) in by_fixture {
        let f = fixtures
            .get(fixture)
            .unwrap_or_else(|| panic!("no fixture {fixture}"));
        let artifact = common::open(&f.path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries);
        for method in methods {
            let id = program
                .symbols()
                .lookup_method_desc(method)
                .unwrap_or_else(|| panic!("{fixture} has no method {method}"));
            let ir = dexrs_lift::lift_method(&program, id, &mut dexrs_ir::Fuel::unlimited())
                .unwrap_or_else(|e| panic!("{fixture} {method}: {e}"));
            dexrs_ir::verify(&ir).unwrap_or_else(|e| panic!("{fixture} {method}: {e}"));
            dexrs_ir::verify_with(&ir, program.symbols())
                .unwrap_or_else(|e| panic!("{fixture} {method}: {e}"));
            let text = dexrs_ir::print(&ir, program.symbols());
            let path = path_of(fixture, method);
            expected.insert(path.clone());
            if update {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, &text).unwrap();
                continue;
            }
            match std::fs::read_to_string(&path) {
                Ok(want) if want == text => {}
                Ok(want) => failures.push(format!(
                    "{}: {}",
                    path.display(),
                    first_difference(&want, &text)
                )),
                Err(e) => failures.push(format!("{}: {e}", path.display())),
            }
        }
    }
    let mut present = BTreeSet::new();
    listed_files(&golden_dir(), &mut present);
    for stale in present.difference(&expected) {
        if update {
            std::fs::remove_file(stale).unwrap();
        } else {
            failures.push(format!("{}: not listed in GOLDEN", stale.display()));
        }
    }
    assert!(
        failures.is_empty(),
        "golden listings differ (UPDATE_GOLDEN=1 rewrites them):\n{}",
        failures.join("\n")
    );
}
