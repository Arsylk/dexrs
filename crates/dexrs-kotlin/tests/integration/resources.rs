//! Resources on crafted metadata, as `docs/TESTING.md` §4 asks of hostile input: small,
//! well-formed DEX files and `kotlin.Metadata` annotations built to make a decoder
//! allocate without bound, take quadratic time or recurse deeply. Each must end in an
//! error or a result, never in an abort.
//!
//! Every test runs again in a child process of this binary whose address space is
//! capped with `ulimit -v` at 2 GiB and which must finish within [`TIME_LIMIT`]; inside
//! it, the input is decoded on a thread with a 1 MiB stack, half of a default test
//! thread. An allocation the budgets of the crate failed to stop therefore fails the
//! child (and the test, which prints the child's output) instead of the machine, and so
//! does a stack overflow. The time limit is loose because the tests run in a debug
//! build on a shared machine: each input takes well under a second here, and the
//! quadratic and per-element costs these inputs used to have took minutes.

// Tests assert on inputs they built themselves; unwrap and panic are the intended failure
// mode here.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use common::dexbuild::{DexBuilder, Pb, Value};
use dexrs_format::Dex;
use dexrs_kotlin::schema::{
    PbAnnotation, PbAnnotationArgument, PbAnnotationValue, PbClass, PbCompilerPluginData,
    PbPackage, PbStringTableRecord, PbStringTableTypes, PbType, PbTypeArgument, PbTypeParameter,
    PbTypeTable, PbVersionRequirement, PbVersionRequirementTable,
};
use dexrs_kotlin::{
    Error, KotlinClassMetadata, KotlinHeader, MAX_DECODED_SIZE, MAX_HEADER_SIZE, Result,
    read_header, read_metadata,
};

/// The environment variable that marks the capped child process.
const CHILD: &str = "DEXRS_KOTLIN_RESOURCES_CHILD";

/// The address space of the child process, in KiB.
const ADDRESS_SPACE_KIB: u64 = 2 << 20;

/// How long one test may take in its child process.
const TIME_LIMIT: Duration = Duration::from_secs(60);

