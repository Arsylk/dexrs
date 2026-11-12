//! Prints the Java the whole pipeline (`dexrs_decompile`, with the embedded framework class
//! set) gives the unit of one class of an application, with the fallback reasons and
//! details of its methods, for debugging the idioms on real code. Ignored by default: set
//! `DEXRS_UNIT_DUMP=<application or DEX path>:<class descriptor>[,<class descriptor>..]`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a debugging aid that prints what it finds"
)]

use dexrs_container::Artifact;
use dexrs_decompile::{DecompileOptions, decompile_unit};
use dexrs_model::{Program, Role};

#[test]
#[ignore = "debugging aid: set DEXRS_UNIT_DUMP=<path>:<class descriptor>"]
fn dump_unit() {
    let Ok(spec) = std::env::var("DEXRS_UNIT_DUMP") else {
        eprintln!("skipping dump_unit: DEXRS_UNIT_DUMP is not set");
        return;
    };
    let (path, class) = spec.rsplit_once(':').expect("<path>:<class descriptor>");
    let set = dexrs_decompile::embedded_framework().expect("embedded framework");
    let artifact = Artifact::open(std::path::Path::new(path)).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(&set).expect("framework");
    for entry in &entries {
        let dex = entry.open().expect("dex");
        program
            .add_dex_with(
                &entry.to_string(),
                dex,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    let opts = DecompileOptions::default();
    let plan = dexrs_decompile::plan(&program, &opts, &dexrs_decompile::Hooks::none());
    // Several classes, comma-separated, share the one load of the program.
    for class in class.split(',') {
        let ty = program.symbols().lookup_type(class).expect("class type");
        let id = program.class_id(ty).expect("defined class");
        let unit = plan.unit_of(id).expect("unit");
        let out = decompile_unit(
            &program,
            &plan,
            unit,
            &opts,
            &dexrs_decompile::Hooks::none(),
        )
        .expect("no hooks");
        println!("===== {class}");
        println!("{}", out.text);
        for m in &out.methods {
            if !m.reasons.is_empty() {
                println!("{} {:?}: {:?} {:?}", m.name, m.tier, m.reasons, m.details);
            }
        }
    }
}
