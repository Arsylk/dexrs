//! `dexrs classset` over small inputs built in the test: JARs of the class
//! files `dexrs-classfile` commits under `tests/data/classes` (javac 25,
//! `--release 17`, with every declaration form the set records), a `.jmod`
//! with its `JM` header, and a `ct.sym` with release directories. The set
//! keeps what javap shows of every class, a module input hides its packages
//! from later inputs while JARs merge,
//! `ct.sym` entries are chosen by release, every problem is reported and
//! leaves the output alone, a compressed set reads back as the same set, the
//! binary keeps its exit codes, and mutated class files never make the
//! command panic or print unsafe text.

// Tests assert on inputs they built themselves; unwrap, indexing and panic are the intended
// failure mode here.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::float_cmp
)]

use super::common;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use dexrs::Error;
use dexrs::commands::{
    ClassSetOptions, ClassSetProblemKind, ClassSetSummary, InputKind, classset, load_class_set,
};
use dexrs_classfile::{ClassFile, CpEntry, Mutf8Defect};
use dexrs_model::ClassSet;
use dexrs_model::classset::{SetClass, SetValue};
use dexrs_testkit::{ScratchDir, mutations, workspace_root};

/// The committed class files of `dexrs-classfile`'s tests.
fn data_dir() -> PathBuf {
    workspace_root().join("crates/dexrs-classfile/tests/data/classes")
}

/// The bytes of a committed class file, by its path under `data_dir`.
fn class_file(rel: &str) -> Vec<u8> {
    let path = data_dir().join(rel);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Every class file of the `plain` set: its entry name and bytes.
fn demo_classes() -> Vec<(String, Vec<u8>)> {
    let dir = data_dir().join("plain/demo");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| Path::new(n).extension().is_some_and(|x| x == "class"))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|n| {
            let bytes = std::fs::read(dir.join(&n)).unwrap();
            (format!("demo/{n}"), bytes)
        })
        .collect()
}

/// A ZIP archive of stored entries.
fn zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let refs: Vec<(&[u8], &[u8])> = entries
        .iter()
        .map(|(n, b)| (n.as_bytes(), b.as_slice()))
        .collect();
    common::stored_zip(&refs)
}

/// Writes `bytes` to `name` in `dir` and returns the path.
fn put(dir: &ScratchDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Runs the command, checks that what it printed is safe, and returns the
/// summary with the text.
fn run(options: &ClassSetOptions) -> (ClassSetSummary, String) {
    let mut out = Vec::new();
    let summary = classset(options, &mut out).unwrap_or_else(|e| panic!("classset: {e}"));
    let text = common::safe_text("classset", &out).to_owned();
    (summary, text)
}

/// A class file built by hand, version 61, for shapes javac does not write.
/// The constant pool holds each string, class and string constant once, so
/// a name used many times is one index used many times.
#[derive(Default)]
struct Hand {
    pool: Vec<u8>,
    count: u16,
    utf8: HashMap<Vec<u8>, u16>,
    refs: HashMap<(u8, u16), u16>,
}

impl Hand {
    /// The index of the `CONSTANT_Utf8` entry with these bytes.
    fn utf8(&mut self, s: &[u8]) -> u16 {
        if let Some(&i) = self.utf8.get(s) {
            return i;
        }
        self.pool.push(1);
        self.pool
            .extend_from_slice(&u16::try_from(s.len()).unwrap().to_be_bytes());
        self.pool.extend_from_slice(s);
        self.count += 1;
        self.utf8.insert(s.to_vec(), self.count);
        self.count
    }

    /// The index of a `CONSTANT_Class` (tag 7) or `CONSTANT_String` (tag 8)
    /// entry naming the string `s`.
    fn named(&mut self, tag: u8, s: &[u8]) -> u16 {
        let u = self.utf8(s);
        if let Some(&i) = self.refs.get(&(tag, u)) {
            return i;
        }
        self.pool.push(tag);
        self.pool.extend_from_slice(&u.to_be_bytes());
        self.count += 1;
        self.refs.insert((tag, u), self.count);
        self.count
    }

    fn class(&mut self, name: &[u8]) -> u16 {
        self.named(7, name)
    }

    fn string(&mut self, s: &[u8]) -> u16 {
        self.named(8, s)
    }

    /// A field or method: access, name, descriptor and attributes (name,
    /// body).
    fn member(
        &mut self,
        access: u16,
        name: &[u8],
        desc: &[u8],
        attrs: &[(&str, Vec<u8>)],
    ) -> Vec<u8> {
        let mut m = access.to_be_bytes().to_vec();
        m.extend_from_slice(&self.utf8(name).to_be_bytes());
        m.extend_from_slice(&self.utf8(desc).to_be_bytes());
        m.extend_from_slice(&u16::try_from(attrs.len()).unwrap().to_be_bytes());
        for (attr, body) in attrs {
            m.extend_from_slice(&self.utf8(attr.as_bytes()).to_be_bytes());
            m.extend_from_slice(&u32::try_from(body.len()).unwrap().to_be_bytes());
            m.extend_from_slice(body);
        }
        m
    }

    /// The class file of class `name` (a public abstract class extending
    /// `Object`) with these interfaces (pool indices), fields and methods.
    fn finish(
        mut self,
        name: &[u8],
        interfaces: &[u16],
        fields: &[Vec<u8>],
        methods: &[Vec<u8>],
    ) -> Vec<u8> {
        let this = self.class(name);
        let sup = self.class(b"java/lang/Object");
        let mut c = vec![0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 61];
        c.extend_from_slice(&(self.count + 1).to_be_bytes());
        c.extend_from_slice(&self.pool);
        c.extend_from_slice(&0x0421u16.to_be_bytes());
        c.extend_from_slice(&this.to_be_bytes());
        c.extend_from_slice(&sup.to_be_bytes());
        for list in [
            interfaces
                .iter()
                .map(|i| i.to_be_bytes().to_vec())
                .collect(),
            fields.to_vec(),
            methods.to_vec(),
        ] {
            c.extend_from_slice(&u16::try_from(list.len()).unwrap().to_be_bytes());
            c.extend(list.into_iter().flatten());
        }
        c.extend_from_slice(&0u16.to_be_bytes());
        c
    }
}

/// A public abstract class `name` with an abstract method per name in
/// `methods`, each `()I`.
fn abstract_class(name: &str, methods: &[&str]) -> Vec<u8> {
    let mut h = Hand::default();
    let methods: Vec<Vec<u8>> = methods
        .iter()
        .map(|m| h.member(0x0401, m.as_bytes(), b"()I", &[]))
        .collect();
    h.finish(name.as_bytes(), &[], &[], &methods)
}

/// The names of the methods of class `d` in the set.
fn method_names(set: &ClassSet, d: &str) -> Vec<String> {
    let mut names: Vec<String> = class(set, d)
        .methods()
        .map(|m| m.name().to_owned())
        .collect();
    names.sort();
    names
}

/// The class of a set by descriptor.
fn class<'s>(set: &'s ClassSet, d: &str) -> SetClass<'s> {
    set.find(d)
        .unwrap_or_else(|| panic!("{d} is not in the set"))
}

