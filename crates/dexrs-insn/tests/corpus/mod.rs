//! The code items of every fixture, read through `dexrs-container` and `dexrs-format`,
//! for the fixture sweep (`fixture_sweep.rs`) and the mutation test
//! (`fixture_mutation.rs`) of the decoder.
//!
//! Every fixture is opened as `dexrs-container` opens it, so the entries of
//! `external-multidex.apk` and the sections of the version 041 container are all
//! covered, and every method with code contributes its `insns` bytes. The fixtures are
//! well formed, so anything this walk cannot read is a test failure.

// Each test binary that includes this module uses a different part of it.
#![allow(dead_code)]

use dexrs_container::Artifact;
use dexrs_format::Dex;
use dexrs_testkit::{Fixture, require_fixtures};

/// One code item of a fixture.
pub struct CodeItem {
    /// Where it comes from: the fixture, the logical DEX file, the method and the offset
    /// of the code item.
    pub label: String,
    /// The `insns` array, `2 * insns_size` bytes.
    pub insns: Vec<u8>,
    /// `registers_size`.
    pub registers: u16,
    /// `ins_size`.
    pub ins: u16,
    /// `outs_size`.
    pub outs: u16,
}

/// The code items of one fixture, in load order: DEX file, class definition, then
/// direct and virtual methods in class data order.
pub struct FixtureCode {
    /// The fixture name, such as `java-arith` or `external-multidex`.
    pub name: String,
    /// How many logical DEX files the fixture holds.
    pub dex_files: usize,
    /// Its code items.
    pub items: Vec<CodeItem>,
}

impl FixtureCode {
    /// The total size of the `insns` arrays of the fixture in bytes.
    pub fn code_bytes(&self) -> usize {
        self.items.iter().map(|item| item.insns.len()).sum()
    }
}

/// The code items of every fixture, sorted by fixture name.
pub fn load() -> Vec<FixtureCode> {
    require_fixtures().iter().map(load_fixture).collect()
}

fn load_fixture(fixture: &Fixture) -> FixtureCode {
    let name = &fixture.name;
    let artifact = Artifact::open(&fixture.path).unwrap_or_else(|e| panic!("{name}: {e}"));
    let entries = artifact
        .dex_entries()
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut items = Vec::new();
    for entry in &entries {
        let dex = entry
            .open()
            .unwrap_or_else(|e| panic!("{name} {entry}: {e}"));
        collect(&format!("{name} {entry}"), &dex, &mut items);
    }
    FixtureCode {
        name: name.clone(),
        dex_files: entries.len(),
        items,
    }
}

/// Appends the code items of every method of `dex`, labelled with `file`.
fn collect(file: &str, dex: &Dex<'_>, items: &mut Vec<CodeItem>) {
    for (idx, def) in dex.class_defs().entries() {
        let data = dex
            .class_data(&def)
            .unwrap_or_else(|e| panic!("{file} class_def {}: {e}", idx.0));
        let Some(data) = data else { continue };
        for method in data.methods() {
            let method = method.unwrap_or_else(|e| panic!("{file} class_def {}: {e}", idx.0));
            let Some(off) = method.code_off else { continue };
            let code = dex
                .code(off)
                .unwrap_or_else(|e| panic!("{file} code at {off}: {e}"));
            items.push(CodeItem {
                label: format!("{file} method@{} code@{off}", method.method_idx.0),
                insns: code.insns.to_vec(),
                registers: code.registers_size,
                ins: code.ins_size,
                outs: code.outs_size,
            });
        }
    }
}
