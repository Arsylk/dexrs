//! The decoder against an independent one: the listing of `tools/refdump`, which
//! decodes with the Go `dexfile` package, equals the listing dex-rs prints from
//! `dexrs-insn` over `dexrs-format` and `dexrs-container`, line for line. The format
//! is specified in `tools/refdump/README.md`.
//!
//! The fixtures are compared against the committed listings
//! `fixtures/ref/<name>.refdump.txt` (gzipped for the `external-*` set); the real
//! applications named by `DEXRS_APKS` are compared against the tool run at test time.

// Tests assert on inputs they read themselves; unwrap, indexing and panic are the intended
// failure mode here, and the counts and timings are printed on purpose.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout
)]

use super::common;

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::refdump::{
    Block, Comparison, Counts, Tally, blocks, compare, print_artifact, print_entry, print_insn,
};
use common::{lines, open_artifact, put_hex, put_i64, put_u64, show};
use dexrs_insn::insns;
use dexrs_testkit::{XorShift64, read_ref, real_apks, require_fixtures, workspace_root};

/// How many differing blocks a failure message lists.
const REPORT_LIMIT: usize = 200;

/// Little-endian bytes of the given code units.
fn units(units: &[u16]) -> Vec<u8> {
    units.iter().flat_map(|u| u.to_le_bytes()).collect()
}