#[test]
fn a_jar_of_class_files_becomes_a_set_with_every_declaration() {
    let dir = ScratchDir::new("classset-jar");
    let mut entries = demo_classes();
    let classes = entries.len() - 1; // package-info is not a class
    entries.push((
        "META-INF/MANIFEST.MF".into(),
        b"Manifest-Version: 1.0\n".to_vec(),
    ));
    // A multi-release JAR's versioned classes are not on its base class path.
    entries.push((
        "META-INF/versions/11/demo/Extra.class".into(),
        class_file("module/demo/api/Api.class"),
    ));
    entries.push((
        "module-info.class".into(),
        class_file("module/module-info.class"),
    ));
    entries.push(("demo/".into(), Vec::new()));
    let jar = put(&dir, "demo.jar", &zip(&entries));
    let out = dir.join("demo.dxcs");
    let (summary, text) = run(&ClassSetOptions::new([&jar], &out));
    assert!(summary.problems.is_empty(), "{text}");
    let input = &summary.inputs[0];
    assert_eq!(input.kind, InputKind::Jar);
    assert_eq!(input.entries, classes as u64, "{text}");
    assert_eq!(input.added, classes as u64);
    assert_eq!(
        (input.shadowed, input.repeated, input.other_releases),
        (0, 0, 0)
    );
    assert_eq!(summary.label, "demo.jar");
    // The one string constant with an unpaired surrogate is left out, and said so.
    assert_eq!(
        summary.dropped,
        ["Ldemo/Features;->STRING:Ljava/lang/String;"]
    );
    assert!(
        text.contains(
            "Ldemo/Features;->STRING:Ljava/lang/String;: constant value left out: it holds an \
             unpaired surrogate"
        ),
        "{text}"
    );
    assert!(text.contains(&format!("wrote {}: {classes} classes", out.display())));
    assert_eq!(summary.written, Some(summary.set_bytes));

    let set = load_class_set(&out).unwrap();
    assert_eq!(set.len(), classes);
    assert_eq!(set.label(), Some("demo.jar"));
    assert_eq!(
        (
            summary.classes,
            summary.fields,
            summary.methods,
            summary.strings
        ),
        (
            set.len(),
            set.field_count(),
            set.method_count(),
            set.string_count()
        )
    );
    assert!(set.find("Ldemo/package-info;").is_none());
    assert!(set.find("Ldemo/api/Api;").is_none());
    assert!(set.find("Lmodule-info;").is_none());

    // Every class keeps every member, fields in declaration order.
    for (name, bytes) in demo_classes() {
        let cf = ClassFile::parse(&bytes).unwrap();
        let Some(c) = set.find(&format!("L{};", cf.name())) else {
            assert!(name.ends_with("package-info.class"), "{name}");
            continue;
        };
        assert_eq!(c.access(), u32::from(cf.access().bits()), "{name}");
        let fields: Vec<String> = cf.fields().iter().map(|f| f.name.to_string()).collect();
        let kept: Vec<&str> = c.fields().map(|f| f.name()).collect();
        assert_eq!(kept, fields, "{name}");
        assert_eq!(c.methods().count(), cf.methods().len(), "{name}");
    }

    // What javap shows of demo.Features.
    let f = class(&set, "Ldemo/Features;");
    assert_eq!(f.access(), 0x21);
    assert_eq!(f.superclass(), Some("Ljava/lang/Object;"));
    assert_eq!(
        f.interfaces().collect::<Vec<_>>(),
        ["Ljava/lang/Comparable;", "Ljava/io/Serializable;"]
    );
    assert_eq!(
        f.signature(),
        Some(
            "<T::Ljava/lang/Comparable<-TT;>;>Ljava/lang/Object;Ljava/lang/Comparable<Ldemo/\
             Features<TT;>;>;Ljava/io/Serializable;"
        )
    );
    assert!(f.inner().is_none());
    // Member classes: the InnerClasses entries whose outer class is Features, in order.
    assert_eq!(
        f.member_classes().collect::<Vec<_>>(),
        [
            "Ldemo/Features$Kind;",
            "Ldemo/Features$Defaults;",
            "Ldemo/Features$Nested;",
            "Ldemo/Features$Inner;"
        ]
    );
    let constant = |name: &str| {
        f.fields()
            .find(|x| x.name() == name)
            .unwrap_or_else(|| panic!("{name}"))
            .constant()
    };
    assert_eq!(constant("INT"), Some(SetValue::Int(42)));
    assert_eq!(constant("LONG"), Some(SetValue::Long(i64::MIN)));
    assert_eq!(constant("CHAR"), Some(SetValue::Int(99)));
    assert_eq!(constant("BOOL"), Some(SetValue::Int(1)));
    assert_eq!(constant("BYTE"), Some(SetValue::Int(-3)));
    assert_eq!(constant("SHORT"), Some(SetValue::Int(300)));
    assert_eq!(constant("STRING"), None);
    assert_eq!(constant("ANON"), None);
    let bits = |v: Option<SetValue>| match v {
        Some(SetValue::Float(x)) => u64::from(x.to_bits()),
        Some(SetValue::Double(x)) => x.to_bits(),
        other => panic!("{other:?}"),
    };
    assert_eq!(bits(constant("FLOAT")), 1);
    assert_eq!(bits(constant("NAN")), 0x7FC0_0000);
    assert_eq!(bits(constant("DOUBLE")), (-0.0f64).to_bits());
    assert_eq!(bits(constant("INF")), f64::NEG_INFINITY.to_bits());
    assert_eq!(bits(constant("SMALL")), 1);
    let list = f.fields().find(|x| x.name() == "list").unwrap();
    assert_eq!(list.signature(), Some("Ljava/util/List<+TT;>;"));
    let tv = f.fields().find(|x| x.name() == "tv").unwrap();
    assert_eq!((tv.access(), tv.descriptor()), (0xC2, "I"));
    let generic = f.method("generic", "(I[Ljava/lang/String;)V").unwrap();
    assert_eq!(generic.access(), 0x81);
    assert_eq!(
        generic.signature(),
        Some("<E:Ljava/lang/Exception;>(I[Ljava/lang/String;)V^TE;^Ljava/io/IOException;")
    );
    assert_eq!(
        generic.exceptions().collect::<Vec<_>>(),
        ["Ljava/lang/Exception;", "Ljava/io/IOException;"]
    );
    let params: Vec<(Option<&str>, u32)> = generic
        .parameters()
        .unwrap()
        .map(|p| (p.name, p.access))
        .collect();
    assert_eq!(params, [(Some("a"), 0x10), (Some("rest"), 0)]);
    assert_eq!(f.method("nat", "()V").unwrap().access(), 0x120);
    assert!(f.method("nat", "()V").unwrap().parameters().is_none());
    let bridge = f.method("compareTo", "(Ljava/lang/Object;)I").unwrap();
    assert_eq!(bridge.access(), 0x1041);
    assert_eq!(
        bridge
            .parameters()
            .unwrap()
            .map(|p| (p.name, p.access))
            .collect::<Vec<_>>(),
        [(Some("o"), 0x1000)]
    );
    assert!(f.method("<clinit>", "()V").is_some());
    assert_eq!(f.methods_named("compareTo").count(), 2);

    // Nested classes: their own InnerClasses entry.
    let inner = |d: &str| class(&set, d).inner().unwrap();
    let kind = inner("Ldemo/Features$Kind;");
    assert_eq!(
        (kind.outer, kind.name),
        (Some("Ldemo/Features;"), Some("Kind"))
    );
    assert_eq!(kind.access & 0x4008, 0x4008, "static enum");
    let deeper = inner("Ldemo/Features$Inner$Deeper;");
    assert_eq!(
        (deeper.outer, deeper.name, deeper.access),
        (Some("Ldemo/Features$Inner;"), Some("Deeper"), 0)
    );
    let anonymous = inner("Ldemo/Features$1;");
    assert_eq!((anonymous.outer, anonymous.name), (None, None));
    let local = inner("Ldemo/Features$1Local;");
    assert_eq!((local.outer, local.name), (None, Some("Local")));
    let constant_body = inner("Ldemo/Features$Kind$1;");
    assert_eq!(
        (
            constant_body.outer,
            constant_body.name,
            constant_body.access
        ),
        (None, None, 0x4010)
    );
    let k = class(&set, "Ldemo/Features$Kind;");
    assert_eq!(
        k.signature(),
        Some("Ljava/lang/Enum<Ldemo/Features$Kind;>;")
    );
    let enum_fields: Vec<(&str, u32)> = k
        .fields()
        .filter(|x| x.access() & 0x4000 != 0)
        .map(|x| (x.name(), x.access()))
        .collect();
    assert_eq!(enum_fields, [("A", 0x4019), ("B", 0x4019)]);
    assert!(k.member_classes().next().is_none());
    let defaults = class(&set, "Ldemo/Features$Defaults;");
    assert_eq!(defaults.access(), 0x600);
    assert_eq!(defaults.method("helper", "()I").unwrap().access(), 0x2);
    assert_eq!(
        class(&set, "Ldemo/Circle;").superclass(),
        Some("Ljava/lang/Record;")
    );
    assert_eq!(class(&set, "Ldemo/Shape;").access(), 0x600);

    // Annotation defaults of every kind.
    let visible = class(&set, "Ldemo/Visible;");
    let default = |name: &str, desc: &str| {
        visible
            .method(name, desc)
            .unwrap_or_else(|| panic!("{name}{desc}"))
            .annotation_default()
    };
    assert_eq!(default("i", "()I"), Some(SetValue::Int(3)));
    assert_eq!(
        default("s", "()[Ljava/lang/String;"),
        Some(SetValue::Array(vec![
            SetValue::String("a".into()),
            SetValue::String("b".into())
        ]))
    );
    assert_eq!(
        default("e", "()Ljava/lang/annotation/ElementType;"),
        Some(SetValue::Enum {
            ty: "Ljava/lang/annotation/ElementType;".into(),
            name: "FIELD".into()
        })
    );
    assert_eq!(
        default("cls", "()Ljava/lang/Class;"),
        Some(SetValue::Class("V".into()))
    );
    assert_eq!(
        default("arr", "()[Ldemo/Hidden;"),
        Some(SetValue::Array(Vec::new()))
    );
    assert_eq!(
        default("nested", "()Ldemo/Hidden;"),
        Some(SetValue::Annotation {
            ty: "Ldemo/Hidden;".into(),
            elements: vec![("value".into(), SetValue::String("d".into()))]
        })
    );
    assert_eq!(default("b", "()B"), Some(SetValue::Byte(1)));
    assert_eq!(default("c", "()C"), Some(SetValue::Char(10)));
    assert_eq!(default("sh", "()S"), Some(SetValue::Short(-2)));
    assert_eq!(default("l", "()J"), Some(SetValue::Long(5)));
    assert!(matches!(default("f", "()F"), Some(SetValue::Float(x)) if x.is_nan()));
    assert_eq!(default("d", "()D"), Some(SetValue::Double(1.5)));
    assert_eq!(default("z", "()Z"), Some(SetValue::Boolean(true)));
    assert_eq!(visible.access(), 0x2600);
}

