//! The fallback bodies of `docs/DECOMPILE.md` §11: with every method of a fixture forced to
//! the bytecode tier, every member kind (methods, constructors of plain classes, enums and
//! records, static initialisers of classes and interfaces) prints a stub that javac
//! compiles: the smali in a comment, an accessible `super(..)` with cast default arguments,
//! `if (true) { throw ..; }`, an enum constructor and a record's canonical constructor that
//! only throw, a record constructor that delegates to the canonical one.

mod common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    use dexrs_ast::Tier;
    use dexrs_decompile::DecompileOptions;
    use dexrs_testkit::JsonValue;

    use super::common::{self, oracle};

    const FIXTURES: [&str; 9] = [
        "java-inner.dex",
        "java-enums.dex",
        "java-java17.dex",
        "java-records34.dex",
        "java-records35.release.dex",
        "java-interfaces.dex",
        "java-generics.r8.dex",
        "java-annotations.dex",
        "java-statics.dex",
    ];

    #[test]
    fn every_forced_member_kind_compiles() {
        let Some(inputs) = oracle::inputs("every_forced_member_kind_compiles") else {
            return;
        };
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-stubs");
        let mut failed = Vec::new();
        for name in FIXTURES {
            let dir = scratch.join(name);
            let (sources, forced, stubs) = common::with_fixture(
                name,
                common::class_set(),
                &DecompileOptions::default(),
                |program, plan| {
                    let all: BTreeSet<_> = program
                        .classes()
                        .flat_map(|c| c.methods.iter())
                        .filter(|m| m.code.is_some())
                        .map(|m| m.id)
                        .collect();
                    let opts = DecompileOptions {
                        force_fallback: all.clone(),
                        ..DecompileOptions::default()
                    };
                    let report = dexrs_decompile::export(
                        program,
                        plan,
                        &dir,
                        &opts,
                        &dexrs_decompile::Hooks::none(),
                    );
                    let stubs = report
                        .methods()
                        .filter(|m| m.has_code && m.hidden.is_none())
                        .inspect(|m| assert_eq!(m.tier, Tier::Bytecode, "{}", m.name))
                        .count();
                    let sources: Vec<PathBuf> =
                        report.units.iter().map(|u| dir.join(&u.path)).collect();
                    (sources, all.len(), stubs)
                },
            );
            let out = scratch.join(format!("{name}.classes"));
            let r = inputs
                .jc
                .run_with_timeout(
                    "compile",
                    &JsonValue::object([
                        (
                            "sources",
                            JsonValue::Array(
                                sources
                                    .iter()
                                    .map(|p| JsonValue::str(&p.display().to_string()))
                                    .collect(),
                            ),
                        ),
                        (
                            "classpath",
                            JsonValue::Array(vec![JsonValue::str(
                                &inputs.android_jar.display().to_string(),
                            )]),
                        ),
                        ("output", JsonValue::str(&out.display().to_string())),
                    ]),
                    oracle::JAVACHECK_TIMEOUT,
                )
                .unwrap();
            let errors: Vec<String> = r
                .get("diagnostics")
                .map(JsonValue::items)
                .unwrap_or_default()
                .iter()
                .filter(|d| {
                    d.get("kind").and_then(JsonValue::as_string).as_deref() == Some("ERROR")
                })
                .map(|d| {
                    format!(
                        "{}:{}: {}",
                        d.get("source")
                            .and_then(JsonValue::as_string)
                            .unwrap_or_default(),
                        d.get("line").and_then(JsonValue::as_u64).unwrap_or(0),
                        d.get("message")
                            .and_then(JsonValue::as_string)
                            .unwrap_or_default()
                    )
                })
                .collect();
            println!(
                "{name:30} {forced:4} methods forced, {stubs:4} stubs printed, {} errors",
                errors.len()
            );
            for e in &errors {
                println!("    {e}");
            }
            if !errors.is_empty() {
                failed.push(name);
            }
        }
        assert!(failed.is_empty(), "stubs that do not compile in {failed:?}");
    }
}
