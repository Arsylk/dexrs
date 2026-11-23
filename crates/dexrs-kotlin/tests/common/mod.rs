//! Shared support of the integration tests: the fixtures with Kotlin classes, a walk
//! over the classes of a fixture, and the string escaping both reference formats use.

// Each test binary uses its own part of this module; what one leaves unused is not dead.
#![allow(dead_code)]

pub mod dexbuild;
pub mod json;
pub mod kmjson;
pub mod kmtext;
pub mod plan_util;

use std::fmt::Write as _;
use std::path::Path;

use dexrs_container::Artifact;
use dexrs_format::{ClassDefItem, Dex};
use dexrs_testkit::Fixture;

/// The fixtures built from Kotlin sources, `kotlin-<set>` and `kotlin-<set>.r8`.
pub fn kotlin_fixtures() -> Vec<Fixture> {
    let fixtures: Vec<Fixture> = dexrs_testkit::require_fixtures()
        .into_iter()
        .filter(|f| f.name.starts_with("kotlin-"))
        .collect();
    assert!(
        fixtures.len() >= 22,
        "expected the 11 Kotlin sets in debug and R8 builds, found {}",
        fixtures.len()
    );
    fixtures
}

/// One class definition of a fixture, with the logical DEX file it is in.
pub struct ClassAt<'d, 'a> {
    /// The logical DEX file.
    pub dex: &'d Dex<'a>,
    /// The class definition.
    pub def: ClassDefItem,
    /// The class's type descriptor as UTF-16 code units.
    pub descriptor: Vec<u16>,
}

impl ClassAt<'_, '_> {
    /// The descriptor as a Rust string, lossily.
    pub fn descriptor_lossy(&self) -> String {
        String::from_utf16_lossy(&self.descriptor)
    }
}

/// Calls `f` for every class definition of every logical DEX file of the artifact at
/// `path`, in load order and then `class_defs` order.
pub fn for_each_class(path: &Path, mut f: impl FnMut(&ClassAt<'_, '_>)) {
    let artifact = Artifact::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let entries = artifact
        .dex_entries()
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    for entry in &entries {
        let dex = entry
            .open()
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for (_, def) in dex.class_defs().entries() {
            let descriptor = dex
                .type_desc(def.class)
                .unwrap_or_else(|e| panic!("{entry}: {e}"))
                .utf16_units()
                .collect();
            f(&ClassAt {
                dex: &dex,
                def,
                descriptor,
            });
        }
    }
}

/// The string as `KmText.java` and `KmDump.java` escape it, without quotes: `"` and
/// `\` behind a backslash, printable ASCII as itself, every other UTF-16 unit as
/// `\uXXXX` in lower-case hex.
pub fn escape_units(units: impl IntoIterator<Item = u16>) -> String {
    let mut out = String::new();
    for u in units {
        match u {
            0x22 | 0x5C => {
                out.push('\\');
                out.push(char::from(u as u8));
            }
            0x20..=0x7E => out.push(char::from(u as u8)),
            _ => {
                let _ = write!(out, "\\u{u:04x}");
            }
        }
    }
    out
}

/// [`escape_units`] of a Rust string.
pub fn escape(s: &str) -> String {
    escape_units(s.encode_utf16())
}

/// The first line where two texts differ, with a few lines of context, or `None`.
pub fn first_difference(expected: &str, actual: &str) -> Option<String> {
    let e: Vec<&str> = expected.lines().collect();
    let a: Vec<&str> = actual.lines().collect();
    let n = e.len().max(a.len());
    (0..n).find(|&i| e.get(i) != a.get(i)).map(|i| {
        let from = i.saturating_sub(3);
        let mut out = format!("first difference at line {}:\n", i + 1);
        for j in from..i {
            let _ = writeln!(out, "    {}", e.get(j).unwrap_or(&"<end>"));
        }
        let _ = writeln!(out, "  - {}", e.get(i).unwrap_or(&"<end>"));
        let _ = writeln!(out, "  + {}", a.get(i).unwrap_or(&"<end>"));
        out
    })
}