#[test]
fn jars_merge_packages_and_the_first_class_of_a_name_wins() {
    let dir = ScratchDir::new("classset-order");
    let square = class_file("plain/demo/Square.class");
    let circle = class_file("plain/demo/Circle.class");
    let api = class_file("module/demo/api/Api.class");
    let first = put(
        &dir,
        "first.jar",
        &zip(&[("demo/Square.class".into(), square.clone())]),
    );
    // Circle is in demo, which the first JAR defines too: the class path
    // merges the two. Square again, in the second JAR and twice in one
    // input: the first wins.
    let second = put(
        &dir,
        "second.jar",
        &zip(&[
            ("demo/Circle.class".into(), circle),
            ("demo/Square.class".into(), square.clone()),
            ("demo/api/Api.class".into(), api.clone()),
            ("demo/api/Api.class".into(), api),
        ]),
    );
    let out = dir.join("set.dxcs");
    let (summary, text) = run(&ClassSetOptions::new([&first, &second], &out));
    assert!(summary.problems.is_empty(), "{text}");
    let [a, b] = summary.inputs.as_slice() else {
        panic!("{:?}", summary.inputs)
    };
    assert_eq!((a.entries, a.added, a.shadowed), (1, 1, 0));
    assert_eq!(
        (b.entries, b.added, b.shadowed, b.repeated),
        (4, 2, 0, 2),
        "{text}"
    );
    assert!(
        text.contains("2 classes added, 2 repeated left out"),
        "{text}"
    );
    assert_eq!(summary.label, "first.jar + second.jar");
    let mut names: Vec<String> = load_class_set(&out)
        .unwrap()
        .classes()
        .map(|c| c.descriptor().to_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["Ldemo/Circle;", "Ldemo/Square;", "Ldemo/api/Api;"]);
}

#[test]
fn packages_an_earlier_jmod_defines_are_not_taken_from_a_later_input() {
    let dir = ScratchDir::new("classset-module-order");
    let mut jmod = b"JM\x01\x00".to_vec();
    jmod.extend_from_slice(&zip(&[(
        "classes/demo/Square.class".into(),
        class_file("plain/demo/Square.class"),
    )]));
    let module = put(&dir, "demo.jmod", &jmod);
    // Circle is in demo, which the module defines; Api's package is new.
    let jar = put(
        &dir,
        "later.jar",
        &zip(&[
            (
                "demo/Circle.class".into(),
                class_file("plain/demo/Circle.class"),
            ),
            (
                "demo/api/Api.class".into(),
                class_file("module/demo/api/Api.class"),
            ),
        ]),
    );
    let out = dir.join("set.dxcs");
    let (summary, text) = run(&ClassSetOptions::new([&module, &jar], &out));
    assert!(summary.problems.is_empty(), "{text}");
    let b = &summary.inputs[1];
    assert_eq!(
        (b.entries, b.added, b.shadowed, b.repeated),
        (2, 1, 1, 0),
        "{text}"
    );
    assert!(
        text.contains("1 in packages of earlier inputs left out"),
        "{text}"
    );
    let mut names: Vec<String> = load_class_set(&out)
        .unwrap()
        .classes()
        .map(|c| c.descriptor().to_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["Ldemo/Square;", "Ldemo/api/Api;"]);

    // A JAR first hides nothing: the module's class of demo still comes in.
    let (summary, text) = run(&ClassSetOptions::new([&jar, &module], &out));
    assert!(summary.problems.is_empty(), "{text}");
    assert_eq!(
        (summary.inputs[1].added, summary.inputs[1].shadowed),
        (1, 0),
        "{text}"
    );
}

