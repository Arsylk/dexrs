//! Differential test of the Rust JDK emulation (`docs/DEOBF.md` §3.2) against the JDK on
//! `PATH`, over generated inputs: every call the emulation folds must give what the JVM
//! gives, and every call it refuses as "the original throws" must throw there. The JVM runs
//! under `-Dfile.encoding=UTF-8` twice, under `en_US` and `tr_TR` (§3.5, §13.3), and the
//! locale-sensitive members must equal both. Skipped, saying why, without `javac`/`java`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    clippy::many_single_char_names,
    clippy::unreadable_literal,
    clippy::cast_precision_loss,
    clippy::items_after_statements,
    clippy::too_many_lines,
    missing_docs
)]

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;

use dexrs_deobf::jdk::{self, Host};
use dexrs_deobf::{
    DeobfOptions, EvalResult, EvalValue, Heap, ObjId, Origin, Reason, Refusal, WireArray, WireValue,
};
use dexrs_ir::Fuel;

/// A host without a program.
struct H {
    heap: Heap,
    fuel: Fuel,
    opts: DeobfOptions,
}

impl Host for H {
    fn heap(&self) -> &Heap {
        &self.heap
    }
    fn heap_mut(&mut self) -> &mut Heap {
        &mut self.heap
    }
    fn opts(&self) -> &DeobfOptions {
        &self.opts
    }
    fn charge(&mut self, units: u64) -> EvalResult<()> {
        self.fuel.consume(units).map_err(Refusal::from)
    }
    fn program_to_string(&mut self, _: ObjId) -> EvalResult<Rc<[u16]>> {
        Err(Refusal::new(Reason::Identity, "none"))
    }
    fn program_hash_code(&mut self, _: ObjId) -> EvalResult<i32> {
        Err(Refusal::new(Reason::Identity, "none"))
    }
    fn program_equals(&mut self, _: ObjId, _: &EvalValue) -> EvalResult<bool> {
        Err(Refusal::new(Reason::Identity, "none"))
    }
}

/// An argument of a generated call.
#[derive(Clone, Debug)]
enum A {
    I(i32),
    J(i64),
    C(u16),
    F(u32),
    D(u64),
    T(Vec<u16>),
    Bytes(Vec<u8>),
    Ints(Vec<i32>),
    /// A `short`.
    Sh(i16),
    /// A `byte`.
    By(i8),
}

impl A {
    fn s(s: &str) -> Self {
        Self::T(s.encode_utf16().collect())
    }

    fn wire(&self) -> String {
        let hex = |u: &[u16]| {
            u.iter()
                .map(|c| format!("{c:x}"))
                .collect::<Vec<_>>()
                .join(",")
        };
        match self {
            Self::I(v) => format!("I:{v}"),
            Self::J(v) => format!("J:{v}"),
            Self::C(v) => format!("C:{v}"),
            Self::F(v) => format!("F:{}", *v as i32),
            Self::D(v) => format!("D:{}", *v as i64),
            Self::T(u) => format!("T:{}", hex(u)),
            Self::Bytes(b) => format!(
                "[B:{}",
                b.iter().fold(String::new(), |mut s, x| {
                    let _ = write!(s, "{x:02x}");
                    s
                })
            ),
            Self::Ints(v) => format!(
                "[I:{}",
                v.iter().map(i32::to_string).collect::<Vec<_>>().join(",")
            ),
            Self::Sh(v) => format!("S:{v}"),
            Self::By(v) => format!("B:{v}"),
        }
    }

    fn value(&self, h: &mut H) -> EvalValue {
        match self {
            Self::I(v) => EvalValue::I32(*v),
            Self::J(v) => EvalValue::I64(*v),
            Self::C(v) => EvalValue::I32(i32::from(*v)),
            Self::F(v) => EvalValue::I32(*v as i32),
            Self::D(v) => EvalValue::I64(*v as i64),
            Self::T(u) => h
                .heap
                .import_with(&WireValue::String(u.clone().into()), Origin::Fresh)
                .unwrap(),
            Self::Bytes(b) => h
                .heap
                .import_with(
                    &WireValue::Array(WireArray::Byte(b.iter().map(|&x| x as i8).collect())),
                    Origin::Fresh,
                )
                .unwrap(),
            Self::Ints(v) => h
                .heap
                .import_with(&WireValue::Array(WireArray::Int(v.clone())), Origin::Fresh)
                .unwrap(),
            Self::Sh(v) => EvalValue::I32(i32::from(*v)),
            Self::By(v) => EvalValue::I32(i32::from(*v)),
        }
    }
}

