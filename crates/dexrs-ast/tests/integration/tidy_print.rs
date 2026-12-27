//! The printing forms of the tidy switch (`docs/DECOMPILE.md` §8.1, `PrintOptions::tidy`):
//! hex literals (every `byte` value; `int` and `long` operands of `&`, `|`, `^`, `~`, the
//! left operand of a shift and the right operand of `&=`, `|=`, `^=`, outside `-9 .. 9`) and
//! `this` qualifiers (a call on `this` unqualified unless a lexically enclosing class prints
//! a method of that name). With the switch off everything prints as before.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    reason = "tests assert on units they built themselves"
)]

use super::common;

use common::*;
use dexrs_ast::{Expr, ExprKind, JBinOp, JType, JUnOp, Literal, MemberAst, MethodKind, UnitAst};
use dexrs_ir::InvokeKind;
use dexrs_model::AccessFlags;

const CLS: &str = "Lcom/t/T;";

/// The printed form of `e` as the value of `return` in a static method of `com.t.T` with
/// parameters `int x` and `long j`, with the tidy switch set to `tidy`.
fn ret_text(tidy: bool, f: impl FnOnce(&mut World, Expr, Expr) -> Expr) -> String {
    let mut w = World::new();
    w.opts.tidy = tidy;
    let mut c = w.class(CLS, PUB);
    let m = w.m(CLS, "m", "(IJ)J");
    let mut mb = Mb::new(m, MethodKind::Static, STATIC, JType::LONG);
    let x = mb.param(&mut w, JType::INT, "x");
    let j = mb.param(&mut w, JType::LONG, "j");
    let e = f(&mut w, local(x, &JType::INT), local(j, &JType::LONG));
    mb.push(ret(e));
    c.members.push(mb.done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    };
    let t = w.print(&u).text;
    let line = t
        .lines()
        .find(|l| l.trim_start().starts_with("return "))
        .unwrap();
    line.trim()
        .strip_prefix("return ")
        .unwrap()
        .strip_suffix(';')
        .unwrap()
        .to_owned()
}

/// A case of the operand tests: the expression over `x` and `j`, then its tidy and plain
/// forms.
type Case = (Box<dyn Fn(Expr, Expr) -> Expr>, &'static str, &'static str);

fn long(v: i64) -> Expr {
    lit(Literal::Long(v), JType::LONG)
}

fn byte(v: i8) -> Expr {
    lit(Literal::Byte(v), JType::BYTE)
}

#[test]
fn bitwise_int_operands_print_in_hex_outside_minus_nine_to_nine() {
    let cases: Vec<Case> = vec![
        (
            Box::new(|x, _| bin(JBinOp::And, x, int(255), JType::INT)),
            "x & 0xFF",
            "x & 255",
        ),
        (
            Box::new(|x, _| bin(JBinOp::Xor, x, int(0x3580_49D7), JType::INT)),
            "x ^ 0x358049D7",
            "x ^ 897599959",
        ),
        // Negative values in the operand type's two's complement.
        (
            Box::new(|x, _| bin(JBinOp::Or, int(-256), x, JType::INT)),
            "0xFFFFFF00 | x",
            "-256 | x",
        ),
        // The minimum and maximum values, named otherwise.
        (
            Box::new(|x, _| bin(JBinOp::And, x, int(i32::MIN), JType::INT)),
            "x & 0x80000000",
            "x & Integer.MIN_VALUE",
        ),
        (
            Box::new(|x, _| bin(JBinOp::And, x, int(i32::MAX), JType::INT)),
            "x & 0x7FFFFFFF",
            "x & Integer.MAX_VALUE",
        ),
        // -9 .. 9 stay decimal.
        (
            Box::new(|x, _| bin(JBinOp::And, x, int(1), JType::INT)),
            "x & 1",
            "x & 1",
        ),
        (
            Box::new(|x, _| bin(JBinOp::Or, x, int(-1), JType::INT)),
            "x | -1",
            "x | -1",
        ),
        (
            Box::new(|x, _| bin(JBinOp::Or, x, int(9), JType::INT)),
            "x | 9",
            "x | 9",
        ),
        (
            Box::new(|x, _| bin(JBinOp::Or, x, int(10), JType::INT)),
            "x | 0xA",
            "x | 10",
        ),
        // `~` takes its operand in hex.
        (
            Box::new(|_, _| un(JUnOp::BitNot, int(0xFF00), JType::INT)),
            "~0xFF00",
            "~65280",
        ),
        // Arithmetic operands stay decimal.
        (
            Box::new(|x, _| bin(JBinOp::Add, x, int(255), JType::INT)),
            "x + 255",
            "x + 255",
        ),
        // The left operand of a shift is in hex, the distance stays decimal.
        (
            Box::new(|x, _| bin(JBinOp::Shl, int(255), x, JType::INT)),
            "0xFF << x",
            "255 << x",
        ),
        (
            Box::new(|x, _| bin(JBinOp::Ushr, x, int(24), JType::INT)),
            "x >>> 24",
            "x >>> 24",
        ),
    ];
    // Each is the operand of a cast to `long`, in parentheses when it is a binary operation.
    let wrap = |t: &str| {
        if t.contains(' ') {
            format!("(long) ({t})")
        } else {
            format!("(long) {t}")
        }
    };
    for (f, tidy, plain) in cases {
        let on = ret_text(true, |_, x, j| cast(JType::LONG, f(x, j)));
        assert_eq!(on, wrap(tidy));
        let off = ret_text(false, |_, x, j| cast(JType::LONG, f(x, j)));
        assert_eq!(off, wrap(plain));
    }
}