#[test]
fn a_jmod_is_read_after_its_header() {
    let dir = ScratchDir::new("classset-jmod");
    let archive = zip(&[
        (
            "classes/module-info.class".into(),
            class_file("module/module-info.class"),
        ),
        (
            "classes/demo/api/Api.class".into(),
            class_file("module/demo/api/Api.class"),
        ),
        ("lib/libdemo.so".into(), b"\x7fELF".to_vec()),
        ("conf/demo.properties".into(), b"x=1\n".to_vec()),
        (
            "demo/Square.class".into(),
            class_file("plain/demo/Square.class"),
        ),
    ]);
    let mut jmod = b"JM\x01\x00".to_vec();
    jmod.extend_from_slice(&archive);
    let path = put(&dir, "demo.jmod", &jmod);
    let out = dir.join("set.dxcs");
    let (summary, text) = run(&ClassSetOptions::new([&path], &out));
    assert!(summary.problems.is_empty(), "{text}");
    assert_eq!(summary.inputs[0].kind, InputKind::Jmod);
    assert_eq!(summary.inputs[0].entries, 1);
    assert!(
        text.contains("demo.jmod: jmod: 1 class files, 1 classes added"),
        "{text}"
    );
    let set = load_class_set(&out).unwrap();
    let api = class(&set, "Ldemo/api/Api;");
    assert_eq!(api.access(), 0x601);
    assert_eq!(
        api.method("name", "()Ljava/lang/String;").unwrap().access(),
        0x401
    );
    assert_eq!(set.len(), 1);
}

#[test]
fn ct_sym_entries_are_chosen_by_release() {
    let dir = ScratchDir::new("classset-ctsym");
    let ct = zip(&[
        (
            "8/demo.mod/demo/Square.sig".into(),
            class_file("plain/demo/Square.class"),
        ),
        (
            "9A/demo.mod/demo/Circle.sig".into(),
            class_file("plain/demo/Circle.class"),
        ),
        (
            "BCDEFGHIJ/demo.mod/demo/Shape.sig".into(),
            class_file("plain/demo/Shape.class"),
        ),
        (
            "H/demo.mod/module-info.sig".into(),
            class_file("module/module-info.class"),
        ),
        (
            "89ABCDEFGHIJKLMNOP/demo.mod/demo/api/Api.sig".into(),
            class_file("module/demo/api/Api.class"),
        ),
        ("89ABCDEFGHIJKLMNOP/demo.mod/demo/".into(), Vec::new()),
    ]);
    let path = put(&dir, "ct.sym", &ct);
    let out = dir.join("set.dxcs");
    let names = |release: u32| {
        let mut options = ClassSetOptions::new([&path], &out);
        options.release = Some(release);
        let (summary, text) = run(&options);
        assert!(summary.problems.is_empty(), "{text}");
        assert_eq!(summary.inputs[0].kind, InputKind::CtSym);
        assert_eq!(summary.label, format!("ct.sym (release {release})"));
        assert!(
            text.contains(&format!("ct.sym: ct.sym, release {release}: ")),
            "{text}"
        );
        let set = load_class_set(&out).unwrap();
        let names: Vec<String> = set.classes().map(|c| c.descriptor().to_owned()).collect();
        (names, summary.inputs[0].other_releases)
    };
    assert_eq!(
        names(17),
        (vec!["Ldemo/Shape;".into(), "Ldemo/api/Api;".into()], 2)
    );
    assert_eq!(
        names(8),
        (vec!["Ldemo/Square;".into(), "Ldemo/api/Api;".into()], 2)
    );
    assert_eq!(
        names(10),
        (vec!["Ldemo/Circle;".into(), "Ldemo/api/Api;".into()], 2)
    );
    assert_eq!(
        names(11),
        (vec!["Ldemo/Shape;".into(), "Ldemo/api/Api;".into()], 2)
    );

    // Without a release, and with one ct.sym does not have, nothing is written.
    let (summary, text) = run(&ClassSetOptions::new([&path], &out));
    assert!(
        text.contains("holds 4 ct.sym signature entries (.sig); --release selects a release"),
        "{text}"
    );
    assert_eq!(summary.written, None);
    let mut options = ClassSetOptions::new([&path], &out);
    options.release = Some(7);
    let (summary, _) = run(&options);
    assert_eq!(
        summary.first_error().unwrap().to_string(),
        format!("{}: has no class for release 7", path.display())
    );
}

