use super::*;

fn method(name: &str, descriptor: &str, access: u32) -> MethodRecord {
    MethodRecord {
        name: name.into(),
        descriptor: descriptor.into(),
        access,
        ..MethodRecord::default()
    }
}

fn field(name: &str, descriptor: &str, access: u32, constant: Option<SetValue>) -> FieldRecord {
    FieldRecord {
        name: name.into(),
        descriptor: descriptor.into(),
        access,
        signature: None,
        constant,
    }
}

/// Three classes covering every record field and every value form.
pub(crate) fn sample() -> Vec<ClassRecord> {
    let every_value = SetValue::Array(vec![
        SetValue::Byte(-3),
        SetValue::Char(0x263A),
        SetValue::Double(f64::NAN),
        SetValue::Float(-0.0),
        SetValue::Int(i32::MIN),
        SetValue::Long(i64::MAX),
        SetValue::Short(-2),
        SetValue::Boolean(true),
        SetValue::String("text \u{1F600}".into()),
        SetValue::Enum {
            ty: "Ljava/lang/annotation/RetentionPolicy;".into(),
            name: "RUNTIME".into(),
        },
        SetValue::Class("V".into()),
        SetValue::Class("[Ljava/lang/String;".into()),
        SetValue::Annotation {
            ty: "Ljava/lang/Deprecated;".into(),
            elements: vec![("since".into(), SetValue::String("9".into()))],
        },
    ]);
    vec![
        ClassRecord {
            descriptor: "Ljava/util/Map;".into(),
            access: 0x601,
            superclass: Some("Ljava/lang/Object;".into()),
            signature: Some("<K:Ljava/lang/Object;V:Ljava/lang/Object;>Ljava/lang/Object;".into()),
            member_classes: vec!["Ljava/util/Map$Entry;".into()],
            methods: vec![
                method(
                    "put",
                    "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                    0x401,
                ),
                method("get", "(Ljava/lang/Object;)Ljava/lang/Object;", 0x401),
                MethodRecord {
                    signature: Some("(TK;)TV;".into()),
                    ..method("remove", "(Ljava/lang/Object;)Ljava/lang/Object;", 0x401)
                },
            ],
            ..ClassRecord::default()
        },
        ClassRecord {
            descriptor: "Ljava/util/Map$Entry;".into(),
            access: 0x601,
            superclass: Some("Ljava/lang/Object;".into()),
            inner: Some(InnerRecord {
                outer: Some("Ljava/util/Map;".into()),
                name: Some("Entry".into()),
                access: 0x609,
            }),
            methods: vec![method("getKey", "()Ljava/lang/Object;", 0x401)],
            ..ClassRecord::default()
        },
        ClassRecord {
            descriptor: "Lp/Every;".into(),
            access: 0x2601,
            superclass: Some("Ljava/lang/Object;".into()),
            interfaces: vec!["Ljava/lang/annotation/Annotation;".into()],
            fields: vec![
                field("Z_LAST", "I", 0x19, Some(SetValue::Int(7))),
                field(
                    "A_FIRST",
                    "Ljava/lang/String;",
                    0x19,
                    Some(SetValue::String("s".into())),
                ),
                field("plain", "[J", 0x1, None),
            ],
            methods: vec![
                MethodRecord {
                    annotation_default: Some(every_value),
                    ..method("values", "()[Ljava/lang/Object;", 0x401)
                },
                MethodRecord {
                    exceptions: vec![
                        "Ljava/io/IOException;".into(),
                        "Ljava/lang/InterruptedException;".into(),
                    ],
                    parameters: Some(vec![
                        ParamRecord {
                            name: Some("count".into()),
                            access: 0x10,
                        },
                        ParamRecord {
                            name: None,
                            access: 0x1000,
                        },
                    ]),
                    ..method("call", "(IJ)V", 0x1)
                },
                MethodRecord {
                    parameters: Some(Vec::new()),
                    ..method("<init>", "()V", 0x1)
                },
                method("call", "()V", 0x1),
            ],
            ..ClassRecord::default()
        },
    ]
}

pub(crate) fn sample_set() -> ClassSet {
    let mut b = ClassSetBuilder::new();
    b.set_label("sample");
    for c in sample() {
        assert!(b.add(c).unwrap());
    }
    ClassSet::from_bytes(b.build().unwrap()).unwrap()
}