#[test]
fn bitwise_long_operands_print_in_hex_with_the_minimum_value() {
    for (v, tidy, plain) in [
        (0xFFFF_FFFF_i64, "0xFFFFFFFFL", "4294967295L"),
        (i64::MIN, "0x8000000000000000L", "Long.MIN_VALUE"),
        (i64::MAX, "0x7FFFFFFFFFFFFFFFL", "Long.MAX_VALUE"),
        (-256, "0xFFFFFFFFFFFFFF00L", "-256L"),
        (7, "7L", "7L"),
    ] {
        let on = ret_text(true, |_, _, j| bin(JBinOp::And, j, long(v), JType::LONG));
        assert_eq!(on, format!("j & {tidy}"));
        let off = ret_text(false, |_, _, j| bin(JBinOp::And, j, long(v), JType::LONG));
        assert_eq!(off, format!("j & {plain}"));
    }
    // A shift distance stays decimal, `long` or not.
    let on = ret_text(true, |_, _, j| bin(JBinOp::Shl, long(0xFF), j, JType::LONG));
    assert_eq!(on, "0xFFL << j");
}

#[test]
fn compound_bitwise_assignments_take_hex_and_shift_distances_do_not() {
    let text = |tidy: bool| {
        let mut w = World::new();
        w.opts.tidy = tidy;
        let mut c = w.class(CLS, PUB);
        let m = w.m(CLS, "m", "(I)V");
        let mut mb = Mb::new(m, MethodKind::Static, STATIC, JType::VOID);
        let x = mb.param(&mut w, JType::INT, "x");
        let xe = || local(x, &JType::INT);
        mb.push(expr(compound(xe(), JBinOp::And, int(0xFF))));
        mb.push(expr(compound(xe(), JBinOp::Or, int(-16))));
        mb.push(expr(compound(xe(), JBinOp::Shl, int(16))));
        mb.push(expr(compound(xe(), JBinOp::Add, int(255))));
        c.members.push(mb.done());
        let u = UnitAst {
            top: c.id,
            classes: vec![c],
            kotlin: None,
        };
        w.print(&u).text
    };
    let on = text(true);
    assert!(
        on.contains("x &= 0xFF;\n        x |= 0xFFFFFFF0;\n        x <<= 16;\n        x += 255;"),
        "{on}"
    );
    let off = text(false);
    assert!(
        off.contains("x &= 255;\n        x |= -16;\n        x <<= 16;\n        x += 255;"),
        "{off}"
    );
}

