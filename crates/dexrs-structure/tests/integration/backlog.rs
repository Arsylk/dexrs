//! Structuring shapes the plugin phase's backlog found in real applications, reproduced as
//! hand-written smali assembled at test time with the jadx distribution's smali jar
//! (`SMALI_LIB` overrides its directory); a test without java or the jar is skipped with
//! the reason printed.
//!
//! - A merge block inside a try range whose code cannot throw, so that it has no catch
//!   edge, between the try's exits and the copy of the `finally` on the normal path:
//!   mobywatel's `Lg1/c0$a;->a(Lh1/z0;J)Le4/x0;` after string-decrypt's stage removed the
//!   unused `sget` that made the block throw (the IR stays valid; the lifter makes the same
//!   shape from a `nop` in the range).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::indexing_slicing,
    reason = "tests assert on inputs they built themselves"
)]

use super::common;

use std::path::PathBuf;
use std::process::Command;

use dexrs_ast::{MethodKind, Stmt, Tier};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::Program;
use dexrs_structure::{OutputTarget, Structured, Typing, check_completeness, structure_tier};
use dexrs_testkit::ScratchDir;
use dexrs_types::{DeclaredTypes, UnitSignatures, infer};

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
    let scratch = ScratchDir::new(&format!("structure-backlog-{name}"));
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

/// Lifts method `desc` of `p`.
fn lift(p: &Program<'_>, desc: &str) -> MethodIr {
    let m = p
        .symbols()
        .lookup_method_desc(desc)
        .unwrap_or_else(|| panic!("method {desc}"));
    dexrs_lift::lift_method(p, m, &mut Fuel::new(50_000_000)).unwrap()
}

/// Infers and structures `ir` at `tier`, checking completeness.
fn structure(p: &Program<'_>, ir: &MethodIr, tier: Tier) -> Result<Structured, String> {
    let sigs = UnitSignatures::of_irs(p, [ir]);
    let decl = DeclaredTypes::of_method(ir, p, &sigs);
    let table = infer(ir, p, &decl, &sigs, &mut Fuel::new(10_000_000));
    let types = Typing {
        table: &table,
        sigs: &sigs,
    };
    let s = structure_tier(
        ir,
        &types,
        p,
        OutputTarget::Java,
        tier,
        &mut Fuel::new(common::FUEL),
    )
    .map_err(|e| format!("{}: {e}", e.reason()))?;
    check_completeness(ir, &s, &mut Fuel::new(common::FUEL))
        .map_err(|e| format!("completeness: {e}"))?;
    Ok(s)
}

/// `pkg/Ops`: instance methods the static methods under test call, and the methods.
const OPS: &str = r".class public Lpkg/Ops;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public v()I
    .registers 2
    const/4 v0, 1
    return v0
.end method

.method public w()I
    .registers 2
    const/4 v0, 2
    return v0
.end method

.method public e(I)I
    .registers 2
    return p1
.end method

.method public l()V
    .registers 1
    return-void
.end method

# mobywatel's Lg1/c0$a;->a after the stage: the merge block :L60 lies in the try range but
# cannot throw (here a nop; there an sget the stage removed), so it has no catch edge, and
# the finally's normal-path copy follows it.
.method public static mergeBeforeFinally(Lpkg/Ops;I)I
    .registers 6
    :try_start
    invoke-virtual {p0}, Lpkg/Ops;->v()I
    move-result v0
    if-lt v0, p1, :L58
    if-gtz p1, :L55
    goto :L58
    :L55
    add-int/lit8 v1, p1, -1
    invoke-virtual {p0, v1}, Lpkg/Ops;->e(I)I
    move-result v1
    const/4 v2, 0
    goto :L60
    :L58
    invoke-virtual {p0, v0}, Lpkg/Ops;->e(I)I
    move-result v1
    invoke-virtual {p0}, Lpkg/Ops;->w()I
    move-result v2
    :L60
    nop
    :try_end
    .catchall {:try_start .. :try_end} :handler
    invoke-virtual {p0}, Lpkg/Ops;->l()V
    add-int v0, v1, v2
    return v0
    :handler
    move-exception v0
    invoke-virtual {p0}, Lpkg/Ops;->l()V
    throw v0
.end method

# The same with the throwing instruction kept in the merge block (the method as the lifter
# sees it without the stage), which structured before the fix.
.method public static mergeThrowsBeforeFinally(Lpkg/Ops;I)I
    .registers 6
    :try_start
    invoke-virtual {p0}, Lpkg/Ops;->v()I
    move-result v0
    if-lt v0, p1, :L58
    if-gtz p1, :L55
    goto :L58
    :L55
    add-int/lit8 v1, p1, -1
    invoke-virtual {p0, v1}, Lpkg/Ops;->e(I)I
    move-result v1
    const/4 v2, 0
    goto :L60
    :L58
    invoke-virtual {p0, v0}, Lpkg/Ops;->e(I)I
    move-result v1
    invoke-virtual {p0}, Lpkg/Ops;->w()I
    move-result v2
    :L60
    sget-object v3, Ljava/lang/System;->out:Ljava/io/PrintStream;
    :try_end
    .catchall {:try_start .. :try_end} :handler
    invoke-virtual {p0}, Lpkg/Ops;->l()V
    add-int v0, v1, v2
    return v0
    :handler
    move-exception v0
    invoke-virtual {p0}, Lpkg/Ops;->l()V
    throw v0
.end method
";

/// Whether `stmts` holds a `try` with a `finally` block, at any depth.
fn has_finally(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Try {
            finally: Some(_), ..
        } => true,
        _ => s.child_lists().any(has_finally),
    })
}

#[test]
fn a_merge_block_without_a_catch_edge_before_the_finally_copy_structures() {
    let Some((_scratch, dex)) = assemble("merge-finally", &[("Ops.smali", OPS)]) else {
        return;
    };
    let artifact = common::open(&dex);
    let entries = common::entries(&artifact);
    let set = common::class_set();
    let p = common::program(&entries, set);
    for desc in [
        "Lpkg/Ops;->mergeThrowsBeforeFinally(Lpkg/Ops;I)I",
        "Lpkg/Ops;->mergeBeforeFinally(Lpkg/Ops;I)I",
    ] {
        let ir = lift(&p, desc);
        let s = structure(&p, &ir, Tier::Expression).unwrap_or_else(|e| panic!("{desc}: {e}"));
        dexrs_ast::verify(&s.body, MethodKind::Static).unwrap();
        assert!(
            has_finally(&s.body.stmts),
            "{desc}: the catch-all is the finally: {:#?}",
            s.body.stmts
        );
    }
}