/// One generated call.
struct Case {
    class: &'static str,
    name: &'static str,
    desc: &'static str,
    args: Vec<A>,
}

impl Case {
    fn line(&self) -> String {
        let mut s = format!("{}|{}|{}", self.class, self.name, self.desc);
        for a in &self.args {
            s.push('|');
            s.push_str(&a.wire());
        }
        s
    }
}

/// What the emulation says, in the harness's encoding: `Some(Ok(line))` for a fold,
/// `Some(Err(()))` for "the original throws", `None` for any other refusal.
fn ours(c: &Case) -> Option<Result<String, ()>> {
    let mut h = H {
        heap: Heap::new(),
        fuel: Fuel::new(10_000_000),
        opts: DeobfOptions {
            min_sdk: 26,
            ..DeobfOptions::default()
        },
    };
    let row = jdk::lookup(c.class, c.name, c.desc)
        .unwrap_or_else(|| panic!("no row {}.{}{}", c.class, c.name, c.desc));
    let mut args: Vec<EvalValue> = c.args.iter().map(|a| a.value(&mut h)).collect();
    let receiver = (c.name == "<init>").then(|| {
        let id = h
            .heap
            .alloc(dexrs_deobf::Obj::Uninit(Rc::from(c.class)))
            .unwrap();
        EvalValue::Ref(id)
    });
    if let Some(r) = &receiver {
        args.insert(0, r.clone());
    }
    match jdk::call(&mut h, row, &args) {
        Ok(None) => match receiver {
            Some(r) => {
                let w = h.heap.export(&r, c.class).expect("constructed object");
                Some(Ok(format!("R|{}", encode(&w))))
            }
            None => Some(Ok("V".to_owned())),
        },
        Ok(Some(v)) => {
            let ret = c.desc.rsplit(')').next().unwrap();
            let w = h.heap.export(&v, ret).expect("exportable result");
            Some(Ok(format!("R|{}", encode(&w))))
        }
        Err(r) if r.reason == Reason::Throws => Some(Err(())),
        Err(_) => None,
    }
}

