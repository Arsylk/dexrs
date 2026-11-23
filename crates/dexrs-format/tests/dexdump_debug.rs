//! The line table and the local-variable table of every method of every
//! fixture equal `dexdump -d`'s `positions` and `locals` listings, which are
//! produced by ART's own debug-info decoder.

// Tests assert on fixtures they read themselves; unwrap, indexing and panic are the intended
// failure mode here, and the counts are printed on purpose.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::cast_possible_truncation
)]

use dexrs_format::{Dex, LocalName, LocalVarTable, container_sections};
use dexrs_testkit::{Fixture, dex_fixtures, external_dir, external_fixtures};

/// The `positions` and `locals` lines of one method, trimmed.
#[derive(Debug, Default, PartialEq, Eq)]
struct OracleMethod {
    positions: Vec<String>,
    locals: Vec<String>,
}

#[derive(Debug, Default)]
struct OracleClass {
    direct: Vec<OracleMethod>,
    virtual_: Vec<OracleMethod>,
}

/// Parses the per-method debug listings of a `dexdump -d` output; one
/// entry per `Opened` logical file.
fn parse_dexdump(text: &str) -> Vec<Vec<OracleClass>> {
    #[derive(PartialEq, Clone, Copy)]
    enum Mode {
        None,
        Positions,
        Locals,
    }
    #[derive(PartialEq, Clone, Copy)]
    enum Section {
        Other,
        Direct,
        Virtual,
    }
    let mut files: Vec<Vec<OracleClass>> = Vec::new();
    let mut section = Section::Other;
    let mut mode = Mode::None;
    for line in text.lines() {
        if line.starts_with("Opened '") {
            files.push(Vec::new());
            continue;
        }
        let Some(classes) = files.last_mut() else {
            continue;
        };
        if line.starts_with("Class #") {
            classes.push(OracleClass::default());
            section = Section::Other;
            mode = Mode::None;
            continue;
        }
        let Some(class) = classes.last_mut() else {
            continue;
        };
        if line.starts_with("  ") && !line.starts_with("    ") {
            // A class-level key or section header.
            section = if line.starts_with("  Direct methods") {
                Section::Direct
            } else if line.starts_with("  Virtual methods") {
                Section::Virtual
            } else {
                Section::Other
            };
            mode = Mode::None;
            continue;
        }
        let list = match section {
            Section::Direct => &mut class.direct,
            Section::Virtual => &mut class.virtual_,
            Section::Other => continue,
        };
        if line.starts_with("    #") {
            list.push(OracleMethod::default());
            mode = Mode::None;
            continue;
        }
        if line.starts_with("      positions") {
            mode = Mode::Positions;
            continue;
        }
        if line.starts_with("      locals") {
            mode = Mode::Locals;
            continue;
        }
        if line.starts_with("        ") && mode != Mode::None {
            let method = list.last_mut().unwrap();
            match mode {
                Mode::Positions => method.positions.push(line.trim().to_string()),
                Mode::Locals => method.locals.push(line.trim().to_string()),
                Mode::None => {}
            }
            continue;
        }
        if !line.starts_with("        ") {
            mode = Mode::None;
        }
    }
    files
}

