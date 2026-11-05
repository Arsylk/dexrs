//! Shared support for the fixture and round-trip tests: the DEX files of
//! every fixture, the reference disassembly trees, and a line diff.

// Test support: a missing fixture or reference is a test failure. The line diff keeps the
// one-letter names of Myers' paper.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    dead_code
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use dexrs_container::Artifact;
use dexrs_testkit::{Fixture, read_ref, refs_dir};

/// One DEX file of a fixture, with the name its references are recorded
/// under.
pub struct DexFile {
    /// The fixture.
    pub fixture: Fixture,
    /// The reference name: the fixture name, or `<fixture>.<entry>` for an
    /// archive entry.
    pub ref_name: String,
    /// The bytes every offset is relative to (the whole container for a
    /// section of a version 041 container).
    pub bytes: Vec<u8>,
    /// Where the logical file's header is in `bytes`.
    pub header_offset: usize,
    /// The section of a version 041 container (0 otherwise).
    pub section: usize,
}

impl DexFile {
    /// Opens the file.
    pub fn dex(&self) -> dexrs_format::Dex<'_> {
        dexrs_format::Dex::open_at(&self.bytes, self.header_offset).unwrap()
    }
}

/// Every DEX file of every fixture, in fixture order. Only the first
/// section of a version 041 container is included, because baksmali
/// 3.0.10 disassembles only that one.
pub fn dex_files() -> Vec<DexFile> {
    let mut out = Vec::new();
    for fixture in dexrs_testkit::require_fixtures() {
        let artifact = Artifact::open(&fixture.path).unwrap();
        for entry in artifact.dex_entries().unwrap() {
            if entry.section() != 0 {
                continue;
            }
            out.push(DexFile {
                ref_name: fixture.entry_ref_name(entry.name()),
                fixture: fixture.clone(),
                bytes: entry.bytes().to_vec(),
                header_offset: entry.header_offset(),
                section: entry.section(),
            });
        }
    }
    out
}

/// The `java` executable, if one runs.
pub fn java() -> Option<PathBuf> {
    let java = std::env::var_os("JAVA").map_or_else(|| PathBuf::from("java"), PathBuf::from);
    let ok = Command::new(&java)
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success());
    ok.then_some(java)
}

/// The smali classpath, if the jars are there.
pub fn smali_cp() -> Option<String> {
    if let Ok(cp) = std::env::var("SMALI_CP") {
        return Some(cp);
    }
    let lib = std::env::var_os("JADX_LIB").map_or_else(
        || PathBuf::from("/opt/github/jadx/jadx-cli/build/install/jadx/lib"),
        PathBuf::from,
    );
    let mut jars: Vec<String> = std::fs::read_dir(&lib)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            p.extension().is_some_and(|e| e == "jar")
                && ["smali-", "guava-", "antlr", "stringtemplate", "jcommander"]
                    .iter()
                    .any(|prefix| name.starts_with(prefix))
        })
        .map(|p| p.display().to_string())
        .collect();
    jars.sort();
    let has = |part: &str| jars.iter().any(|j| j.contains(part));
    (has("smali-3") && has("smali-baksmali") && has("smali-dexlib2")).then(|| jars.join(":"))
}

/// The reference tree of a DEX file: path relative to the tree (without a
/// `.gz` suffix) to text.
pub fn reference_tree(ref_name: &str) -> BTreeMap<PathBuf, String> {
    let root = refs_dir().join(format!("{ref_name}.baksmali"));
    assert!(root.is_dir(), "no reference tree {}", root.display());
    let mut out = BTreeMap::new();
    collect(&root, &root, &mut out);
    out
}

fn collect(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, String>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect(root, &path, out);
            continue;
        }
        let name = path.to_string_lossy();
        let rel = path.strip_prefix(root).unwrap();
        let rel = match name.strip_suffix(".gz") {
            Some(_) => rel.with_extension(""),
            None => rel.to_path_buf(),
        };
        if rel.extension().is_some_and(|e| e == "smali") {
            let text = String::from_utf8(read_ref(&path)).unwrap();
            out.insert(rel, text);
        }
    }
}

/// Reads a tree of `.smali` files written by a tool: relative path to text.
pub fn read_tree(root: &Path) -> BTreeMap<PathBuf, String> {
    let mut out = BTreeMap::new();
    if root.is_dir() {
        collect(root, root, &mut out);
    }
    out
}

/// The number of lines two texts have in common, by the longest common
/// subsequence (Myers' algorithm), and the line counts of both.
pub fn common_lines(expected: &str, actual: &str) -> (usize, usize, usize) {
    let a: Vec<&str> = expected.lines().collect();
    let b: Vec<&str> = actual.lines().collect();
    if a == b {
        return (a.len(), a.len(), b.len());
    }
    let n = a.len();
    let m = b.len();
    let max = n + m;
    let offset = max + 1;
    let mut v = vec![0usize; 2 * max + 3];
    let mut d_found = max;
    'outer: for d in 0..=max {
        let d_i = d as isize;
        let mut k = -d_i;
        while k <= d_i {
            let idx = (k + offset as isize) as usize;
            let mut x = if k == -d_i || (k != d_i && v[idx - 1] < v[idx + 1]) {
                v[idx + 1]
            } else {
                v[idx - 1] + 1
            };
            let mut y = (x as isize - k) as usize;
            while x < n && y < m && a[x] == b[y] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if x >= n && y >= m {
                d_found = d;
                break 'outer;
            }
            k += 2;
        }
    }
    ((n + m - d_found) / 2, n, m)
}

/// The first line where two texts differ, with a little context, for a
/// failure report.
pub fn first_difference(expected: &str, actual: &str) -> String {
    let a: Vec<&str> = expected.lines().collect();
    let b: Vec<&str> = actual.lines().collect();
    let i = a
        .iter()
        .zip(&b)
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()));
    let from = i.saturating_sub(2);
    let show = |lines: &[&str]| -> String {
        let mut text = String::new();
        for (n, l) in lines.iter().enumerate().skip(from).take(5) {
            let _ = writeln!(text, "      {:5} {l}", n + 1);
        }
        text
    };
    format!(
        "    line {}:\n    expected:\n{}    actual:\n{}",
        i + 1,
        show(&a),
        show(&b)
    )
}

#[test]
fn common_lines_counts_the_longest_common_subsequence() {
    assert_eq!(common_lines("a\nb\nc\n", "a\nb\nc\n"), (3, 3, 3));
    assert_eq!(common_lines("a\nb\nc\n", "a\nc\n"), (2, 3, 2));
    assert_eq!(common_lines("a\nb\n", "x\ny\n"), (0, 2, 2));
    assert_eq!(common_lines("", "a\n"), (0, 0, 1));
    assert_eq!(common_lines("a\nb\nc\nd\n", "b\nx\nd\n"), (2, 4, 3));
}