#[test]
fn a_built_set_reads_back_every_record() {
    let set = sample_set();
    assert_eq!(set.label(), Some("sample"));
    assert_eq!(set.len(), 3);
    assert_eq!((set.field_count(), set.method_count()), (3, 8));
    let names: Vec<&str> = set.classes().map(|c| c.descriptor()).collect();
    assert_eq!(
        names,
        ["Ljava/util/Map$Entry;", "Ljava/util/Map;", "Lp/Every;"]
    );
    for record in sample() {
        let c = set.find(&record.descriptor).unwrap();
        assert_eq!(c.descriptor(), record.descriptor);
        assert_eq!(c.access(), record.access);
        assert_eq!(c.superclass(), record.superclass.as_deref());
        assert_eq!(c.signature(), record.signature.as_deref());
        assert_eq!(c.interfaces().collect::<Vec<_>>(), record.interfaces);
        assert_eq!(
            c.member_classes().collect::<Vec<_>>(),
            record.member_classes
        );
        let inner = record.inner.as_ref().map(|i| SetInner {
            outer: i.outer.as_deref(),
            name: i.name.as_deref(),
            access: i.access,
        });
        assert_eq!(c.inner(), inner);
        // Fields keep declaration order.
        assert_eq!(c.fields().len(), record.fields.len());
        for (f, r) in c.fields().zip(&record.fields) {
            assert_eq!(
                (f.name(), f.descriptor(), f.access()),
                (&*r.name, &*r.descriptor, r.access)
            );
            assert_eq!(f.signature(), r.signature.as_deref());
            match (f.constant(), &r.constant) {
                (Some(SetValue::Double(a)), Some(SetValue::Double(b))) => {
                    assert_eq!(a.to_bits(), b.to_bits());
                }
                (a, b) => assert_eq!(a.as_ref(), b.as_ref()),
            }
        }
        // Methods are sorted by name and descriptor.
        let mut want: Vec<&MethodRecord> = record.methods.iter().collect();
        want.sort_by(|a, b| (&a.name, &a.descriptor).cmp(&(&b.name, &b.descriptor)));
        assert_eq!(c.methods().len(), want.len());
        for (m, r) in c.methods().zip(want) {
            assert_eq!(
                (m.name(), m.descriptor(), m.access()),
                (&*r.name, &*r.descriptor, r.access)
            );
            assert_eq!(m.signature(), r.signature.as_deref());
            assert_eq!(m.exceptions().collect::<Vec<_>>(), r.exceptions);
            let params = m.parameters().map(|p| {
                p.map(|p| ParamRecord {
                    name: p.name.map(str::to_owned),
                    access: p.access,
                })
                .collect::<Vec<_>>()
            });
            assert_eq!(params, r.parameters);
            assert_eq!(c.method(&r.name, &r.descriptor).unwrap().index(), m.index());
            if r.annotation_default.is_some() {
                // NaN compares unequal: compare the encodings instead.
                assert_eq!(
                    format!("{:?}", m.annotation_default()),
                    format!("{:?}", r.annotation_default)
                );
            } else {
                assert_eq!(m.annotation_default(), None);
            }
        }
    }
    let every = set.find("Lp/Every;").unwrap();
    assert_eq!(every.methods_named("call").count(), 2);
    assert_eq!(every.methods_named("nothing").count(), 0);
    assert!(every.method("call", "(I)V").is_none());
    assert_eq!(
        every
            .field("A_FIRST", "Ljava/lang/String;")
            .unwrap()
            .index(),
        1
    );
    assert!(set.find("Ljava/lang/Object;").is_none());
    assert!(set.find("Lnot/There;").is_none());
    assert_eq!(
        set.string(set.find_string("RUNTIME").unwrap()),
        Some("RUNTIME")
    );
    assert!(set.class(3).is_none());
    assert!(format!("{set:?} {every:?}").contains("Lp/Every;"));
}

#[test]
fn the_first_record_of_a_class_wins() {
    let mut b = ClassSetBuilder::new();
    let first = ClassRecord {
        descriptor: "La/A;".into(),
        access: 1,
        ..ClassRecord::default()
    };
    assert!(b.add(first.clone()).unwrap());
    assert!(
        !b.add(ClassRecord {
            access: 0x11,
            ..first
        })
        .unwrap()
    );
    assert!(b.contains("La/A;") && b.len() == 1 && !b.is_empty());
    let set = ClassSet::from_bytes(b.build().unwrap()).unwrap();
    assert_eq!(set.find("La/A;").unwrap().access(), 1);
}