#[test]
fn problems_are_reported_and_nothing_is_written() {
    let dir = ScratchDir::new("classset-problems");
    let out = put(&dir, "set.dxcs", b"the old set");
    let square = class_file("plain/demo/Square.class");
    // A class file cut short, one that is not a class file, one whose name
    // holds an unpaired surrogate, and one whose int constant sits on a
    // long field.
    let mut surrogate = square.clone();
    patch_utf8(&mut surrogate, b"demo/Square", b"demo/Sq\xed\xa0\x80e");
    let mut mismatch = class_file("plain/demo/Features.class");
    patch_utf8(&mut mismatch, b"I", b"J");
    let jar = put(
        &dir,
        "bad.jar",
        &zip(&[
            ("demo/Cut.class".into(), square[..square.len() / 2].to_vec()),
            ("demo/Text.class".into(), b"not a class".to_vec()),
            ("demo/Sq.class".into(), surrogate),
            ("demo/Features.class".into(), mismatch),
            (
                "demo/Circle.class".into(),
                class_file("plain/demo/Circle.class"),
            ),
        ]),
    );
    let not_zip = put(&dir, "Square.class", &square);
    let empty = put(&dir, "empty.jar", &zip(&[("README".into(), b"x".to_vec())]));
    let missing = dir.join("missing.jar");
    let (summary, text) = run(&ClassSetOptions::new(
        [&jar, &not_zip, &empty, &missing],
        &out,
    ));
    assert_eq!(summary.written, None);
    assert_eq!(
        std::fs::read(&out).unwrap(),
        b"the old set",
        "the old set stays"
    );
    let kinds: Vec<(Option<&str>, String)> = summary
        .problems
        .iter()
        .map(|p| {
            let kind = match &p.kind {
                ClassSetProblemKind::ClassFile(_) => "class file".to_owned(),
                ClassSetProblemKind::Record(e) => format!("record: {e}"),
                ClassSetProblemKind::Input(reason) => format!("input: {reason}"),
                other => format!("{other:?}"),
            };
            (p.entry.as_deref(), kind)
        })
        .collect();
    assert_eq!(kinds.len(), 7, "{kinds:#?}");
    assert_eq!(kinds[0], (Some("demo/Cut.class"), "class file".into()));
    assert_eq!(kinds[1], (Some("demo/Text.class"), "class file".into()));
    assert_eq!(kinds[2].0, Some("demo/Sq.class"));
    assert!(
        kinds[2].1.contains(
            "Ldemo/Sq\u{fffd}e;: a name, descriptor or signature holds an unpaired surrogate"
        ),
        "{}",
        kinds[2].1
    );
    assert_eq!(
        kinds[3],
        (
            Some("demo/Features.class"),
            "record: class set record Ldemo/Features;: a ConstantValue of a kind its field's \
             type cannot hold"
                .into()
        )
    );
    assert!(
        kinds[4].1.starts_with("input: not a JAR, jmod or ct.sym"),
        "{kinds:?}"
    );
    assert_eq!(kinds[5], (None, "input: holds no class files".into()));
    assert!(kinds[6].1.starts_with("input: "), "{kinds:?}");
    assert_eq!(summary.inputs[0].added, 1, "Circle is fine");
    assert_eq!(
        text.lines().filter(|l| l.starts_with("!! ")).count(),
        7,
        "{text}"
    );
    assert!(text.ends_with("nothing written: 7 problems\n"), "{text}");
    let first = summary.first_error().unwrap();
    assert!(matches!(first, Error::ClassFile { .. }), "{first:?}");
    assert!(
        first.to_string().starts_with(&format!(
            "{}: demo/Cut.class: not a readable class file: ",
            jar.display()
        )),
        "{first}"
    );
    assert!(matches!(
        summary.problems[2].to_error(),
        Error::ClassRecord { .. }
    ));
    assert!(matches!(
        summary.problems[4].to_error(),
        Error::ClassSetInput { .. }
    ));

    // Without inputs, or with a release ct.sym cannot name, the command does not start.
    let mut out_text = Vec::new();
    let e = classset(
        &ClassSetOptions::new(Vec::<PathBuf>::new(), &out),
        &mut out_text,
    )
    .unwrap_err();
    assert!(matches!(e, Error::Usage(_)), "{e:?}");
    let mut options = ClassSetOptions::new([&jar], &out);
    options.release = Some(36);
    assert!(matches!(
        classset(&options, &mut out_text),
        Err(Error::Usage(_))
    ));
    // An output that cannot be written is the command's own error.
    let fine = put(
        &dir,
        "fine.jar",
        &zip(&[("demo/Square.class".into(), square)]),
    );
    let options = ClassSetOptions::new([&fine], dir.join("no/such/dir/set.dxcs"));
    let e = classset(&options, &mut out_text).unwrap_err();
    assert!(matches!(e, Error::Io(_)), "{e:?}");
    assert!(e.to_string().contains("no/such/dir/set.dxcs"), "{e}");
}

/// Replaces the bytes of the `CONSTANT_Utf8` entry `from` of a class file
/// with `to`, of the same length.
fn patch_utf8(class: &mut [u8], from: &[u8], to: &[u8]) {
    assert_eq!(from.len(), to.len());
    let cf = ClassFile::parse(class).unwrap();
    let (index, _) = cf
        .pool()
        .entries()
        .find(|(_, e)| matches!(e, CpEntry::Utf8(u) if u.as_bytes() == from))
        .unwrap();
    // The entry: tag, u2 length, then the bytes.
    let at = cf.pool().offset(index).unwrap().0 as usize + 3;
    drop(cf);
    class[at..at + to.len()].copy_from_slice(to);
}

#[test]
fn a_compressed_set_reads_back_as_the_same_set() {
    let dir = ScratchDir::new("classset-zlib");
    let jar = put(&dir, "demo.jar", &zip(&demo_classes()));
    let raw = dir.join("raw.dxcs");
    let packed = dir.join("packed.dxcs");
    let (plain, _) = run(&ClassSetOptions::new([&jar], &raw));
    let mut options = ClassSetOptions::new([&jar], &packed);
    options.compress = true;
    options.label = Some("demo classes".into());
    let (summary, text) = run(&options);
    assert!(text.contains(", compressed to "), "{text}");
    let file = std::fs::read(&packed).unwrap();
    assert_eq!(Some(file.len()), summary.written);
    assert!(
        file.len() < summary.set_bytes / 2,
        "{} of {}",
        file.len(),
        summary.set_bytes
    );
    assert_eq!(file[0], 0x78, "a zlib header");
    let inflated = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&file, 1 << 24).unwrap();
    let set = ClassSet::from_bytes(inflated).unwrap();
    assert_eq!(set.label(), Some("demo classes"));
    let loaded = load_class_set(&packed).unwrap();
    assert_eq!(loaded.as_bytes(), set.as_bytes());
    // The same declarations as the raw set; only the label differs.
    let raw_set = load_class_set(&raw).unwrap();
    assert_eq!(raw_set.len(), set.len());
    assert_eq!(plain.set_bytes, std::fs::read(&raw).unwrap().len());
    assert_eq!(raw_set.label(), Some("demo.jar"));

    // A damaged file is an error, not a panic.
    let mut cut = file.clone();
    cut.truncate(file.len() / 2);
    let damaged = put(&dir, "cut.dxcs", &cut);
    let e = load_class_set(&damaged).unwrap_err();
    assert!(matches!(e, Error::ClassSetInput { .. }), "{e:?}");
    let not_a_set = put(&dir, "text.dxcs", b"DXCS but nothing else");
    let e = load_class_set(&not_a_set).unwrap_err();
    assert!(matches!(e, Error::ClassSet { .. }), "{e:?}");
    let e = load_class_set(dir.join("missing.dxcs")).unwrap_err();
    assert!(matches!(e, Error::ClassSetInput { .. }), "{e:?}");
}