#[test]
fn byte_values_print_in_hex_minimum_and_maximum_included() {
    for (v, tidy, plain) in [
        (-12, "(byte) 0xF4", "(byte) -12"),
        (5, "(byte) 0x05", "(byte) 5"),
        (i8::MIN, "(byte) 0x80", "Byte.MIN_VALUE"),
        (i8::MAX, "(byte) 0x7F", "Byte.MAX_VALUE"),
        (0, "(byte) 0x00", "(byte) 0"),
    ] {
        let on = ret_text(true, |_, _, _| byte(v));
        assert_eq!(on, tidy);
        let off = ret_text(false, |_, _, _| byte(v));
        assert_eq!(off, plain);
    }
    // A cast to `byte` of an `int` in byte range prints the byte's digits; out of range it
    // stays as it was.
    assert_eq!(
        ret_text(true, |_, _, _| cast(JType::BYTE, int(-12))),
        "(byte) 0xF4"
    );
    assert_eq!(
        ret_text(true, |_, _, _| cast(JType::BYTE, int(1))),
        "(byte) 0x01"
    );
    assert_eq!(
        ret_text(true, |_, _, _| cast(JType::BYTE, int(300))),
        "(byte) 300"
    );
    assert_eq!(
        ret_text(false, |_, _, _| cast(JType::BYTE, int(1))),
        "(byte) 1"
    );
    // A negated byte keeps its cast in the operand's parentheses as before.
    assert_eq!(
        ret_text(true, |_, _, _| un(JUnOp::Neg, byte(i8::MIN), JType::INT)),
        "-(byte) 0x80"
    );
}

#[test]
fn byte_array_initialisers_drop_the_cast_of_non_negative_elements() {
    let text = |tidy: bool| {
        let mut w = World::new();
        w.opts.tidy = tidy;
        let mut c = w.class(CLS, PUB);
        let m = w.m(CLS, "m", "()[B");
        let bytes = JType::BYTE.array_of();
        let mut mb = Mb::new(m, MethodKind::Static, STATIC, bytes.clone());
        let a = mb.var(&mut w, bytes.clone(), None);
        let items = vec![byte(0x7F), byte(-12), byte(0), byte(i8::MIN), int(5)];
        mb.push(decl(
            a,
            Some(Expr::synth(
                ExprKind::ArrayLit(items.clone()),
                bytes.clone(),
            )),
        ));
        mb.push(ret(Expr::synth(
            ExprKind::NewArray {
                ty: bytes.clone(),
                dims: vec![],
                init: Some(items),
            },
            bytes,
        )));
        c.members.push(mb.done());
        let u = UnitAst {
            top: c.id,
            classes: vec![c],
            kotlin: None,
        };
        w.print(&u).text
    };
    let on = text(true);
    assert!(
        on.contains("byte[] arr = {0x7F, (byte) 0xF4, 0x00, (byte) 0x80, 0x05};"),
        "{on}"
    );
    assert!(
        on.contains("return new byte[]{0x7F, (byte) 0xF4, 0x00, (byte) 0x80, 0x05};"),
        "{on}"
    );
    let off = text(false);
    assert!(
        off.contains("byte[] arr = {Byte.MAX_VALUE, (byte) -12, (byte) 0, Byte.MIN_VALUE, 5};"),
        "{off}"
    );
}

