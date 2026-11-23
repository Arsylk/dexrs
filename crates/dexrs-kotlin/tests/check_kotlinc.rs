//! Ground-truth kotlinc 2.4.21 tests via `dexrs_testkit::ktcheck`: for every typing,
//! nullability, smart-cast, expression, legalise and §5.6 binding rule (`docs/KOTLIN.md`
//! §3.3, §4.13, §5.3, §5.6; `verify-exact.md` B1), compiles a positive and a negative Kotlin
//! text with `ktcheck` and verifies both accept/reject and exact JVM bindings with `javap`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::too_many_lines,
    reason = "integration tests assert directly on compiler and javap output"
)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use dexrs_ast::{
    Body, ClassAst, ConcatMode, Expr, ExprKind, FacadeDecl, FacadeKind, GroupId, JBinOp, JParam,
    JType, JvmDefaultMode, KClassKind, KLocal, KModifiers, KNull, KParam, KType, KotlinClassDecl,
    KotlinFunDecl, KotlinUnit, Literal, LocalDecl, LocalId, LocalRole, MemberAst, MethodAst,
    MethodKind, PrintContext, PrintOptions, PropRef, Stmt, UnitAst, print_kotlin,
};
use dexrs_container::Artifact;
use dexrs_idioms::{Plan, PlanParts, Scope, UnitFacts, UnitId, run_legalise_with};
use dexrs_ir::{Fuel, InvokeTarget, MethodIr};
use dexrs_kotlin::{check_kotlin, legalise};
use dexrs_model::{AccessFlags, InvokeKind, MethodId, Prim, Program, Role};
use dexrs_testkit::{JsonValue, Ktcheck, ktcheck_or_skip};
use dexrs_types::UnitSignatures;

struct ScratchDir(PathBuf);

impl ScratchDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("dexrs-k1check-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn compile_j_java(tool: &Ktcheck, out: &Path) {
    let j_java = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/check/J.java");
    std::fs::create_dir_all(out).expect("create java out dir");
    let status = Command::new(&tool.jdk().javac)
        .arg("--release")
        .arg("17")
        .arg("-d")
        .arg(out)
        .arg(&j_java)
        .status()
        .expect("run javac on J.java");
    assert!(status.success(), "javac failed on {}", j_java.display());
}

fn stdlib_jar(tool: &Ktcheck) -> PathBuf {
    let jar = tool.kotlin().home.join("lib").join("kotlin-stdlib.jar");
    assert!(
        jar.is_file(),
        "missing kotlin-stdlib.jar at {}",
        jar.display()
    );
    jar
}

fn kt_compile(tool: &Ktcheck, sources: &[PathBuf], classpath: &[PathBuf], out: &Path) -> JsonValue {
    std::fs::create_dir_all(out).expect("create kt out dir");
    let to_paths = |ps: &[PathBuf]| {
        JsonValue::Array(
            ps.iter()
                .map(|p| JsonValue::str(&p.display().to_string()))
                .collect(),
        )
    };
    let input = JsonValue::object([
        ("sources", to_paths(sources)),
        ("classpath", to_paths(classpath)),
        ("flags", JsonValue::strs(["-nowarn"])),
        ("output", JsonValue::str(&out.display().to_string())),
    ]);
    tool.run("compile", &input).expect("ktcheck compile")
}