/// In the child process, runs `case` on a thread with a 1 MiB stack. In the test
/// process, runs the test `name` again in a capped child process and checks that it
/// passes in time.
fn capped(name: &str, case: impl FnOnce() + Send + 'static) {
    if std::env::var_os(CHILD).is_some() {
        let started = Instant::now();
        std::thread::Builder::new()
            .name(name.to_owned())
            .stack_size(1 << 20)
            .spawn(case)
            .unwrap()
            .join()
            .unwrap();
        println!("{name}: {:?}", started.elapsed());
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let child = Command::new("sh")
        .arg("-c")
        .arg(format!(
            "ulimit -v {ADDRESS_SPACE_KIB} && exec \"$0\" \"$@\""
        ))
        .arg(exe)
        .args([
            &format!("resources::{name}"),
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("cannot run the capped child process with sh: {e}"));
    let id = child.id();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    let Ok(out) = rx.recv_timeout(TIME_LIMIT) else {
        let _ = Command::new("kill").args(["-9", &id.to_string()]).status();
        panic!("{name} took more than {TIME_LIMIT:?}");
    };
    let out = out.unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "{name} failed in its capped process ({}):\n{stdout}\n{stderr}",
        out.status
    );
    let marker = format!("{name}: ");
    if let Some(timing) = stdout.lines().find_map(|l| l.split_once(&marker)) {
        println!("{name}: {} in a debug build", timing.1);
    }
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// A header of kind `kind` and version 2.4.0.
fn header(kind: i32, d1: Vec<u16>, d2: Vec<Vec<u16>>) -> KotlinHeader {
    KotlinHeader {
        kind: Some(kind),
        metadata_version: Some(vec![2, 4, 0]),
        data1: vec![d1],
        data2: d2,
        ..KotlinHeader::default()
    }
}

/// A string table in which index i is `d2[i]` for `n` strings.
fn table(n: i32) -> Pb {
    Pb::default().msg(
        PbStringTableTypes::RECORD,
        &Pb::default().int(PbStringTableRecord::RANGE, n),
    )
}

fn decode(h: &KotlinHeader) -> Result<KotlinClassMetadata> {
    h.decode()
}

fn budget_exceeded<T: std::fmt::Debug>(result: Result<T>) {
    match result {
        Err(Error::BudgetExceeded { limit }) => assert_eq!(limit, MAX_DECODED_SIZE),
        other => panic!("expected BudgetExceeded, got {other:?}"),
    }
}

/// The class `Lx/A;` of a DEX file whose metadata annotation has `elements`, decoded.
fn read_class(b: &DexBuilder) -> Result<Option<KotlinClassMetadata>> {
    let bytes = b.build();
    let dex = Dex::open(&bytes).unwrap();
    let (_, def) = dex.class_defs().entries().next().unwrap();
    read_metadata(&dex, &def)
}

// ---- the annotation --------------------------------------------------------------------

#[test]
fn a_d2_string_named_many_times_is_copied_within_the_header_limit() {
    capped(
        "a_d2_string_named_many_times_is_copied_within_the_header_limit",
        || {
            // One 65,535-unit string named 20,000 times by d2: 1.3 GB of copies, in a
            // DEX file of 125 KB.
            let mut b = DexBuilder::default();
            let long = b.string(&"a".repeat(65_535));
            let (k, mv, d1, d2) = (
                b.string("k"),
                b.string("mv"),
                b.string("d1"),
                b.string("d2"),
            );
            let empty_package = b.string("\0\0");
            b.class(
                "Lx/A;",
                vec![
                    (k, Value::Int(2)),
                    (
                        mv,
                        Value::Array(vec![Value::Int(2), Value::Int(4), Value::Int(0)]),
                    ),
                    (d1, Value::Array(vec![Value::String(empty_package)])),
                    (d2, Value::Array(vec![Value::String(long); 20_000])),
                ],
            );
            assert!(matches!(
                read_class(&b),
                Err(Error::HeaderTooLarge { limit, .. }) if limit == MAX_HEADER_SIZE
            ));
            // The same string named 60 times fits, and the file facade decodes.
            let mut b = DexBuilder::default();
            let long = b.string(&"a".repeat(65_535));
            let (k, mv, d1, d2) = (
                b.string("k"),
                b.string("mv"),
                b.string("d1"),
                b.string("d2"),
            );
            let empty_package = b.string("\0\0");
            b.class(
                "Lx/A;",
                vec![
                    (k, Value::Int(2)),
                    (
                        mv,
                        Value::Array(vec![Value::Int(2), Value::Int(4), Value::Int(0)]),
                    ),
                    (d1, Value::Array(vec![Value::String(empty_package)])),
                    (d2, Value::Array(vec![Value::String(long); 60])),
                ],
            );
            assert_eq!(
                read_class(&b).unwrap().unwrap().metadata.kind_name(),
                "FileFacade"
            );
        },
    );
}

#[test]
fn repeated_elements_are_decoded_once() {
    capped("repeated_elements_are_decoded_once", || {
        // A synthetic class (no d1) whose xs names a 1,000,000-character string 4,000
        // times, and whose d2 names it in 4,000 arrays: one decode each, the last
        // kept.
        let mut b = DexBuilder::default();
        let long = b.string(&"x".repeat(1_000_000));
        let short = b.string("y");
        let (k, mv, xs, d2) = (
            b.string("k"),
            b.string("mv"),
            b.string("xs"),
            b.string("d2"),
        );
        let mut elements = vec![
            (k, Value::Int(3)),
            (
                mv,
                Value::Array(vec![Value::Int(2), Value::Int(4), Value::Int(0)]),
            ),
        ];
        for _ in 0..4000 {
            elements.push((xs, Value::String(long)));
            elements.push((d2, Value::Array(vec![Value::String(long)])));
        }
        elements.push((xs, Value::String(short)));
        b.class("Lx/A;", elements);
        let bytes = b.build();
        let dex = Dex::open(&bytes).unwrap();
        let (_, def) = dex.class_defs().entries().next().unwrap();
        let h = read_header(&dex, &def).unwrap().unwrap();
        assert_eq!(h.extra_string(), "y");
        assert_eq!(h.data2.len(), 1);
        assert_eq!(h.decode().unwrap().metadata.kind_name(), "SyntheticClass");
    });
}

#[test]
fn elements_named_by_long_strings_cost_nothing() {
    capped("elements_named_by_long_strings_cost_nothing", || {
        // 250,000 elements whose name is one 500,000-character string, next to the
        // real ones: 125 GB of scanning for the end of the name, if each were resolved.
        let mut b = DexBuilder::default();
        let long = b.string(&"n".repeat(500_000));
        let (k, mv) = (b.string("k"), b.string("mv"));
        let mut elements = vec![
            (k, Value::Int(3)),
            (
                mv,
                Value::Array(vec![Value::Int(2), Value::Int(4), Value::Int(0)]),
            ),
        ];
        elements.extend(std::iter::repeat_with(|| (long, Value::Null)).take(250_000));
        b.class("Lx/A;", elements);
        assert_eq!(
            read_class(&b).unwrap().unwrap().metadata.kind_name(),
            "SyntheticClass"
        );
    });
}

#[test]
fn a_long_version_is_refused_before_it_is_read() {
    capped("a_long_version_is_refused_before_it_is_read", || {
        let mut b = DexBuilder::default();
        let (k, mv) = (b.string("k"), b.string("mv"));
        b.class(
            "Lx/A;",
            vec![
                (k, Value::Int(3)),
                (mv, Value::Array(vec![Value::Int(1); 100_000])),
            ],
        );
        assert_eq!(read_class(&b), Err(Error::BadVersion { len: 100_000 }));
    });
}

// ---- parsing -----------------------------------------------------------------------------

#[test]
fn empty_messages_are_charged_as_they_are_built() {
    capped("empty_messages_are_charged_as_they_are_built", || {
        // A package of 2,000,000 empty properties: two bytes of input each, 1.4 GB
        // of structs before the missing names were noticed.
        let mut message = Pb::default();
        for _ in 0..2_000_000 {
            message.0.extend([0x22, 0x00]);
        }
        let h = header(2, Pb::default().jvm_d1(&message), vec![]);
        budget_exceeded(decode(&h));
    });
}

#[test]
fn repeated_type_ids_fail_before_they_are_collected() {
    capped("repeated_type_ids_fail_before_they_are_collected", || {
        // A class with four million supertype ids, all naming entry 0.
        let tt = Pb::default().msg(PbTypeTable::TYPE, &Pb::default().int(PbType::CLASS_NAME, 0));
        let class = Pb::default()
            .int(PbClass::FQ_NAME, 0)
            .packed(PbClass::SUPERTYPE_ID, std::iter::repeat_n(0, 4_000_000))
            .msg(PbClass::TYPE_TABLE, &tt);
        let h = header(1, table(1).jvm_d1(&class), vec![units("a/B")]);
        assert!(matches!(decode(&h), Err(Error::TooManyTypes { .. })));
    });
}

// ---- reading -----------------------------------------------------------------------------

/// A class whose supertype is entry 17 of a type table in which entry i is
/// `C<entry i-1, entry i-1>` and entry 0 is `C` with `entry0` added: 2^17 references to
/// entry 0.
fn type_dag(entry0: &Pb) -> Pb {
    let mut tt = Pb::default().msg(PbTypeTable::TYPE, entry0);
    for i in 1..=17 {
        let arg = Pb::default().int(PbTypeArgument::TYPE_ID, i - 1);
        let t = Pb::default()
            .int(PbType::CLASS_NAME, 0)
            .msg(PbType::ARGUMENT, &arg)
            .msg(PbType::ARGUMENT, &arg);
        tt = tt.msg(PbTypeTable::TYPE, &t);
    }
    Pb::default()
        .int(PbClass::FQ_NAME, 0)
        .packed(PbClass::SUPERTYPE_ID, [17])
        .msg(PbClass::TYPE_TABLE, &tt)
}

#[test]
fn a_long_name_under_a_type_dag_is_charged_for_every_copy() {
    capped(
        "a_long_name_under_a_type_dag_is_charged_for_every_copy",
        || {
            // 262,143 types named by one 65,535-unit string: 16 GiB of names from 222 bytes.
            let class = type_dag(&Pb::default().int(PbType::CLASS_NAME, 0));
            let h = header(1, table(1).jvm_d1(&class), vec![units(&"a".repeat(65_535))]);
            budget_exceeded(decode(&h));
        },
    );
}

#[test]
fn stars_of_a_shared_type_are_charged_for_every_copy() {
    capped("stars_of_a_shared_type_are_charged_for_every_copy", || {
        // Entry 0 has 1,000 star arguments, built 2^17 times: 14.6 GiB from 4 KB.
        let star = Pb::default().int(PbTypeArgument::PROJECTION, 3);
        let mut entry0 = Pb::default().int(PbType::CLASS_NAME, 0);
        for _ in 0..1000 {
            entry0 = entry0.msg(PbType::ARGUMENT, &star);
        }
        let h = header(1, table(1).jvm_d1(&type_dag(&entry0)), vec![units("a")]);
        budget_exceeded(decode(&h));
    });
}

#[test]
fn a_type_annotation_of_a_shared_type_is_charged_for_every_copy() {
    capped(
        "a_type_annotation_of_a_shared_type_is_charged_for_every_copy",
        || {
            // Entry 0 carries an annotation whose argument is an array of 1,000 empty
            // values (two bytes each), built 2^17 times.
            let mut array = Pb::default().int(1, 12);
            for _ in 0..1000 {
                array = array.bytes(9, &[]);
            }
            let argument = Pb::default().int(1, 0).msg(2, &array);
            let annotation = Pb::default().int(1, 0).msg(2, &argument);
            let entry0 = Pb::default()
                .int(PbType::CLASS_NAME, 0)
                .msg(PbType::ANNOTATION, &annotation);
            let h = header(1, table(1).jvm_d1(&type_dag(&entry0)), vec![units("a")]);
            budget_exceeded(decode(&h));
        },
    );
}

#[test]
fn a_requirement_message_named_many_times_is_charged_for_every_copy() {
    capped(
        "a_requirement_message_named_many_times_is_charged_for_every_copy",
        || {
            // One version requirement whose message is a 65,535-unit string, named by
            // 20,000 one-byte ids of the class: 2.6 GB of messages.
            let requirement = Pb::default().int(PbVersionRequirement::MESSAGE, 1);
            let class = Pb::default()
                .int(PbClass::FQ_NAME, 0)
                .packed(PbClass::VERSION_REQUIREMENT, std::iter::repeat_n(0, 20_000))
                .msg(
                    PbClass::VERSION_REQUIREMENT_TABLE,
                    &Pb::default().msg(PbVersionRequirementTable::REQUIREMENT, &requirement),
                );
            let h = header(
                1,
                table(2).jvm_d1(&class),
                vec![units("a/B"), units(&"m".repeat(65_535))],
            );
            budget_exceeded(decode(&h));
        },
    );
}

/// `n` strings `s0`, `s1`, ... after `first`.
fn names(first: &str, n: usize) -> Vec<Vec<u16>> {
    std::iter::once(units(first))
        .chain((0..n).map(|i| units(&format!("s{i}"))))
        .collect()
}

#[test]
fn many_annotation_arguments_take_linear_time() {
    capped("many_annotation_arguments_take_linear_time", || {
        // One class annotation with 60,000 distinct argument names.
        let n = 60_000;
        let mut annotation = Pb::default().int(PbAnnotation::ID, 0);
        for i in 0..n {
            let value = Pb::default().int(PbAnnotationValue::TYPE, 3);
            let argument = Pb::default()
                .int(PbAnnotationArgument::NAME_ID, i + 1)
                .msg(PbAnnotationArgument::VALUE, &value);
            annotation = annotation.msg(PbAnnotation::ARGUMENT, &argument);
        }
        let class = Pb::default()
            .int(PbClass::FQ_NAME, 0)
            .msg(PbClass::ANNOTATION, &annotation);
        let h = header(1, table(n + 1).jvm_d1(&class), names("a/B", n as usize));
        let m = decode(&h).unwrap();
        let dexrs_kotlin::KotlinMetadata::Class(c) = m.metadata else {
            panic!("not a class");
        };
        assert_eq!(c.annotations[0].arguments.len(), n as usize);
    });
}

#[test]
fn many_plugin_ids_take_linear_time() {
    capped("many_plugin_ids_take_linear_time", || {
        let n = 60_000;
        let mut class = Pb::default().int(PbClass::FQ_NAME, 0);
        for i in 0..n {
            let data = Pb::default()
                .int(PbCompilerPluginData::PLUGIN_ID, i + 1)
                .bytes(PbCompilerPluginData::DATA, &[1]);
            class = class.msg(PbClass::COMPILER_PLUGIN_DATA, &data);
        }
        let h = header(1, table(n + 1).jvm_d1(&class), names("a/B", n as usize));
        let dexrs_kotlin::KotlinMetadata::Class(c) = decode(&h).unwrap().metadata else {
            panic!("not a class");
        };
        assert_eq!(c.compiler_plugin_data.len(), n as usize);
    });
}

#[test]
fn many_type_parameters_take_linear_time() {
    capped("many_type_parameters_take_linear_time", || {
        // 60,000 type parameters, and 60,000 supertypes naming the first of them by
        // name, which the last-wins lookup scans to.
        let n = 60_000;
        let record = Pb::default()
            .int(PbStringTableRecord::RANGE, n + 1)
            .bytes(PbStringTableRecord::STRING, b"T");
        let strings = Pb::default().msg(PbStringTableTypes::RECORD, &record);
        let mut class = Pb::default().int(PbClass::FQ_NAME, 0);
        for i in 0..n {
            let tp = Pb::default()
                .int(PbTypeParameter::ID, i)
                .int(PbTypeParameter::NAME_FIELD, i + 1);
            class = class.msg(PbClass::TYPE_PARAMETER, &tp);
        }
        let by_name = Pb::default().int(PbType::TYPE_PARAMETER_NAME, 1);
        let class = class
            .packed(PbClass::SUPERTYPE_ID, std::iter::repeat_n(0, n as usize))
            .msg(
                PbClass::TYPE_TABLE,
                &Pb::default().msg(PbTypeTable::TYPE, &by_name),
            );
        let h = header(1, strings.jvm_d1(&class), vec![]);
        let dexrs_kotlin::KotlinMetadata::Class(c) = decode(&h).unwrap().metadata else {
            panic!("not a class");
        };
        assert_eq!(c.supertypes.len(), n as usize);
        assert_eq!(
            c.supertypes[0].classifier,
            dexrs_kotlin::KmClassifier::TypeParameter(0)
        );
    });
}

#[test]
fn deep_types_of_every_kind_fit_in_a_small_stack() {
    capped("deep_types_of_every_kind_fit_in_a_small_stack", || {
        // For the four ways types nest, a chain of 256 type table entries read as the
        // supertype, decoded from protobuf, with the deepest entry annotated as deeply
        // as protobuf allows. Entry 255 is at type depth 255, the deepest allowed; a
        // chain of 257 entries is too deep.
        for field in [
            PbType::ARGUMENT,
            PbType::OUTER_TYPE_ID,
            PbType::FLEXIBLE_UPPER_BOUND_ID,
            PbType::ABBREVIATED_TYPE_ID,
        ] {
            for (len, ok) in [(256, true), (257, false)] {
                let mut value = Pb::default().int(1, 8).int(5, 0);
                for _ in 0..56 {
                    value = Pb::default().int(1, 12).msg(9, &value);
                }
                let argument = Pb::default().int(1, 0).msg(2, &value);
                let annotation = Pb::default().int(1, 0).msg(2, &argument);
                let mut tt = Pb::default();
                for i in 0..len {
                    let mut t = Pb::default().int(PbType::CLASS_NAME, 0);
                    if i + 1 < len {
                        t = if field == PbType::ARGUMENT {
                            t.msg(field, &Pb::default().int(PbTypeArgument::TYPE_ID, i + 1))
                        } else {
                            t.int(field, i + 1)
                        };
                    } else {
                        t = t.msg(PbType::ANNOTATION, &annotation);
                    }
                    tt = tt.msg(PbTypeTable::TYPE, &t);
                }
                let class = Pb::default()
                    .int(PbClass::FQ_NAME, 0)
                    .packed(PbClass::SUPERTYPE_ID, [0])
                    .msg(PbClass::TYPE_TABLE, &tt);
                let h = header(1, table(1).jvm_d1(&class), vec![units("a/B")]);
                let result = decode(&h);
                if ok {
                    assert!(result.is_ok(), "field {field}: {result:?}");
                } else {
                    assert!(
                        matches!(result, Err(Error::TypeTooDeep { .. })),
                        "field {field}: {result:?}"
                    );
                }
            }
        }
    });
}

#[test]
fn a_package_can_be_parsed_on_its_own() {
    // PbPackage is public; the budget applies to it through parse_jvm_data too.
    let mut message = Pb::default();
    for _ in 0..3 {
        message.0.extend([0x22, 0x00]);
    }
    let d1 = Pb::default().jvm_d1(&message);
    let bytes: Vec<u8> = d1[1..].iter().map(|&u| u as u8).collect();
    assert!(matches!(
        dexrs_kotlin::schema::parse_jvm_data::<PbPackage>(&bytes),
        Err(Error::MissingField { .. })
    ));
}