/// The binary: exit code, standard output and standard error.
fn dexrs(args: &[&std::ffi::OsStr]) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_dexrs"))
        .args(args)
        .output()
        .unwrap();
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn the_binary_exits_with_the_documented_codes() {
    let dir = ScratchDir::new("classset-bin");
    let jar = put(&dir, "demo.jar", &zip(&demo_classes()));
    let out = dir.join("set.dxcs");
    let os = |p: &Path| p.as_os_str().to_owned();
    let (code, stdout, stderr) = dexrs(&[
        "classset".as_ref(),
        &os(&jar),
        "-o".as_ref(),
        &os(&out),
        "--compress".as_ref(),
    ]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
    assert!(
        stdout.contains("demo.jar: JAR: 14 class files, 14 classes added"),
        "{stdout}"
    );
    assert!(stdout.contains("note: "), "{stdout}");
    assert_eq!(load_class_set(&out).unwrap().len(), 14);

    let (code, stdout, _) = dexrs(&["classset".as_ref(), "--help".as_ref()]);
    assert_eq!(code, 0);
    assert!(stdout.starts_with("usage: dexrs classset"), "{stdout}");
    let (code, stdout, _) = dexrs(&["--help".as_ref()]);
    assert_eq!(code, 0);
    assert!(
        stdout.contains("  classset <input>... -o <file>\n"),
        "{stdout}"
    );
    let (code, _, stderr) = dexrs(&["classset".as_ref(), &os(&jar)]);
    assert_eq!(code, 2);
    assert!(stderr.contains("classset needs an output file"), "{stderr}");
    let (code, _, stderr) = dexrs(&[
        "classset".as_ref(),
        &os(&jar),
        "-o".as_ref(),
        &os(&out),
        "--release=x".as_ref(),
    ]);
    assert_eq!(code, 2, "{stderr}");

    let bad = put(
        &dir,
        "bad\u{1b}[2J.jar",
        &zip(&[("A.class".into(), b"\xca\xfe".to_vec())]),
    );
    let before = std::fs::read(&out).unwrap();
    let (code, stdout, stderr) = dexrs(&["classset".as_ref(), &os(&bad), "-o".as_ref(), &os(&out)]);
    assert_eq!(code, 1);
    assert!(stdout.contains("!! "), "{stdout}");
    assert!(stdout.ends_with("nothing written: 1 problem\n"), "{stdout}");
    assert!(stderr.starts_with("dexrs: "), "{stderr}");
    assert!(
        stderr.contains("bad\\u001b[2J.jar: A.class: not a readable class file"),
        "{stderr}"
    );
    common::safe_text("stdout", stdout.as_bytes());
    common::safe_text("stderr", stderr.as_bytes());
    assert_eq!(std::fs::read(&out).unwrap(), before);
}

#[test]
fn mutated_class_files_never_panic_and_print_only_safe_text() {
    let dir = ScratchDir::new("classset-mutation");
    let out = dir.join("set.dxcs");
    let jar_path = dir.join("m.jar");
    let mut runs = 0usize;
    let mut built = 0usize;
    let mut exercise = |bytes: &[u8]| {
        std::fs::write(&jar_path, bytes).unwrap();
        let mut text = Vec::new();
        let result = catch_unwind(AssertUnwindSafe(|| {
            classset(&ClassSetOptions::new([&jar_path], &out), &mut text)
        }));
        let result = result.unwrap_or_else(|_| {
            panic!(
                "classset panicked; the input is kept at {}",
                jar_path.display()
            )
        });
        common::safe_text("classset", &text);
        let message = match result {
            Ok(summary) => {
                built += usize::from(summary.written.is_some());
                summary.first_error().map(|e| e.to_string())
            }
            Err(e) => Some(e.to_string()),
        };
        common::safe_text("classset error", message.unwrap_or_default().as_bytes());
        runs += 1;
    };
    // Mutated class files inside an intact archive reach the class-file
    // reader and the conversion; mutated archives reach the ZIP reader.
    // Each at its own path, so that a mutation that keeps the name reaches
    // the builder.
    for name in ["demo/Features", "demo/Visible"] {
        for mutated in mutations(&class_file(&format!("plain/{name}.class")), 150, 30) {
            exercise(&zip(&[(format!("{name}.class"), mutated)]));
        }
    }
    let jar = zip(&[
        (
            "demo/Square.class".into(),
            class_file("plain/demo/Square.class"),
        ),
        (
            "demo/Shape.class".into(),
            class_file("plain/demo/Shape.class"),
        ),
    ]);
    for mutated in mutations(&jar, 150, 30) {
        exercise(&mutated);
    }
    println!("{runs} mutated inputs, {built} of them still built a set");
    assert!(built > 0 && built < runs, "{built} of {runs}");
}

/// The problems of a summary as (entry, text of the error).
fn problem_texts(summary: &ClassSetSummary) -> Vec<(Option<String>, String)> {
    summary
        .problems
        .iter()
        .map(|p| (p.entry.clone(), p.to_error().to_string()))
        .collect()
}

#[test]
fn a_record_that_would_repeat_a_long_string_is_refused_before_it_is_made() {
    // A class file names a string by a two-byte index, so a small file can
    // name one 65,000-byte string thousands of times. Made into a record
    // as it is, each of these classes holds more than 500 MB of text.
    let long = |c: u8| {
        let mut s = vec![b'p', b'/'];
        s.resize(65_000, c);
        s
    };
    let dir = ScratchDir::new("classset-amplified");
    // 8,000 interfaces that are one interface, which HotSpot refuses.
    let mut h = Hand::default();
    let iface = h.class(&long(b'i'));
    let interfaces = h.finish(b"p/Interfaces", &vec![iface; 8_000], &[], &[]);
    // 8,000 fields that share one long descriptor: a legal class file.
    let mut h = Hand::default();
    let mut descriptor = b"L".to_vec();
    descriptor.extend_from_slice(&long(b'd'));
    descriptor.push(b';');
    let fields: Vec<Vec<u8>> = (0..8_000)
        .map(|i| h.member(0x0001, format!("f{i}").as_bytes(), &descriptor, &[]))
        .collect();
    let fields = h.finish(b"p/Fields", &[], &fields, &[]);
    // A method that declares one long exception 8,000 times.
    let mut h = Hand::default();
    let exception = h.class(&long(b'e'));
    let mut table = 8_000u16.to_be_bytes().to_vec();
    for _ in 0..8_000 {
        table.extend_from_slice(&exception.to_be_bytes());
    }
    let method = h.member(0x0401, b"m", b"()V", &[("Exceptions", table)]);
    let exceptions = h.finish(b"p/Exceptions", &[], &[], &[method]);
    // An annotation default: an array of 20,000 elements that are one long
    // string.
    let mut h = Hand::default();
    let text = h.utf8(&long(b's'));
    let mut value = vec![b'['];
    value.extend_from_slice(&20_000u16.to_be_bytes());
    for _ in 0..20_000 {
        value.push(b's');
        value.extend_from_slice(&text.to_be_bytes());
    }
    let method = h.member(
        0x0401,
        b"v",
        b"()[Ljava/lang/String;",
        &[("AnnotationDefault", value)],
    );
    let defaults = h.finish(b"p/Defaults", &[], &[], &[method]);
    for bytes in [&interfaces, &fields, &exceptions, &defaults] {
        assert!(bytes.len() < 200_000, "{}", bytes.len());
    }
    let jar = put(
        &dir,
        "amplified.jar",
        &zip(&[
            ("p/Interfaces.class".into(), interfaces),
            ("p/Fields.class".into(), fields),
            ("p/Exceptions.class".into(), exceptions),
            ("p/Defaults.class".into(), defaults),
            ("p/Fine.class".into(), abstract_class("p/Fine", &["x"])),
        ]),
    );
    let out = dir.join("set.dxcs");
    let started = std::time::Instant::now();
    let (summary, text) = run(&ClassSetOptions::new([&jar], &out));
    let elapsed = started.elapsed();
    assert_eq!(summary.written, None);
    assert_eq!(summary.inputs[0].added, 1, "{text}");
    let problems = problem_texts(&summary);
    assert_eq!(problems.len(), 4, "{text}");
    assert_eq!(problems[0].0.as_deref(), Some("p/Interfaces.class"));
    assert!(
        problems[0]
            .1
            .ends_with("it lists an interface twice, which the JVM refuses"),
        "{}",
        problems[0].1
    );
    for (entry, message) in &problems[1..] {
        assert!(
            message.contains("would take far more memory than the class file"),
            "{entry:?}: {message}"
        );
        assert!(
            summary
                .problems
                .iter()
                .all(|p| matches!(p.kind, ClassSetProblemKind::Record(_)))
        );
    }
    // Refused within the allowance, not after the text was made: a debug
    // build takes milliseconds for what took seconds and gigabytes.
    assert!(elapsed.as_secs() < 30, "{elapsed:?}");
}

#[test]
fn a_malformed_string_refuses_its_class_and_a_lone_surrogate_only_drops_a_value() {
    /// A class `name` with a `static final String S` of constant `value`
    /// (raw modified UTF-8), and a method whose annotation default is an
    /// array of the strings `defaults`.
    fn with_strings(name: &[u8], value: &[u8], defaults: &[&[u8]]) -> Vec<u8> {
        let mut h = Hand::default();
        let constant = h.string(value);
        let field = h.member(
            0x0019,
            b"S",
            b"Ljava/lang/String;",
            &[("ConstantValue", constant.to_be_bytes().to_vec())],
        );
        let mut array = vec![b'['];
        array.extend_from_slice(&u16::try_from(defaults.len()).unwrap().to_be_bytes());
        for d in defaults {
            array.push(b's');
            array.extend_from_slice(&h.utf8(d).to_be_bytes());
        }
        let method = h.member(
            0x0401,
            b"v",
            b"()[Ljava/lang/String;",
            &[("AnnotationDefault", array)],
        );
        h.finish(name, &[], &[field], &[method])
    }
    let lone: &[u8] = b"\xed\xa0\x80";
    let dir = ScratchDir::new("classset-mutf8");
    let jar = put(
        &dir,
        "strings.jar",
        &zip(&[
            // A start byte no sequence has: HotSpot's "Illegal UTF8 string".
            (
                "p/Bad.class".into(),
                with_strings(b"p/Bad", b"ok\xff\xfe", &[]),
            ),
            // A lone surrogate before the malformed byte does not hide it.
            (
                "p/Mixed.class".into(),
                with_strings(b"p/Mixed", b"\xed\xa0\x80\xff", &[]),
            ),
            // Nor does one in an earlier string of an annotation default.
            (
                "p/Default.class".into(),
                with_strings(b"p/Default", b"ok", &[lone, b"x\xc0"]),
            ),
            // A malformed class name is malformed, not a surrogate.
            ("p/N.class".into(), with_strings(b"p/N\xe0\x80", b"ok", &[])),
            // Lone surrogates alone: the value is left out, the class kept.
            (
                "p/Lone.class".into(),
                with_strings(b"p/Lone", lone, &[b"a", lone]),
            ),
        ]),
    );
    let out = dir.join("set.dxcs");
    let (summary, text) = run(&ClassSetOptions::new([&jar], &out));
    assert_eq!(summary.written, None);
    let defects: Vec<(Option<&str>, Mutf8Defect)> = summary
        .problems
        .iter()
        .map(|p| match &p.kind {
            ClassSetProblemKind::ClassFile(dexrs_classfile::Error::BadMutf8 { defect, .. }) => {
                (p.entry.as_deref(), *defect)
            }
            other => panic!("{:?}: {other:?}", p.entry),
        })
        .collect();
    assert_eq!(
        defects,
        [
            (Some("p/Bad.class"), Mutf8Defect::BadStart { byte: 0xff }),
            (Some("p/Mixed.class"), Mutf8Defect::BadStart { byte: 0xff }),
            (Some("p/Default.class"), Mutf8Defect::Truncated),
            (Some("p/N.class"), Mutf8Defect::Truncated),
        ],
        "{text}"
    );
    // None of them is blamed on a surrogate; only the notes name one.
    let blamed = text
        .lines()
        .filter(|l| l.contains("unpaired surrogate"))
        .collect::<Vec<_>>();
    assert_eq!(blamed.len(), 2, "{text}");
    assert!(blamed.iter().all(|l| l.starts_with("note: ")), "{text}");
    assert_eq!(
        summary.dropped,
        [
            "Lp/Lone;->S:Ljava/lang/String;",
            "Lp/Lone;->v()[Ljava/lang/String;"
        ],
        "{text}"
    );
    assert_eq!(summary.inputs[0].added, 1);
}

/// A writer whose every write fails as a closed pipe does.
struct ClosedPipe;

impl Write for ClosedPipe {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }
}

