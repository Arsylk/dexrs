//! Construct-by-construct tests over hand-built DEX files.
//!
//! Each test builds a small file with [`crate::testdex::Builder`], prints
//! one class and compares the text with a golden file,
//! `tests/data/cases/<name>.smali`. The golden files are baksmali's own
//! output for the same files (`baksmali d` with the flags that match the
//! test's options), except where the crate deliberately differs (noted in
//! the test). With `DEXRS_SMALI_CASES_OUT` set to a directory, the tests
//! write `<name>.dex`, `<name>.flags` (baksmali's flags) and the printer's
//! text there instead of comparing; `tests/data/cases/check-with-baksmali.sh`
//! uses that to check every golden file against baksmali.

// The cases build many small items; one-letter names for the builder and its indices keep
// them readable.
#![allow(clippy::many_single_char_names)]

use std::path::PathBuf;

use dexrs_format::{ClassDefIdx, Dex};

use crate::testdex::{Ann, Builder, Class, Code, Debug, Field, Handler, Method, Value, code};
use crate::{Error, Options, Printer};

const PUBLIC: u32 = 0x1;
const PRIVATE: u32 = 0x2;
const STATIC: u32 = 0x8;
const FINAL: u32 = 0x10;
const NATIVE: u32 = 0x100;
const ABSTRACT: u32 = 0x400;
const SYNTHETIC: u32 = 0x1000;
const CONSTRUCTOR: u32 = 0x1_0000;

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("cases")
}

/// baksmali's flags for `options`.
fn flags(options: Options) -> String {
    let mut f = Vec::new();
    if options.sequential_labels {
        f.push("--sequential-labels");
    }
    if !options.debug_info {
        f.push("--debug-info false");
    }
    if !options.accessor_comments {
        f.push("--accessor-comments false");
    }
    f.join(" ")
}

fn text_of(bytes: &[u8], class: u32, options: Options) -> String {
    let dex = Dex::open(bytes).unwrap();
    Printer::new(&dex, options)
        .class_text(ClassDefIdx(class))
        .unwrap()
}

/// Compares class `class` of the built file with the golden file `name`.
fn check(name: &str, b: &Builder, class: u32, options: Options) {
    let bytes = b.build();
    let text = text_of(&bytes, class, options);
    if let Ok(dir) = std::env::var("DEXRS_SMALI_CASES_OUT") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{name}.dex")), &bytes).unwrap();
        std::fs::write(dir.join(format!("{name}.flags")), flags(options)).unwrap();
        std::fs::write(dir.join(format!("{name}.smali")), &text).unwrap();
        return;
    }
    let path = golden_dir().join(format!("{name}.smali"));
    let golden =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    assert_eq!(text, golden, "{name} differs from {}", path.display());
}

fn i12(op: u16, a: u16, b: u16) -> u16 {
    op | (a << 8) | (b << 12)
}

fn i11(op: u16, aa: u16) -> u16 {
    op | (aa << 8)
}

fn uleb(out: &mut Vec<u8>, v: u32) {
    dexrs_format::bytes::encode_uleb128(v, out);
}

fn sleb(out: &mut Vec<u8>, v: i32) {
    dexrs_format::bytes::encode_sleb128(v, out);
}

/// A debug special opcode advancing the address by `addr` and the line by
/// `line` (-4 to 10).
fn special(addr: u8, line: i8) -> u8 {
    0x0a + (line + 4) as u8 + 15 * addr
}

#[test]
fn class_header_annotations_and_values() {
    let mut b = Builder::new();
    let class = b.type_("Lfx/Values;");
    let object = b.type_("Ljava/lang/Object;");
    let ser = b.type_("Ljava/io/Serializable;");
    let run = b.type_("Ljava/lang/Runnable;");
    let source = b.string("Values.java");
    let ann = b.type_("Lfx/Ann;");
    let inner = b.type_("Lfx/Inner;");
    let names: Vec<u32> = [
        "b", "s", "c", "i", "j", "f", "d", "str", "t", "fld", "m", "e", "arr", "empty", "sub",
        "nul", "bool", "mt", "mh",
    ]
    .iter()
    .map(|n| b.string(n))
    .collect();
    let s = b.string("tab\there \"quoted\" \u{e9}\u{4e2d}\0end");
    let f = b.field("Lfx/Values;", "x", "I");
    let m = b.method("Lfx/Values;", "run", "V", &[]);
    let e = b.field("Lfx/Kind;", "ONE", "Lfx/Kind;");
    let mt = b.proto("Ljava/lang/String;", &["I", "[J"]);
    let mh = b.method_handle(4, m as u16);
    let el = |i: usize, v: Value| (names[i], v);
    let elements = vec![
        el(0, Value::Byte(-128)),
        el(1, Value::Short(0x1234)),
        el(2, Value::Char(u16::from(b'\''))),
        el(3, Value::Int(-1)),
        el(4, Value::Long(i64::MIN)),
        el(5, Value::Float(-2.5)),
        el(6, Value::Double(1e-5)),
        el(7, Value::String(s)),
        el(8, Value::Type(object)),
        el(9, Value::Field(f)),
        el(10, Value::Method(m)),
        el(11, Value::Enum(e)),
        el(
            12,
            Value::Array(vec![
                Value::Int(1),
                Value::Array(vec![Value::Boolean(true), Value::Null]),
                Value::Char(0x7f),
            ]),
        ),
        el(13, Value::Array(Vec::new())),
        el(
            14,
            Value::Annotation(
                inner,
                vec![(names[3], Value::Int(5)), (names[7], Value::String(s))],
            ),
        ),
        el(15, Value::Null),
        el(16, Value::Boolean(false)),
        el(17, Value::MethodType(mt)),
        el(18, Value::MethodHandle(mh)),
    ];
    let build_ann = b.type_("Lfx/Build;");
    b.class(Class {
        class,
        access: PUBLIC | FINAL,
        superclass: Some(object),
        interfaces: vec![ser, run],
        source: Some(source),
        annotations: vec![
            Ann {
                visibility: 1,
                type_: ann,
                elements,
            },
            Ann {
                visibility: 0,
                type_: build_ann,
                elements: Vec::new(),
            },
        ],
        ..Class::default()
    });
    check("header_and_values", &b, 0, Options::default());
}