#[test]
fn malformed_records_are_refused() {
    let base = || ClassRecord {
        descriptor: "La/A;".into(),
        ..ClassRecord::default()
    };
    let cases: Vec<(ClassRecord, &str)> = vec![
        (
            ClassRecord {
                descriptor: "[La/A;".into(),
                ..base()
            },
            "not a class descriptor",
        ),
        (
            ClassRecord {
                superclass: Some("I".into()),
                ..base()
            },
            "a type it names is not a class descriptor",
        ),
        (
            ClassRecord {
                access: 0x1_0000,
                ..base()
            },
            "access flags exceed 16 bits",
        ),
        (
            ClassRecord {
                fields: vec![field("f", "V", 0, None)],
                ..base()
            },
            "malformed field descriptor",
        ),
        (
            ClassRecord {
                fields: vec![field("f", "I", 0, None), field("f", "I", 8, None)],
                ..base()
            },
            "two fields with one name and descriptor",
        ),
        (
            ClassRecord {
                methods: vec![method("m", "(V)V", 0)],
                ..base()
            },
            "malformed method descriptor",
        ),
        (
            ClassRecord {
                methods: vec![method("m", "()V", 0), method("m", "()V", 1)],
                ..base()
            },
            "two methods with one name and descriptor",
        ),
        (
            ClassRecord {
                methods: vec![MethodRecord {
                    exceptions: vec!["LBad".into()],
                    ..method("m", "()V", 0)
                }],
                ..base()
            },
            "a type it names is not a class descriptor",
        ),
        (
            ClassRecord {
                methods: vec![MethodRecord {
                    annotation_default: Some(SetValue::Enum {
                        ty: "I".into(),
                        name: "X".into(),
                    }),
                    ..method("m", "()V", 0)
                }],
                ..base()
            },
            "enum value type is not a class descriptor",
        ),
    ];
    for (record, what) in cases {
        match ClassSetBuilder::new().add(record) {
            Err(Error::ClassRecord { what: got, .. }) => assert_eq!(got, what),
            other => panic!("{what}: {other:?}"),
        }
    }
    let mut deep = SetValue::Int(0);
    for _ in 0..=MAX_VALUE_DEPTH {
        deep = SetValue::Array(vec![deep]);
    }
    let record = ClassRecord {
        methods: vec![MethodRecord {
            annotation_default: Some(deep),
            ..method("m", "()V", 0)
        }],
        ..base()
    };
    assert!(matches!(
        ClassSetBuilder::new().add(record),
        Err(Error::ClassRecord {
            what: "values nest too deeply",
            ..
        })
    ));
}

#[test]
fn an_empty_set_round_trips() {
    let bytes = ClassSetBuilder::new().build().unwrap();
    let set = ClassSet::from_bytes(bytes.clone()).unwrap();
    assert!(set.is_empty() && set.label().is_none());
    assert_eq!(set.as_bytes(), &bytes[..]);
    assert_eq!(set.classes().count(), 0);
}

#[test]
fn descriptors_are_classified() {
    assert!(is_class_descriptor("Ljava/lang/Object;"));
    assert!(!is_class_descriptor("[I") && !is_class_descriptor("Lx"));
    assert!(is_field_descriptor("[[J") && !is_field_descriptor("V"));
    assert!(is_method_descriptor("()V"));
    assert!(is_method_descriptor("(I[JLa/B;)[La/C;"));
    assert!(!is_method_descriptor("(I"));
    assert!(!is_method_descriptor("(V)V"));
    assert!(!is_method_descriptor("()VV"));
    assert!(!is_method_descriptor("I"));
}