#[test]
fn a_report_that_cannot_be_written_does_not_keep_the_set_from_being_written() {
    let dir = ScratchDir::new("classset-pipe");
    let jar = put(&dir, "demo.jar", &zip(&demo_classes()));
    let out = dir.join("set.dxcs");
    // The set is written; the command then fails with the report's error,
    // which the binary turns into exit code 0 for a closed pipe.
    let e = classset(&ClassSetOptions::new([&jar], &out), &mut ClosedPipe).unwrap_err();
    assert!(e.is_broken_pipe(), "{e:?}");
    assert_eq!(load_class_set(&out).unwrap().len(), 14);
    // With a problem nothing is written, and the summary says why.
    let bad = put(
        &dir,
        "bad.jar",
        &zip(&[("A.class".into(), b"\xca\xfe".to_vec())]),
    );
    let other = dir.join("other.dxcs");
    let summary = classset(&ClassSetOptions::new([&bad], &other), &mut ClosedPipe).unwrap();
    assert_eq!(summary.problems.len(), 1);
    assert_eq!(summary.written, None);
    assert!(!other.exists());

    // The binary, its output a pipe closed after the first byte: a report of
    // thousands of lines, more than the pipe and the output buffer hold.
    let long = dir.join(format!("{}.jar", "x".repeat(150)));
    std::fs::copy(&jar, &long).unwrap();
    let piped = dir.join("piped.dxcs");
    let mut child = Command::new(env!("CARGO_BIN_EXE_dexrs"))
        .arg("classset")
        .arg("-o")
        .arg(&piped)
        .args(std::iter::repeat_n(&long, 2_000))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut first = [0u8; 1];
    stdout.read_exact(&mut first).unwrap();
    drop(stdout);
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
    assert_eq!(load_class_set(&piped).unwrap().len(), 14);
}

#[test]
fn a_sig_resource_does_not_make_a_jar_a_ct_sym() {
    let dir = ScratchDir::new("classset-sigres");
    let jar = put(
        &dir,
        "sigres.jar",
        &zip(&[
            (
                "demo/Square.class".into(),
                class_file("plain/demo/Square.class"),
            ),
            (
                "demo/keys/release.sig".into(),
                b"-----BEGIN PGP SIGNATURE-----".to_vec(),
            ),
            ("release.sig".into(), b"x".to_vec()),
        ]),
    );
    let out = dir.join("set.dxcs");
    for release in [None, Some(17)] {
        let mut options = ClassSetOptions::new([&jar], &out);
        options.release = release;
        let (summary, text) = run(&options);
        assert!(summary.problems.is_empty(), "{text}");
        let input = &summary.inputs[0];
        assert_eq!(input.kind, InputKind::Jar, "{text}");
        assert_eq!(
            (input.entries, input.added, input.other_releases),
            (1, 1, 0)
        );
        assert_eq!(summary.label, "sigres.jar");
        assert!(
            text.starts_with(&format!("{}: JAR: 1 class files", jar.display())),
            "{text}"
        );
    }
}