#[test]
fn fields_with_values_duplicates_and_conflicts() {
    let mut b = Builder::new();
    let class = b.type_("Lfx/Fields;");
    let object = b.type_("Ljava/lang/Object;");
    let ann = b.type_("Lfx/Ann;");
    let value = b.string("value");
    let fields = [
        ("a", "I"),
        ("b", "J"),
        ("c", "F"),
        ("d", "D"),
        ("e", "Z"),
        ("f", "Ljava/lang/String;"),
        ("g", "C"),
        ("h", "I"),
        ("i", "I"),
    ];
    let ids: Vec<u32> = fields
        .iter()
        .map(|(n, t)| b.field("Lfx/Fields;", n, t))
        .collect();
    let text = b.string("text");
    let inst = b.field("Lfx/Fields;", "a", "I");
    let clinit = b.method("Lfx/Fields;", "<clinit>", "V", &[]);
    // sput v0, Fields.h; sput v0, Fields.i; return-void
    let clinit_code = code(
        1,
        0,
        &[
            i11(0x67, 0),
            ids[7] as u16,
            i11(0x67, 0),
            ids[8] as u16,
            0x0e,
        ],
    );
    let field = |f: u32, access: u32| Field {
        field: f,
        access,
        annotations: Vec::new(),
    };
    let mut statics: Vec<Field> = ids
        .iter()
        .map(|&f| field(f, PUBLIC | STATIC | FINAL))
        .collect();
    statics[0].annotations = vec![Ann {
        visibility: 1,
        type_: ann,
        elements: vec![(value, Value::Int(3))],
    }];
    // A repeat of the last static field through a zero delta.
    statics.push(field(ids[8], PUBLIC | STATIC));
    b.class(Class {
        class,
        access: PUBLIC,
        superclass: Some(object),
        static_fields: statics,
        instance_fields: vec![field(inst, PRIVATE)],
        direct_methods: vec![Method {
            method: clinit,
            access: STATIC | CONSTRUCTOR,
            code: Some(clinit_code),
            ..Method::default()
        }],
        static_values: Some(vec![
            Value::Int(7),
            Value::Long(-2),
            Value::Float(0.5),
            Value::Double(-0.0),
            Value::Boolean(true),
            Value::String(text),
            Value::Char(0),
            // h is assigned in <clinit>: its default placeholder is left out.
            Value::Int(0),
            // i is assigned in <clinit> but has a value: a comment says so.
            Value::Int(9),
            Value::Int(1),
        ]),
        ..Class::default()
    });
    check("fields", &b, 0, Options::default());
}

#[test]
fn methods_without_code_parameters_and_duplicates() {
    let mut b = Builder::new();
    let class = b.type_("Lfx/Methods;");
    let object = b.type_("Ljava/lang/Object;");
    let ann = b.type_("Lfx/P;");
    let name = b.string("name");
    // Interned in class-data order, so that the index deltas are not negative.
    let init = b.method("Lfx/Methods;", "<init>", "V", &["I", "D", "Z"]);
    let nat = b.method("Lfx/Methods;", "nat", "V", &[]);
    let both = b.method("Lfx/Methods;", "both", "V", &[]);
    let abs = b.method("Lfx/Methods;", "abs", "I", &["J", "Ljava/lang/String;"]);
    let p_name = b.string("count");
    let p_name2 = b.string("ratio");
    let p_ann = |b: &mut Builder, v: &str| {
        let s = b.string(v);
        vec![Ann {
            visibility: 1,
            type_: ann,
            elements: vec![(name, Value::String(s))],
        }]
    };
    let ann1 = p_ann(&mut b, "first");
    let ann3 = p_ann(&mut b, "third");
    let mut ctor = code(6, 5, &[0x0e]);
    ctor.debug = Some(Debug {
        line_start: 10,
        names: vec![Some(p_name), Some(p_name2), None],
        program: Vec::new(),
    });
    b.class(Class {
        class,
        access: PUBLIC | ABSTRACT,
        superclass: Some(object),
        direct_methods: vec![
            Method {
                method: init,
                access: PUBLIC | CONSTRUCTOR,
                code: Some(ctor),
                params: Some(vec![ann1, Vec::new(), ann3]),
                ..Method::default()
            },
            Method {
                method: nat,
                access: PUBLIC | STATIC | NATIVE,
                ..Method::default()
            },
            Method {
                method: both,
                access: PRIVATE,
                code: Some(code(1, 1, &[0x0e])),
                ..Method::default()
            },
            // The same method again, through a zero delta.
            Method {
                method: both,
                access: PRIVATE,
                code: Some(code(1, 1, &[0x0e])),
                ..Method::default()
            },
        ],
        virtual_methods: vec![
            Method {
                method: both,
                access: PUBLIC,
                code: Some(code(1, 1, &[0x0e])),
                ..Method::default()
            },
            Method {
                method: abs,
                access: PUBLIC | ABSTRACT,
                ..Method::default()
            },
        ],
        ..Class::default()
    });
    check("methods", &b, 0, Options::default());
}

/// A method of every operand shape, with literal comments, references and
/// all three label kinds of branches.
fn instruction_file(version: [u8; 3]) -> Builder {
    let mut b = Builder::with_version(version);
    let class = b.type_("Lfx/Insns;");
    let object = b.type_("Ljava/lang/Object;");
    let string = b.string("hi\n");
    let int_array = b.type_("[I");
    let obj_array = b.type_("[Ljava/lang/Object;");
    let field = b.field("Lfx/Insns;", "f", "I");
    let sfield = b.field("Lfx/Insns;", "s", "J");
    let virt = b.method("Lfx/Insns;", "v", "V", &["I"]);
    let stat = b.method("Lfx/Insns;", "st", "J", &["J", "I", "I", "I", "I"]);
    let main = b.method("Lfx/Insns;", "main", "V", &["I", "J"]);
    #[rustfmt::skip]
    let insns: Vec<u16> = vec![
        0x0000,                                   // 0: nop
        i12(0x12, 0, 0xf),                        // 1: const/4 v0, -0x1
        i11(0x13, 1), 0x7fff,                     // 2: const/16 v1, 0x7fff
        i11(0x14, 2), 0x0000, 0x3fc0,             // 4: const v2, 0x3fc00000 (1.5f)
        i11(0x15, 3), 0x4049,                     // 7: const/high16 v3, 0x40490000
        i11(0x16, 4), 0xffff,                     // 9: const-wide/16 v4, -0x1
        i11(0x17, 4), 0x0000, 0x8000,             // 11: const-wide/32 v4, -0x80000000
        i11(0x18, 4), 0x0000, 0x0000, 0x0000, 0x3ff8, // 14: const-wide v4, 1.5
        i11(0x19, 4), 0x7ff0,                     // 19: const-wide/high16 v4, Infinity
        i11(0x1a, 0), string as u16,              // 21: const-string v0, "hi\n"
        i11(0x1c, 0), object as u16,              // 23: const-class v0
        i11(0x1f, 0), object as u16,              // 25: check-cast v0
        i12(0x20, 1, 0), object as u16,           // 27: instance-of v1, v0
        i11(0x22, 0), object as u16,              // 29: new-instance v0
        i12(0x23, 0, 1), int_array as u16,        // 31: new-array v0, v1, [I
        0x3024, obj_array as u16, 0x0210,         // 33: filled-new-array {v0, v1, v2}
        0x0325, obj_array as u16, 0x0000,         // 36: filled-new-array/range {v0 .. v2}
        i12(0x52, 1, 6), field as u16,            // 39: iget v1, p0, f
        i11(0x68, 4), sfield as u16,              // 41: sput-wide v4, s
        0x206e, virt as u16, 0x0016,              // 43: invoke-virtual {p0, v1}
        0x0577, stat as u16, 0x0004,              // 46: invoke-static/range {v4 .. v8}
        i11(0x0b, 4),                             // 49: move-result-wide v4
        i12(0x01, 1, 2),                          // 50: move v1, v2
        i11(0x02, 0), 0x0007,                     // 51: move/from16 v0, p1
        0x0003, 0x0100, 0x0002,                   // 53: move/16 v256, v2
        0x0090, 0x0201,                           // 56: add-int v0, v1, v2
        i12(0xb0, 0, 1),                          // 58: add-int/2addr v0, v1
        0x00d8, 0xfe01,                           // 59: add-int/lit8 v0, v1, -0x2
        i12(0xd1, 0, 1), 0x0100,                  // 61: rsub-int v0, v1, 0x100
        i12(0x32, 0, 1), 0x0005,                  // 63: if-eq v0, v1, +5 (68)
        i11(0x38, 0), 0x0003,                     // 65: if-eqz v0, +3 (68)
        0x0128,                                   // 67: goto +1 (68)
        0x0000, 0x0029, 0x0002,                   // 68: nop; goto/16 +2 (71)
        0x0000,                                   // 71: nop
        0x002a, 0xffff, 0xffff,                   // 72: goto/32 -1 (71)
        0x000e,                                   // 75: return-void
    ];
    let mut main_code = code(257, 4, &insns);
    main_code.outs = 5;
    b.class(Class {
        class,
        access: PUBLIC,
        superclass: Some(object),
        virtual_methods: vec![Method {
            method: main,
            access: PUBLIC,
            code: Some(main_code),
            ..Method::default()
        }],
        ..Class::default()
    });
    b
}

