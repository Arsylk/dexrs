//! The whole pipeline over every fixture: plan, decompile every unit, print. No panic; every
//! unit reports exactly the methods its classes define; every printed unit parses (javac's
//! parser through javacheck, when a JDK is available). Set `DEXRS_SHOW=<fixture file>` to
//! print that fixture's units.

mod common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use dexrs_ast::{Stmt, Tier};
    use dexrs_decompile::{DecompileOptions, TierCounts, decompile_unit};
    use dexrs_model::{Enclosing, MethodId};
    use dexrs_testkit::{JsonValue, ScratchDir};

    use super::common;

    #[test]
    fn every_fixture_decompiles() {
        let framework = common::class_set().unwrap_or_else(|| common::embedded());
        let opts = DecompileOptions::default();
        let show = std::env::var("DEXRS_SHOW").ok();
        let mut total = TierCounts::default();
        let mut reasons: BTreeMap<String, u64> = BTreeMap::new();
        let scratch = ScratchDir::new("decompile-pipeline");
        let mut sources: Vec<String> = Vec::new();
        for (k, fx) in dexrs_testkit::fixtures().iter().enumerate() {
            let name = fx.path.file_name().unwrap().to_string_lossy().into_owned();
            let mut tiers = TierCounts::default();
            common::with_fixture(&name, Some(framework), &opts, |program, plan| {
                for id in plan.unit_ids() {
                    let out =
                        decompile_unit(program, plan, id, &opts, &dexrs_decompile::Hooks::none())
                            .unwrap();
                    assert!(!out.text.is_empty(), "{name}: {id} printed nothing");
                    assert!(
                        std::path::Path::new(&out.path)
                            .extension()
                            .is_some_and(|e| e == "java"),
                        "{name}: {}",
                        out.path
                    );
                    // One report per method the unit's classes define, none more.
                    let defined: BTreeSet<MethodId> = plan
                        .unit(id)
                        .unwrap()
                        .classes()
                        .iter()
                        .filter_map(|&c| program.get_class_by_id(c))
                        .flat_map(|c| c.methods.iter().map(|m| m.id))
                        .collect();
                    let reported: Vec<MethodId> = out.methods.iter().map(|m| m.method).collect();
                    let unique: BTreeSet<MethodId> = reported.iter().copied().collect();
                    assert_eq!(
                        unique.len(),
                        reported.len(),
                        "{name}: {id} reports a method twice"
                    );
                    assert_eq!(
                        unique, defined,
                        "{name}: {id} reports other methods than it defines"
                    );
                    let file = scratch.join(format!("{k}")).join(&out.path);
                    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                    std::fs::write(&file, &out.text).unwrap();
                    sources.push(file.display().to_string());
                    for m in &out.methods {
                        if m.has_code && m.hidden.is_none() {
                            tiers.add(m.tier);
                            for r in &m.reasons {
                                *reasons.entry(r.clone()).or_default() += 1;
                            }
                        }
                    }
                    if show.as_deref() == Some(name.as_str()) {
                        println!("===== {} =====\n{}", out.path, out.text);
                        for m in out.methods.iter().filter(|m| m.tier > Tier::Expression) {
                            println!("  {} {} {:?}", m.tier, m.name, m.reasons);
                            for d in &m.details {
                                println!("      {d}");
                            }
                        }
                    }
                }
            });
            println!(
                "{name:40} t1 {:5} t2 {:5} t3 {:5} t4 {:5}",
                tiers.expression, tiers.statement, tiers.listing, tiers.bytecode
            );
            total.expression += tiers.expression;
            total.statement += tiers.statement;
            total.listing += tiers.listing;
            total.bytecode += tiers.bytecode;
        }
        println!(
            "total: t1 {} t2 {} t3 {} t4 {} ({} methods with code)",
            total.expression,
            total.statement,
            total.listing,
            total.bytecode,
            total.total()
        );
        for (r, n) in &reasons {
            println!("  {n:6} {r}");
        }
        // Every unit parses.
        let Some(jc) = dexrs_testkit::javacheck_or_skip("every_fixture_decompiles (parse)") else {
            return;
        };
        let parsed = jc
            .run(
                "parse",
                &JsonValue::object([
                    ("sources", JsonValue::strs(&sources)),
                    (
                        "flags",
                        JsonValue::strs(&["--release".to_owned(), "17".to_owned()]),
                    ),
                    ("classpath", JsonValue::Array(Vec::new())),
                ]),
            )
            .unwrap();
        let units = parsed
            .get("units")
            .map(JsonValue::items)
            .unwrap_or_default();
        assert_eq!(units.len(), sources.len(), "javacheck parsed every unit");
        let bad: Vec<String> = units
            .iter()
            .filter(|u| u.get("ok").and_then(JsonValue::as_bool) == Some(false))
            .map(|u| {
                format!(
                    "{}: {:?}",
                    u.get("source")
                        .and_then(JsonValue::as_string)
                        .unwrap_or_default(),
                    u.get("errors")
                        .map(JsonValue::items)
                        .and_then(|e| e.first())
                        .and_then(|d| d.get("message"))
                        .and_then(JsonValue::as_string)
                )
            })
            .collect();
        println!(
            "parsed {} units, {} with syntax errors",
            sources.len(),
            bad.len()
        );
        assert!(
            bad.is_empty(),
            "units that do not parse:\n{}",
            bad.join("\n")
        );
    }

    #[test]
    fn unplaced_local_and_anonymous_classes_print_in_their_method() {
        // With every method at the bytecode tier no pass places the local and anonymous
        // classes of java-inner: finish declares each at the start of the method its
        // EnclosingMethod names, since nothing else names it.
        let framework = common::class_set().unwrap_or_else(|| common::embedded());
        common::with_fixture(
            "java-inner.dex",
            Some(framework),
            &DecompileOptions::default(),
            |program, plan| {
                let all = program
                    .classes()
                    .flat_map(|c| c.methods.iter())
                    .filter(|m| m.code.is_some())
                    .map(|m| m.id)
                    .collect();
                let opts = DecompileOptions {
                    force_fallback: all,
                    ..DecompileOptions::default()
                };
                let id = plan.unit_ids().next().unwrap();
                let out = decompile_unit(program, plan, id, &opts, &dexrs_decompile::Hooks::none())
                    .unwrap();
                let text = &out.text;
                assert!(
                    text.contains("anonymous class placed as a local class by dex-rs"),
                    "{text}"
                );
                assert!(!text.contains("placed as a member by dex-rs"), "{text}");
                let mut locals = 0;
                for c in &out.ast.classes {
                    let placed = out
                        .ast
                        .classes
                        .iter()
                        .flat_map(dexrs_ast::ClassAst::methods)
                        .any(|m| {
                            m.body
                                .stmts
                                .iter()
                                .any(|st| matches!(st, Stmt::LocalClass(x) if *x == c.id))
                        });
                    let decl = program.class_decl(c.ty).unwrap();
                    if matches!(decl.enclosing, Enclosing::Method(_)) {
                        assert!(placed, "{} is not declared in its method", c.ty.0);
                        locals += 1;
                    }
                }
                assert!(locals >= 3, "{locals} local and anonymous classes");
            },
        );
    }

    #[test]
    fn parameters_and_throws_print_their_generic_signature_types() {
        // Without debug info a body types its parameters by their erasures; the declaration
        // still prints the signature's types, and a thrown type variable as itself.
        let framework = common::class_set().unwrap_or_else(|| common::embedded());
        for fixture in ["java-generics.release.dex", "java-generics.r8.dex"] {
            common::with_fixture(
                fixture,
                Some(framework),
                &DecompileOptions::default(),
                |program, plan| {
                    let c = common::class_named(program, "fx/java/generics/Generics");
                    let out = decompile_unit(
                        program,
                        plan,
                        plan.unit_of(c).unwrap(),
                        &opts(),
                        &dexrs_decompile::Hooks::none(),
                    )
                    .unwrap();
                    let text = &out.text;
                    for expected in [
                        "double sum(List<? extends Number> xs)",
                        "int size(List<?> xs)",
                        "T clamp(T v, T lo, T hi)",
                        "void throwIt(E e) throws E {",
                    ] {
                        assert!(
                            text.contains(expected),
                            "{fixture}: no `{expected}` in\n{text}"
                        );
                    }
                },
            );
        }
    }

    fn opts() -> DecompileOptions {
        DecompileOptions::default()
    }
}
