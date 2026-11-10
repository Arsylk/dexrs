use super::*;

fn round_trip(v: &WireValue) -> String {
    let text = v.to_json().to_json();
    // The encoding's compact lists print as the parsed tree does, pretty as well.
    assert_eq!(
        v.to_json().to_pretty(),
        JsonValue::parse(&text).unwrap().to_pretty()
    );
    assert_eq!(v.to_json(), JsonValue::parse(&text).unwrap());
    for parsed in [
        JsonValue::parse(&text).unwrap(),
        JsonValue::parse_compact(&text).unwrap(),
    ] {
        let back = WireValue::from_json(&parsed).unwrap();
        assert_eq!(&back, v, "{text}");
    }
    assert!(v.check().is_ok(), "{text}");
    text
}

/// Whether `v`'s own encoding decodes back to `v`, by both readers alike.
fn decodes(v: &WireValue) -> bool {
    let text = v.to_json().to_json();
    let tree = WireValue::from_json(&JsonValue::parse(&text).unwrap());
    let compact = WireValue::from_json(&JsonValue::parse_compact(&text).unwrap());
    assert_eq!(tree, compact, "{text}");
    tree.is_ok_and(|back| back == *v)
}

fn ints(v: &[i32]) -> WireValue {
    WireValue::Array(WireArray::Int(v.to_vec()))
}

fn refs(ty: &str, items: Vec<WireValue>) -> WireValue {
    WireValue::Array(WireArray::Ref {
        ty: ty.into(),
        items,
    })
}

