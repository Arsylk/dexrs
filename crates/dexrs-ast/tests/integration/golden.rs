//! Golden files of whole printed units: `tests/golden/<Name>.java` and
//! `<Name>.java.map`. `UPDATE_GOLDEN=1 cargo test` rewrites them; otherwise the test diffs.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    reason = "tests assert on units they built themselves"
)]

use super::common;

use std::path::Path;

use common::World;
use dexrs_ast::SourceMap;

fn check(name: &str, actual: &str, failures: &mut Vec<String>) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    match std::fs::read_to_string(&path) {
        Ok(expected) if expected == actual => {}
        Ok(expected) => {
            let line = expected
                .lines()
                .zip(actual.lines())
                .position(|(a, b)| a != b)
                .unwrap_or_else(|| expected.lines().count().min(actual.lines().count()));
            failures.push(format!(
                "{name} differs from line {}:\n  expected: {:?}\n  actual:   {:?}",
                line + 1,
                expected.lines().nth(line),
                actual.lines().nth(line)
            ));
        }
        Err(e) => failures.push(format!("{name}: {e} (run with UPDATE_GOLDEN=1)")),
    }
}

#[test]
fn golden_units() {
    let mut w = World::new();
    let mut units = common::units::all(&mut w);
    let broken = common::units::broken(&mut w);
    units.push(("Broken", broken.unit));
    let mut failures = Vec::new();
    for (name, u) in &units {
        let out = w.print(u);
        assert_eq!(out.path, format!("com/example/{name}.java"));
        let map = out.source_map.to_text();
        assert_eq!(SourceMap::parse(&map).unwrap(), out.source_map);
        check(&format!("{name}.java"), &out.text, &mut failures);
        check(&format!("{name}.java.map"), &map, &mut failures);
    }
    // The same unit with every type qualified.
    let (_, names) = units.iter().find(|(n, _)| *n == "Names").unwrap();
    w.opts.qualify_all.insert(names.top);
    let out = w.print(names);
    check("Names.qualified.java", &out.text, &mut failures);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn printing_is_deterministic() {
    let mut w = World::new();
    let units = common::units::all(&mut w);
    for (_, u) in &units {
        let a = w.print(u);
        let b = w.print(u);
        assert_eq!(a, b);
    }
}