/// Our positions and locals of every method of every class, in the same
/// shape as the oracle.
fn render_dex(dex: &Dex<'_>) -> Vec<OracleClass> {
    let mut table = LocalVarTable::new();
    let mut out = Vec::new();
    for def in &dex.class_defs() {
        let mut class = OracleClass::default();
        let Some(data) = dex.class_data(&def).unwrap() else {
            out.push(class);
            continue;
        };
        for (list, virtual_) in [
            (data.direct_methods(), false),
            (data.virtual_methods(), true),
        ] {
            for method in list {
                let method = method.unwrap();
                let mut m = OracleMethod::default();
                if let Some(off) = method.code_off {
                    let code = dex.code(off).unwrap();
                    if let Some(debug_off) = code.debug_info_off {
                        let info = dex.debug_info(debug_off).unwrap();
                        // dexdump stops emitting positions once the address passes the last
                        // instruction's start offset, which R8's shared pc2pc debug_info
                        // items rely on when shorter methods share a longer table.
                        let last_start = dexrs_insn::insns(code.insns)
                            .take_while(Result::is_ok)
                            .filter_map(Result::ok)
                            .last()
                            .map_or_else(|| code.insns_size(), |i| i.at().0);
                        for p in info.positions() {
                            let p = p.unwrap();
                            if p.address.0 > last_start {
                                break;
                            }
                            m.positions
                                .push(format!("{:#06x} line={}", p.address.0, p.line as i32));
                        }
                        // ART logs and gives up on a frame it cannot decode;
                        // dexdump then prints no locals.
                        if dex.local_variables(&method, &code, &mut table).is_ok() {
                            for var in &table {
                                let name = match var.name {
                                    LocalName::This => "this".to_string(),
                                    LocalName::Named(s) => {
                                        dex.string(s).unwrap().to_string_lossy().into_owned()
                                    }
                                    LocalName::Anonymous => "(null)".to_string(),
                                };
                                let type_ = if var.type_.is_some() {
                                    dex.type_desc(var.type_)
                                        .unwrap()
                                        .to_string_lossy()
                                        .into_owned()
                                } else {
                                    "(null)".to_string()
                                };
                                let sig = if var.signature.is_some() {
                                    dex.string(var.signature)
                                        .unwrap()
                                        .to_string_lossy()
                                        .into_owned()
                                } else {
                                    String::new()
                                };
                                let line = format!(
                                    "{:#06x} - {:#06x} reg={} {name} {type_} {sig}",
                                    var.start.0, var.end.0, var.reg
                                );
                                m.locals.push(line.trim_end().to_string());
                            }
                        }
                    }
                }
                if virtual_ {
                    class.virtual_.push(m);
                } else {
                    class.direct.push(m);
                }
            }
        }
        out.push(class);
    }
    out
}

/// The plain-text `dexdump -d` reference of a fixture, if there is one.
fn oracle_path(f: &Fixture, external: bool) -> Option<std::path::PathBuf> {
    if external {
        let p = external_dir()
            .join("oracle")
            .join(format!("{}.dexdump.txt", f.name));
        p.is_file().then_some(p)
    } else {
        f.dexdump_ref()
    }
}

#[test]
fn positions_and_locals_match_dexdump() {
    let mut mismatches = Vec::new();
    let mut methods = 0usize;
    let mut positions = 0usize;
    let mut locals = 0usize;
    let mut files = 0usize;
    let fixtures: Vec<(Fixture, bool)> = external_fixtures()
        .into_iter()
        .map(|f| (f, true))
        .chain(
            dex_fixtures()
                .into_iter()
                .filter(|f| !f.name.starts_with("external-"))
                .map(|f| (f, false)),
        )
        .collect();
    for (f, external) in &fixtures {
        let Some(path) = oracle_path(f, *external) else {
            continue;
        };
        let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        let oracle = parse_dexdump(&text);
        let bytes = f.bytes();
        let sections = container_sections(&bytes).unwrap();
        assert_eq!(oracle.len(), sections.len(), "{}: logical files", f.name);
        for (i, (range, oracle)) in sections.iter().zip(&oracle).enumerate() {
            let dex = Dex::open_at(&bytes, range.start).unwrap();
            let ours = render_dex(&dex);
            let name = format!("{}[{i}]", f.name);
            assert_eq!(ours.len(), oracle.len(), "{name}: class count");
            for (c, (ours, theirs)) in ours.iter().zip(oracle).enumerate() {
                let desc = dex
                    .type_desc(
                        dex.class_def(dexrs_format::ClassDefIdx(c as u32))
                            .unwrap()
                            .class,
                    )
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                for (list, ours, theirs) in [
                    ("direct", &ours.direct, &theirs.direct),
                    ("virtual", &ours.virtual_, &theirs.virtual_),
                ] {
                    if ours.len() != theirs.len() {
                        mismatches.push(format!(
                            "{name} {desc} {list}: {} methods, dexdump lists {}",
                            ours.len(),
                            theirs.len()
                        ));
                        continue;
                    }
                    for (j, (o, t)) in ours.iter().zip(theirs).enumerate() {
                        methods += 1;
                        positions += t.positions.len();
                        locals += t.locals.len();
                        if o != t {
                            mismatches.push(format!(
                                "{name} {desc} {list} #{j}:\n  expected: {t:#?}\n  actual:   {o:#?}"
                            ));
                        }
                    }
                }
            }
            files += 1;
        }
    }
    println!(
        "dexdump oracle: {files} logical files, {methods} methods, {positions} positions, \
         {locals} locals, {} mismatches",
        mismatches.len()
    );
    assert!(
        files >= 60 && locals >= 3000,
        "{files} files, {locals} locals"
    );
    assert!(
        mismatches.is_empty(),
        "{} mismatches:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}