#[test]
fn a_class_is_read_only_from_the_entry_its_name_gives() {
    let dir = ScratchDir::new("classset-paths");
    // javac reads p.A from p/A.class only; the copy under zzz/ is not p.A
    // to it, although it comes first.
    let jar = put(
        &dir,
        "two.jar",
        &zip(&[
            ("zzz/A.class".into(), abstract_class("p/A", &["extra"])),
            ("p/A.class".into(), abstract_class("p/A", &["plain"])),
            (
                "BOOT-INF/classes/p/B.class".into(),
                abstract_class("p/B", &[]),
            ),
        ]),
    );
    let out = dir.join("set.dxcs");
    let (summary, text) = run(&ClassSetOptions::new([&jar], &out));
    assert!(summary.problems.is_empty(), "{text}");
    let input = &summary.inputs[0];
    assert_eq!(
        (input.entries, input.added, input.misplaced, input.repeated),
        (3, 1, 2, 0)
    );
    assert!(
        text.contains(
            "3 class files, 1 classes added, 2 at paths that do not name their class left out"
        ),
        "{text}"
    );
    let set = load_class_set(&out).unwrap();
    assert_eq!(method_names(&set, "Lp/A;"), ["plain"]);
    assert!(set.find("Lp/B;").is_none());
    // A misplaced class defines no package for the inputs after it.
    let later = put(
        &dir,
        "later.jar",
        &zip(&[("p/B.class".into(), abstract_class("p/B", &[]))]),
    );
    let only_misplaced = put(
        &dir,
        "zzz.jar",
        &zip(&[("zzz/B.class".into(), abstract_class("p/B", &["no"]))]),
    );
    let (summary, text) = run(&ClassSetOptions::new([&only_misplaced, &later], &out));
    assert!(summary.problems.is_empty(), "{text}");
    assert_eq!(summary.inputs[1].added, 1, "{text}");

    // The same in a jmod (under classes/) and in ct.sym (under
    // <releases>/<module>/).
    let mut jmod = b"JM\x01\x00".to_vec();
    jmod.extend_from_slice(&zip(&[
        ("classes/x/C.class".into(), abstract_class("p/C", &[])),
        ("classes/p/D.class".into(), abstract_class("p/D", &[])),
    ]));
    let jmod = put(&dir, "m.jmod", &jmod);
    let ct = put(
        &dir,
        "ct.sym",
        &zip(&[
            ("H/m/x/E.sig".into(), abstract_class("q/E", &[])),
            ("H/m/q/F.sig".into(), abstract_class("q/F", &[])),
        ]),
    );
    let mut options = ClassSetOptions::new([&jmod, &ct], &out);
    options.release = Some(17);
    let (summary, text) = run(&options);
    assert!(summary.problems.is_empty(), "{text}");
    let counts: Vec<(u64, u64)> = summary
        .inputs
        .iter()
        .map(|i| (i.added, i.misplaced))
        .collect();
    assert_eq!(counts, [(1, 1), (1, 1)], "{text}");
    let set = load_class_set(&out).unwrap();
    let names: Vec<&str> = set.classes().map(|c| c.descriptor()).collect();
    assert_eq!(names, ["Lp/D;", "Lq/F;"]);
}

#[test]
fn a_multi_release_jar_is_read_for_the_release() {
    let dir = ScratchDir::new("classset-mrjar");
    let jar = |manifest: &[u8]| {
        zip(&[
            ("META-INF/MANIFEST.MF".into(), manifest.to_vec()),
            ("m/C.class".into(), abstract_class("m/C", &["base"])),
            (
                "META-INF/versions/11/m/C.class".into(),
                abstract_class("m/C", &["eleven"]),
            ),
            (
                "META-INF/versions/17/m/C.class".into(),
                abstract_class("m/C", &["seventeen"]),
            ),
            (
                "META-INF/versions/17/m/Only.class".into(),
                abstract_class("m/Only", &[]),
            ),
            (
                "META-INF/versions/21/m/C.class".into(),
                abstract_class("m/C", &["twentyone"]),
            ),
            (
                "META-INF/versions/8/m/C.class".into(),
                abstract_class("m/C", &["eight"]),
            ),
            // A versioned entry at a path that does not name its class.
            (
                "META-INF/versions/17/m/D.class".into(),
                abstract_class("m/Other", &[]),
            ),
        ])
    };
    let mr = put(
        &dir,
        "mr.jar",
        &jar(b"Manifest-Version: 1.0\r\nMulti-Release: true\r\n\r\n"),
    );
    let plain = put(
        &dir,
        "plain.jar",
        &jar(b"Manifest-Version: 1.0\r\n\r\nName: x\r\nMulti-Release: true\r\n"),
    );
    let out = dir.join("set.dxcs");
    let read = |path: &Path, release: Option<u32>| {
        let mut options = ClassSetOptions::new([path], &out);
        options.release = release;
        let (summary, text) = run(&options);
        assert!(summary.problems.is_empty(), "{text}");
        let set = load_class_set(&out).unwrap();
        let label = match summary.inputs[0].versioned {
            0 => "mr.jar".to_owned(),
            _ => format!("mr.jar (release {})", release.unwrap()),
        };
        if path == mr {
            assert_eq!(summary.label, label);
        }
        (
            method_names(&set, "Lm/C;"),
            set.find("Lm/Only;").is_some(),
            summary.inputs[0].versioned,
            text,
        )
    };
    // javac --release N reads the entry of the highest version up to N, and
    // the classes only a version has.
    let (methods, only, versioned, text) = read(&mr, Some(17));
    assert_eq!(
        (methods, only, versioned),
        (vec!["seventeen".to_owned()], true, 3),
        "{text}"
    );
    assert!(
        text.contains("3 class files (3 of them versioned, for release 17), 2 classes added"),
        "{text}"
    );
    assert!(
        text.contains("1 at paths that do not name their class left out"),
        "{text}"
    );
    assert_eq!(read(&mr, Some(25)).0, ["twentyone"]);
    let (methods, only, versioned, _) = read(&mr, Some(11));
    assert_eq!(
        (methods, only, versioned),
        (vec!["eleven".to_owned()], false, 1)
    );
    for release in [None, Some(10), Some(8)] {
        let (methods, only, versioned, _) = read(&mr, release);
        assert_eq!(
            (methods, only, versioned),
            (vec!["base".to_owned()], false, 0),
            "{release:?}"
        );
    }
    // Multi-Release outside the main section does not count.
    let (methods, _, versioned, _) = read(&plain, Some(17));
    assert_eq!((methods, versioned), (vec!["base".to_owned()], 0));
}