#[test]
fn instructions_of_every_shape() {
    check(
        "instructions",
        &instruction_file(*b"035"),
        0,
        Options::default(),
    );
}

#[test]
fn address_labels_name_the_target() {
    let options = Options::default().with_sequential_labels(false);
    check(
        "instructions_address_labels",
        &instruction_file(*b"035"),
        0,
        options,
    );
}

#[test]
fn switches_arrays_and_their_payloads() {
    let mut b = Builder::new();
    let class = b.type_("Lfx/Payloads;");
    let object = b.type_("Ljava/lang/Object;");
    let m = b.method("Lfx/Payloads;", "sw", "I", &["I"]);
    #[rustfmt::skip]
    let insns: Vec<u16> = vec![
        i11(0x2b, 1), 0x0010, 0x0000,   // 0: packed-switch p0, +16 (16)
        i11(0x2c, 1), 0x001b, 0x0000,   // 3: sparse-switch p0, +27 (30)
        i11(0x2b, 1), 0x000a, 0x0000,   // 6: packed-switch p0, +10 (16): shares the payload
        i11(0x26, 0), 0x0023, 0x0000,   // 9: fill-array-data v0, +35 (44)
        i12(0x12, 0, 1),                // 12: const/4 v0, 0x1
        i11(0x0f, 0),                   // 13: return v0
        i11(0x0f, 1),                   // 14: return p0
        0x0000,                         // 15: nop (alignment)
        // 16: packed-switch payload, first key -1, targets +12 and +14
        0x0100, 0x0002, 0xffff, 0xffff, 0x000c, 0x0000, 0x000e, 0x0000,
        // 24: a packed-switch payload no switch refers to, first key 5, target +3
        0x0100, 0x0001, 0x0005, 0x0000, 0x0003, 0x0000,
        // 30: sparse-switch payload: keys 1, 0x100; targets +9, +11
        0x0200, 0x0002, 0x0001, 0x0000, 0x0100, 0x0000, 0x0009, 0x0000, 0x000b, 0x0000,
        // 40: an empty packed-switch payload nobody uses, first key 7
        0x0100, 0x0000, 0x0007, 0x0000,
        // 44: fill-array-data payload: width 4, 3 elements
        0x0300, 0x0004, 0x0003, 0x0000, 0x0000, 0x3fc0, 0x0001, 0x0000, 0xffff, 0xffff,
    ];
    b.class(Class {
        class,
        access: PUBLIC,
        superclass: Some(object),
        direct_methods: vec![Method {
            method: m,
            access: PUBLIC | STATIC,
            code: Some(code(2, 1, &insns)),
            ..Method::default()
        }],
        ..Class::default()
    });
    check("payloads", &b, 0, Options::default());
}

#[test]
fn an_array_payload_of_an_odd_width_is_a_comment() {
    let mut b = Builder::new();
    let class = b.type_("Lfx/OddWidth;");
    let object = b.type_("Ljava/lang/Object;");
    let m = b.method("Lfx/OddWidth;", "m", "V", &[]);
    // return-void, a spacer, then two elements of 5 bytes nothing refers to.
    let insns = [
        0x000e, 0x0000, 0x0300, 5, 2, 0, 0x0201, 0x0403, 0x0605, 0x0807, 0x0a09,
    ];
    b.class(Class {
        class,
        access: PUBLIC,
        superclass: Some(object),
        direct_methods: vec![Method {
            method: m,
            access: STATIC,
            code: Some(code(1, 0, &insns)),
            ..Method::default()
        }],
        ..Class::default()
    });
    let text = text_of(&b.build(), 0, Options::default());
    let want =
        "    # .array-data 5\n    #     0102030405\n    #     060708090a\n    # .end array-data\n";
    assert!(text.contains(want), "{text}");
}

#[test]
fn tries_and_handlers() {
    let mut b = Builder::new();
    let class = b.type_("Lfx/Tries;");
    let object = b.type_("Ljava/lang/Object;");
    let ex = b.type_("Ljava/lang/Exception;");
    let rt = b.type_("Ljava/lang/RuntimeException;");
    let m = b.method("Lfx/Tries;", "t", "V", &[]);
    #[rustfmt::skip]
    let insns: Vec<u16> = vec![
        0x0000,           // 0: nop
        0x0000,           // 1: nop
        0x0000,           // 2: nop
        0x000e,           // 3: return-void
        i11(0x0d, 0),     // 4: move-exception v0
        i11(0x27, 0),     // 5: throw v0
        i11(0x0d, 0),     // 6: move-exception v0
        0x000e,           // 7: return-void
    ];
    let mut c = code(1, 0, &insns);
    c.handlers = vec![
        Handler {
            catches: vec![(rt, 4), (ex, 6)],
            catch_all: Some(6),
        },
        Handler {
            catches: Vec::new(),
            catch_all: Some(4),
        },
    ];
    // Two blocks share the first handler; a nested one ends with the outer.
    c.tries = vec![(0, 2, 0), (1, 2, 1), (2, 1, 0)];
    b.class(Class {
        class,
        access: PUBLIC,
        superclass: Some(object),
        direct_methods: vec![Method {
            method: m,
            access: STATIC,
            code: Some(c),
            ..Method::default()
        }],
        ..Class::default()
    });
    check("tries", &b, 0, Options::default());
}