/// A unit `com.t.T extends com.t.Base` with a member class `T.In extends com.t.Base2`; `T`
/// declares `outerOnly()` and `shared()`, `In.go()` calls `shared()`, `inherited()` and
/// `outerOnly()`-free names on `this`, with the methods declared by the superclasses.
fn this_calls(tidy: bool) -> String {
    let mut w = World::new();
    w.opts.tidy = tidy;
    let inner = "Lcom/t/T$In;";
    w.nest(inner, CLS, "In");
    let this_t = w.j(CLS);
    let inner_t = w.j(inner);
    let mut c = w.class(CLS, PUB);
    c.superclass = Some(w.j("Lcom/t/Base;"));
    let mut ic = w.class(inner, AccessFlags::NONE);
    ic.superclass = Some(w.j("Lcom/t/Base2;"));
    // T declares shared() and calls an inherited method on this.
    let shared = w.m(CLS, "shared", "()V");
    c.members
        .push(Mb::new(shared, MethodKind::Instance, PUB, JType::VOID).done());
    let run = w.m(CLS, "run", "()V");
    let mut mb = Mb::new(run, MethodKind::Instance, PUB, JType::VOID);
    let inherited = w.call(
        InvokeKind::Virtual,
        Some(this(&this_t)),
        "Lcom/t/Base;",
        "inherited",
        "()V",
        vec![],
    );
    mb.push(expr(inherited));
    let generic = Expr::synth(
        ExprKind::Call {
            recv: Some(Box::new(this(&this_t))),
            target: dexrs_ir::InvokeTarget::Method(w.m("Lcom/t/Base;", "typed", "()V")),
            kind: InvokeKind::Virtual,
            type_args: vec![w.j("Ljava/lang/String;")],
            args: vec![],
        },
        JType::VOID,
    );
    mb.push(expr(generic));
    let yields = w.call(
        InvokeKind::Virtual,
        Some(this(&this_t)),
        "Lcom/t/Base;",
        "yield",
        "()V",
        vec![],
    );
    mb.push(expr(yields));
    c.members.push(mb.done());
    // In.go(): shared() is a method of In's superclass, but T prints one too.
    let go = w.m(inner, "go", "()V");
    let mut mb = Mb::new(go, MethodKind::Instance, AccessFlags::NONE, JType::VOID);
    let s2 = w.call(
        InvokeKind::Virtual,
        Some(this(&inner_t)),
        "Lcom/t/Base2;",
        "shared",
        "()V",
        vec![],
    );
    let other = w.call(
        InvokeKind::Virtual,
        Some(this(&inner_t)),
        "Lcom/t/Base2;",
        "other",
        "()V",
        vec![],
    );
    mb.push(expr(s2));
    mb.push(expr(other));
    ic.members.push(mb.done());
    c.members.push(MemberAst::Class(ic.id));
    let u = UnitAst {
        top: c.id,
        classes: vec![c, ic],
        kotlin: None,
    };
    w.print(&u).text
}

#[test]
fn calls_on_this_print_unqualified_unless_an_enclosing_class_has_the_name() {
    let on = this_calls(true);
    // An inherited method of the top-level class: unqualified.
    assert!(on.contains("        inherited();\n"), "{on}");
    // Explicit type arguments and `yield` need the qualifier.
    assert!(on.contains("this.<String>typed();"), "{on}");
    assert!(on.contains("this.yield();"), "{on}");
    // In the member class, `shared()` alone would find `T.shared()` if `In` did not
    // inherit one: the qualifier stays; `other()` is free.
    assert!(on.contains("this.shared();"), "{on}");
    assert!(on.contains("            other();\n"), "{on}");
    let off = this_calls(false);
    assert!(off.contains("this.inherited();"), "{off}");
    assert!(off.contains("this.other();"), "{off}");
}

#[test]
fn a_method_the_name_environment_records_for_an_enclosing_class_keeps_the_qualifier() {
    let mut w = World::new();
    w.opts.tidy = true;
    let inner = "Lcom/t/T$In;";
    w.nest(inner, CLS, "In");
    let t_ty = w.t(CLS);
    let base = w.t("Lcom/t/Base;");
    w.env.add_supertypes(t_ty, &[base]);
    // The outer class inherits `other()` from `Base`, which only the environment knows.
    w.env.add_method_name(base, "other");
    let inner_t = w.j(inner);
    let mut c = w.class(CLS, PUB);
    let mut ic = w.class(inner, AccessFlags::NONE);
    let go = w.m(inner, "go", "()V");
    let mut mb = Mb::new(go, MethodKind::Instance, AccessFlags::NONE, JType::VOID);
    let other = w.call(
        InvokeKind::Virtual,
        Some(this(&inner_t)),
        "Lcom/t/Base2;",
        "other",
        "()V",
        vec![],
    );
    mb.push(expr(other));
    ic.members.push(mb.done());
    c.members.push(MemberAst::Class(ic.id));
    let u = UnitAst {
        top: c.id,
        classes: vec![c, ic],
        kotlin: None,
    };
    let t = w.print(&u).text;
    assert!(t.contains("this.other();"), "{t}");
}

