//! Call sites and method handles against baksmali's references: every
//! `invoke-custom` call site and every `const-method-handle` handle of the
//! fixtures (`java-invokedynamic`, `java-records34` in their three builds,
//! `smali-opcodes`, and any other that has them) decoded through
//! `Program::call_site` and `Program::method_handle`, and the method-handle
//! targets the reverse-reference index files, counted per target against
//! the instructions baksmali lists.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "tests fail by panicking on the inputs they chose and report what they compared"
)]

use super::common;

use std::collections::BTreeMap;

use common::smali;
use dexrs_model::{
    CallSiteId, CallSiteIdx, DexId, HandleTarget, MethodHandleId, MethodHandleIdx,
    MethodHandleKind, MethodHandleSym, Opcode, Program, ProgramValue,
};
use dexrs_testkit::require_fixtures;

/// Splits `s` at the commas outside quotes and parentheses.
fn split_top(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut depth, mut quoted, mut escaped) = (0i32, false, false);
    for c in s.chars() {
        if quoted {
            cur.push(c);
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => quoted = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => {
                quoted = true;
                cur.push(c);
            }
            '(' => {
                depth += 1;
                cur.push(c);
            }
            ')' => {
                depth -= 1;
                cur.push(c);
            }
            ',' if depth == 0 => out.push(std::mem::take(&mut cur).trim().to_owned()),
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_owned());
    }
    out
}

/// A method handle as baksmali prints it: `kind@reference`.
fn handle_text(p: &Program<'_>, h: &MethodHandleSym) -> String {
    let s = p.symbols();
    let target = match h.target {
        HandleTarget::Method(m) => s.method_descriptor(m),
        HandleTarget::Field(f) => s.field_descriptor(f),
    };
    format!("{}@{target}", h.kind.name().unwrap())
}

/// The reference a method handle names, as baksmali prints it.
fn target_text(p: &Program<'_>, h: &MethodHandleSym) -> String {
    match h.target {
        HandleTarget::Method(m) => p.symbols().method_descriptor(m),
        HandleTarget::Field(f) => p.symbols().field_descriptor(f),
    }
}

/// Whether an extra argument as baksmali prints it is `v`.
fn arg_matches(p: &Program<'_>, text: &str, v: &ProgramValue) -> bool {
    match v {
        ProgramValue::MethodType(proto) => text == p.symbols().proto_descriptor(*proto),
        ProgramValue::MethodHandle(h) => text == handle_text(p, &p.method_handle(*h).unwrap()),
        v => smali::matches_value(p, text, v),
    }
}

/// The references named by the method handles in a call site's text and its
/// bootstrap method: what the index files the instruction under.
fn call_site_targets(args: &[String], bootstrap: &str) -> Vec<String> {
    let mut out: Vec<String> = args
        .iter()
        .filter_map(|a| {
            let (kind, reference) = a.split_once('@')?;
            (!kind.starts_with('"') && kind.chars().all(|c| c.is_ascii_lowercase() || c == '-'))
                .then(|| reference.to_owned())
        })
        .collect();
    out.push(bootstrap.to_owned());
    out.sort();
    out.dedup();
    out
}

#[derive(Default)]
struct Totals {
    call_sites: usize,
    args: usize,
    const_handles: usize,
    handles: usize,
    handle_sites: usize,
    fixtures: Vec<String>,
}