#[test]
fn printer_follows_the_documented_format() {
    // One instruction of every operand layout and the three payloads, each with the line
    // tools/refdump/README.md prescribes for it.
    let cases: &[(&[u16], &str)] = &[
        (&[0x3012], "12 1 0 3"),                            // const/4 v0, #3
        (&[0xf112], "12 1 1 -1"),                           // const/4 v1, #-1
        (&[0x0115, 0x8000], "15 2 1 -2147483648"),          // const/high16 v1
        (&[0x0219, 0x8000], "19 2 2 -9223372036854775808"), // const-wide/high16 v2
        (&[0x0313, 0xffd6], "13 2 3 -42"),                  // const/16 v3, #-42
        (&[0x0416, 0x8000], "16 2 4 -32768"),               // const-wide/16 v4
        (&[0x0414, 0xbeef, 0xdead], "14 3 4 -559038737"),   // const v4, #0xdeadbeef
        (&[0x0417, 0xffff, 0x7fff], "17 3 4 2147483647"),   // const-wide/32 v4
        (
            &[0x0518, 0xcdef, 0x89ab, 0x4567, 0x0123],
            "18 5 5 81985529216486895",
        ), // const-wide v5
        (&[0x2101], "01 1 1 2"),                            // move v1, v2
        (&[0x0102, 0x1234], "02 2 1 4660"),                 // move/from16 v1, v4660
        (&[0x0003, 0x1234, 0xfedc], "03 3 4660 65244"),     // move/16
        (&[0x050c], "0c 1 5"),                              // move-result-object v5
        (&[0x206e, 0x0002, 0x0021], "6e 3 2 1 2 2"),        // invoke-virtual {v1, v2}, method@2
        (&[0x5571, 0x0002, 0x4321], "71 3 5 1 2 3 4 5 2"),  // invoke-static {v1..v5}
        (&[0x0071, 0x0009, 0x0000], "71 3 0 9"),            // invoke-static {}, method@9
        (&[0x0377, 0x0002, 0x0010], "77 3 3 16 2"),         // invoke-static/range {v16..v18}
        (&[0x20fa, 0x0001, 0x0010, 0x0002], "fa 4 2 0 1 1 2"), // invoke-polymorphic
        (&[0x02fb, 0x0001, 0x0003, 0x0004], "fb 4 2 3 1 4"), // invoke-polymorphic/range
        (&[0x10fc, 0x0003, 0x0007], "fc 3 1 7 3"),          // invoke-custom {v7}, call_site@3
        (&[0x01fd, 0x0004, 0x0007], "fd 3 1 7 4"),          // invoke-custom/range {v7}
        (&[0x1024, 0x0005, 0x0000], "24 3 1 0 5"),          // filled-new-array {v0}, type@5
        (&[0x0122, 0x0007], "22 2 1 7"),                    // new-instance v1, type@7
        (&[0x011b, 0x5678, 0x1234], "1b 3 1 305419896"),    // const-string/jumbo
        (&[0x0ffe, 0x0003], "fe 2 15 3"),                   // const-method-handle v15
        (&[0x0fff, 0x0009], "ff 2 15 9"),                   // const-method-type v15
        (&[0x2152, 0x0003], "52 2 1 2 3"),                  // iget v1, v2, field@3
        (&[0x0190, 0x0403], "90 2 1 3 4"),                  // add-int v1, v3, v4
        (&[0x01d8, 0xfe02], "d8 2 1 2 -2"),                 // add-int/lit8 v1, v2, #-2
        (&[0x21d0, 0x8000], "d0 2 1 2 -32768"),             // add-int/lit16 v1, v2, #-32768
        (&[0x2132, 0xfffe], "32 2 1 2 -2"),                 // if-eq v1, v2, -2
        (&[0x0138, 0x0003], "38 2 1 3"),                    // if-eqz v1, +3
        (&[0xfe28], "28 1 -2"),                             // goto -2
        (&[0x0029, 0x8000], "29 2 -32768"),                 // goto/16
        (&[0x002a, 0x0000, 0x8000], "2a 3 -2147483648"),    // goto/32
        (&[0x0526, 0x0010, 0x0000], "26 3 5 16"),           // fill-array-data v5, +16
        (&[0x002b, 0xfffc, 0xffff], "2b 3 0 -4"),           // packed-switch v0, -4
        (&[0x000e], "0e 1"),                                // return-void
        (&[0x003e], "3e 1"),                                // unused-3e
        (&[0x0400], "00 1"),                                // nop with a non-payload high byte
        (
            &[0x0100, 2, 0xffff, 0xffff, 5, 0, 0xfffd, 0xffff],
            "0100 8 2 -1 5 -3",
        ), // packed-switch-payload
        (&[0x0100, 0, 0x0000, 0x8000], "0100 4 0 -2147483648"),
        (
            &[0x0200, 2, 0xff9c, 0xffff, 7, 0, 4, 0, 0xffc4, 0xffff],
            "0200 10 2 -100 7 4 -60",
        ), // sparse-switch-payload
        (&[0x0200, 0], "0200 2 0"),
        (
            &[0x0300, 2, 3, 0, 0xffff, 0x0001, 0x8000],
            "0300 7 2 3 65535 1 32768",
        ), // fill-array-data-payload, 2-byte elements
        (
            &[0x0300, 8, 1, 0, 0xfffe, 0xffff, 0xffff, 0xffff],
            "0300 8 8 1 18446744073709551614",
        ),
        (&[0x0300, 1, 3, 0, 0x0201, 0x00ff], "0300 6 1 3 1 2 255"),
        (&[0x0300, 3, 1, 0, 0x0201, 0x0003], "0300 6 3 1 1 2 3"), // odd width: bytes
        (&[0x0300, 4, 0, 0], "0300 4 4 0"),
    ];
    let mut code: Vec<u16> = Vec::new();
    let mut expected = String::new();
    for (insn, line) in cases {
        // Payloads must start at an even code unit.
        if matches!(insn[0], 0x0100 | 0x0200 | 0x0300) && code.len() % 2 == 1 {
            writeln!(expected, "{} 00 1", code.len()).unwrap();
            code.push(0x0000);
        }
        writeln!(expected, "{} {line}", code.len()).unwrap();
        code.extend_from_slice(insn);
    }
    let bytes = units(&code);
    let mut actual = Vec::new();
    for insn in insns(&bytes) {
        let insn = insn.unwrap();
        assert!(print_insn(&mut actual, &bytes, &insn), "{insn}");
    }
    let actual = String::from_utf8(actual).unwrap();
    for (e, a) in expected.lines().zip(actual.lines()) {
        assert_eq!(e, a, "expected `{e}`, printed `{a}`");
    }
    assert_eq!(expected, actual);
}

#[test]
fn text_helpers() {
    let mut out = Vec::new();
    put_u64(&mut out, 0);
    out.push(b' ');
    put_u64(&mut out, u64::MAX);
    out.push(b' ');
    put_i64(&mut out, i64::MIN);
    out.push(b' ');
    put_hex(&mut out, 0x1a, 4);
    out.push(b' ');
    put_hex(&mut out, 0x12345, 4);
    out.push(b' ');
    put_hex(&mut out, 0, 2);
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "0 18446744073709551615 -9223372036854775808 001a 12345 00"
    );
    assert_eq!(lines(b"").count(), 0);
    assert_eq!(lines(b"\n").collect::<Vec<_>>(), [b""]);
    assert_eq!(lines(b"a\nb\n").collect::<Vec<_>>(), [b"a", b"b"]);
    assert_eq!(lines(b"a\n\nb").collect::<Vec<_>>(), [&b"a"[..], b"", b"b"]);
    assert_eq!(show(b"a\xc0\x80\"b"), "a\\xc0\\x80\\\"b");
    let mut escaped = Vec::new();
    common::refdump::escape(&mut escaped, b"La b\\\xc3\xa9\x7f;");
    assert_eq!(escaped, b"La\\x20b\\x5c\\xc3\\xa9\\x7f;");
}