#[test]
fn what_baksmali_cannot_print() {
    let mut b = Builder::new();
    let class = b.type_("Lfx/Odd;");
    let object = b.type_("Ljava/lang/Object;");
    let m = b.method("Lfx/Odd;", "odd", "V", &[]);
    #[rustfmt::skip]
    let insns: Vec<u16> = vec![
        0x003e,                 // 0: an unused opcode
        0x0400,                 // 1: a nop with a stray high byte
        0x21e3, 0x0010,         // 2: iget-quick v1, v2, field@0x10
        0x10e9, 0x0007, 0x0002, // 4: invoke-virtual-quick {v2}, vtable@7
        0x0073,                 // 7: return-void-no-barrier
        0x00fc, 0x0000, 0x0000, // 8: invoke-custom in a 035 file: unknown
        i11(0x1a, 0), 0x0999,   // 11: const-string v0, string@2457 (out of range)
        i11(0x26, 0), 0x0003, 0x0000, // 13: fill-array-data v0, +3: not a payload
        0x000e,                 // 16: return-void
    ];
    b.class(Class {
        class,
        access: PUBLIC,
        superclass: Some(object),
        direct_methods: vec![Method {
            method: m,
            access: STATIC,
            code: Some(code(3, 0, &insns)),
            ..Method::default()
        }],
        ..Class::default()
    });
    check("unprintable", &b, 0, Options::default());
}

fn debug_file() -> Builder {
    let mut b = Builder::new();
    let class = b.type_("Lfx/Debug;");
    let object = b.type_("Ljava/lang/Object;");
    let list = b.type_("Ljava/util/List;");
    let sig_ann = b.type_("Ldalvik/annotation/Signature;");
    let value = b.string("value");
    let sig1 = b.string("Ljava/util/List<");
    let sig2 = b.string("Ljava/lang/String;>;");
    let m = b.method("Lfx/Debug;", "dbg", "V", &["J", "Ljava/util/List;"]);
    let n_a = b.string("a");
    let n_list = b.string("list");
    let n_x = b.string("x");
    let t_int = b.type_("I");
    let s_sig = b.string("TT;");
    let file = b.string("Other.java");
    let _ = list;
    let mut p = Vec::new();
    p.push(7); // prologue end at 0
    p.push(special(0, 0)); // line 5 at 0
    p.push(3); // start local v0 "x":I at 0
    uleb(&mut p, 0);
    uleb(&mut p, n_x + 1);
    uleb(&mut p, t_int + 1);
    p.push(special(1, 1)); // line 6 at 1
    p.push(4); // start local extended v1 "x":I, "TT;"
    uleb(&mut p, 1);
    uleb(&mut p, n_x + 1);
    uleb(&mut p, t_int + 1);
    uleb(&mut p, s_sig + 1);
    p.push(5); // end local v0 (comment from the table)
    uleb(&mut p, 0);
    p.push(5); // end local v0 again: no comment
    uleb(&mut p, 0);
    p.push(6); // restart local v0
    uleb(&mut p, 0);
    p.push(1); // advance pc 1
    uleb(&mut p, 1);
    p.push(5); // end local p0 (this)
    uleb(&mut p, 3);
    p.push(5); // end local p1 (the long a)
    uleb(&mut p, 4);
    p.push(5); // end local p3 (list, with the parameter's signature)
    uleb(&mut p, 6);
    p.push(9); // set file
    uleb(&mut p, file + 1);
    p.push(2); // advance line -2
    sleb(&mut p, -2);
    p.push(8); // epilogue begin
    p.push(special(0, 0)); // line 4 at 2
    p.push(3); // start local on a register past the frame
    uleb(&mut p, 50);
    uleb(&mut p, 0);
    uleb(&mut p, 0);
    p.push(5); // end local of it: nothing in the table
    uleb(&mut p, 50);
    p.push(special(5, 1)); // past the last instruction: dropped
    p.push(special(0, 1));
    let mut c = code(7, 4, &[0x0000, 0x0000, 0x000e]);
    c.debug = Some(Debug {
        line_start: 5,
        names: vec![Some(n_a), Some(n_list)],
        program: p,
    });
    b.class(Class {
        class,
        access: PUBLIC,
        superclass: Some(object),
        virtual_methods: vec![Method {
            method: m,
            access: PUBLIC,
            code: Some(c),
            params: Some(vec![
                Vec::new(),
                vec![Ann {
                    visibility: 2,
                    type_: sig_ann,
                    elements: vec![(
                        value,
                        Value::Array(vec![Value::String(sig1), Value::String(sig2)]),
                    )],
                }],
            ]),
            ..Method::default()
        }],
        ..Class::default()
    });
    b
}

#[test]
fn debug_directives_and_the_local_table() {
    check("debug", &debug_file(), 0, Options::default());
}

#[test]
fn debug_info_can_be_left_out() {
    check(
        "debug_off",
        &debug_file(),
        0,
        Options::default().with_debug_info(false),
    );
}

fn accessor_file() -> Builder {
    let mut b = Builder::new();
    let outer = b.type_("Lfx/Outer;");
    let object = b.type_("Ljava/lang/Object;");
    let x = b.field("Lfx/Outer;", "x", "I");
    let get = b.method("Lfx/Outer;", "access$000", "I", &["Lfx/Outer;"]);
    let use_ = b.method("Lfx/Outer;", "use", "I", &[]);
    b.class(Class {
        class: outer,
        access: PUBLIC,
        superclass: Some(object),
        direct_methods: vec![
            Method {
                method: get,
                access: STATIC | SYNTHETIC,
                // iget v0, p0, x; return v0
                code: Some(code(2, 1, &[i12(0x52, 0, 1), x as u16, i11(0x0f, 0)])),
                ..Method::default()
            },
            Method {
                method: use_,
                access: PUBLIC | STATIC,
                code: Some(code(
                    1,
                    0,
                    // const/4 v0, 0x0; invoke-static {v0}, access$000; move-result v0; return v0
                    &[
                        i12(0x12, 0, 0),
                        0x1071,
                        get as u16,
                        0x0000,
                        i11(0x0a, 0),
                        i11(0x0f, 0),
                    ],
                )),
                ..Method::default()
            },
        ],
        ..Class::default()
    });
    b
}

