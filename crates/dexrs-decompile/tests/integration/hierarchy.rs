//! Class headers, overrides and bridges decided per hierarchy (`docs/DECOMPILE.md` §9) over
//! `tests/data/hierarchy.dex`, assembled from `tests/data/hierarchy/*.smali`.

use super::common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::path::PathBuf;

    use dexrs_decompile::{DecompileOptions, UnitOutput, decompile_unit};

    use super::common;

    /// The units of the fixture, in the order of `names`.
    fn units(names: &[&str]) -> Vec<UnitOutput> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/hierarchy.dex");
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let opts = DecompileOptions::default();
        let hooks = dexrs_decompile::Hooks::none();
        let plan = dexrs_decompile::plan(&program, &opts, &hooks);
        names
            .iter()
            .map(|n| {
                let c = common::class_named(&program, &format!("t/{n}"));
                decompile_unit(&program, &plan, plan.unit_of(c).unwrap(), &opts, &hooks).unwrap()
            })
            .collect()
    }

    /// Declarations that are right one by one and that javac rejects together: a bridge no
    /// Java compiler writes, a raw interface beside a superclass that fixes it, a dropped
    /// `Signature` above a kept one, duplicates of a covariant bridge, an overload by the
    /// return type alone and a missing implementation. They compile, and every call reaches
    /// the method it reaches in the DEX file.
    #[test]
    fn a_hierarchy_java_cannot_write_as_declared_compiles_and_dispatches_alike() {
        let names = [
            "Hf", "Hg", "Hv", "Hs", "Hc", "Ha", "Hb", "Hn", "Hi", "Hd", "He",
        ];
        let units = units(&names);
        let text = |n: &str| {
            let i = names.iter().position(|x| *x == n).unwrap();
            units.get(i).unwrap().text.as_str()
        };
        let has = |n: &str, part: &str| assert!(text(n).contains(part), "{part}\n{}", text(n));
        // The void target is renamed, the bridge implements Hg<String, String>.
        has("Hv", "public String invoke(String ");
        has("Hv", "/* renamed from: invoke */");
        has("Hc", "extends Hs implements Hg<Object, Object>");
        // Ha has no type parameter, so Hb's bridge overrides put(Object) itself.
        has("Hb", "extends Ha {");
        has("Hb", "public String put(Object ");
        has("Hb", "public final String put(String ");
        has("Hn", "throw new AbstractMethodError();");
        assert_eq!(text("Hd").matches(" a(int ").count(), 1, "{}", text("Hd"));
        has("Hd", "public final String a(int ");
        assert!(!text("He").contains("boolean b()"), "{}", text("He"));
        let main = "package m;\npublic class Main {\n    \
                    public static void main(String[] x) {\n        \
                    t.Hg<String, String> v = new t.Hv();\n        \
                    System.out.print(v.invoke(\"v\"));\n        \
                    t.Hg<Object, Object> c = new t.Hc();\n        \
                    System.out.print(c.invoke(\"c\"));\n        \
                    t.Ha b = new t.Hb();\n        \
                    System.out.print(b.put(\"b\"));\n        \
                    try { new t.Hn().put(\"n\"); } \
                    catch (AbstractMethodError e) { System.out.print(\"n\"); }\n        \
                    t.Hi i = new t.He();\n        \
                    System.out.print(i.a(0));\n        \
                    System.out.print(new t.He().b());\n    }\n}\n";
        let mut sources: Vec<(&str, &str)> = units
            .iter()
            .map(|u| (u.path.as_str(), u.text.as_str()))
            .collect();
        sources.push(("m/Main.java", main));
        if let Some(r) = common::java_run("hierarchy", &sources, "m.Main") {
            let out = r.unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(out, "v.cbna1");
        }
    }
}