/// The harness's encoding of a value.
fn encode(w: &WireValue) -> String {
    let hex = |u: &[u16]| {
        u.iter()
            .map(|c| format!("{c:x}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    match w {
        WireValue::Int(v) => format!("I:{v}"),
        WireValue::Long(v) => format!("J:{v}"),
        WireValue::Boolean(v) => format!("Z:{}", u8::from(*v)),
        WireValue::Char(v) => format!("C:{v}"),
        WireValue::Byte(v) => format!("B:{v}"),
        WireValue::Short(v) => format!("S:{v}"),
        WireValue::Float(v) => format!("F:{}", *v as i32),
        WireValue::Double(v) => format!("D:{}", *v as i64),
        WireValue::Null(_) => "N".to_owned(),
        WireValue::String(u) => format!("T:{}", hex(u)),
        WireValue::Array(WireArray::Char(u)) => format!("[C:{}", hex(u)),
        WireValue::Array(WireArray::Byte(b)) => format!(
            "[B:{}",
            b.iter().fold(String::new(), |mut s, x| {
                let _ = write!(s, "{:02x}", *x as u8);
                s
            })
        ),
        WireValue::Array(WireArray::Ref { items, .. }) => format!(
            "[S:{}",
            items.iter().fold(String::new(), |mut s, i| {
                if let WireValue::String(u) = i {
                    s.push_str(&hex(u));
                }
                s.push(';');
                s
            })
        ),
        WireValue::Object { ty, build } => {
            match (&**ty, build.first().map(|b| b.args.as_slice())) {
                ("Ljava/lang/Integer;", Some([WireValue::Int(v)])) => format!("BOX:I:{v}"),
                ("Ljava/lang/Long;", Some([WireValue::Long(v)])) => format!("BOX:J:{v}"),
                _ => format!("?{ty}"),
            }
        }
        other => format!("?{other:?}"),
    }
}

/// A deterministic generator.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
    fn text(&mut self, alphabet: &str, max: usize) -> String {
        let chars: Vec<char> = alphabet.chars().collect();
        let n = self.below(max + 1);
        (0..n).map(|_| *self.pick(&chars)).collect()
    }
    fn int(&mut self) -> i32 {
        match self.below(4) {
            0 => *self.pick(&[0, 1, -1, i32::MAX, i32::MIN, 7, -128, 255]),
            1 => (self.next() % 1000) as i32 - 500,
            _ => self.next() as i32,
        }
    }
    fn long(&mut self) -> i64 {
        match self.below(3) {
            0 => *self.pick(&[0, 1, -1, i64::MAX, i64::MIN, 1 << 52, (1 << 53) + 1]),
            _ => self.next() as i64,
        }
    }
    fn double(&mut self) -> f64 {
        match self.below(5) {
            0 => *self.pick(&[
                0.0,
                -0.0,
                0.5,
                -0.5,
                1.5,
                2.5,
                -2.5,
                0.499_999_999_999_999_94,
                f64::NAN,
                f64::INFINITY,
                f64::MIN_POSITIVE,
                4_503_599_627_370_497.0,
                1e300,
                -1e-320,
            ]),
            1 => (self.below(2000) as f64 - 1000.0) / 8.0,
            2 => f64::from(self.int()),
            _ => f64::from_bits(self.next()),
        }
    }
}

/// The generated cases.
fn cases() -> Vec<Case> {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let mut out = Vec::new();
    let mut add = |class, name, desc, args| {
        out.push(Case {
            class,
            name,
            desc,
            args,
        });
    };
    const INT: &str = "Ljava/lang/Integer;";
    const LONG: &str = "Ljava/lang/Long;";
    const STR: &str = "Ljava/lang/String;";
    const MATH: &str = "Ljava/lang/Math;";
    // Fixed edge pairs the generator would rarely draw: the overflowing division.
    for name in ["floorDiv", "floorMod"] {
        for (a, b) in [
            (i32::MIN, -1),
            (i32::MIN, 1),
            (i32::MAX, -1),
            (-1, i32::MIN),
        ] {
            add(MATH, name, "(II)I", vec![A::I(a), A::I(b)]);
        }
        for (a, b) in [
            (i64::MIN, -1),
            (i64::MIN, 1),
            (i64::MAX, -1),
            (-1, i64::MIN),
        ] {
            add(MATH, name, "(JJ)J", vec![A::J(a), A::J(b)]);
        }
    }
    add(MATH, "floorDiv", "(JI)J", vec![A::J(i64::MIN), A::I(-1)]);
    add(MATH, "floorMod", "(JI)I", vec![A::J(i64::MIN), A::I(-1)]);
    for (a, b) in [
        (i16::MIN, i16::MAX),
        (i16::MAX, i16::MIN),
        (0, 0),
        (5, 2),
        (-3, 4),
    ] {
        add(
            "Ljava/lang/Short;",
            "compare",
            "(SS)I",
            vec![A::Sh(a), A::Sh(b)],
        );
    }
    for (a, b) in [
        (i8::MIN, i8::MAX),
        (i8::MAX, i8::MIN),
        (-100, 27),
        (1, 1),
        (2, 3),
    ] {
        add(
            "Ljava/lang/Byte;",
            "compare",
            "(BB)I",
            vec![A::By(a), A::By(b)],
        );
    }
    for _ in 0..400 {
        let s = r.text("0123456789abcfzZ+- ", 11);
        let radix = *r.pick(&[2, 8, 10, 10, 16, 36, 1, 37]);
        add(
            INT,
            "parseInt",
            "(Ljava/lang/String;I)I",
            vec![A::s(&s), A::I(radix)],
        );
        let s = r.text("0123456789-+", 21);
        add(LONG, "parseLong", "(Ljava/lang/String;)J", vec![A::s(&s)]);
        let pre = *r.pick(&["", "-", "+", "+-"]);
        let base = *r.pick(&["0x", "0X", "#", "0", ""]);
        let digits = r.text("0123456789abcdefABCDEF-", 9);
        add(
            INT,
            "decode",
            "(Ljava/lang/String;)Ljava/lang/Integer;",
            vec![A::s(&format!("{pre}{base}{digits}"))],
        );
        let v = r.int();
        add(
            INT,
            "toString",
            "(II)Ljava/lang/String;",
            vec![A::I(v), A::I(*r.pick(&[2, 10, 16, 36, 99]))],
        );
        add(INT, "toHexString", "(I)Ljava/lang/String;", vec![A::I(v)]);
        add(
            INT,
            "toBinaryString",
            "(I)Ljava/lang/String;",
            vec![A::I(v)],
        );
        add(
            INT,
            "toUnsignedString",
            "(II)Ljava/lang/String;",
            vec![A::I(v), A::I(*r.pick(&[2, 10, 16]))],
        );
        add(INT, "reverse", "(I)I", vec![A::I(v)]);
        add(INT, "highestOneBit", "(I)I", vec![A::I(v)]);
        add(
            INT,
            "remainderUnsigned",
            "(II)I",
            vec![A::I(v), A::I(r.int())],
        );
        let lv = r.long();
        add(
            LONG,
            "toString",
            "(JI)Ljava/lang/String;",
            vec![A::J(lv), A::I(*r.pick(&[2, 10, 16, 36]))],
        );
        add(
            LONG,
            "toUnsignedString",
            "(J)Ljava/lang/String;",
            vec![A::J(lv)],
        );
        add(LONG, "rotateRight", "(JI)J", vec![A::J(lv), A::I(r.int())]);
        // Floating parsing by Java's grammar.
        let num = match r.below(4) {
            0 => format!(
                "{}{}{}{}{}{}{}",
                r.pick(&["", " ", "\t"]),
                r.pick(&["", "-", "+"]),
                r.text("0123456789", 18),
                r.pick(&["", ".", ".5", ".0001"]),
                r.pick(&["", "e3", "E-7", "e+308", "e400", "e-400", "e"]),
                r.pick(&["", "f", "d", "D", "x"]),
                r.pick(&["", " "])
            ),
            1 => format!(
                "{}0x{}{}p{}{}",
                r.pick(&["", "-"]),
                r.text("0123456789abcdef", 15),
                r.pick(&["", ".", ".8"]),
                r.pick(&["", "-", "+"]),
                r.text("0123456789", 4)
            ),
            2 => (*r.pick(&[
                "NaN",
                "-Infinity",
                "Infinity",
                "inf",
                "nan",
                "+NaN",
                "1_0",
                "",
                ".",
                "1e",
            ]))
            .to_owned(),
            _ => format!("{}", r.double()),
        };
        add(
            "Ljava/lang/Double;",
            "parseDouble",
            "(Ljava/lang/String;)D",
            vec![A::s(&num)],
        );
        add(
            "Ljava/lang/Float;",
            "parseFloat",
            "(Ljava/lang/String;)F",
            vec![A::s(&num)],
        );
        // Strings.
        let s = r.text("abcAiIxy,. -", 10);
        let t = r.text("abc,", 3);
        add(STR, "toUpperCase", "()Ljava/lang/String;", vec![A::s(&s)]);
        add(STR, "toLowerCase", "()Ljava/lang/String;", vec![A::s(&s)]);
        add(
            STR,
            "indexOf",
            "(Ljava/lang/String;I)I",
            vec![A::s(&s), A::s(&t), A::I(r.below(14) as i32 - 2)],
        );
        add(
            STR,
            "lastIndexOf",
            "(Ljava/lang/String;I)I",
            vec![A::s(&s), A::s(&t), A::I(r.below(14) as i32 - 2)],
        );
        add(
            STR,
            "indexOf",
            "(II)I",
            vec![
                A::s(&s),
                A::I(*r.pick(&[97, 44, 0x1F600, -1])),
                A::I(r.below(14) as i32 - 2),
            ],
        );
        add(
            STR,
            "substring",
            "(II)Ljava/lang/String;",
            vec![
                A::s(&s),
                A::I(r.below(12) as i32 - 1),
                A::I(r.below(12) as i32),
            ],
        );
        add(
            STR,
            "replace",
            "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Ljava/lang/String;",
            vec![A::s(&s), A::s(&t), A::s("<>")],
        );
        add(STR, "trim", "()Ljava/lang/String;", vec![A::s(&s)]);
        add(
            STR,
            "compareTo",
            "(Ljava/lang/String;)I",
            vec![A::s(&s), A::s(&t)],
        );
        add(STR, "hashCode", "()I", vec![A::s(&s)]);
        add(
            STR,
            "split",
            "(Ljava/lang/String;I)[Ljava/lang/String;",
            vec![
                A::s(&s),
                A::s(r.pick(&[",", " ", "\\.", "a", "i"])),
                A::I(r.below(5) as i32 - 2),
            ],
        );
        add(
            STR,
            "regionMatches",
            "(ILjava/lang/String;II)Z",
            vec![
                A::s(&s),
                A::I(r.below(6) as i32 - 1),
                A::s(&t),
                A::I(r.below(3) as i32),
                A::I(r.below(5) as i32 - 1),
            ],
        );
        // Charsets over well-formed and malformed input.
        let bytes: Vec<u8> = (0..r.below(8))
            .map(|_| {
                *r.pick(&[
                    0x41, 0x7f, 0x80, 0xc3, 0xa9, 0xe2, 0x82, 0xac, 0xfe, 0xff, 0x00, 0xd8,
                ])
            })
            .collect();
        let cs = *r.pick(&[
            "UTF-8",
            "ISO-8859-1",
            "US-ASCII",
            "UTF-16BE",
            "UTF-16LE",
            "UTF-16",
            "utf-8",
        ]);
        add(
            STR,
            "<init>",
            "([BLjava/lang/String;)V",
            vec![A::Bytes(bytes.clone()), A::s(cs)],
        );
        add(
            STR,
            "<init>",
            "([BI)V",
            vec![
                A::Bytes(bytes.clone()),
                A::I(*r.pick(&[0, 1, 0x7f, 0xff, 0x1234, -1])),
            ],
        );
        add(
            STR,
            "<init>",
            "([BIII)V",
            vec![
                A::Bytes(bytes),
                A::I(*r.pick(&[0, 1, 0xff, -1])),
                A::I(r.below(6) as i32 - 1),
                A::I(r.below(6) as i32 - 1),
            ],
        );
        let txt: Vec<u16> = (0..r.below(5))
            .map(|_| *r.pick(&[0x41, 0xe9, 0x20ac, 0xd83d, 0xde00, 0x7f]))
            .collect();
        add(
            STR,
            "getBytes",
            "(Ljava/lang/String;)[B",
            vec![A::T(txt), A::s(cs)],
        );
        // Math.
        let d = r.double();
        add(MATH, "round", "(D)J", vec![A::D(d.to_bits())]);
        add(MATH, "round", "(F)I", vec![A::F((d as f32).to_bits())]);
        add(MATH, "rint", "(D)D", vec![A::D(d.to_bits())]);
        add(MATH, "sqrt", "(D)D", vec![A::D(d.to_bits())]);
        add(MATH, "ulp", "(D)D", vec![A::D(d.to_bits())]);
        add(MATH, "getExponent", "(D)I", vec![A::D(d.to_bits())]);
        add(
            MATH,
            "scalb",
            "(DI)D",
            vec![A::D(d.to_bits()), A::I(r.below(2300) as i32 - 1150)],
        );
        let e = r.double();
        add(
            MATH,
            "IEEEremainder",
            "(DD)D",
            vec![A::D(d.to_bits()), A::D(e.to_bits())],
        );
        add(
            MATH,
            "nextAfter",
            "(DD)D",
            vec![A::D(d.to_bits()), A::D(e.to_bits())],
        );
        add(
            MATH,
            "copySign",
            "(DD)D",
            vec![A::D(d.to_bits()), A::D(e.to_bits())],
        );
        add(
            MATH,
            "fma",
            "(DDD)D",
            vec![
                A::D(d.to_bits()),
                A::D(e.to_bits()),
                A::D(r.double().to_bits()),
            ],
        );
        add(
            MATH,
            "pow",
            "(DD)D",
            vec![
                A::D(f64::from(r.below(40) as i32 - 20).to_bits()),
                A::D(f64::from(r.below(70) as i32 - 30).to_bits()),
            ],
        );
        add(
            MATH,
            "floorMod",
            "(II)I",
            vec![A::I(r.int()), A::I(r.int() % 50)],
        );
        add(
            MATH,
            "floorDiv",
            "(II)I",
            vec![A::I(r.int()), A::I(*r.pick(&[-1, 1, 7, -7]))],
        );
        add(
            "Ljava/lang/Short;",
            "compare",
            "(SS)I",
            vec![A::Sh(r.int() as i16), A::Sh(r.int() as i16)],
        );
        add(
            "Ljava/lang/Byte;",
            "compare",
            "(BB)I",
            vec![A::By(r.int() as i8), A::By(r.int() as i8)],
        );
        add(
            MATH,
            "floorDiv",
            "(JJ)J",
            vec![A::J(r.long()), A::J(r.long() % 50)],
        );
        add(
            MATH,
            "multiplyHigh",
            "(JJ)J",
            vec![A::J(r.long()), A::J(r.long())],
        );
        // Character and Arrays.
        let cp = *r.pick(&[0x41, 0x1F600, 0x10FFFF, 0x110000, -1, 0xD800]);
        add("Ljava/lang/Character;", "toChars", "(I)[C", vec![A::I(cp)]);
        add(
            "Ljava/lang/Character;",
            "forDigit",
            "(II)C",
            vec![
                A::I(r.below(40) as i32 - 2),
                A::I(*r.pick(&[2, 10, 16, 36, 37])),
            ],
        );
        add(
            "Ljava/lang/Character;",
            "isISOControl",
            "(I)Z",
            vec![A::I(r.below(0x200) as i32 - 2)],
        );
        add(
            "Ljava/lang/Character;",
            "toCodePoint",
            "(CC)I",
            vec![
                A::C(*r.pick(&[0xD83D, 0xDBFF, 0x41])),
                A::C(*r.pick(&[0xDE00, 0xDC00, 0x42])),
            ],
        );
        let ints: Vec<i32> = (0..r.below(6)).map(|_| r.int()).collect();
        add(
            "Ljava/util/Arrays;",
            "hashCode",
            "([I)I",
            vec![A::Ints(ints.clone())],
        );
        add(
            "Ljava/util/Arrays;",
            "toString",
            "([I)Ljava/lang/String;",
            vec![A::Ints(ints)],
        );
    }
    out
}

/// The harness compiled into a scratch directory.
fn harness() -> Option<PathBuf> {
    let javac = Command::new("javac").arg("-version").output();
    if javac.is_err() {
        eprintln!("jdk_diff: skipped, no javac on PATH");
        return None;
    }
    let tmp = std::env::var_os("TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let dir = tmp.join(format!("dexrs-deobf-jdk-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/jdk/Harness.java");
    let out = Command::new("javac")
        .arg("-d")
        .arg(&dir)
        .arg(&src)
        .output()
        .ok()?;
    assert!(
        out.status.success(),
        "javac: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(dir)
}

/// Runs the harness under a locale over `lines`.
fn jvm(dir: &Path, lang: &str, country: &str, lines: &str) -> Vec<String> {
    let mut child = Command::new("java")
        .arg("-Dfile.encoding=UTF-8")
        .arg("-Dsun.jnu.encoding=UTF-8")
        .arg(format!("-Duser.language={lang}"))
        .arg(format!("-Duser.country={country}"))
        .arg("-cp")
        .arg(dir)
        .arg("Harness")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("java");
    let mut stdin = child.stdin.take().unwrap();
    let text = lines.to_owned();
    let feeder = std::thread::spawn(move || stdin.write_all(text.as_bytes()));
    let out = child.wait_with_output().expect("java output");
    feeder.join().unwrap().unwrap();
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_emulation_agrees_with_the_jdk() {
    let Some(dir) = harness() else { return };
    let cases = cases();
    let lines: String = cases.iter().map(|c| c.line() + "\n").collect();
    let en = jvm(&dir, "en", "US", &lines);
    let tr = jvm(&dir, "tr", "TR", &lines);
    assert_eq!(en.len(), cases.len());
    assert_eq!(tr.len(), cases.len());
    let (mut folded, mut threw, mut skipped) = (0, 0, 0);
    let mut failures = Vec::new();
    for (i, c) in cases.iter().enumerate() {
        match ours(c) {
            None => skipped += 1,
            Some(Err(())) => {
                threw += 1;
                for (loc, got) in [("en", &en[i]), ("tr", &tr[i])] {
                    if !got.starts_with("X|") {
                        failures.push(format!(
                            "{} [{loc}]: we say it throws, the JVM gives {got}",
                            c.line()
                        ));
                    }
                }
            }
            Some(Ok(want)) => {
                folded += 1;
                for (loc, got) in [("en", &en[i]), ("tr", &tr[i])] {
                    if *got != want {
                        failures.push(format!(
                            "{} [{loc}]: we fold {want}, the JVM gives {got}",
                            c.line()
                        ));
                    }
                }
            }
        }
    }
    eprintln!(
        "jdk_diff: {} cases, {folded} folded, {threw} refused as throwing, {skipped} refused otherwise",
        cases.len()
    );
    assert!(
        failures.is_empty(),
        "{} differences:\n{}",
        failures.len(),
        failures[..failures.len().min(40)].join("\n")
    );
    assert!(folded > 4000, "{folded}");
}