#[test]
fn synthetic_accessors_are_commented() {
    check("accessor", &accessor_file(), 0, Options::default());
}

#[test]
fn accessor_comments_can_be_left_out() {
    let options = Options::default().with_accessor_comments(false);
    check("accessor_off", &accessor_file(), 0, options);
}

#[test]
fn version_039_opcodes_and_call_sites() {
    let mut b = Builder::with_version(*b"039");
    let class = b.type_("Lfx/Indy;");
    let object = b.type_("Ljava/lang/Object;");
    let bsm = b.method(
        "Lfx/Indy;",
        "bsm",
        "Ljava/lang/invoke/CallSite;",
        &[
            "Ljava/lang/invoke/MethodHandles$Lookup;",
            "Ljava/lang/String;",
            "Ljava/lang/invoke/MethodType;",
            "I",
        ],
    );
    let bsm_handle = b.method_handle(4, bsm as u16);
    let name = b.string("run");
    let proto = b.proto("V", &["I"]);
    let site = b.call_site(vec![
        Value::MethodHandle(bsm_handle),
        Value::String(name),
        Value::MethodType(proto),
        Value::Int(42),
    ]);
    let invoke = b.method(
        "Ljava/lang/invoke/MethodHandle;",
        "invoke",
        "Ljava/lang/Object;",
        &["[Ljava/lang/Object;"],
    );
    let call_proto = b.proto("I", &["Ljava/lang/String;"]);
    let field = b.field("Lfx/Indy;", "f", "I");
    let get_handle = b.method_handle(3, field as u16);
    let m = b.method("Lfx/Indy;", "go", "V", &["I"]);
    #[rustfmt::skip]
    let insns: Vec<u16> = vec![
        0x10fc, site as u16, 0x0001,              // invoke-custom {p0}, call_site_0
        0x01fd, site as u16, 0x0001,              // invoke-custom/range {p0 .. p0}
        0x20fa, invoke as u16, 0x0010, call_proto as u16, // invoke-polymorphic {v0, p0}
        i11(0xfe, 0), get_handle as u16,          // const-method-handle v0
        i11(0xff, 0), call_proto as u16,          // const-method-type v0
        0x000e,
    ];
    b.class(Class {
        class,
        access: PUBLIC,
        superclass: Some(object),
        direct_methods: vec![Method {
            method: m,
            access: STATIC,
            code: Some(code(2, 1, &insns)),
            ..Method::default()
        }],
        ..Class::default()
    });
    check("indy", &b, 0, Options::default());
}

#[test]
fn hidden_api_flags_follow_the_access_flags() {
    let mut b = Builder::with_version(*b"039");
    let class = b.type_("Lfx/Hidden;");
    let object = b.type_("Ljava/lang/Object;");
    let f1 = b.field("Lfx/Hidden;", "a", "I");
    let f2 = b.field("Lfx/Hidden;", "b", "I");
    let m1 = b.method("Lfx/Hidden;", "c", "V", &[]);
    let m2 = b.method("Lfx/Hidden;", "d", "V", &[]);
    let field = |f| Field {
        field: f,
        access: PUBLIC | STATIC,
        annotations: Vec::new(),
    };
    b.class(Class {
        class,
        access: PUBLIC,
        superclass: Some(object),
        static_fields: vec![field(f1), field(f2)],
        direct_methods: vec![
            Method {
                method: m1,
                access: STATIC,
                code: Some(code(0, 0, &[0x000e])),
                ..Method::default()
            },
            Method {
                method: m2,
                access: STATIC | NATIVE,
                ..Method::default()
            },
        ],
        // blacklist, whitelist and core-platform-api, no restriction,
        // greylist-max-o and test-api.
        hiddenapi: Some(vec![2, 8, 7, 3 | 16]),
        ..Class::default()
    });
    check("hiddenapi", &b, 0, Options::default());
}

#[test]
fn names_with_spaces_are_backticked_everywhere() {
    // baksmali writes the name and return type of a method without code,
    // the type of `.catch` and the type of `.annotation` without backticks;
    // dex-rs puts them in, so that smali can read the text back. The golden
    // file is dex-rs's output.
    let mut b = Builder::with_version(*b"040");
    let class = b.type_("Lfx/a b/C d;");
    let object = b.type_("Ljava/lang/Object;");
    let ex = b.type_("Lfx/a b/E x;");
    let ann = b.type_("Lfx/A n;");
    let abs = b.method("Lfx/a b/C d;", "m n", "Lfx/a b/C d;", &["Lfx/a b/E x;"]);
    let t = b.method("Lfx/a b/C d;", "t", "V", &[]);
    let f = b.field("Lfx/a b/C d;", "f g", "Lfx/a b/C d;");
    let mut c = code(1, 1, &[0x0000, 0x000e, i11(0x0d, 0), 0x000e]);
    c.handlers = vec![Handler {
        catches: vec![(ex, 2)],
        catch_all: None,
    }];
    c.tries = vec![(0, 1, 0)];
    b.class(Class {
        class,
        access: PUBLIC | ABSTRACT,
        superclass: Some(object),
        annotations: vec![Ann {
            visibility: 1,
            type_: ann,
            elements: Vec::new(),
        }],
        instance_fields: vec![Field {
            field: f,
            access: PUBLIC,
            annotations: Vec::new(),
        }],
        virtual_methods: vec![
            Method {
                method: abs,
                access: PUBLIC | ABSTRACT,
                ..Method::default()
            },
            Method {
                method: t,
                access: PUBLIC,
                code: Some(c),
                ..Method::default()
            },
        ],
        ..Class::default()
    });
    check("spaces", &b, 0, Options::default());
}

fn one_method(insns: &[u16], tries: Vec<(u32, u16, usize)>, handlers: Vec<Handler>) -> Vec<u8> {
    let mut b = Builder::new();
    let class = b.type_("Lfx/Bad;");
    let object = b.type_("Ljava/lang/Object;");
    let m = b.method("Lfx/Bad;", "bad", "V", &[]);
    let mut c: Code = code(1, 0, insns);
    c.tries = tries;
    c.handlers = handlers;
    b.class(Class {
        class,
        access: PUBLIC,
        superclass: Some(object),
        direct_methods: vec![Method {
            method: m,
            access: STATIC,
            code: Some(c),
            ..Method::default()
        }],
        ..Class::default()
    });
    b.build()
}

fn error_of(bytes: &[u8]) -> Error {
    let dex = Dex::open(bytes).unwrap();
    Printer::new(&dex, Options::default())
        .class_text(ClassDefIdx(0))
        .unwrap_err()
}