#[test]
fn a_call_on_this_two_classes_deep_looks_past_the_middle_class() {
    // `T { shared() }`, `T.In { mid() }`, `T.In.Deep.go()` calls `shared()`, `mid()` and
    // `free()` on `this`, all declared by Deep's superclass: the walk out from Deep passes
    // In and reaches T.
    let mut w = World::new();
    w.opts.tidy = true;
    let inner = "Lcom/t/T$In;";
    let deep = "Lcom/t/T$In$Deep;";
    w.nest(inner, CLS, "In");
    w.nest(deep, inner, "Deep");
    let deep_t = w.j(deep);
    let mut c = w.class(CLS, PUB);
    let mut ic = w.class(inner, AccessFlags::NONE);
    let mut dc = w.class(deep, AccessFlags::NONE);
    dc.superclass = Some(w.j("Lcom/t/Base2;"));
    let shared = w.m(CLS, "shared", "()V");
    c.members
        .push(Mb::new(shared, MethodKind::Instance, PUB, JType::VOID).done());
    let mid = w.m(inner, "mid", "()V");
    ic.members
        .push(Mb::new(mid, MethodKind::Instance, PUB, JType::VOID).done());
    let go = w.m(deep, "go", "()V");
    let mut mb = Mb::new(go, MethodKind::Instance, AccessFlags::NONE, JType::VOID);
    for name in ["shared", "mid", "free"] {
        let call = w.call(
            InvokeKind::Virtual,
            Some(this(&deep_t)),
            "Lcom/t/Base2;",
            name,
            "()V",
            vec![],
        );
        mb.push(expr(call));
    }
    dc.members.push(mb.done());
    ic.members.push(MemberAst::Class(dc.id));
    c.members.push(MemberAst::Class(ic.id));
    let u = UnitAst {
        top: c.id,
        classes: vec![c, ic, dc],
        kotlin: None,
    };
    let t = w.print(&u).text;
    assert!(t.contains("this.shared();"), "{t}");
    assert!(t.contains("this.mid();"), "{t}");
    assert!(t.contains("                free();\n"), "{t}");
}

/// A unit `T { shared() }` with a member class `T.In extends com.t.Base2` whose `go()` calls
/// `shared()` (declared by `Base2`) on `this`; `In` prints `shared(int)` when `own` is set,
/// and the name environment records `shared` as a member of `In` when `member` is set.
fn shadowed_call(own: bool, member: bool) -> String {
    let mut w = World::new();
    w.opts.tidy = true;
    let inner = "Lcom/t/T$In;";
    w.nest(inner, CLS, "In");
    let inner_ty = w.t(inner);
    if member {
        w.env.add_method_member(inner_ty, "shared");
    }
    let inner_t = w.j(inner);
    let mut c = w.class(CLS, PUB);
    let mut ic = w.class(inner, AccessFlags::NONE);
    ic.superclass = Some(w.j("Lcom/t/Base2;"));
    let shared = w.m(CLS, "shared", "()V");
    c.members
        .push(Mb::new(shared, MethodKind::Instance, PUB, JType::VOID).done());
    if own {
        let overload = w.m(inner, "shared", "(I)V");
        ic.members
            .push(Mb::new(overload, MethodKind::Instance, PUB, JType::VOID).done());
    }
    let go = w.m(inner, "go", "()V");
    let mut mb = Mb::new(go, MethodKind::Instance, AccessFlags::NONE, JType::VOID);
    let call = w.call(
        InvokeKind::Virtual,
        Some(this(&inner_t)),
        "Lcom/t/Base2;",
        "shared",
        "()V",
        vec![],
    );
    mb.push(expr(call));
    ic.members.push(mb.done());
    c.members.push(MemberAst::Class(ic.id));
    let u = UnitAst {
        top: c.id,
        classes: vec![c, ic],
        kotlin: None,
    };
    w.print(&u).text
}

#[test]
fn a_call_on_this_prints_unqualified_where_its_own_class_prints_the_name() {
    // `In` declares `shared(int)`: `shared()` alone searches `In` (JLS §15.12.1), as
    // `this.shared()` does, whatever `T` declares.
    let t = shadowed_call(true, false);
    assert!(t.contains("            shared();\n"), "{t}");
    assert!(!t.contains("this.shared();"), "{t}");
}

#[test]
fn a_call_on_this_prints_unqualified_where_the_environment_records_a_member() {
    // `In` inherits `shared()` from `Base2`, which the environment records as its member.
    let t = shadowed_call(false, true);
    assert!(t.contains("            shared();\n"), "{t}");
    assert!(!t.contains("this.shared();"), "{t}");
    // Without the record, `T.shared()` could be chosen: the qualifier stays.
    let t = shadowed_call(false, false);
    assert!(t.contains("this.shared();"), "{t}");
}