fn javap_code(tool: &Ktcheck, classpath: &Path, class_name: &str) -> String {
    let javap = tool.jdk().javac.with_file_name("javap");
    let out = Command::new(&javap)
        .arg("-c")
        .arg("-p")
        .arg("-cp")
        .arg(classpath)
        .arg(class_name)
        .output()
        .expect("run javap");
    assert!(
        out.status.success(),
        "javap failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Positive cases for every rule of `check_kotlin` and Kotlin legalise: every declaration must
/// compile cleanly with zero errors under kotlinc 2.4.21.
const POSITIVE_CASES: &str = r#"
import test.J

class MutableHolder {
    var p: String? = null
}

// 1. Primitive conversions & literal adaptation
fun posWidenCast(i: Int): Long = i.toLong()
fun posLitLong(): Long = 5
fun posLitByte(): Byte = 42
fun posLitShort(): Short = -32768
fun posArgLong(i: Int) = J.takeLong(i.toLong())

// 2. Char rules
fun posCharAddInt(c: Char): Char = c + 1
fun posCharSubChar(a: Char, b: Char): Int = a - b
fun posCharCode(c: Char): Int = c.code
fun posCharCmp(a: Char, b: Char): Boolean = a < b
fun posCharCmpInt(c: Char, i: Int): Boolean = c.code < i
fun posCharNeg(c: Char): Int = -c.code

// 3. Bitwise & shifts
fun posBitInt(a: Int, b: Int): Int = (a and b) or (a xor b)
fun posBitLong(a: Long, b: Long): Long = (a and b) or (a xor b)
fun posBitBool(a: Boolean, b: Boolean): Boolean = (a and b) or (a xor b)
fun posInv(a: Int): Int = a.inv()
fun posByteAnd(a: Byte, b: Byte): Int = a.toInt() and b.toInt()
fun posByteShl(b: Byte, n: Int): Int = b.toInt() shl n
fun posLongShiftInt(a: Long, n: Long): Long = a shl n.toInt()

// 4. Equality & identity
fun posEqInt(a: Int, b: Int): Boolean = a == b
fun posEqPromoted(a: Long, b: Int): Boolean = a == b.toLong()
fun posEqDoubleQ(a: Double?, b: Double?): Boolean = a == b
fun posEqDoubleBang(a: Double?, b: Double): Boolean = a!! == b
fun posIdOpen(a: J.OpenA, b: J.OpenB): Boolean = a === b

// 5. Nullability & platform types
fun posNonNull(s: String): Int = s.length
fun posSafeCall(s: String?): Int? = s?.length
fun posNotNullBang(s: String?): Int = s!!.length
fun posElvis(s: String?): String = s ?: ""
fun posPlatformInferred(): String {
    val s = J.str()
    return s
}
fun posPlatformDeref(): Int {
    val s: String? = J.str()
    return s!!.length
}
fun posCastNonNull(o: Any): Int = (o as String?)!!.length

// 6. Smart casts & stability (§4.13)
fun posSmartNull(s: String?): Int = if (s != null) s.length else 0
fun posSmartIs(o: Any): Int = if (o is String) o.length else 0
fun posSmartEarlyReturn(s: String?): Int {
    if (s == null) return 0
    return s.length
}
fun posSmartElvisReturn(s: String?): Int {
    s ?: return 0
    return s.length
}
fun posSmartBang(s: String?): Int {
    s!!
    return s.length
}
fun posSmartWhen(o: Any?): Int = when (o) {
    is String -> o.length
    null -> -1
    else -> o.hashCode()
}

// 7. if / when / try expressions & arrays
fun posIfLong(c: Boolean): Long = if (c) 1L else 2L
fun posIfLitLong(c: Boolean): Long = if (c) 1 else 2
fun posWhenExpr(x: Int): String = when (x) {
    1 -> "a"
    else -> "b"
}
fun posTryExpr(): Int = try { 1 } catch (e: Exception) { 2 }
fun posArraySame(a: Array<String>): Array<String> = a
fun posArrayIdx(a: IntArray, l: Long): Int = a[l.toInt()]
fun posRange(x: Int): Boolean = x in 1..10

// 8. Compound assignments & hoisted/run assignments
fun posByteAddExpanded(b0: Byte): Byte {
    var b = b0
    b = (b + 1).toByte()
    return b
}
fun posIntLongExpanded(i0: Int): Int {
    var i = i0
    i = (i + 1L).toInt()
    return i
}
fun posHoistedAssign(x0: Int): Int {
    var x = x0
    x = 3
    return x + 1
}
fun posLoopHoist(n0: J.Node?): Int {
    var n = n0
    var count = 0
    while (true) {
        n = n?.nextNode()
        if (n == null) break
        count++
    }
    return count
}
fun posShortCircuitRun(p: J.Node?): Boolean {
    var q: J.Node? = null
    return p != null && run { q = p.nextNode(); q != null }
}

// 9. §5.6 binding conditions (B1)
fun posSamDisambig(): Any? = J.submit(J.SamCall { 42 })
fun posSamBareSingle() = J.submitRunOnly { }
fun posJavaGetterExplicit(j: J): Int = j.getX()
fun posJavaPropUnshadowed(j: J): Int = j.url
fun posMappedBuiltins(
    l: MutableList<Int>,
    s: String,
    cs: CharSequence,
    n: Number,
    t: Throwable,
    o: Any
): Int {
    l.removeAt(0)
    return s.length + l.size + cs.get(0).code + n.toInt() + (t.message?.length ?: 0) + o.javaClass.hashCode()
}
fun posClassLitPrim(): Class<*> = java.lang.Integer.TYPE
fun posClassLitBox(): Class<*> = Int::class.javaObjectType
fun posHexNegInt(): Int = -0x100
fun posHexPosInt(): Int = 0x7FFFFFFF
fun posOverloadBox(i: Int) = J.h(i as Int?)
fun posOverloadLong(i: Int) = J.g(i.toLong())
fun posOverloadNull() = J.pick(null as String?)
"#;

/// Negative cases: each `(name, source)` MUST be rejected by kotlinc 2.4.21 with at least one
/// `ERROR` diagnostic on that file.
const NEGATIVE_CASES: &[(&str, &str)] = &[
    // 1. Primitive widening
    ("neg_widen_ret", "fun negWidenRet(i: Int): Long = i"),
    ("neg_widen_double", "fun negWidenDouble(i: Int): Double = i"),
    (
        "neg_widen_arg",
        "import test.J\nfun negWidenArg(i: Int) = J.takeLong(i)",
    ),
    ("neg_byte_lit_overflow", "fun negByteOverflow(): Byte = 200"),
    // 2. Char is not a number
    ("neg_char_ret_int", "fun negCharRetInt(c: Char): Int = c"),
    ("neg_char_mul", "fun negCharMul(c: Char) = c * 2"),
    ("neg_char_neg", "fun negCharNeg(c: Char) = -c"),
    (
        "neg_char_add_char",
        "fun negCharAddChar(a: Char, b: Char) = a + b",
    ),
    (
        "neg_char_cmp_int",
        "fun negCharCmpInt(c: Char, i: Int) = c < i",
    ),
    (
        "neg_char_add_long",
        "fun negCharAddLong(c: Char, l: Long) = c + l",
    ),
    // 3. Bitwise & shifts
    ("neg_byte_and", "fun negByteAnd(a: Byte, b: Byte) = a and b"),
    ("neg_byte_shl", "fun negByteShl(b: Byte) = b shl 1"),
    ("neg_byte_inv", "fun negByteInv(b: Byte) = b.inv()"),
    (
        "neg_long_shift_dist",
        "fun negLongShiftDist(a: Int, n: Long) = a shl n",
    ),
    ("neg_mix_and", "fun negMixAnd(a: Int, b: Long) = a and b"),
    // 4. Equality & identity
    (
        "neg_eq_long_int",
        "fun negEqLongInt(a: Long, b: Int) = a == b",
    ),
    ("neg_eq_long_lit", "fun negEqLongLit(a: Long) = a == 1"),
    (
        "neg_eq_char_int",
        "fun negEqCharInt(c: Char, i: Int) = c == i",
    ),
    (
        "neg_eq_float_double",
        "fun negEqFloatDouble(f: Float, d: Double) = f == d",
    ),
    (
        "neg_eq_byte_int",
        "fun negEqByteInt(b: Byte, i: Int) = b == i",
    ),
    (
        "neg_id_str_int",
        "fun negIdStrInt(s: String, i: Int) = s === i",
    ),
    // 5. Nullability & platform printed nullable
    (
        "neg_deref_nullable",
        "fun negDerefNullable(s: String?) = s.length",
    ),
    (
        "neg_ret_nullable",
        "fun negRetNullable(s: String?): String = s",
    ),
    (
        "neg_cond_nullable",
        "fun negCondNullable(b: Boolean?) { if (b) {} }",
    ),
    (
        "neg_throw_nullable",
        "fun negThrowNullable(t: Throwable?) { throw t }",
    ),
    (
        "neg_arr_nullable",
        "fun negArrNullable(a: Array<String>?) = a[0]",
    ),
    ("neg_op_nullable", "fun negOpNullable(a: Int?) = a + 1"),
    (
        "neg_platform_needs_type",
        "import test.J\nfun negPlatformNeedsType(): String { val s: String? = J.str(); return s }",
    ),
    // 6. Smart-cast stability (§4.13)
    (
        "neg_smart_mutated",
        "fun negSmartMutated(s0: String?): Int { var s = s0; if (s != null) { s = null; return s.length }; return 0 }",
    ),
    (
        "neg_smart_lambda",
        "fun negSmartLambda(s0: String?): Int { var s = s0; val r = { s = null }; if (s != null) { r(); return s.length }; return 0 }",
    ),
    (
        "neg_smart_mutable_prop",
        "class H { var p: String? = null }\nfun negSmartMutableProp(h: H): Int = if (h.p != null) h.p.length else 0",
    ),
    // 7. if-join, array invariance, array index
    (
        "neg_if_join_int_long",
        "fun negIfJoin(c: Boolean, i: Int, l: Long): Long = if (c) i else l",
    ),
    (
        "neg_arr_invariance",
        "fun negArrInv(a: Array<String>): Array<Any> = a",
    ),
    (
        "neg_arr_long_idx",
        "fun negArrLongIdx(a: IntArray, l: Long) = a[l]",
    ),
    // 8. Compound assignment & assignment as value
    (
        "neg_byte_plus_eq",
        "fun negBytePlusEq(b0: Byte) { var b = b0; b += 1 }",
    ),
    (
        "neg_int_long_plus_eq",
        "fun negIntLongPlusEq(i0: Int) { var i = i0; i += 1L }",
    ),
    (
        "neg_assign_as_value",
        "fun negAssignAsVal(x0: Int): Int { var x = x0; return (x = 3) }",
    ),
    // 9. §5.6 binding negatives (B1)
    (
        "neg_hex_overflow_int",
        "fun negHexOverflow(): Int = 0xFFFFFF00",
    ),
    (
        "neg_overload_null",
        "import test.J\nfun negOverloadNull() = J.pick(null)",
    ),
    (
        "neg_builtin_len_call",
        "fun negLenCall(s: String) = s.length()",
    ),
    (
        "neg_builtin_char_at",
        "fun negCharAt(cs: CharSequence) = cs.charAt(0)",
    ),
    (
        "neg_builtin_get_msg",
        "fun negGetMsg(t: Throwable) = t.getMessage()",
    ),
    (
        "neg_builtin_int_val",
        "fun negIntVal(n: Number) = n.intValue()",
    ),
    (
        "neg_builtin_get_class",
        "fun negGetClass(o: Any) = o.getClass()",
    ),
    ("neg_str_rhs_add", "fun negStrRhsAdd(): String = 1 + \"a\""),
];

/// Binding verification file (`verify-exact.md` B1 + M1 + `NOTES.md`): compiles both the
/// naive (wrong-binding) and legalised (right-binding) forms so `javap -c` confirms the exact
/// JVM member/constant each form binds to!
const BINDING_CHECK_SRC: &str = r"
import test.J

// B1 #1: SAM overload — bare lambda vs SAM constructor
fun bindSamBare() = J.submit { }
fun bindSamCtor(): Any? = J.submit(J.SamCall { 42 })

// B1 #2: Java field vs getter
fun bindFieldWins(j: J): Int = j.x
fun bindGetterCall(j: J): Int = j.getX()
fun bindUnshadowedProp(j: J): Int = j.url

// B1 #3: List.remove(Object) vs List.removeAt(int)
fun bindListRemoveObj(l: MutableList<Int>) = l.remove(0)
fun bindListRemoveAt(l: MutableList<Int>) = l.removeAt(0)

// B1 #4: Class literals
fun bindPrimClass(): Class<*> = java.lang.Integer.TYPE
fun bindBoxClass(): Class<*> = Int::class.javaObjectType
fun bindWrongBoxClass(): Class<*> = Int::class.java

// B1 #5: Hex literal types
fun bindNegHexInt(): Int = -0x100
fun bindPosHexLong() = 0xFFFFFF00

// M1 (§3.3): Double? == Double? (IEEE) vs Any? == Any? (equals)
fun bindDoubleQEq(a: Double?, b: Double?): Boolean = a == b
fun bindAnyQEq(a: Double?, b: Double?): Boolean = (a as Any?) == b

// Overload disambiguation: h(int) vs h(Integer), g(long) vs g(Object)
fun bindHInt(i: Int) = J.h(i)
fun bindHBox(i: Int) = J.h(i as Int?)
fun bindGObj(i: Int) = J.g(i)
fun bindGLong(i: Int) = J.g(i.toLong())
";

#[test]
fn kotlinc_accepts_positives_and_rejects_every_negative() {
    let Some(tool) = ktcheck_or_skip("kotlinc_accepts_positives_and_rejects_every_negative") else {
        return;
    };
    let scratch = ScratchDir::new("posneg");
    let j_classes = scratch.path().join("jclasses");
    compile_j_java(tool, &j_classes);
    let cp = vec![stdlib_jar(tool), j_classes];

    // 1. Batch-compile all positives -> must succeed cleanly.
    let pos_file = scratch.path().join("Positive.kt");
    std::fs::write(&pos_file, POSITIVE_CASES).expect("write Positive.kt");
    let pos_out = scratch.path().join("pos_out");
    let pos_res = kt_compile(tool, &[pos_file], &cp, &pos_out);
    assert_eq!(
        pos_res.get("success").and_then(JsonValue::as_bool),
        Some(true),
        "positive cases failed to compile: {}",
        pos_res.to_pretty()
    );
    assert_eq!(pos_res.get("errors").and_then(JsonValue::as_i64), Some(0));

    // 2. Batch-compile all negatives -> every single file must produce at least one ERROR.
    let neg_dir = scratch.path().join("neg_src");
    std::fs::create_dir_all(&neg_dir).expect("create neg_src");
    let mut neg_files = Vec::with_capacity(NEGATIVE_CASES.len());
    for (name, body) in NEGATIVE_CASES {
        let p = neg_dir.join(format!("{name}.kt"));
        std::fs::write(&p, body).expect("write negative file");
        neg_files.push(p);
    }
    let neg_out = scratch.path().join("neg_out");
    let neg_res = kt_compile(tool, &neg_files, &cp, &neg_out);
    assert_eq!(
        neg_res.get("success").and_then(JsonValue::as_bool),
        Some(false),
        "expected negative batch to fail"
    );

    let mut errored_files: BTreeSet<String> = BTreeSet::new();
    if let Some(diags) = neg_res.get("diagnostics") {
        for d in diags.items() {
            let sev = d
                .get("severity")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            if sev == "ERROR" {
                if let Some(src) = d.get("source").and_then(JsonValue::as_string) {
                    if let Some(fname) = Path::new(&src).file_name().and_then(|n| n.to_str()) {
                        errored_files.insert(fname.to_owned());
                    }
                }
            }
        }
    }
    let missing: Vec<&str> = NEGATIVE_CASES
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !errored_files.contains(&format!("{name}.kt")))
        .collect();
    assert!(
        missing.is_empty(),
        "kotlinc did NOT report an error for negative cases: {missing:?}\ndiagnostics:\n{}",
        neg_res.to_pretty()
    );
}

#[test]
fn kotlinc_b1_and_overload_bytecode_bindings() {
    let Some(tool) = ktcheck_or_skip("kotlinc_b1_and_overload_bytecode_bindings") else {
        return;
    };
    let scratch = ScratchDir::new("bindings");
    let j_classes = scratch.path().join("jclasses");
    compile_j_java(tool, &j_classes);
    let cp = vec![stdlib_jar(tool), j_classes.clone()];

    let bind_file = scratch.path().join("Bindings.kt");
    std::fs::write(&bind_file, BINDING_CHECK_SRC).expect("write Bindings.kt");
    let bind_out = scratch.path().join("bind_out");
    let res = kt_compile(tool, &[bind_file], &cp, &bind_out);
    assert_eq!(
        res.get("success").and_then(JsonValue::as_bool),
        Some(true),
        "Bindings.kt failed to compile: {}",
        res.to_pretty()
    );

    let dump = javap_code(tool, &bind_out, "BindingsKt");

    // Helper: slice the bytecode of one method from javap -c output.
    let method_body = |sig: &str| -> &str {
        let start = dump
            .find(sig)
            .unwrap_or_else(|| panic!("method {sig} not found in javap:\n{dump}"));
        let rest = &dump[start..];
        let end = rest[sig.len()..]
            .find("\n\n  public static")
            .map_or(rest.len(), |i| sig.len() + i);
        &rest[..end]
    };

    // B1 #1: SAM overloads
    assert!(
        method_body("bindSamBare()").contains("test/J.submit:(Ltest/J$SamRun;)V"),
        "bare lambda should bind to SamRun"
    );
    assert!(
        method_body("bindSamCtor()").contains("test/J.submit:(Ltest/J$SamCall;)Ljava/lang/Object;"),
        "SAM constructor should bind to SamCall"
    );

    // B1 #2: Java field vs getter
    assert!(
        method_body("bindFieldWins(test.J)").contains("getfield"),
        "j.x should bind to getfield J.x"
    );
    assert!(
        method_body("bindGetterCall(test.J)").contains("invokevirtual")
            && method_body("bindGetterCall(test.J)").contains("test/J.getX:()I"),
        "j.getX() should bind to invokevirtual J.getX"
    );
    assert!(
        method_body("bindUnshadowedProp(test.J)").contains("test/J.getURL:()I"),
        "j.url should bind to J.getURL"
    );

    // B1 #3: List.remove vs removeAt
    assert!(
        method_body("bindListRemoveObj(").contains("java/util/List.remove:(Ljava/lang/Object;)Z"),
        "l.remove(0) should bind to remove(Object)"
    );
    assert!(
        method_body("bindListRemoveAt(").contains("java/util/List.remove:(I)Ljava/lang/Object;"),
        "l.removeAt(0) should bind to remove(int)"
    );

    // B1 #4: Class literals
    assert!(
        method_body("bindPrimClass()").contains("java/lang/Integer.TYPE:Ljava/lang/Class;"),
        "java.lang.Integer.TYPE should getstatic Integer.TYPE"
    );
    assert!(
        method_body("bindBoxClass()").contains("class java/lang/Integer"),
        "Int::class.javaObjectType should ldc Integer.class"
    );
    assert!(
        method_body("bindWrongBoxClass()").contains("java/lang/Integer.TYPE:Ljava/lang/Class;"),
        "Int::class.java binds to Integer.TYPE (primitive class!)"
    );

    // B1 #5: Hex literals
    assert!(
        method_body("bindNegHexInt()").contains("sipush        -256"),
        "-0x100 should compile as Int -256"
    );
    assert!(
        method_body("bindPosHexLong()").contains("4294967040l"),
        "0xFFFFFF00 compiles as Long 4294967040L"
    );

    // M1 (§3.3): Double? == Double? uses IEEE areEqual(Double, Double), Any? uses (Object, Object)
    assert!(
        method_body("bindDoubleQEq(")
            .contains("Intrinsics.areEqual:(Ljava/lang/Double;Ljava/lang/Double;)Z"),
        "Double? == Double? should use IEEE areEqual(Double, Double)"
    );
    assert!(
        method_body("bindAnyQEq(")
            .contains("Intrinsics.areEqual:(Ljava/lang/Object;Ljava/lang/Object;)Z"),
        "(a as Any?) == b should use areEqual(Object, Object)"
    );

    // Overload disambiguation: h(int) vs h(Integer), g(long) vs g(Object)
    assert!(method_body("bindHInt(int)").contains("test/J.h:(I)V"));
    assert!(method_body("bindHBox(int)").contains("test/J.h:(Ljava/lang/Integer;)V"));
    assert!(method_body("bindGObj(int)").contains("test/J.g:(Ljava/lang/Object;)V"));
    assert!(method_body("bindGLong(int)").contains("test/J.g:(J)V"));
}

fn no_lift(_: MethodId) -> Option<MethodIr> {
    None
}

fn rt_param(ty: JType, kty: KType, name: &str, idx: u32) -> (LocalDecl, JParam, KParam) {
    let mut d = LocalDecl::var(ty);
    d.role = LocalRole::Param;
    let jp = JParam {
        local: LocalId(idx),
        annotations: vec![],
    };
    let kp = KParam {
        local: LocalId(idx),
        name: name.into(),
        ty: kty,
        default: None,
        vararg: false,
    };
    (d, jp, kp)
}

fn rt_fun(
    id: MethodId,
    name: &str,
    params: Vec<(JType, KType, &str)>,
    extra_locals: Vec<LocalDecl>,
    ret_j: JType,
    ret_k: KType,
    stmts: Vec<Stmt>,
) -> MethodAst {
    let mut locals = Vec::new();
    let mut jparams = Vec::new();
    let mut kparams = Vec::new();
    for (i, (jt, kt, pname)) in params.into_iter().enumerate() {
        let (d, jp, kp) = rt_param(jt, kt, pname, i as u32);
        locals.push(d);
        jparams.push(jp);
        kparams.push(kp);
    }
    locals.extend(extra_locals);
    let mut m = MethodAst::new(id, MethodKind::Static, AccessFlags(9), ret_j);
    m.params = jparams;
    m.body = Body { stmts, locals };
    m.kotlin = Some(Box::new(KotlinFunDecl {
        name: name.into(),
        modifiers: KModifiers::PUBLIC_FINAL,
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: kparams,
        ret: ret_k,
    }));
    m
}

/// Full end-to-end round-trip test: builds ASTs for every bug-prone legalise/checker/printer
/// interaction, runs `legalise`, asserts `check_kotlin == Ok(())`, prints with `print_kotlin`,
/// compiles the printed Kotlin source with kotlinc 2.4.21 (`ktcheck`), and verifies JVM
/// bytecode with `javap -c`.
#[test]
fn roundtrip_legalise_check_print_and_kotlinc() {
    let Some(tool) = ktcheck_or_skip("roundtrip_legalise_check_print_and_kotlinc") else {
        return;
    };
    let j_dex = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/check/j.dex");
    let artifact = Artifact::open(&j_dex).expect("open j.dex");
    let entries = artifact.dex_entries().expect("dex entries");
    let mut program = Program::new();
    for e in &entries {
        let dex = e.open().expect("open dex");
        program
            .add_dex(&e.to_string(), dex, Role::Primary)
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();

    let s = program.symbols();
    let ty_of = |d: &str| s.lookup_type(d).unwrap_or_else(|| panic!("missing {d}"));
    let cls_of = |d: &str| JType::class(ty_of(d));
    let method_of = |full: &str| -> MethodId {
        let (c, rest) = full.split_once("->").unwrap();
        let (name, desc) = rest.split_once('(').unwrap();
        let want = format!("({desc}");
        let ct = ty_of(c);
        s.method_ids()
            .find(|&id| {
                let Some(sym) = s.get_method(id) else {
                    return false;
                };
                if sym.class != ct || s.get_string(sym.name) != Some(name) {
                    return false;
                }
                let Some(pr) = s.get_proto(sym.proto) else {
                    return false;
                };
                let mut got = String::from("(");
                for &p in &pr.params {
                    got.push_str(s.type_desc(p));
                }
                got.push(')');
                got.push_str(s.type_desc(pr.ret));
                got == want
            })
            .unwrap_or_else(|| panic!("missing method {full}"))
    };
    let field_of = |c: &str, name: &str| {
        let ct = ty_of(c);
        s.field_ids()
            .find(|&id| {
                s.get_field(id)
                    .is_some_and(|f| f.class == ct && s.get_string(f.name) == Some(name))
            })
            .unwrap_or_else(|| panic!("missing field {c}->{name}"))
    };

    let mut sig_b = UnitSignatures::builder(&program);
    for c in program.classes() {
        sig_b.add_class(c.ty);
    }
    for m in s.method_ids() {
        sig_b.add_method(m);
    }
    for f in s.field_ids() {
        sig_b.add_field(f);
    }
    let sigs = sig_b.finish();
    let plan = Plan::new(&program, PlanParts::default()).expect("plan");
    let facts = UnitFacts {
        program: &program,
        plan: &plan,
        sigs: &sigs,
        methods: &[],
        lift_other: &no_lift,
        unit: UnitId(0),
    };

    let open_a_ty = ty_of("Ltest/J$OpenA;");
    let open_a_cid = program.class_id(open_a_ty).expect("OpenA class id");
    let j_cls = cls_of("Ltest/J;");
    let obj_ty = cls_of("Ljava/lang/Object;");
    let str_ty = cls_of("Ljava/lang/String;");
    let int_box = cls_of("Ljava/lang/Integer;");
    let double_box = cls_of("Ljava/lang/Double;");
    let int_arr = JType::array_of(JType::INT);

    let distinct_ids: Vec<MethodId> = vec![
        method_of("Ltest/J;->h(I)V"),
        method_of("Ltest/J;->g(J)V"),
        method_of("Ltest/J;->pick(Ljava/lang/String;)V"),
        method_of("Ltest/J;->il(I)V"),
        method_of("Ltest/J;->bi(I)V"),
        method_of("Ltest/J;->privOverload(Ljava/lang/String;)V"),
        method_of("Ltest/J;->submit(Ltest/J$SamRun;)V"),
        method_of("Ltest/J;->submitRunOnly(Ltest/J$SamRun;)V"),
        method_of("Ltest/J;->takeLong(J)V"),
        method_of("Ltest/J;->takeString(Ljava/lang/String;)V"),
        method_of("Ltest/J;->takeInt(I)V"),
        method_of("Ltest/J;->takeChar(C)V"),
        method_of("Ltest/J;->takeByte(B)V"),
        method_of("Ltest/J;->takeShort(S)V"),
        method_of("Ltest/J;->takeOpenA(Ltest/J$OpenA;)V"),
        method_of("Ltest/J;->takeOpenB(Ltest/J$OpenB;)V"),
    ];
    let int_val_of = method_of("Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;");
    let int_value = method_of("Ljava/lang/Integer;->intValue()I");
    let get_class = method_of("Ljava/lang/Object;->getClass()Ljava/lang/Class;");
    let boxed_int = method_of("Ltest/J;->boxedInt()Ljava/lang/Integer;");
    let str_len = method_of("Ljava/lang/String;->length()I");
    let get_j = method_of("Ltest/J;->getJ()Ltest/J;");
    let compute = method_of("Ltest/J;->compute()I");
    let take_int = method_of("Ltest/J;->takeInt(I)V");
    let get_x = method_of("Ltest/J;->getX()I");
    let il_int = method_of("Ltest/J;->il(I)V");
    let bi_int = method_of("Ltest/J;->bi(I)V");
    let f_field = field_of("Ltest/J;", "f");

    let le = |id: u32, ty: JType| Expr::synth(ExprKind::Local(LocalId(id)), ty);
    let li = |v: i32| Expr::synth(ExprKind::Lit(Literal::Int(v)), JType::INT);
    let ll = |v: i64| Expr::synth(ExprKind::Lit(Literal::Long(v)), JType::LONG);
    let ld = |v: f64| Expr::synth(ExprKind::Lit(Literal::Double(v.to_bits())), JType::DOUBLE);
    let bin = |op, l: Expr, r: Expr, ty| {
        Expr::synth(
            ExprKind::Binary {
                op,
                l: Box::new(l),
                r: Box::new(r),
            },
            ty,
        )
    };
    let assign = |target: Expr, op, value: Expr| {
        let ty = target.ty.clone();
        Expr::synth(
            ExprKind::Assign {
                target: Box::new(target),
                op,
                value: Box::new(value),
            },
            ty,
        )
    };
    let scall = |m, args, ty| {
        Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(m),
                kind: InvokeKind::Static,
                type_args: vec![],
                args,
            },
            ty,
        )
    };
    let vcall = |recv: Expr, m, args, ty| {
        Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(recv)),
                target: InvokeTarget::Method(m),
                kind: InvokeKind::Virtual,
                type_args: vec![],
                args,
            },
            ty,
        )
    };

    let methods = vec![
        // 1. `long j = 5; return j;` -> must print `var j: Long = 5; return j`
        rt_fun(
            distinct_ids[0],
            "rtLongLit",
            vec![],
            vec![LocalDecl::var(JType::LONG)],
            JType::LONG,
            KType::not_null(JType::LONG),
            vec![
                Stmt::Declare {
                    local: LocalId(0),
                    init: Some(li(5)),
                },
                Stmt::Return(Some(le(0, JType::LONG))),
            ],
        ),
        // 2. `int f(char c) { return c + 1; }` -> `return c.code + 1` (32-bit, no i2c!)
        rt_fun(
            distinct_ids[1],
            "rtCharAddInt",
            vec![(JType::CHAR, KType::not_null(JType::CHAR), "c")],
            vec![],
            JType::INT,
            KType::not_null(JType::INT),
            vec![Stmt::Return(Some(bin(
                JBinOp::Add,
                le(0, JType::CHAR),
                li(1),
                JType::INT,
            )))],
        ),
        // 3. `boolean f(char c, long l) { return (c + l) < 0L; }` -> no `.toInt()` truncation!
        rt_fun(
            distinct_ids[2],
            "rtCharPlusLongCmp",
            vec![
                (JType::CHAR, KType::not_null(JType::CHAR), "c"),
                (JType::LONG, KType::not_null(JType::LONG), "l"),
            ],
            vec![],
            JType::BOOLEAN,
            KType::not_null(JType::BOOLEAN),
            vec![Stmt::Return(Some(bin(
                JBinOp::Lt,
                bin(
                    JBinOp::Add,
                    le(0, JType::CHAR),
                    le(1, JType::LONG),
                    JType::LONG,
                ),
                ll(0),
                JType::BOOLEAN,
            )))],
        ),
        // 4. `long f(char c, long l) { return (c + l) * 2; }` -> no `.toInt()` truncation!
        rt_fun(
            distinct_ids[3],
            "rtCharPlusLongMul",
            vec![
                (JType::CHAR, KType::not_null(JType::CHAR), "c"),
                (JType::LONG, KType::not_null(JType::LONG), "l"),
            ],
            vec![],
            JType::LONG,
            KType::not_null(JType::LONG),
            vec![Stmt::Return(Some(bin(
                JBinOp::Mul,
                bin(
                    JBinOp::Add,
                    le(0, JType::CHAR),
                    le(1, JType::LONG),
                    JType::LONG,
                ),
                li(2),
                JType::LONG,
            )))],
        ),
        // 5. `boolean f(Double? d) { return d == 1.0; }` -> `d!! == 1.0` (not `===`!)
        rt_fun(
            distinct_ids[4],
            "rtDoubleBoxEq",
            vec![(double_box.clone(), KType::nullable(JType::DOUBLE), "d")],
            vec![],
            JType::BOOLEAN,
            KType::not_null(JType::BOOLEAN),
            vec![Stmt::Return(Some(bin(
                JBinOp::Eq,
                le(0, double_box.clone()),
                ld(1.0),
                JType::BOOLEAN,
            )))],
        ),
        // 6. `int f(Object? obj) { return ((obj!!) as String).length; }`
        rt_fun(
            distinct_ids[5],
            "rtNotNullCast",
            vec![(obj_ty.clone(), KType::nullable(obj_ty.clone()), "obj")],
            vec![],
            JType::INT,
            KType::not_null(JType::INT),
            vec![Stmt::Return(Some(vcall(
                Expr::synth(
                    ExprKind::Cast {
                        ty: str_ty.clone(),
                        e: Box::new(Expr::synth(
                            ExprKind::NotNull(Box::new(le(0, obj_ty.clone()))),
                            obj_ty.clone(),
                        )),
                    },
                    str_ty.clone(),
                ),
                str_len,
                vec![],
                JType::INT,
            )))],
        ),
        // 7. `Object f(byte b) { return Integer.valueOf(b); }` -> boxes as Integer!
        rt_fun(
            distinct_ids[6],
            "rtBoxByteInObj",
            vec![(JType::BYTE, KType::not_null(JType::BYTE), "b")],
            vec![],
            obj_ty.clone(),
            KType::not_null(obj_ty.clone()),
            vec![Stmt::Return(Some(scall(
                int_val_of,
                vec![le(0, JType::BYTE)],
                int_box.clone(),
            )))],
        ),
        // 8. `Object f(int x) { return Integer.valueOf(x).getClass(); }` -> keeps valueOf!
        rt_fun(
            distinct_ids[7],
            "rtBoxGetClass",
            vec![(JType::INT, KType::not_null(JType::INT), "x")],
            vec![],
            obj_ty.clone(),
            KType::not_null(obj_ty.clone()),
            vec![Stmt::Return(Some(vcall(
                scall(int_val_of, vec![le(0, JType::INT)], int_box.clone()),
                get_class,
                vec![],
                cls_of("Ljava/lang/Class;"),
            )))],
        ),
        // 9. `Object f() { return J.boxedInt().intValue(); }` -> keeps intValue() NPE!
        rt_fun(
            distinct_ids[8],
            "rtUnboxInObj",
            vec![],
            vec![],
            obj_ty.clone(),
            KType::not_null(obj_ty.clone()),
            vec![Stmt::Return(Some(vcall(
                scall(boxed_int, vec![], int_box.clone()),
                int_value,
                vec![],
                JType::INT,
            )))],
        ),
        // 10. `boolean f() { return J.boxedInt().intValue() == 1; }` -> keeps intValue() NPE!
        rt_fun(
            distinct_ids[9],
            "rtUnboxInEq",
            vec![],
            vec![],
            JType::BOOLEAN,
            KType::not_null(JType::BOOLEAN),
            vec![Stmt::Return(Some(bin(
                JBinOp::Eq,
                vcall(
                    scall(boxed_int, vec![], int_box.clone()),
                    int_value,
                    vec![],
                    JType::INT,
                ),
                li(1),
                JType::BOOLEAN,
            )))],
        ),
        // 11. `void f(int[] a, int i) { a[i] = (i = 2); }`
        rt_fun(
            distinct_ids[10],
            "rtHoistArrAlias",
            vec![(int_arr.clone(), KType::not_null(int_arr.clone()), "a")],
            vec![LocalDecl::var(JType::INT)],
            JType::VOID,
            KType::not_null(JType::VOID),
            vec![
                Stmt::Declare {
                    local: LocalId(1),
                    init: Some(li(0)),
                },
                Stmt::Expr(assign(
                    Expr::synth(
                        ExprKind::ArrayIndex {
                            arr: Box::new(le(0, int_arr.clone())),
                            idx: Box::new(le(1, JType::INT)),
                        },
                        JType::INT,
                    ),
                    None,
                    assign(le(1, JType::INT), None, li(2)),
                )),
            ],
        ),
        // 12. `void f() { J.takeInt(J.getJ().f = J.compute()); }`
        rt_fun(
            distinct_ids[11],
            "rtHoistEvalOrder",
            vec![],
            vec![],
            JType::VOID,
            KType::not_null(JType::VOID),
            vec![Stmt::Expr(scall(
                take_int,
                vec![assign(
                    Expr::synth(
                        ExprKind::Field {
                            obj: Some(Box::new(scall(get_j, vec![], j_cls.clone()))),
                            field: f_field,
                        },
                        JType::INT,
                    ),
                    None,
                    scall(compute, vec![], JType::INT),
                )],
                JType::VOID,
            ))],
        ),
        // 13. `long f(int i) { long l = 0L; return (l = i); }`
        rt_fun(
            distinct_ids[12],
            "rtHoistThenConv",
            vec![(JType::INT, KType::not_null(JType::INT), "i")],
            vec![LocalDecl::var(JType::LONG)],
            JType::LONG,
            KType::not_null(JType::LONG),
            vec![
                Stmt::Declare {
                    local: LocalId(1),
                    init: Some(ll(0)),
                },
                Stmt::Return(Some(assign(le(1, JType::LONG), None, le(0, JType::INT)))),
            ],
        ),
        // 14. `void f() { for (byte b = 0; b < 10; b += 1) {} }`
        rt_fun(
            distinct_ids[13],
            "rtForByteUpdate",
            vec![],
            vec![LocalDecl::var(JType::BYTE)],
            JType::VOID,
            KType::not_null(JType::VOID),
            vec![Stmt::For {
                label: None,
                init: vec![Stmt::Declare {
                    local: LocalId(0),
                    init: Some(li(0)),
                }],
                cond: Some(bin(JBinOp::Lt, le(0, JType::BYTE), li(10), JType::BOOLEAN)),
                update: vec![assign(le(0, JType::BYTE), Some(JBinOp::Add), li(1))],
                body: vec![],
            }],
        ),
        // 15. `Int? f(J? j) { return j?.x; }` (JavaGetter shadowed on J, called from OpenA)
        rt_fun(
            distinct_ids[14],
            "rtSafeJavaProp",
            vec![(j_cls.clone(), KType::nullable(j_cls.clone()), "j")],
            vec![],
            int_box.clone(),
            KType::nullable(JType::INT),
            vec![Stmt::Return(Some(Expr::synth(
                ExprKind::SafeCall {
                    recv: Box::new(le(0, j_cls.clone())),
                    call: Box::new(Expr::synth(
                        ExprKind::PropertyRead {
                            recv: None,
                            prop: PropRef::JavaGetter {
                                get: get_x,
                                set: None,
                            },
                        },
                        JType::INT,
                    )),
                },
                int_box.clone(),
            )))],
        ),
        // 16. `void f() { J.il(1); J.bi(1); }`
        rt_fun(
            distinct_ids[15],
            "rtLitOverload",
            vec![],
            vec![],
            JType::VOID,
            KType::not_null(JType::VOID),
            vec![
                Stmt::Expr(scall(il_int, vec![li(1)], JType::VOID)),
                Stmt::Expr(scall(bi_int, vec![li(1)], JType::VOID)),
            ],
        ),
    ];

    let mut cls = ClassAst::new(open_a_cid, open_a_ty, AccessFlags(1));
    cls.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Class)));
    for m in methods {
        cls.members.push(MemberAst::Method(m));
    }
    let mut unit = UnitAst {
        top: open_a_cid,
        classes: vec![cls],
        kotlin: Some(KotlinUnit {
            group: GroupId(0),
            facade: Some(FacadeDecl {
                class: open_a_cid,
                kind: FacadeKind::File,
                jvm_name: Some("RoundTripKt".into()),
            }),
            module: "test".into(),
            jvm_default: JvmDefaultMode::Enable,
            concat: ConcatMode::Inline,
        }),
    };

    // 1. Legalise the unit.
    let mut fuel = Fuel::unlimited();
    let _ = run_legalise_with(&mut unit, &facts, legalise(), &mut fuel);

    // 2. Assert `check_kotlin` accepts EVERY legalised method!
    for member in &unit.classes[0].members {
        if let MemberAst::Method(m) = member {
            if let Some(kf) = m.kotlin.as_deref() {
                let scope = Scope::new(&facts, open_a_ty)
                    .with_unit(&unit)
                    .with_method(m.id, m.kind.is_static())
                    .with_return(&m.ret);
                let res = check_kotlin(&m.body, &scope);
                assert_eq!(
                    res,
                    Ok(()),
                    "check_kotlin rejected legalised {}: {res:?}",
                    kf.name
                );
            }
        }
    }

    // 3. Print Kotlin text with `dexrs_ast::print_kotlin`.
    let opts = PrintOptions::default();
    let pctx = PrintContext {
        symbols: program.symbols(),
        aliases: plan.aliases(),
        env: plan.env(),
        options: &opts,
    };
    let printed = print_kotlin(&unit, &pctx);
    let source = printed.file_text();

    // 4. Compile printed Kotlin text with kotlinc 2.4.21 (`ktcheck`).
    let scratch = ScratchDir::new("roundtrip");
    let j_classes = scratch.path().join("jclasses");
    compile_j_java(tool, &j_classes);
    let cp = vec![stdlib_jar(tool), j_classes];

    let rt_file = scratch.path().join("RoundTrip.kt");
    std::fs::write(&rt_file, &source).expect("write RoundTrip.kt");
    let rt_out = scratch.path().join("rt_out");
    let res = kt_compile(tool, &[rt_file], &cp, &rt_out);
    assert_eq!(
        res.get("success").and_then(JsonValue::as_bool),
        Some(true),
        "printed Kotlin failed kotlinc:\n--- SOURCE ---\n{source}\n--- DIAGNOSTICS ---\n{}",
        res.to_pretty()
    );
    assert_eq!(res.get("errors").and_then(JsonValue::as_i64), Some(0));

    // 5. Inspect `javap -c` bytecode for binding- and truncation-sensitive cases!
    let dump = javap_code(tool, &rt_out, "test.RoundTripKt");
    let method_body = |sig: &str| -> &str {
        let start = dump
            .find(sig)
            .unwrap_or_else(|| panic!("method {sig} not found in javap:\n{dump}"));
        let rest = &dump[start..];
        let end = rest[sig.len()..]
            .find("\n\n  public static")
            .map_or(rest.len(), |i| sig.len() + i);
        &rest[..end]
    };

    // Char + 1 -> 32-bit `iadd`, NO `i2c` truncation!
    let char_add = method_body("g(char)");
    assert!(
        char_add.contains("iadd") && !char_add.contains("i2c"),
        "rtCharAddInt must not truncate to 16-bit char:\n{char_add}"
    );
    // (char + long) < 0L -> 64-bit `ladd` + `lcmp`, NO `l2i` truncation!
    let cpl_cmp = method_body("pick(char, long)");
    assert!(
        cpl_cmp.contains("ladd") && !cpl_cmp.contains("l2i"),
        "rtCharPlusLongCmp must not truncate Long to Int:\n{cpl_cmp}"
    );
    // (char + long) * 2 -> 64-bit `ladd` + `lmul`, NO `l2i` truncation!
    let cpl_mul = method_body("il(char, long)");
    assert!(
        cpl_mul.contains("ladd") && !cpl_mul.contains("l2i"),
        "rtCharPlusLongMul must not truncate Long to Int:\n{cpl_mul}"
    );
    // `Object f(byte b) { return Integer.valueOf(b); }` -> boxes as Integer, NOT Byte!
    let box_byte = method_body("submit(byte)");
    assert!(
        box_byte.contains("java/lang/Integer.valueOf:(I)Ljava/lang/Integer;")
            && !box_byte.contains("java/lang/Byte.valueOf"),
        "rtBoxByteInObj must box as java.lang.Integer:\n{box_byte}"
    );
    // `Integer.valueOf(x).getClass()` -> calls Integer.valueOf + getClass, NOT Integer.TYPE!
    let box_cls = method_body("submitRunOnly(int)");
    assert!(
        box_cls.contains("java/lang/Integer.valueOf:(I)Ljava/lang/Integer;")
            && !box_cls.contains("java/lang/Integer.TYPE"),
        "rtBoxGetClass must preserve Integer.valueOf(x).javaClass:\n{box_cls}"
    );
    // `J.boxedInt().intValue()` in Object and in `== 1` -> calls `Integer.intValue:()I`!
    assert!(
        method_body("takeLong()").contains("java/lang/Integer.intValue:()I"),
        "rtUnboxInObj must preserve intValue() unboxing NPE"
    );
    assert!(
        method_body("takeString()").contains("java/lang/Integer.intValue:()I"),
        "rtUnboxInEq must preserve intValue() unboxing NPE"
    );
    // `J.takeInt(J.getJ().f = J.compute())` -> `J.getJ()` runs BEFORE `J.compute()`!
    let eval_bc = method_body("takeChar()");
    let pos_get_j = eval_bc.find("test/J.getJ:()Ltest/J;").expect("getJ");
    let pos_compute = eval_bc.find("test/J.compute:()I").expect("compute");
    assert!(
        pos_get_j < pos_compute,
        "J.getJ() must run before J.compute():\n{eval_bc}"
    );
    // `J.il(1)` / `J.bi(1)` -> bind to `(I)V`!
    let lit_ov = method_body("takeOpenB()");
    assert!(
        lit_ov.contains("test/J.il:(I)V") && lit_ov.contains("test/J.bi:(I)V"),
        "rtLitOverload must bind to il(int) and bi(int):\n{lit_ov}"
    );
    // `SafeCall(JavaGetter)` on `J` inside `OpenA` -> binds to `J.getX:()I`, not `getfield`!
    assert!(
        method_body("takeOpenA(test.J)").contains("test/J.getX:()I"),
        "rtSafeJavaProp must call J.getX()"
    );
    let _ = (
        Prim::Int,
        KLocal {
            ty: KType::not_null(JType::INT),
            null: KNull::NotNull,
            explicit_type: false,
        },
    );
}