#[test]
fn classes_baksmali_refuses_are_errors() {
    // A truncated const-string.
    let e = error_of(&one_method(&[0x0e, i11(0x1a, 0)], Vec::new(), Vec::new()));
    assert!(matches!(e, Error::Insn { .. }), "{e:?}");
    // A try block past the end of the code.
    let handler = Handler {
        catches: Vec::new(),
        catch_all: Some(0),
    };
    let e = error_of(&one_method(&[0x0e], vec![(0, 2, 0)], vec![handler.clone()]));
    assert!(matches!(e, Error::Malformed { .. }), "{e:?}");
    // A handler past the end.
    let far = Handler {
        catches: Vec::new(),
        catch_all: Some(9),
    };
    let e = error_of(&one_method(&[0x0e], vec![(0, 1, 0)], vec![far]));
    assert!(matches!(e, Error::Malformed { .. }), "{e:?}");
    // A code item without instructions.
    let e = error_of(&one_method(&[], Vec::new(), Vec::new()));
    assert!(matches!(e, Error::Malformed { .. }), "{e:?}");
    // A type descriptor that is not one.
    let mut b = Builder::new();
    let class = b.type_("Lfx/Bad");
    b.class(Class {
        class,
        access: PUBLIC,
        ..Class::default()
    });
    let e = error_of(&b.build());
    assert!(matches!(e, Error::Malformed { .. }), "{e:?}");
}

/// An I/O sink that is always full.
struct Full;
impl std::io::Write for Full {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::from(std::io::ErrorKind::StorageFull))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn io_sinks_and_strings_get_the_same_text() {
    let bytes = accessor_file().build();
    let dex = Dex::open(&bytes).unwrap();
    let mut printer = Printer::new(&dex, Options::default());
    let text = printer.class_text(ClassDefIdx(0)).unwrap();
    let mut io = Vec::new();
    printer.write_class_io(ClassDefIdx(0), &mut io).unwrap();
    assert_eq!(String::from_utf8(io).unwrap(), text);
    // A failing I/O sink reports its error.
    let e = printer
        .write_class_io(ClassDefIdx(0), &mut Full)
        .unwrap_err();
    assert!(
        matches!(&e, Error::Io { source, .. } if source.kind() == std::io::ErrorKind::StorageFull),
        "{e:?}"
    );
}

#[test]
fn types_baksmali_writes_as_they_are() {
    // baksmali writes the exception type of `.catch` and the type of
    // `.annotation` as the strings they are, where it checks every other
    // type descriptor. dex-rs used to fail the class on malformed ones
    // there; the golden file is baksmali's text.
    let mut b = Builder::new();
    let class = b.type_("Lfx/Lenient;");
    let object = b.type_("Ljava/lang/Object;");
    let unterminated = b.type_("LQQ");
    let primitive = b.type_("I");
    let empty = b.type_("Lfx//E;");
    let abs = b.method("Lfx/Lenient;", "a", "V", &["I"]);
    let t = b.method("Lfx/Lenient;", "t", "V", &[]);
    let f = b.field("Lfx/Lenient;", "f", "I");
    let mut c = code(1, 0, &[0x0000, 0x000e, i11(0x0d, 0), 0x000e]);
    c.handlers = vec![Handler {
        catches: vec![(unterminated, 2), (primitive, 2)],
        catch_all: None,
    }];
    c.tries = vec![(0, 1, 0)];
    let ann = |type_| Ann {
        visibility: 1,
        type_,
        elements: Vec::new(),
    };
    b.class(Class {
        class,
        access: PUBLIC | ABSTRACT,
        superclass: Some(object),
        annotations: vec![ann(primitive)],
        instance_fields: vec![Field {
            field: f,
            access: PUBLIC,
            annotations: vec![ann(empty)],
        }],
        virtual_methods: vec![
            Method {
                method: abs,
                access: PUBLIC | ABSTRACT,
                annotations: vec![ann(unterminated)],
                ..Method::default()
            },
            Method {
                method: t,
                access: PUBLIC,
                code: Some(c),
                ..Method::default()
            },
        ],
        ..Class::default()
    });
    check("lenient_types", &b, 0, Options::default());
    // writeEmptyMethodTo writes the return type of a method without code as
    // it is too, but baksmali formats every method's descriptor with
    // writeType first, to find duplicates, and fails the class there on a
    // malformed one ("Invalid type string"); so does dex-rs.
    let bad = b.method("Lfx/Lenient;", "b", "Lfx/NoEnd", &[]);
    b.classes[0].virtual_methods.push(Method {
        method: bad,
        access: PUBLIC | ABSTRACT,
        ..Method::default()
    });
    let e = error_of(&b.build());
    assert!(
        matches!(
            e,
            Error::Malformed {
                what: "not a type descriptor",
                ..
            }
        ),
        "{e:?}"
    );
}

/// A file whose method `m(I)V` has a debug info item that names two
/// parameters, as one shared with a method of two parameters would.
fn extra_names_file(line_start: u32) -> Builder {
    let mut b = Builder::new();
    let class = b.type_("Lfx/Names;");
    let object = b.type_("Ljava/lang/Object;");
    let m = b.method("Lfx/Names;", "m", "V", &["I"]);
    let first = b.string("first");
    let second = b.string("second");
    let mut c = code(1, 1, &[0x0000, 0x000e]);
    c.debug = Some(Debug {
        line_start,
        names: vec![Some(first), Some(second)],
        // .line at 0, then .line + 1 at 1.
        program: vec![special(0, 0), special(1, 1)],
    });
    b.class(Class {
        class,
        access: PUBLIC,
        superclass: Some(object),
        direct_methods: vec![Method {
            method: m,
            access: STATIC,
            code: Some(c),
            ..Method::default()
        }],
        ..Class::default()
    });
    b
}

#[test]
fn debug_info_with_more_names_than_parameters_is_read_as_dexrs_format_reads_it() {
    // An admitted difference (see the crate docs): dex-rs starts the debug
    // events after every parameter name the item declares, as dexrs-format
    // reads it, where dexlib2 starts them after one name per parameter and
    // reads the rest as opcodes. The golden file is dex-rs's text, `.line
    // 10` and `.line 11`. baksmali 3.0.10 reads the second name, `second`
    // (string 7, so the byte 0x08, DBG_SET_EPILOGUE_BEGIN), as an opcode
    // and writes `.prologue` before `.line 10`.
    check(
        "debug_extra_names",
        &extra_names_file(10),
        0,
        Options::default(),
    );
    // A parameters_size beyond 65536 is refused by dexrs-format, where
    // dexlib2 reads one name and goes on: the class fails cleanly. The
    // header is line_start 16384 (three bytes) and parameters_size 2; it is
    // rewritten in place to line_start 1 and parameters_size 131071.
    let mut bytes = extra_names_file(16384).build();
    let dex = Dex::open(&bytes).unwrap();
    let def = dex.class_def(ClassDefIdx(0)).unwrap();
    let data = dex.class_data(&def).unwrap().unwrap();
    let method = data.direct_methods().next().unwrap().unwrap();
    let code = dex.code(method.code_off.unwrap()).unwrap();
    let at = code.debug_info_off.unwrap().as_usize();
    assert_eq!(bytes[at..at + 4], [0x80, 0x80, 0x01, 0x02]);
    bytes[at..at + 4].copy_from_slice(&[0x01, 0xff, 0xff, 0x07]);
    let e = error_of(&bytes);
    assert!(
        matches!(
            e,
            Error::Format(dexrs_format::Error::Malformed {
                what: "more than 65536 debug parameter names",
                ..
            })
        ),
        "{e:?}"
    );
}