#[test]
fn comparison_names_the_place_of_a_difference() {
    let reference = b"dex a.dex\nclass 0 LA;\nmethod 1 LA;->m()V 112 1 1 0 3 0\n0 12 1 0 3\n\
                      1 0f 1 0\nmethod 2 LA;->n()V 132 1 1 0 1 0\n0 0e 1\n";
    let mut cmp = Comparison::default();
    compare("same", reference, reference, &mut cmp);
    assert_eq!((cmp.lines, cmp.equal, cmp.mismatches), (3, 3, 0));
    assert!(cmp.messages.is_empty());

    let changed = b"dex a.dex\nclass 0 LA;\nmethod 1 LA;->m()V 112 1 1 0 3 0\n0 12 1 0 4\n\
                    1 0f 1 0\nmethod 2 LA;->n()V 132 1 1 0 1 0\n0 0e 1\n";
    let mut cmp = Comparison::default();
    compare("x.dex", reference, changed, &mut cmp);
    assert_eq!((cmp.lines, cmp.equal, cmp.mismatches), (3, 2, 1));
    assert_eq!(
        cmp.messages,
        [
            "x.dex: dex a.dex class 0 LA;: method 1 LA;->m()V 112 1 1 0 3 0: at code unit 0 \
          (reference line 4): expected `0 12 1 0 3`, actual `0 12 1 0 4`; 1 of 2 lines differ"
        ]
    );

    let missing = b"dex a.dex\nclass 0 LA;\nmethod 2 LA;->n()V 132 1 1 0 1 0\n0 0e 1\n";
    let mut cmp = Comparison::default();
    compare("y.dex", reference, missing, &mut cmp);
    assert_eq!(cmp.mismatches, 3);
    assert_eq!(cmp.messages.len(), 2, "{:#?}", cmp.messages);
    assert_eq!(
        cmp.messages[1],
        "y.dex: dex a.dex class 0 LA;: method 1 LA;->m()V 112 1 1 0 3 0: missing from the \
         dex-rs listing (reference line 3, 2 instruction lines)"
    );
}

/// The blocks of a listing of two DEX files whose `class 0 LA;` and `method 1` headers
/// repeat in the second file, with a different first instruction there.
const ORDER_BLOCKS: &[&str] = &[
    "dex a.dex",
    "class 0 LA;",
    "method 1 LA;->m()V 112 1 1 0 3 0\n0 12 1 0 3\n1 0f 1 0",
    "method 2 LA;->n()V 132 1 1 0 1 0\n0 0e 1",
    "class 1 LB;",
    "method 3 LB;->o()V 152 1 1 0 1 0\n0 0e 1",
    "dex b.dex",
    "class 0 LA;",
    "method 1 LA;->m()V 112 1 1 0 3 0\n0 12 1 0 4\n1 0f 1 0",
];

/// The listing of `ORDER_BLOCKS` in the order `order`.
fn listing_of(order: &[usize]) -> Vec<u8> {
    order
        .iter()
        .flat_map(|&i| format!("{}\n", ORDER_BLOCKS[i]).into_bytes())
        .collect()
}

/// `(lines, equal, mismatches)` of comparing the listing in `order` with the listing in
/// block order, and the messages.
fn compare_order(order: &[usize]) -> ((u64, u64, u64), Vec<String>) {
    let reference = listing_of(&(0..ORDER_BLOCKS.len()).collect::<Vec<_>>());
    let mut cmp = Comparison::default();
    compare("t", &reference, &listing_of(order), &mut cmp);
    ((cmp.lines, cmp.equal, cmp.mismatches), cmp.messages)
}

