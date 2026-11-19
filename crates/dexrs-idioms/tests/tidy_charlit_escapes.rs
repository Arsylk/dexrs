//! Every `char` value as the printer spells its literal (`docs/DECOMPILE.md` §7, "Literals":
//! printable characters as themselves, `'\n'`, `'\r'`, `'\''`, `'\\'`, `'\b'`, `'\t'`,
//! `'\f'` by name, the rest as `'\uXXXX'`, lone surrogates included), read back by javac:
//! a generated class compares each of the 65,536 literals with its value. Each comparison is
//! a constant expression, so javac folds it, and a literal it read as another value leaves a
//! report the program prints; a spelling javac rejects (a `'\u000a'`, which Unicode escape
//! translation turns into a line break before lexing) fails the compilation. The char
//! literals pass (`docs/DECOMPILE.md` §8.1) prints its rewrites through this spelling. A
//! test that needs a JDK skips with the reason when there is none.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    reason = "tests assert on inputs they built themselves"
)]

use std::fmt::Write as _;
use std::process::Command;

use dexrs_ast::Literal;
use dexrs_testkit::ScratchDir;

/// The literals of `0 ..= 0xFFFF`, one method per 4,096 values (javac's limits stay far).
fn source() -> String {
    let mut s = String::from("public class Esc {\n");
    for chunk in 0u32..16 {
        writeln!(s, "    static int m{chunk}() {{\n        int bad = 0;").unwrap();
        for v in chunk * 4096..(chunk + 1) * 4096 {
            let lit = Literal::Char(u16::try_from(v).unwrap()).to_java();
            writeln!(
                s,
                "        if ({lit} != {v}) {{ System.out.println(\"{v} \" + (int) {lit}); bad++; }}"
            )
            .unwrap();
        }
        s.push_str("        return bad;\n    }\n");
    }
    s.push_str("    public static void main(String[] a) {\n        int bad = 0;\n");
    for chunk in 0..16 {
        writeln!(s, "        bad += m{chunk}();").unwrap();
    }
    s.push_str("        System.out.println(\"bad \" + bad);\n    }\n}\n");
    s
}

#[test]
fn every_char_literal_reads_back_as_its_value() {
    let jdk = match dexrs_testkit::jdk() {
        Ok(j) => j,
        Err(why) => {
            eprintln!("every_char_literal_reads_back_as_its_value: skipped, {why}");
            return;
        }
    };
    let dir = ScratchDir::new("idioms-charlit-escapes");
    let file = dir.join("Esc.java");
    std::fs::write(&file, source()).unwrap();
    let classes = dir.join("classes");
    let out = Command::new(&jdk.javac)
        .arg("-nowarn")
        .arg("-encoding")
        .arg("UTF-8")
        .arg("-J-Xmx1g")
        .arg("-d")
        .arg(&classes)
        .arg(&file)
        .output()
        .expect("javac runs");
    assert!(
        out.status.success(),
        "javac rejects the literals:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(&jdk.java)
        .arg("-cp")
        .arg(&classes)
        .arg("Esc")
        .output()
        .expect("java runs");
    assert!(
        run.status.success(),
        "Esc fails: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout), "bad 0\n");
}

#[test]
fn the_escape_classes_have_their_spellings() {
    let spell = |v: u16| Literal::Char(v).to_java();
    assert_eq!(spell(u16::from(b'A')), "'A'");
    assert_eq!(spell(0x27), "'\\''");
    assert_eq!(spell(0x5C), "'\\\\'");
    assert_eq!(spell(0x0A), "'\\n'");
    assert_eq!(spell(0x0D), "'\\r'");
    assert_eq!(spell(0x08), "'\\b'");
    assert_eq!(spell(0x09), "'\\t'");
    assert_eq!(spell(0x0C), "'\\f'");
    assert_eq!(spell(0x22), "'\"'");
    assert_eq!(spell(0x00), "'\\u0000'");
    assert_eq!(spell(0x7F), "'\\u007f'");
    assert_eq!(spell(0xE9), "'é'");
    assert_eq!(spell(0x416), "'Ж'");
    assert_eq!(spell(0xD800), "'\\ud800'");
    assert_eq!(spell(0xDFFF), "'\\udfff'");
    assert_eq!(spell(0x2028), "'\\u2028'");
    assert_eq!(spell(0xFFFF), "'\\uffff'");
}