/// A text sink that keeps counts instead of the text: bytes, lines, and
/// the lines that start with `prefix` after their indentation.
struct Counter {
    prefix: &'static str,
    line: String,
    bytes: usize,
    lines: usize,
    matching: usize,
}

impl Counter {
    const fn new(prefix: &'static str) -> Self {
        Self {
            prefix,
            line: String::new(),
            bytes: 0,
            lines: 0,
            matching: 0,
        }
    }
}

impl std::fmt::Write for Counter {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.bytes += s.len();
        for c in s.chars() {
            if c == '\n' {
                self.lines += 1;
                if self.line.trim_start().starts_with(self.prefix) {
                    self.matching += 1;
                }
                self.line.clear();
            } else if self.line.len() < 64 {
                self.line.push(c);
            }
        }
        Ok(())
    }
}

/// Prints class 0 of `bytes` into a [`Counter`]: the counts, the number of
/// items the class's last method with code collected, and the time it took.
fn count(bytes: &[u8], prefix: &'static str) -> (Counter, usize, std::time::Duration) {
    let dex = Dex::open(bytes).unwrap();
    let mut printer = Printer::new(&dex, Options::default());
    let mut counter = Counter::new(prefix);
    let started = std::time::Instant::now();
    printer.write_class(ClassDefIdx(0), &mut counter).unwrap();
    (counter, printer.item_count(), started.elapsed())
}

/// A bound on the time of the scale tests below, far above what the
/// printer needs in a debug build on a loaded machine and far below what
/// the quadratic forms they guard against took.
const SCALE_BOUND: std::time::Duration = std::time::Duration::from_secs(60);

#[test]
fn many_switches_cost_time_and_items_in_proportion() {
    // N times [packed-switch v0, +4; nop; an empty packed-switch payload],
    // then return-void. Finding a switch's payload used to scan every
    // payload seen before, so this took quadratic time: 80,000 switches
    // took 7 s in a release build.
    const N: usize = 100_000;
    let mut insns = Vec::with_capacity(8 * N + 1);
    for _ in 0..N {
        insns.extend_from_slice(&[0x002b, 4, 0, 0x0000, 0x0100, 0, 0, 0]);
    }
    insns.push(0x000e);
    let (counter, items, took) = count(&one_method(&insns, vec![], vec![]), ".packed-switch");
    assert_eq!(counter.matching, N);
    // One item per label, the `:pswitch_data_` of each payload.
    assert_eq!(items, N);
    assert!(took < SCALE_BOUND, "{N} switches took {took:?}");
    // N switches that share one payload, which baksmali prints again at the
    // end of the method for every switch after the first.
    let payload = 3 * N + 2;
    let mut insns = Vec::with_capacity(payload + 4);
    for k in 0..N {
        let target = u32::try_from(payload - 3 * k).unwrap();
        insns.extend_from_slice(&[0x002b, target as u16, (target >> 16) as u16]);
    }
    insns.extend_from_slice(&[0x000e, 0x0000, 0x0100, 0, 0, 0]);
    let (counter, items, took) = count(&one_method(&insns, vec![], vec![]), ".packed-switch");
    assert_eq!(counter.matching, N);
    assert_eq!(items, N);
    assert!(
        took < SCALE_BOUND,
        "{N} switches of one payload took {took:?}"
    );
}

#[test]
fn straight_line_code_needs_no_items() {
    // Every instruction used to be two items (itself and the empty line
    // after it), about 180 bytes per code unit before any text was written.
    const N: usize = 200_000;
    let mut insns = vec![0x0000; N];
    insns.push(0x000e);
    let (counter, items, _) = count(&one_method(&insns, vec![], vec![]), "nop");
    assert_eq!(counter.matching, N);
    assert_eq!(items, 0);
}

#[test]
fn tries_sharing_a_large_handler_need_an_item_each() {
    // T one-unit try blocks over T nops, all with one handler of K typed
    // catches. Every catch of every try used to be an item, T x K of them,
    // so a 100 KB file needed gigabytes before writing any text; now each
    // try is one item and its `.catch` lines are read from the handler as
    // they are written.
    const T: usize = 2048;
    const K: usize = 256;
    let mut b = Builder::new();
    let class = b.type_("Lfx/Fan;");
    let object = b.type_("Ljava/lang/Object;");
    let ex = b.type_("Ljava/lang/Exception;");
    let m = b.method("Lfx/Fan;", "fan", "V", &[]);
    let mut insns = vec![0x0000; T];
    insns.push(0x000e);
    let mut c = code(1, 0, &insns);
    c.handlers = vec![Handler {
        catches: vec![(ex, 0); K],
        catch_all: Some(0),
    }];
    c.tries = (0..T).map(|i| (u32::try_from(i).unwrap(), 1, 0)).collect();
    b.class(Class {
        class,
        access: PUBLIC,
        superclass: Some(object),
        direct_methods: vec![Method {
            method: m,
            access: STATIC,
            code: Some(c),
            ..Method::default()
        }],
        ..Class::default()
    });
    let (counter, items, took) = count(&b.build(), ".catch");
    // `.catch` and `.catchall` lines: every handler of every try.
    assert_eq!(counter.matching, T * (K + 1));
    // A `:try_start_` and a `:try_end_` label per try, the `:catch_0` and
    // `:catchall_0` labels, and one item per try.
    assert_eq!(items, 3 * T + 2);
    assert!(took < SCALE_BOUND, "{T} x {K} catches took {took:?}");
}