fn check_fixture(
    name: &str,
    program: &Program<'_>,
    dir: &std::path::Path,
    totals: &mut Totals,
) -> Vec<String> {
    let mut failures = Vec::new();
    let dex = DexId(0);
    let s = program.symbols();
    // Every method handle of the entry decodes.
    let n_handles = program.dex(dex).method_handles().len();
    let mut handles = std::collections::HashSet::new();
    for i in 0..n_handles {
        let h = program
            .method_handle(MethodHandleId {
                dex,
                index: MethodHandleIdx(i),
            })
            .unwrap_or_else(|e| panic!("{name}: method handle {i}: {e}"));
        handles.insert(handle_text(program, &h));
        totals.handles += 1;
    }
    let mut want_targets: BTreeMap<String, usize> = BTreeMap::new();
    for class in smali::parse_dir(dir) {
        for m in &class.methods {
            for line in &m.code {
                if let Some(rest) = line.strip_prefix("const-method-handle ") {
                    let (_, handle) = rest.split_once(", ").unwrap();
                    totals.const_handles += 1;
                    if !handles.contains(handle) {
                        failures.push(format!("{name}: {handle} is no method handle of the entry"));
                    }
                    let (_, reference) = handle.split_once('@').unwrap();
                    *want_targets.entry(reference.to_owned()).or_default() += 1;
                    continue;
                }
                if !line.starts_with("invoke-custom") {
                    continue;
                }
                // invoke-custom {regs}, call_site_N(args)@bootstrap
                let site = line.split_once("}, call_site_").unwrap().1;
                let (index, rest) = site.split_once('(').unwrap();
                let close = rest.rfind(")@").unwrap();
                let (inner, bootstrap) = (&rest[..close], &rest[close + 2..]);
                let parts = split_top(inner);
                let id = CallSiteId {
                    dex,
                    index: CallSiteIdx(index.parse().unwrap()),
                };
                let cs = program
                    .call_site(id)
                    .unwrap_or_else(|e| panic!("{name}: {id}: {e}"));
                totals.call_sites += 1;
                let at = format!("{name} {}: {id}", class.descriptor);
                let want_name = smali::unescape(smali::unquote(&parts[0]).unwrap());
                if want_name != s.string(cs.name).encode_utf16().collect::<Vec<_>>() {
                    failures.push(format!("{at}: name {} vs {}", parts[0], s.string(cs.name)));
                }
                if parts[1] != s.proto_descriptor(cs.proto) {
                    failures.push(format!(
                        "{at}: type {} vs {}",
                        parts[1],
                        s.proto_descriptor(cs.proto)
                    ));
                }
                let boot = program.method_handle(cs.bootstrap).unwrap();
                if boot.kind != MethodHandleKind::InvokeStatic
                    || target_text(program, &boot) != bootstrap
                {
                    failures.push(format!("{at}: bootstrap {bootstrap} vs {boot:?}"));
                }
                let args = &parts[2..];
                if args.len() != cs.args.len() {
                    failures.push(format!(
                        "{at}: {} arguments vs {}",
                        args.len(),
                        cs.args.len()
                    ));
                }
                for (text, v) in args.iter().zip(cs.args.iter()) {
                    totals.args += 1;
                    if !arg_matches(program, text, v) {
                        failures.push(format!("{at}: argument {text} vs {v:?}"));
                    }
                }
                for reference in call_site_targets(args, bootstrap) {
                    *want_targets.entry(reference).or_default() += 1;
                }
            }
        }
    }
    // The handle targets the index files, by the reference they name.
    let mut got_targets: BTreeMap<String, usize> = BTreeMap::new();
    for m in s.method_ids() {
        let sites = program.handle_refs_to_method(m);
        for site in sites {
            assert!(
                matches!(
                    site.op,
                    Opcode::ConstMethodHandle | Opcode::InvokeCustom | Opcode::InvokeCustomRange
                ),
                "{name}: {site:?}"
            );
        }
        if !sites.is_empty() {
            got_targets.insert(s.method_descriptor(m), sites.len());
        }
    }
    for f in s.field_ids() {
        let n = program.handle_refs_to_field(f).len();
        if n > 0 {
            got_targets.insert(s.field_descriptor(f), n);
        }
    }
    totals.handle_sites += got_targets.values().sum::<usize>();
    if want_targets != got_targets {
        failures.push(format!(
            "{name}: handle targets\n  baksmali {want_targets:?}\n  model    {got_targets:?}"
        ));
    }
    let stats = program.xref_stats().unwrap();
    assert_eq!(
        stats.handle_target_sites as usize,
        got_targets.values().sum::<usize>()
    );
    failures
}

#[test]
fn call_sites_and_method_handles_match_the_baksmali_references() {
    let mut totals = Totals::default();
    let mut failures = Vec::new();
    for fixture in require_fixtures() {
        let Some(dir) = fixture.baksmali_ref() else {
            continue;
        };
        let artifact = common::open(&fixture.path);
        let entries = common::entries(&artifact);
        if entries.len() != 1 {
            continue;
        }
        let program = common::build(&entries);
        let has = !program.dex(DexId(0)).call_site_ids().is_empty()
            || !program.dex(DexId(0)).method_handles().is_empty();
        if !has {
            continue;
        }
        totals.fixtures.push(fixture.name.clone());
        failures.extend(check_fixture(&fixture.name, &program, &dir, &mut totals));
    }
    println!(
        "{} fixtures ({}): {} call sites with {} extra arguments, {} const-method-handle, \
         {} method handles, {} handle-target sites",
        totals.fixtures.len(),
        totals.fixtures.join(", "),
        totals.call_sites,
        totals.args,
        totals.const_handles,
        totals.handles,
        totals.handle_sites
    );
    for want in [
        "java-invokedynamic",
        "java-invokedynamic.release",
        "java-invokedynamic.r8",
        "smali-opcodes",
    ] {
        assert!(
            totals.fixtures.iter().any(|f| f == want),
            "{want} was not compared"
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(totals.call_sites > 0 && totals.const_handles > 0 && totals.handle_sites > 0);
}

#[test]
fn bad_ids_are_errors() {
    let fixture = require_fixtures()
        .into_iter()
        .find(|f| f.name == "smali-opcodes")
        .unwrap();
    let artifact = common::open(&fixture.path);
    let entries = common::entries(&artifact);
    let program = common::build(&entries);
    let past = |dex, index| CallSiteId {
        dex: DexId(dex),
        index: CallSiteIdx(index),
    };
    assert!(matches!(
        program.call_site(past(5, 0)),
        Err(dexrs_model::Error::BadItem {
            what: "DEX entry",
            ..
        })
    ));
    assert!(matches!(
        program.call_site(past(0, 1000)),
        Err(dexrs_model::Error::Format { .. })
    ));
    assert!(matches!(
        program.method_handle(MethodHandleId {
            dex: DexId(0),
            index: MethodHandleIdx(1000)
        }),
        Err(dexrs_model::Error::Format { .. })
    ));
}
