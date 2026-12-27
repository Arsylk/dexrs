//! A debugging aid, ignored by default: prints the IR and the inferred types of the
//! methods whose descriptor contains `DEXRS_TYPES_METHOD` in fixture
//! `DEXRS_TYPES_FIXTURE` (`java-types` by default) or in the file `DEXRS_TYPES_FILE`,
//! with the local bindings withheld unless `DEXRS_TYPES_BINDINGS` is set.
//!
//! ```text
//! DEXRS_TYPES_FIXTURE=java-generics DEXRS_TYPES_METHOD=max \
//!     cargo test -p dexrs-types --test dump -- --ignored --nocapture
//! ```

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::indexing_slicing,
    clippy::many_single_char_names,
    clippy::print_stderr,
    clippy::explicit_iter_loop,
    clippy::case_sensitive_file_extension_comparisons,
    clippy::cast_precision_loss,
    clippy::expect_used,
    reason = "tests fail by panicking on the inputs they chose, print what they measured and name hand-built values briefly"
)]

use super::common;

use dexrs_ir::Fuel;
use dexrs_types::{DeclaredTypes, UnitSignatures, infer};

#[test]
#[ignore = "a debugging aid; set DEXRS_TYPES_METHOD"]
fn dump_inferred_types() {
    let fixture = std::env::var("DEXRS_TYPES_FIXTURE").unwrap_or_else(|_| "java-types".into());
    let Ok(needle) = std::env::var("DEXRS_TYPES_METHOD") else {
        println!("set DEXRS_TYPES_METHOD");
        return;
    };
    let bindings = std::env::var_os("DEXRS_TYPES_BINDINGS").is_some();
    let path = match std::env::var_os("DEXRS_TYPES_FILE") {
        Some(p) => std::path::PathBuf::from(p),
        None => {
            dexrs_testkit::fixtures()
                .into_iter()
                .find(|f| f.name == fixture)
                .unwrap_or_else(|| panic!("no fixture {fixture}"))
                .path
        }
    };
    let artifact = common::open(&path);
    let entries = common::entries(&artifact);
    let program = common::program(&entries, common::android_set());
    let s = program.symbols();
    for class in program.classes() {
        let mut failed = 0;
        let irs = common::lift_class(&program, class, &mut failed);
        let sigs = UnitSignatures::of_irs(&program, irs.iter());
        for ir in &irs {
            let name = common::method_name(&program, ir);
            if !name.contains(&needle) {
                continue;
            }
            let mut decl = DeclaredTypes::of_method(ir, &program, &sigs);
            if !bindings {
                decl = decl.without_bindings();
            }
            let table = infer(ir, &program, &decl, &sigs, &mut Fuel::unlimited());
            println!("{}", dexrs_ir::print(ir, s));
            for (i, t) in table.values().iter().enumerate() {
                let v = dexrs_ir::ValueId(i as u32);
                println!("  v{i}: {} {:?}", t.java(s), table.marks(v));
            }
            for (site, t) in table.const_uses() {
                println!("  const use {site}: {}", t.java(s));
            }
            for r in table.repairs() {
                println!("  repair {}: {:?} {:?}", r.site, r.kind, r.conversion);
            }
            for c in table.erasure_casts() {
                println!(
                    "  erasure cast {}: {} printed {}",
                    c.inst,
                    c.ty.java(s),
                    c.printed
                );
            }
            for g in sigs.ignored() {
                println!("  ignored signature {:?}: {:?}", g.member, g.reason);
            }
        }
    }
}