#[test]
fn accessor_lookups_cost_the_same_however_many_methods_the_class_has() {
    // A class that calls A distinct `access$` methods of a class with M
    // methods. Each lookup used to walk the M methods, A x M in all (20,000
    // of each took 8 s in a release build); the methods are now indexed
    // once per class.
    const A: usize = 20_000;
    const M: usize = 20_000;
    let mut b = Builder::new();
    let user = b.type_("Lfx/P;");
    let target = b.type_("Lfx/T;");
    let object = b.type_("Ljava/lang/Object;");
    let ids: Vec<u32> = (0..A)
        .map(|i| b.method("Lfx/T;", &format!("access${i}"), "V", &[]))
        .collect();
    let caller = b.method("Lfx/P;", "use", "V", &[]);
    let mut insns = Vec::with_capacity(3 * A + 1);
    for &id in &ids {
        // invoke-static {}, method@id
        insns.extend_from_slice(&[0x0071, u16::try_from(id).unwrap(), 0]);
    }
    insns.push(0x000e);
    b.class(Class {
        class: user,
        access: PUBLIC,
        superclass: Some(object),
        direct_methods: vec![Method {
            method: caller,
            access: STATIC,
            code: Some(code(0, 0, &insns)),
            ..Method::default()
        }],
        ..Class::default()
    });
    let methods: Vec<Method> = (0..M)
        .map(|i| Method {
            method: b.method("Lfx/T;", &format!("m{i}"), "V", &[]),
            access: STATIC,
            code: Some(code(0, 0, &[0x000e])),
            ..Method::default()
        })
        .collect();
    b.class(Class {
        class: target,
        access: PUBLIC,
        superclass: Some(object),
        direct_methods: methods,
        ..Class::default()
    });
    let (counter, _, took) = count(&b.build(), "invoke-static");
    assert_eq!(counter.matching, A);
    assert!(took < SCALE_BOUND, "{A} accessor lookups took {took:?}");
}

/// The `.method` ... `.end method` blocks of a class text, commented out or not.
fn method_blocks(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches('\n');
        if current.is_none() && (bare.starts_with(".method ") || bare.starts_with("# .method ")) {
            current = Some(String::new());
        }
        if let Some(block) = current.as_mut() {
            block.push_str(line);
            if bare == ".end method" || bare == "# .end method" {
                out.extend(current.take());
            }
        }
    }
    out
}

#[test]
fn write_method_prints_the_block_the_class_holds() {
    // Hidden-API flags, one per member, distinct, so that a method that took a
    // field's flags or its neighbour's would show it; annotations on two methods; a
    // direct method listed twice (commented out the second time) and a virtual method
    // with the name and prototype of a direct one.
    let mut b = Builder::with_version(*b"039");
    let class = b.type_("Lfx/Each;");
    let object = b.type_("Ljava/lang/Object;");
    let ann = b.type_("Lfx/Mark;");
    let f1 = b.field("Lfx/Each;", "a", "I");
    let f2 = b.field("Lfx/Each;", "b", "J");
    let m1 = b.method("Lfx/Each;", "c", "V", &[]);
    let m2 = b.method("Lfx/Each;", "d", "I", &["I"]);
    let m3 = b.method("Lfx/Each;", "e", "V", &[]);
    let mark = Ann {
        visibility: 1,
        type_: ann,
        elements: Vec::new(),
    };
    let method = |m, access, annotations| Method {
        method: m,
        access,
        code: Some(code(1, 0, &[0x000e])),
        annotations,
        ..Method::default()
    };
    let native = Method {
        method: m2,
        access: PRIVATE | STATIC | NATIVE,
        ..Method::default()
    };
    b.class(Class {
        class,
        access: PUBLIC,
        superclass: Some(object),
        static_fields: vec![
            Field {
                field: f1,
                access: PUBLIC | STATIC,
                annotations: Vec::new(),
            },
            Field {
                field: f2,
                access: PUBLIC | STATIC,
                annotations: Vec::new(),
            },
        ],
        direct_methods: vec![
            method(m1, STATIC, vec![mark.clone()]),
            native.clone(),
            native,
        ],
        virtual_methods: vec![method(m3, PUBLIC, vec![mark])],
        // blacklist, greylist, whitelist, greylist-max-o, blacklist and greylist-max-p
        // with test-api: one per member, in class-data order.
        hiddenapi: Some(vec![2, 1, 0, 3, 2, 4 | 16]),
        ..Class::default()
    });
    let bytes = b.build();
    let dex = Dex::open(&bytes).unwrap();
    let mut printer = Printer::new(&dex, Options::default());
    let whole = printer.class_text(ClassDefIdx(0)).unwrap();
    let blocks = method_blocks(&whole);
    assert_eq!(blocks.len(), 4, "{whole}");
    assert!(
        blocks[2].starts_with("# .method"),
        "the repeat is commented out\n{whole}"
    );
    // The first definition of each method is the block at its first entry.
    for (method, block) in [(m1, 0), (m2, 1), (m3, 3)] {
        let mut text = String::new();
        printer
            .write_method(ClassDefIdx(0), dexrs_format::MethodIdx(method), &mut text)
            .unwrap();
        assert_eq!(text, blocks[block], "method {method}\n{whole}");
    }
    assert!(
        blocks[0].starts_with(".method static whitelist c()V"),
        "{whole}"
    );
    assert!(blocks[1].contains(" greylist-max-o "), "{whole}");
    assert!(blocks[3].contains(" greylist-max-p test-api "), "{whole}");
}

#[test]
fn offsets_tag_accessors_floats_and_unknown_opcodes() {
    // Accessor comment stays on its own line; invoke-static carries `# @0x1`.
    let bytes = accessor_file().build();
    let dex = Dex::open(&bytes).unwrap();
    let mut p = Printer::new(&dex, Options::new().with_offsets(true));
    let text = p.class_text(ClassDefIdx(0)).unwrap();
    assert!(
        text.contains("    # getter for: Lfx/Outer;->x:I\n"),
        "{text}"
    );
    assert!(
        text.contains("    invoke-static {v0}, Lfx/Outer;->access$000(Lfx/Outer;)I    # @0x1\n"),
        "{text}"
    );
    assert!(text.contains("    const/4 v0, 0x0    # @0x0\n"), "{text}");
    assert!(text.contains("    move-result v0    # @0x4\n"), "{text}");
    assert!(text.contains("    return v0    # @0x5\n"), "{text}");

    // Float literal comment combines cleanly as `# @0x0; 1.0f`, unknown opcode tags `nop`.
    // const v0, 0x3f800000 (3 units: 0x0014, 0x0000, 0x3f80); unused 0x003e (1 unit); return-void
    let bytes = one_method(&[0x0014, 0x0000, 0x3f80, 0x003e, 0x000e], vec![], vec![]);
    let dex = Dex::open(&bytes).unwrap();
    let mut p = Printer::new(&dex, Options::new().with_offsets(true));
    let text = p.class_text(ClassDefIdx(0)).unwrap();
    assert!(
        text.contains("    const v0, 0x3f800000    # @0x0; 1.0f\n"),
        "{text}"
    );
    assert!(
        text.contains("    #unknown opcode: 0x3e\n    nop    # @0x3\n"),
        "{text}"
    );
    assert!(text.contains("    return-void    # @0x4\n"), "{text}");
}