#[test]
fn comparison_counts_every_block_out_of_place() {
    let (counts, messages) = compare_order(&[0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!((counts, messages.len()), ((6, 6, 0), 0));

    // Two classes swapped: the class that moved and its method are out of place, and
    // their contents still compare equal.
    let (counts, messages) = compare_order(&[0, 4, 5, 1, 2, 3, 6, 7, 8]);
    assert_eq!(counts, (6, 6, 2), "{messages:#?}");
    assert_eq!(
        messages[1..],
        [
            "t: dex a.dex: class 1 LB;: out of place: reference line 8, dex-rs line 2",
            "t: dex a.dex class 1 LB;: method 3 LB;->o()V 152 1 1 0 1 0: out of place: \
             reference line 9, dex-rs line 3",
        ]
    );

    // A method moved from its class to the end of the class before it.
    let (counts, messages) = compare_order(&[0, 1, 2, 3, 5, 4, 6, 7, 8]);
    assert_eq!(counts, (6, 6, 1), "{messages:#?}");
    assert_eq!(
        messages[1],
        "t: dex a.dex class 1 LB;: method 3 LB;->o()V 152 1 1 0 1 0: out of place: reference \
         line 9, dex-rs line 8 under class 0 LA;"
    );

    // The methods of a class in the other order.
    let (counts, messages) = compare_order(&[0, 1, 3, 2, 4, 5, 6, 7, 8]);
    assert_eq!(counts, (6, 6, 1), "{messages:#?}");
    assert!(messages[1].contains(": out of place: "), "{messages:#?}");

    // The DEX files in the other order: every block of the shorter one is out of place,
    // and each is compared with its partner in the same file.
    let (counts, messages) = compare_order(&[6, 7, 8, 0, 1, 2, 3, 4, 5]);
    assert_eq!(counts, (6, 6, 3), "{messages:#?}");
    assert_eq!(
        messages[0],
        "t: the listings have different blocks: 9 in the reference and 9 from dex-rs, 6 of \
         them in place, 3 out of place, 0 only in the reference and 0 only from dex-rs; the \
         differing ones follow"
    );
    assert!(
        messages[1..].iter().all(|m| m.starts_with("t: dex b.dex")),
        "{messages:#?}"
    );

    // A class missing from the first file: its blocks are missing, and the repeated
    // headers of the second file pair with the second file's blocks, not the first's.
    let (counts, messages) = compare_order(&[0, 4, 5, 6, 7, 8]);
    assert_eq!(counts, (6, 3, 6), "{messages:#?}");
    assert_eq!(messages.len(), 4, "{messages:#?}");
    assert!(
        messages[1..]
            .iter()
            .all(|m| m.starts_with("t: dex a.dex") && m.contains("missing from the dex-rs")),
        "{messages:#?}"
    );
}

#[test]
fn every_reordering_of_a_fixture_listing_differs() {
    let fixture = |name: &str| {
        let fixture = require_fixtures()
            .into_iter()
            .find(|f| f.name == name)
            .unwrap();
        read_ref(&fixture.refdump_ref().unwrap())
    };
    let join = |blocks: &[&Block<'_>]| {
        let mut out = Vec::new();
        for block in blocks {
            if !block.header.is_empty() {
                out.extend_from_slice(block.header);
                out.push(b'\n');
            }
            for line in &block.body {
                out.extend_from_slice(line);
                out.push(b'\n');
            }
        }
        out
    };
    let differs = |what: &str, reference: &[u8], actual: &[u8]| {
        let mut cmp = Comparison::default();
        compare(what, reference, actual, &mut cmp);
        assert!(cmp.mismatches > 0, "{what}: no mismatch");
        assert_eq!(cmp.equal, cmp.lines, "{what}: {}", cmp.report(5));
        assert!(
            cmp.messages.iter().any(|m| m.contains(": out of place: ")),
            "{what}: {}",
            cmp.report(5)
        );
    };

    // Any two blocks of one DEX file swapped (the `dex` header stays first, or the blocks
    // above it would be outside any DEX file, which is checked below).
    let text = fixture("java-arith");
    let all = blocks(&text);
    let refs: Vec<&Block<'_>> = all.iter().collect();
    assert_eq!(join(&refs), text);
    let mut headers: Vec<&[u8]> = all.iter().map(|b| b.header).collect();
    headers.sort_unstable();
    headers.dedup();
    assert_eq!(headers.len(), all.len(), "java-arith repeats a header");
    let mut rng = XorShift64::new(0x5eed);
    for _ in 0..200 {
        let (i, j) = (1 + rng.below(all.len() - 1), 1 + rng.below(all.len() - 1));
        if i == j {
            continue;
        }
        let mut swapped = refs.clone();
        swapped.swap(i, j);
        differs(
            &format!("java-arith, blocks {i} and {j} swapped"),
            &text,
            &join(&swapped),
        );
    }
    let mut reversed = refs.clone();
    let methods = 2..all.len();
    reversed[methods].reverse();
    differs("java-arith, methods reversed", &text, &join(&reversed));
    let mut late = refs.clone();
    late.swap(0, 1);
    let mut cmp = Comparison::default();
    compare(
        "java-arith, dex header second",
        &text,
        &join(&late),
        &mut cmp,
    );
    assert!(cmp.mismatches > 0, "{}", cmp.report(5));

    // The DEX files of an archive and the sections of a container in the other order.
    for (name, second) in [
        ("external-multidex", &b"dex classes2.dex"[..]),
        ("external-container041", b"dex external-container041.dex#1"),
    ] {
        let text = fixture(name);
        let all = blocks(&text);
        let at = all.iter().position(|b| b.header == second).unwrap();
        let moved: Vec<&Block<'_>> = all[at..].iter().chain(&all[..at]).collect();
        differs(
            &format!("{name}, files in the other order"),
            &text,
            &join(&moved),
        );
    }
}

#[test]
fn the_counts_of_one_input_are_their_own() {
    // A refdump chunk that dex-rs does not list at all: more mismatches (the headers) than
    // lines, which a summary must not subtract from each other.
    let chunk = b"dex classes2.dex\nclass 0 LA;\nmethod 1 LA;->m()V 112 1 1 0 1 0\n0 0e 1\n\
                  class 1 LB;\n";
    let mut cmp = Comparison::default();
    compare("x.apk", b"dex a.dex\n", b"dex a.dex\n", &mut cmp);
    let before = cmp.tally();
    compare("x.apk", chunk, b"", &mut cmp);
    assert_eq!(
        cmp.tally().since(before),
        Tally {
            lines: 1,
            equal: 0,
            mismatches: 5
        }
    );
    assert_eq!(cmp.tally().since(cmp.tally()), Tally::default());
}

#[test]
fn fixtures_match_refdump_references() {
    let fixtures = require_fixtures();
    let mut cmp = Comparison::default();
    let mut counts = Counts::default();
    let mut missing = Vec::new();
    for fixture in &fixtures {
        let Some(path) = fixture.refdump_ref() else {
            missing.push(fixture.name.clone());
            continue;
        };
        let expected = read_ref(&path);
        let artifact = open_artifact(&fixture.path);
        let mut these = Counts::default();
        let actual = print_artifact(&artifact, &mut these);
        compare(&fixture.name, &expected, &actual, &mut cmp);
        counts.dex_files += these.dex_files;
        counts.classes += these.classes;
        counts.methods += these.methods;
        counts.insns += these.insns;
        counts.payloads += these.payloads;
        counts.errors += these.errors;
    }
    println!(
        "refdump references: {} fixtures, {} DEX files, {} classes, {} methods, {} \
         instructions, {} payloads, {} error lines; {} of {} lines equal, {} differ",
        fixtures.len(),
        counts.dex_files,
        counts.classes,
        counts.methods,
        counts.insns,
        counts.payloads,
        counts.errors,
        cmp.equal,
        cmp.lines,
        cmp.mismatches
    );
    assert!(
        missing.is_empty(),
        "no refdump reference for {missing:?}; run tools/refdump/regen-fixtures.sh"
    );
    assert!(
        cmp.mismatches == 0 && cmp.messages.is_empty(),
        "{} lines differ from the refdump references:\n{}",
        cmp.mismatches,
        cmp.report(REPORT_LIMIT)
    );
    assert!(
        counts.insns > 300_000 && counts.payloads > 100,
        "the fixtures hold fewer instructions than expected: {counts:?}"
    );
    assert_eq!(counts.errors, 0, "error lines in the listings");
}

/// Builds `tools/refdump` into `tools/refdump/bin/refdump` with the Go command `go`
/// (looked up on `PATH`), without network access. Without one the comparison cannot run,
/// and since the test that needs it runs only on request, that is a setup error and
/// fails rather than passing unseen.
fn build_refdump(go: &str) -> PathBuf {
    let dir = workspace_root().join("tools").join("refdump");
    let result = Command::new(go)
        .args(["build", "-o", "bin/refdump", "."])
        .current_dir(&dir)
        .env("GOWORK", "off")
        .env("GOFLAGS", "-mod=readonly")
        .env("GOPROXY", "off")
        .output();
    let output = match result {
        Ok(output) => output,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => panic!(
            "no `{go}` on PATH to build the reference dumper tools/refdump, so the real \
             applications cannot be compared with it: install Go 1.27.1 or newer (the version \
             tools/refdump/go.mod names), or leave this test out with `--skip apk_refdump_diff`"
        ),
        Err(e) => panic!("cannot run {go}: {e}"),
    };
    assert!(
        output.status.success(),
        "go build failed in {}:\n{}{}",
        dir.display(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    dir.join("bin").join("refdump")
}

#[test]
#[should_panic(expected = "no `dexrs-no-such-go` on PATH")]
fn the_reference_dumper_needs_go() {
    build_refdump("dexrs-no-such-go");
}

/// The listing of one DEX file at a time, read from refdump's output as it arrives.
struct DexChunks<R> {
    reader: R,
    /// The `dex` line that starts the next chunk, read ahead.
    next: Vec<u8>,
}

impl<R: BufRead> DexChunks<R> {
    /// The next chunk: a `dex` line and everything up to the next one, or `None` at the
    /// end of the output.
    fn next_chunk(&mut self) -> Option<Vec<u8>> {
        let mut chunk = std::mem::take(&mut self.next);
        let mut line = Vec::new();
        loop {
            line.clear();
            let n = self
                .reader
                .read_until(b'\n', &mut line)
                .expect("read the refdump output");
            if n == 0 {
                break;
            }
            if line.starts_with(b"dex ") && !chunk.is_empty() {
                self.next = line;
                break;
            }
            chunk.extend_from_slice(&line);
        }
        (!chunk.is_empty()).then_some(chunk)
    }
}

#[test]
#[ignore = "needs DEXRS_APKS and the go tool; run by scripts/check.sh --apk"]
fn apk_refdump_diff() {
    let apks = real_apks();
    assert!(!apks.is_empty(), "DEXRS_APKS names no application");
    let t = Instant::now();
    let tool = build_refdump("go");
    println!(
        "built {} in {:.1} s",
        tool.display(),
        t.elapsed().as_secs_f64()
    );
    let mut cmp = Comparison::default();
    for apk in &apks {
        let total = Instant::now();
        let mut child = Command::new(&tool)
            .arg(apk)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("run {}: {e}", tool.display()));
        let mut stderr = child.stderr.take().unwrap();
        let errors = std::thread::spawn(move || {
            let mut text = Vec::new();
            stderr.read_to_end(&mut text).map(|_| text)
        });
        let mut go = DexChunks {
            reader: BufReader::with_capacity(1 << 20, child.stdout.take().unwrap()),
            next: Vec::new(),
        };
        let context = apk.display().to_string();
        let artifact = open_artifact(apk);
        let entries = artifact
            .dex_entries()
            .unwrap_or_else(|e| panic!("{context}: {e}"));
        let (mut print, mut wait, mut diff) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
        let mut counts = Counts::default();
        let mut ours = Vec::new();
        let before = cmp.tally();
        for entry in &entries {
            let t = Instant::now();
            ours.clear();
            print_entry(&mut ours, entry, &mut counts);
            print += t.elapsed();
            let t = Instant::now();
            let theirs = go.next_chunk().unwrap_or_default();
            wait += t.elapsed();
            let t = Instant::now();
            compare(&context, &theirs, &ours, &mut cmp);
            diff += t.elapsed();
        }
        while let Some(rest) = go.next_chunk() {
            compare(&context, &rest, b"", &mut cmp);
        }
        let status = child.wait().unwrap();
        let errors = errors.join().unwrap().unwrap();
        let summary = String::from_utf8_lossy(&errors);
        assert!(
            status.success(),
            "{} failed on {context}: {summary}",
            tool.display()
        );
        let these = cmp.tally().since(before);
        println!(
            "{context}: {} DEX files, {} classes, {} methods, {} instructions, {} payloads; \
             {} of {} lines equal, {} differ; dex-rs printed in {:.2} s, waited {:.2} s for \
             refdump, compared in {:.2} s, {:.2} s in all\n  {}",
            counts.dex_files,
            counts.classes,
            counts.methods,
            counts.insns,
            counts.payloads,
            these.equal,
            these.lines,
            these.mismatches,
            print.as_secs_f64(),
            wait.as_secs_f64(),
            diff.as_secs_f64(),
            total.elapsed().as_secs_f64(),
            summary.trim()
        );
        assert_eq!(
            counts.errors, 0,
            "{context}: error lines in the dex-rs listing"
        );
    }
    assert!(
        cmp.mismatches == 0 && cmp.messages.is_empty(),
        "{} lines differ from refdump:\n{}",
        cmp.mismatches,
        cmp.report(REPORT_LIMIT)
    );
}