#[test]
fn every_kind_round_trips_in_its_documented_form() {
    let cases: Vec<(WireValue, &str)> = vec![
        (WireValue::Int(-5), r#"{"t":"int","v":-5}"#),
        (
            WireValue::Long(i64::MIN),
            r#"{"t":"long","v":"-9223372036854775808"}"#,
        ),
        (
            WireValue::Long(i64::MAX),
            r#"{"t":"long","v":"9223372036854775807"}"#,
        ),
        (WireValue::Long(0), r#"{"t":"long","v":"0"}"#),
        (
            WireValue::Float(1.5f32.to_bits()),
            r#"{"t":"float","v":1069547520}"#,
        ),
        (
            WireValue::Float((-0.0f32).to_bits()),
            r#"{"t":"float","v":-2147483648}"#,
        ),
        (
            WireValue::Double(2.0f64.to_bits()),
            r#"{"t":"double","v":"4611686018427387904"}"#,
        ),
        (
            WireValue::Double(f64::NAN.to_bits() | 1),
            r#"{"t":"double","v":"9221120237041090561"}"#,
        ),
        (
            WireValue::Double((-0.0f64).to_bits()),
            r#"{"t":"double","v":"-9223372036854775808"}"#,
        ),
        (WireValue::Boolean(true), r#"{"t":"boolean","v":true}"#),
        (WireValue::Char(0xd800), r#"{"t":"char","v":55296}"#),
        (WireValue::Byte(-128), r#"{"t":"byte","v":-128}"#),
        (WireValue::Short(32767), r#"{"t":"short","v":32767}"#),
        (
            WireValue::String(vec![0x61, 0xd800, 0x22].into()),
            r#"{"t":"string","v":"a\ud800\""}"#,
        ),
        (WireValue::Class("I".into()), r#"{"t":"class","v":"I"}"#),
        (WireValue::Class("V".into()), r#"{"t":"class","v":"V"}"#),
        (
            WireValue::Null("Ljava/lang/String;".into()),
            r#"{"t":"null","type":"Ljava/lang/String;"}"#,
        ),
        (
            WireValue::Unknown {
                ty: "I".into(),
                receiver: false,
            },
            r#"{"t":"unknown","type":"I"}"#,
        ),
        (
            WireValue::Unknown {
                ty: "Ljava/io/PrintStream;".into(),
                receiver: true,
            },
            r#"{"t":"unknown","type":"Ljava/io/PrintStream;","receiver":true}"#,
        ),
        (
            WireValue::Array(WireArray::Byte(vec![1, -2])),
            r#"{"t":"[B","v":[1,-2]}"#,
        ),
        (
            WireValue::Array(WireArray::Boolean(vec![true])),
            r#"{"t":"[Z","v":[true]}"#,
        ),
        (
            WireValue::Array(WireArray::Char(vec![65])),
            r#"{"t":"[C","v":[65]}"#,
        ),
        (
            WireValue::Array(WireArray::Short(vec![-1])),
            r#"{"t":"[S","v":[-1]}"#,
        ),
        (ints(&[]), r#"{"t":"[I","v":[]}"#),
        (
            WireValue::Array(WireArray::Long(vec![7, -9_007_199_254_740_993])),
            r#"{"t":"[J","v":["7","-9007199254740993"]}"#,
        ),
        (
            WireValue::Array(WireArray::Float(vec![(-1.0f32).to_bits()])),
            r#"{"t":"[F","v":[-1082130432]}"#,
        ),
        (
            WireValue::Array(WireArray::Double(vec![0, 1.5f64.to_bits()])),
            r#"{"t":"[D","v":["0","4609434218613702656"]}"#,
        ),
        (
            refs(
                "[Ljava/lang/String;",
                vec![
                    WireValue::string("x"),
                    WireValue::Null("Ljava/lang/String;".into()),
                ],
            ),
            r#"{"t":"[Ljava/lang/String;","v":[{"t":"string","v":"x"},{"t":"null","type":"Ljava/lang/String;"}]}"#,
        ),
        (
            refs("[[I", vec![ints(&[1])]),
            r#"{"t":"[[I","v":[{"t":"[I","v":[1]}]}"#,
        ),
    ];
    for (v, text) in &cases {
        assert_eq!(round_trip(v), *text);
    }
}

#[test]
fn sixty_four_bit_kinds_survive_double_precision_readers() {
    // 2^53 + 1, and the bits of 0.1 and 1.5: a reader that holds JSON numbers as doubles
    // would change each of them, so they travel as strings.
    for v in [
        WireValue::Long((1 << 53) + 1),
        WireValue::Double(0.1f64.to_bits()),
        WireValue::Double(1.5f64.to_bits()),
    ] {
        let json = v.to_json();
        assert!(json.get("v").unwrap().as_utf16().is_some(), "{json}");
        round_trip(&v);
    }
    // A number there, even an exact one, is refused: the strings are the one form.
    for bad in [
        r#"{"t":"long","v":5}"#,
        r#"{"t":"double","v":4609434218613702656}"#,
        r#"{"t":"long","v":"+5"}"#,
        r#"{"t":"long","v":"05"}"#,
        r#"{"t":"long","v":"-0"}"#,
        r#"{"t":"long","v":"-"}"#,
        r#"{"t":"long","v":""}"#,
        r#"{"t":"long","v":" 5"}"#,
        r#"{"t":"long","v":"5.0"}"#,
        r#"{"t":"long","v":"1e3"}"#,
        r#"{"t":"long","v":"9223372036854775808"}"#,
        r#"{"t":"double","v":"18446744073709551615"}"#,
        r#"{"t":"long","v":"５"}"#,
        r#"{"t":"[J","v":[7]}"#,
        r#"{"t":"[D","v":[0]}"#,
        r#"{"t":"[J","v":["07"]}"#,
        r#"{"t":"[J","v":[["7"]]}"#,
    ] {
        for v in [
            JsonValue::parse(bad).unwrap(),
            JsonValue::parse_compact(bad).unwrap(),
        ] {
            assert!(WireValue::from_json(&v).is_err(), "{bad}");
        }
    }
}

#[test]
fn objects_round_trip() {
    let key = WireValue::Object {
        ty: "Ljavax/crypto/spec/SecretKeySpec;".into(),
        build: vec![BuildStep {
            member: MemberRef::new(
                "Ljavax/crypto/spec/SecretKeySpec;",
                "<init>",
                "([BLjava/lang/String;)V",
            ),
            args: vec![
                WireValue::Array(WireArray::Byte(vec![1, 2])),
                WireValue::string("AES"),
            ],
        }],
    };
    let cipher = WireValue::Object {
        ty: "Ljavax/crypto/Cipher;".into(),
        build: vec![
            BuildStep {
                member: MemberRef::new(
                    "Ljavax/crypto/Cipher;",
                    "getInstance",
                    "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
                ),
                args: vec![WireValue::string("AES/ECB/PKCS5Padding")],
            },
            BuildStep {
                member: MemberRef::new("Ljavax/crypto/Cipher;", "init", "(ILjava/security/Key;)V"),
                args: vec![WireValue::Int(2), key],
            },
        ],
    };
    let text = round_trip(&cipher);
    assert!(text.starts_with(r#"{"t":"object","type":"Ljavax/crypto/Cipher;","build":[{"class":"#));
    let root = WireValue::Object {
        ty: "Ljava/util/Locale;".into(),
        build: vec![BuildStep {
            member: MemberRef::new("Ljava/util/Locale;", "ROOT", "Ljava/util/Locale;"),
            args: vec![],
        }],
    };
    round_trip(&root);
    assert_eq!(cipher.type_descriptor(), "Ljavax/crypto/Cipher;");
}

#[test]
fn malformed_values_are_refused() {
    for bad in [
        r"[]",
        r#"{"v":1}"#,
        r#"{"t":"int"}"#,
        r#"{"t":"int","v":2147483648}"#,
        r#"{"t":"int","v":1.0}"#,
        r#"{"t":"byte","v":128}"#,
        r#"{"t":"char","v":-1}"#,
        r#"{"t":"float","v":4294967295}"#,
        r#"{"t":"boolean","v":1}"#,
        r#"{"t":"string","v":1}"#,
        r#"{"t":"class","v":"java.lang.String"}"#,
        r#"{"t":"class","v":"Ljava/lang/String"}"#,
        r#"{"t":"null","type":"I"}"#,
        r#"{"t":"null"}"#,
        r#"{"t":"unknown","type":"V"}"#,
        r#"{"t":"unknown","type":"I","receiver":1}"#,
        r#"{"t":"[I","v":[true]}"#,
        r#"{"t":"[I","v":[[1]]}"#,
        r#"{"t":"[I","v":1}"#,
        r#"{"t":"[Z","v":[1]}"#,
        r#"{"t":"[V","v":[]}"#,
        r#"{"t":"[","v":[]}"#,
        r#"{"t":"[Ljava/lang/String;","v":[1]}"#,
        r#"{"t":"[Ljava/lang/String;","v":[null]}"#,
        r#"{"t":"[Ljava/lang/String;x","v":[]}"#,
        r#"{"t":"object","type":"Lx;","build":{}}"#,
        r#"{"t":"object","type":"Lx;","build":[1]}"#,
        r#"{"t":"object","type":"I","build":[]}"#,
        r#"{"t":"object","type":"Lx;","build":[{"class":"Lx;","name":"m","descriptor":"(I","args":[]}]}"#,
        r#"{"t":"object","type":"Lx;","build":[{"class":"Lx;","name":"","descriptor":"()V","args":[]}]}"#,
        r#"{"t":"object","type":"Lx;","build":[{"class":"Lx;","name":"m","descriptor":"()V","args":[1]}]}"#,
        r#"{"t":"bogus","v":1}"#,
        r#"{"t":"class","v":"L\ud800;"}"#,
    ] {
        for v in [
            JsonValue::parse(bad).unwrap(),
            JsonValue::parse_compact(bad).unwrap(),
        ] {
            assert!(WireValue::from_json(&v).is_err(), "{bad}");
        }
    }
}

#[test]
fn reference_array_elements_must_fit_the_component() {
    // The cases the review found decoding: a string, a null of `String` and a `byte[]` in
    // an `int[][]`, and an int in a `String[]`.
    for bad in [
        r#"{"t":"[[I","v":[{"t":"string","v":"x"}]}"#,
        r#"{"t":"[[I","v":[{"t":"null","type":"Ljava/lang/String;"}]}"#,
        r#"{"t":"[[I","v":[{"t":"[B","v":[1]}]}"#,
        r#"{"t":"[Ljava/lang/String;","v":[{"t":"int","v":1}]}"#,
        r#"{"t":"[Ljava/lang/Integer;","v":[{"t":"long","v":"1"}]}"#,
        r#"{"t":"[Ljava/lang/Number;","v":[{"t":"boolean","v":true}]}"#,
        r#"{"t":"[Ljava/lang/CharSequence;","v":[{"t":"class","v":"I"}]}"#,
        r#"{"t":"[Ljava/lang/Runnable;","v":[{"t":"[I","v":[]}]}"#,
        r#"{"t":"[[Ljava/lang/Object;","v":[{"t":"[I","v":[]}]}"#,
        r#"{"t":"[[[I","v":[{"t":"[I","v":[1]}]}"#,
        r#"{"t":"[Ljava/lang/Object;","v":[{"t":"unknown","type":"V"}]}"#,
    ] {
        let v = JsonValue::parse(bad).unwrap();
        let e = WireValue::from_json(&v).unwrap_err();
        assert!(
            e.to_string().contains("array") || e.to_string().contains("type"),
            "{bad}: {e}"
        );
    }
    let object = |items: Vec<WireValue>| refs("[Ljava/lang/Object;", items);
    for good in [
        // Anything in an Object[], a primitive standing for its box.
        object(vec![
            WireValue::Int(1),
            WireValue::string("s"),
            ints(&[1]),
            WireValue::Class("I".into()),
            WireValue::Null("[J".into()),
        ]),
        // The supertypes of the final classes: String is a CharSequence, a box a Number or
        // a Comparable, an array Cloneable or Serializable.
        refs("[Ljava/lang/CharSequence;", vec![WireValue::string("s")]),
        refs(
            "[Ljava/lang/Number;",
            vec![WireValue::Byte(1), WireValue::Double(0)],
        ),
        refs(
            "[Ljava/lang/Comparable;",
            vec![WireValue::Char(1), WireValue::string("s")],
        ),
        refs(
            "[Ljava/io/Serializable;",
            vec![ints(&[]), WireValue::Boolean(true)],
        ),
        refs("[Ljava/lang/Cloneable;", vec![ints(&[])]),
        refs(
            "[Ljava/lang/reflect/Type;",
            vec![WireValue::Class("I".into())],
        ),
        // Covariant arrays: a String[] is an Object[] and a CharSequence[].
        refs(
            "[[Ljava/lang/Object;",
            vec![
                refs("[Ljava/lang/String;", vec![]),
                WireValue::Null("[[I".into()),
            ],
        ),
        refs(
            "[[Ljava/lang/CharSequence;",
            vec![refs("[Ljava/lang/String;", vec![])],
        ),
        // A null of one program class among another's depends on the hierarchy: accepted.
        refs("[La/Base;", vec![WireValue::Null("La/Sub;".into())]),
        refs(
            "[La/Base;",
            vec![WireValue::Unknown {
                ty: "La/Sub;".into(),
                receiver: false,
            }],
        ),
        refs("[Ljava/lang/Integer;", vec![WireValue::Int(3)]),
    ] {
        round_trip(&good);
    }
    for bad in [
        refs("[Ljava/lang/String;", vec![WireValue::Int(1)]),
        refs("[[I", vec![WireValue::Array(WireArray::Byte(vec![]))]),
        refs("[La/Base;", vec![WireValue::string("s")]),
        refs("[La/Base;", vec![ints(&[])]),
    ] {
        assert!(bad.check().is_err(), "{bad:?}");
        assert!(!decodes(&bad), "{bad:?}");
    }
}

#[test]
fn descriptors() {
    for good in [
        "I",
        "[I",
        "[[Ljava/lang/String;",
        "La;",
        "La/b$C;",
        "La(b;",
        "L$;",
    ] {
        assert!(is_type_descriptor(good, false), "{good}");
    }
    for bad in [
        "",
        "V",
        "[V",
        "L;",
        "La",
        "La.b;",
        "Q",
        "II",
        "La;I",
        "La//b;",
        "L/a;",
        "La/;",
        "L/;",
        "La[b;",
        "La\u{1}b;",
    ] {
        assert!(!is_type_descriptor(bad, false), "{bad}");
    }
    assert!(is_type_descriptor("V", true));
    assert!(is_reference_descriptor("[I") && !is_reference_descriptor("I"));
    assert!(!is_type_descriptor(&format!("{}I", "[".repeat(256)), false));
    assert!(is_type_descriptor(&format!("{}I", "[".repeat(255)), false));
    for good in ["()V", "(I[JLa;)La;", "([B)Ljava/lang/String;", "(La(b;)V"] {
        assert!(is_method_descriptor(good), "{good}");
    }
    for bad in [
        "",
        "V",
        "(",
        "()",
        "(V)V",
        "(I)",
        "(I)VV",
        "I)V",
        "(La)V",
        "(La//b;)V",
        "()L/;",
    ] {
        assert!(!is_method_descriptor(bad), "{bad}");
    }
    // Values and members with such descriptors are refused.
    for bad in [
        r#"{"t":"class","v":"La//b;"}"#,
        r#"{"t":"null","type":"L/a;"}"#,
        r#"{"t":"unknown","type":"La/;"}"#,
        r#"{"t":"object","type":"Lx;","build":[{"class":"L/;","name":"m","descriptor":"()V","args":[]}]}"#,
    ] {
        assert!(
            WireValue::from_json(&JsonValue::parse(bad).unwrap()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn member_names_follow_the_dex_grammar() {
    for good in ["m", "<init>", "<clinit>", "<>", "a$b", "é", "a-b", "a(b"] {
        assert!(is_member_name(good), "{good}");
        assert!(MemberRef::new("La;", good, "()V").check().is_ok(), "{good}");
    }
    // A field may be named `<clinit>` (JVMS §4.2.2 keeps `<` and `>` out of method names
    // only, and DEX's MemberName grammar admits `<`..`>` for both).
    assert!(MemberRef::new("La;", "<clinit>", "I").check().is_ok());
    for bad in [
        "", "a/b;c", "a.b", "a;b", "a[b", "a/b", "<init", "init>", "a<b", "<a<b>", "a\u{0}",
        "a\u{7f}",
    ] {
        assert!(!is_member_name(bad), "{bad:?}");
        let m = MemberRef::new("La;", bad, "I");
        assert!(m.check().is_err(), "{bad:?}");
        assert!(MemberRef::from_json(&m.to_json()).is_err(), "{bad:?}");
    }
    let m = MemberRef::new("La;", "f", "I");
    assert_eq!(MemberRef::from_json(&m.to_json()).unwrap(), m);
    for bad in [
        MemberRef::new("I", "f", "I"),
        MemberRef::new("La;", "f", "V"),
        MemberRef::new("La;", "m", "(V)V"),
    ] {
        assert!(bad.check().is_err(), "{bad:?}");
        assert!(MemberRef::from_json(&bad.to_json()).is_err(), "{bad:?}");
    }
}

/// A `dims`-dimensional int array, one element per level.
fn nested_ints(dims: usize) -> WireValue {
    let mut v = ints(&[7]);
    for d in 2..=dims {
        v = refs(&format!("{}I", "[".repeat(d)), vec![v]);
    }
    v
}

/// An object whose one build argument is `inner`.
fn wrap_in_object(inner: WireValue) -> WireValue {
    WireValue::Object {
        ty: "Lx/O;".into(),
        build: vec![BuildStep {
            member: MemberRef::new("Lx/O;", "<init>", "(Ljava/lang/Object;)V"),
            args: vec![inner],
        }],
    }
}

#[test]
fn every_array_a_descriptor_admits_round_trips() {
    // 255 dimensions, the most a descriptor admits, nest 255 levels.
    let deepest = nested_ints(255);
    let text = round_trip(&deepest);
    assert!(JsonValue::parse(&text).is_ok());
}

#[test]
fn nesting_is_bounded_where_the_docs_say() {
    // An array at level 254 (from 127 objects, two levels each) whose element sits at
    // level 255, the deepest a value may: it round trips.
    let mut at_limit = refs("[[I", vec![ints(&[1])]);
    for _ in 0..127 {
        at_limit = wrap_in_object(at_limit);
    }
    round_trip(&at_limit);
    // One level more is refused by the check and by the decoder alike.
    let mut past = refs("[[[I", vec![refs("[[I", vec![ints(&[1])])]);
    for _ in 0..127 {
        past = wrap_in_object(past);
    }
    let e = past.check().unwrap_err();
    assert!(e.to_string().contains("nest too deep"), "{e}");
    assert!(!decodes(&past));
    let text = past.to_json().to_json();
    let e = WireValue::from_json(&JsonValue::parse(&text).unwrap()).unwrap_err();
    assert!(e.to_string().contains("nest too deep"), "{e}");
    // An object counts two levels: 128 nested objects put the innermost argument at 256.
    let mut objects = WireValue::Int(1);
    for _ in 0..127 {
        objects = wrap_in_object(objects);
    }
    round_trip(&objects);
    assert!(wrap_in_object(objects).check().is_err());
    // A list of values in a frame starts at level 0, as a single value does.
    let list = JsonValue::object([("args", JsonValue::Array(vec![at_limit.to_json()]))]);
    assert!(values_field(&list, "args", "test", 0).is_ok());
}

#[test]
fn check_agrees_with_the_decoder() {
    let cases = [
        WireValue::Int(1),
        WireValue::Class("V".into()),
        WireValue::Class("La//b;".into()),
        WireValue::Null("I".into()),
        WireValue::Null("[I".into()),
        WireValue::Unknown {
            ty: "V".into(),
            receiver: true,
        },
        WireValue::Object {
            ty: "I".into(),
            build: vec![],
        },
        wrap_in_object(WireValue::Null("[[I".into())),
        WireValue::Object {
            ty: "Lx/O;".into(),
            build: vec![BuildStep {
                member: MemberRef::new("Lx/O;", "a.b", "()V"),
                args: vec![],
            }],
        },
        refs("[I", vec![]),
        refs("[[I", vec![ints(&[]), WireValue::Null("[I".into())]),
        refs("[[I", vec![WireValue::Null("[J".into())]),
        nested_ints(3),
    ];
    for v in &cases {
        assert_eq!(v.check().is_ok(), decodes(v), "{v:?}");
    }
}

#[test]
fn large_primitive_arrays_encode_as_one_list() {
    // 4,000,000 elements (the default `max-table-size`): the encoding holds one scalar list,
    // not a node per element, and the compact reader reads it back as one.
    let bytes: Vec<i8> = (0..4_000_000_u32).map(|i| (i % 251) as u8 as i8).collect();
    let v = WireValue::Array(WireArray::Byte(bytes));
    let json = v.to_json();
    assert!(matches!(json.get("v"), Some(JsonValue::Scalars(l)) if l.len() == 4_000_000));
    let text = json.to_json();
    let parsed = JsonValue::parse_compact(&text).unwrap();
    assert!(matches!(parsed.get("v"), Some(JsonValue::Scalars(_))));
    assert_eq!(WireValue::from_json(&parsed).unwrap(), v);
    let longs = WireValue::Array(WireArray::Long((0..100_000).map(|i| i << 40).collect()));
    let parsed = JsonValue::parse_compact(&longs.to_json().to_json()).unwrap();
    assert!(matches!(parsed.get("v"), Some(JsonValue::Scalars(_))));
    assert_eq!(WireValue::from_json(&parsed).unwrap(), longs);
}

#[test]
fn type_descriptors_of_values() {
    assert_eq!(WireValue::Int(1).type_descriptor(), "I");
    assert_eq!(
        WireValue::string("").type_descriptor(),
        "Ljava/lang/String;"
    );
    assert_eq!(
        WireValue::Class("I".into()).type_descriptor(),
        "Ljava/lang/Class;"
    );
    assert_eq!(WireValue::Null("[B".into()).type_descriptor(), "[B");
    assert_eq!(
        WireValue::Array(WireArray::Long(vec![])).type_descriptor(),
        "[J"
    );
    let a = WireArray::Int(vec![1, 2]);
    assert_eq!((a.len(), a.is_empty()), (2, false));
}