fn put32(bytes: &mut [u8], at: usize, v: u32) {
    bytes[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

#[test]
fn every_truncation_and_header_corruption_is_an_error() {
    let mut b = ClassSetBuilder::new();
    for c in sample() {
        b.add(c).unwrap();
    }
    let bytes = b.build().unwrap();
    for len in 0..bytes.len() {
        assert!(
            ClassSet::from_bytes(bytes[..len].to_vec()).is_err(),
            "a set cut to {len} bytes"
        );
    }
    let mut longer = bytes.clone();
    longer.push(0);
    assert!(ClassSet::from_bytes(longer).is_err());
    for (at, v, what) in [
        (0usize, 0x5858_5858u32, "not a class set: bad magic"),
        (12, NONE, "a count is the reserved value"),
        (20, 1000, "a section runs past the end of the file"),
        (44, 1, "reserved header word is not zero"),
    ] {
        let mut b = bytes.clone();
        put32(&mut b, at, v);
        match ClassSet::from_bytes(b) {
            Err(Error::ClassSet { what: got, .. }) => assert_eq!(got, what),
            other => panic!("{what}: {other:?}"),
        }
    }
    let mut version = bytes.clone();
    version[4] = 2;
    assert!(matches!(
        ClassSet::from_bytes(version),
        Err(Error::ClassSet {
            what: "unsupported class set version",
            ..
        })
    ));
}

/// The byte position of class `i`'s word `k` in `bytes`.
fn class_word_at(bytes: &[u8], i: usize, k: usize) -> usize {
    let set = ClassSet::from_bytes(bytes.to_vec()).unwrap();
    set.layout.classes_at + CLASS_LEN * i + 4 * k
}

#[test]
fn records_that_break_the_invariants_are_refused() {
    let mut b = ClassSetBuilder::new();
    for c in sample() {
        b.add(c).unwrap();
    }
    let bytes = b.build().unwrap();
    let set = ClassSet::from_bytes(bytes.clone()).unwrap();
    let l = set.layout;
    let corrupt = |at: usize, v: u32| {
        let mut b = bytes.clone();
        put32(&mut b, at, v);
        match ClassSet::from_bytes(b) {
            Err(Error::ClassSet { what, .. }) => what,
            Ok(_) => "accepted",
            Err(e) => panic!("{e}"),
        }
    };
    // Classes out of order: the first descriptor after the second.
    let second = set.class_word(1, 0);
    assert_eq!(
        corrupt(class_word_at(&bytes, 0, 0), second),
        "classes are not sorted strictly by descriptor"
    );
    // A superclass that is not a class descriptor: a method name.
    let name = set.method_word(0, 0);
    assert_eq!(
        corrupt(class_word_at(&bytes, 0, 2), name),
        "not a class descriptor"
    );
    // A string index past the table.
    assert_eq!(
        corrupt(class_word_at(&bytes, 0, 3), l.strings),
        "string index out of range"
    );
    // An inner name without an inner entry (Map has none).
    assert_eq!(
        corrupt(class_word_at(&bytes, 1, 6), name),
        "inner class names without an inner entry"
    );
    // Interfaces past the pool.
    assert_eq!(
        corrupt(class_word_at(&bytes, 0, 7), l.pool + 1),
        "list runs past the pool"
    );
    // Member ranges that leave a field out.
    assert_eq!(
        corrupt(class_word_at(&bytes, 2, 11), 2),
        "member ranges do not tile the member tables"
    );
    // Methods out of order: swap the name of a class's first method for a later one.
    let every = set.find("Lp/Every;").unwrap();
    let r = every.method_range();
    let last_name = set.method_word(r.end - 1, 0);
    assert_eq!(
        corrupt(l.methods_at + METHOD_LEN * r.start as usize, last_name),
        "methods are not sorted strictly by name and descriptor"
    );
    // A field descriptor that is a method descriptor.
    let method_desc = set.method_word(0, 1);
    assert_eq!(
        corrupt(l.fields_at + 4, method_desc),
        "not a field descriptor"
    );
    // A constant past the value bytes, a bad tag, parameters past their table.
    assert_eq!(
        corrupt(l.fields_at + 16, l.value_bytes),
        "value offset out of range"
    );
    let mut tag = bytes.clone();
    tag[l.values_at] = b'?';
    assert!(ClassSet::from_bytes(tag).is_err());
    let with_params = every
        .methods()
        .find(|m| m.parameters().is_some_and(|p| p.len() == 2));
    let at = l.methods_at + METHOD_LEN * with_params.unwrap().index() + 28;
    assert_eq!(
        corrupt(at, l.params + 1),
        "parameters run past the parameter table"
    );
    // Strings out of order.
    let mut swapped = bytes.clone();
    let first = l.data_at;
    swapped.swap(first, first + 1);
    assert!(ClassSet::from_bytes(swapped).is_err());
}

/// A class `Lp/A;` whose method `value()` has the annotation default
/// `Array(items)`.
fn with_default(items: Vec<SetValue>) -> ClassRecord {
    ClassRecord {
        descriptor: "Lp/A;".into(),
        access: 0x2601,
        superclass: Some("Ljava/lang/Object;".into()),
        methods: vec![MethodRecord {
            annotation_default: Some(SetValue::Array(items)),
            ..method("value", "()[Ljava/lang/String;", 0x401)
        }],
        ..ClassRecord::default()
    }
}

#[test]
fn values_that_name_one_long_string_many_times_are_refused() {
    // 1,000 references to one string of 100,000 bytes: 100 MB of text on
    // every read of a value of about 5 KB.
    let long = "x".repeat(100_000);
    let mut b = ClassSetBuilder::new();
    b.add(with_default(vec![SetValue::String(long.clone()); 1000]))
        .unwrap();
    assert!(matches!(
        b.build(),
        Err(Error::ClassRecord {
            what: "a value decodes to more text than the set has bytes",
            ..
        })
    ));
    // Written by hand: the long string and 1,000 short ones, read back,
    // then every reference turned to the long one.
    let mut items = vec![SetValue::String(long.clone())];
    items.extend((0..1000).map(|i| SetValue::String(format!("s{i:04}"))));
    let mut b = ClassSetBuilder::new();
    b.add(with_default(items)).unwrap();
    let mut bytes = b.build().unwrap();
    let set = ClassSet::from_bytes(bytes.clone()).unwrap();
    let a = set.find("Lp/A;").unwrap();
    let default = a.methods().next().unwrap().annotation_default();
    assert!(matches!(default, Some(SetValue::Array(v)) if v.len() == 1001));
    let long_index = set.find_string(&long).unwrap();
    let at = set.layout.values_at + a.methods().next().unwrap().default_offset() as usize;
    assert_eq!(bytes[at], TAG_ARRAY);
    // The tag and the count, then a tag and a string index per item.
    for k in 0..1001 {
        assert_eq!(bytes[at + 5 + 5 * k], TAG_STRING);
        put32(&mut bytes, at + 5 + 5 * k + 1, long_index);
    }
    match ClassSet::from_bytes(bytes) {
        Err(Error::ClassSet { what, .. }) => {
            assert_eq!(what, "a value decodes to more text than the set has bytes");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn lists_that_share_pool_entries_past_its_size_are_refused() {
    // 50 classes, each listing one interface of its own, then each made to
    // list all 50 from the start of the pool: 2,500 interface edges from a
    // pool of 50. A class set may alias lists, but not hold more list
    // entries than pool entries.
    let mut b = ClassSetBuilder::new();
    for i in 0..50 {
        b.add(ClassRecord {
            descriptor: format!("Lp/C{i:02};"),
            access: 0x21,
            superclass: Some("Ljava/lang/Object;".into()),
            interfaces: vec![format!("Lp/I{i:02};")],
            ..ClassRecord::default()
        })
        .unwrap();
    }
    let bytes = b.build().unwrap();
    let set = ClassSet::from_bytes(bytes.clone()).unwrap();
    assert_eq!(set.layout.pool, 50);
    let alias = |classes: usize| {
        let mut b = bytes.clone();
        for i in 0..50 {
            let len = if i < classes { 50 } else { 0 };
            put32(&mut b, class_word_at(&bytes, i, 7), 0);
            put32(&mut b, class_word_at(&bytes, i, 8), len);
        }
        ClassSet::from_bytes(b)
    };
    // One class listing the whole pool, the others nothing: accepted.
    let one = alias(1).unwrap();
    assert_eq!(one.class(0).unwrap().interfaces().count(), 50);
    match alias(50) {
        Err(Error::ClassSet { what, .. }) => {
            assert_eq!(what, "lists hold more entries than the pool");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn mutated_sets_are_read_or_refused_without_panicking() {
    let mut b = ClassSetBuilder::new();
    for c in sample() {
        b.add(c).unwrap();
    }
    let bytes = b.build().unwrap();
    let mut read = 0usize;
    for mutated in dexrs_testkit::mutations(&bytes, 3000, 50) {
        if let Ok(set) = ClassSet::from_bytes(mutated) {
            read += 1;
            // Whatever was accepted can be walked in full.
            for c in set.classes() {
                let _ = (c.descriptor(), c.superclass(), c.signature(), c.inner());
                let _ = (c.interfaces().count(), c.member_classes().count());
                for f in c.fields() {
                    let _ = (f.name(), f.descriptor(), f.constant());
                }
                for m in c.methods() {
                    let _ = (m.name(), m.descriptor(), m.exceptions().count());
                    let _ = (m.parameters().map(Iterator::count), m.annotation_default());
                    let _ = set.find(c.descriptor());
                }
            }
            // And joined to a program, whose views answer for every class.
            let mut p = crate::Program::new();
            p.set_framework(&set).unwrap();
            p.finish().unwrap();
            let object = p.object_type();
            for c in set.classes() {
                let Some(ty) = p.symbols().lookup_type(c.descriptor()) else {
                    continue;
                };
                let _ = (p.class_decl(ty), p.superclass_chain(ty).count());
                let _ = (p.is_subtype(ty, object), p.lub(ty, object));
                for m in c.methods() {
                    let _ = p.framework_methods(ty, m.name());
                }
            }
        }
    }
    assert!(read > 0, "some mutations leave a readable set");
}
