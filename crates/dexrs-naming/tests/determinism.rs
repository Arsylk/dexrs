//! The determinism oracle (`docs/DECOMPILE.md` §13.7) with the smart-naming plugin enabled
//! (`docs/PLUGINS.md` §7): every fixture is planned and exported twice, on 1 thread and on
//! 16, with the plugin's default options and again with `--rename-short`; the `.java` and
//! `.java.map` files and `report.json` without its timings are byte-identical.

mod common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use dexrs_decompile::REPORT_FILE;

    use super::common;

    /// Every file under `dir` but the report, by relative path, with its bytes.
    fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut out = BTreeMap::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    let rel = p.strip_prefix(dir).unwrap().to_path_buf();
                    if rel != Path::new(REPORT_FILE) {
                        out.insert(rel, std::fs::read(&p).unwrap());
                    }
                }
            }
        }
        out
    }

    #[test]
    fn exports_with_the_plugin_do_not_depend_on_the_thread_count() {
        let scratch = dexrs_testkit::ScratchDir::new("dexrs-naming-determinism");
        let mut files = 0;
        for fx in dexrs_testkit::fixtures() {
            let name = fx.path.file_name().unwrap().to_string_lossy().into_owned();
            for rename_short in [false, true] {
                common::with_program(&name, Some(common::embedded()), |program| {
                    let mut runs = Vec::new();
                    for threads in [1usize, 16] {
                        let mut opts = common::options(Some(&[]), rename_short);
                        opts.threads = threads;
                        let hooks = common::hooks(&opts);
                        let pool = rayon::ThreadPoolBuilder::new()
                            .num_threads(threads)
                            .build()
                            .unwrap();
                        let plan = pool.install(|| dexrs_decompile::plan(program, &opts, &hooks));
                        let dir = scratch.join(format!("{name}.{rename_short}.{threads}"));
                        let report = dexrs_decompile::export(program, &plan, &dir, &opts, &hooks);
                        assert!(report.errors.is_empty(), "{name}: {:?}", report.errors);
                        assert!(dir.join(REPORT_FILE).exists());
                        runs.push((tree(&dir), report.to_json(false)));
                    }
                    let (a, b) = (&runs[0], &runs[1]);
                    assert_eq!(
                        a.0.keys().collect::<Vec<_>>(),
                        b.0.keys().collect::<Vec<_>>(),
                        "{name}: the file lists differ"
                    );
                    for (p, bytes) in &a.0 {
                        assert!(
                            b.0[p] == *bytes,
                            "{name} (rename_short {rename_short}): {} differs between 1 and 16 \
                             threads",
                            p.display()
                        );
                    }
                    assert_eq!(a.1, b.1, "{name}: report.json without timings differs");
                    files += a.0.len();
                });
            }
        }
        println!("{files} files identical on 1 and 16 threads with smart-naming");
        assert!(files > 0);
    }
}
