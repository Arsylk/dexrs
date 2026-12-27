//! `check_types` on hand-built bodies over the ids of a real fixture and the
//! platform-matched class set: assignment, argument and return compatibility (positive and
//! negative), the operand rules, and the tolerance for what the rules cannot decide.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::too_many_lines,
    clippy::print_stderr,
    reason = "tests assert on inputs they built themselves"
)]

use super::common;

use std::time::{Duration, Instant};

use common::{
    World, arg, assign, bin, boolean, call, cast, cond, field, int, local, long, new_obj, null,
    string_lit, un, with_program, with_program_at,
};
use dexrs_ast::{
    Body, Case, ClassAst, Expr, ExprKind, FieldAst, JBinOp, JType, JTypeArg, JTypeParam,
    JTypeVarOwner, JUnOp, LambdaBody, LocalDecl, LocalId, MemberAst, MethodAst, MethodKind, Stmt,
    UnitAst,
};
use dexrs_idioms::{
    Scope, TypeErrorKind, UnitIndex, check_expr, check_types, check_types_with_fuel, java_type,
};
use dexrs_ir::Fuel;
use dexrs_model::{AccessFlags, ClassId, FieldId, InvokeKind, MethodId};

const G: &str = "Lfx/java/generics/Generics;";
const BOX: &str = "Lfx/java/generics/Generics$Box;";

/// Local indices of the table below.
mod l {
    pub const BYTE: u32 = 0;
    pub const SHORT: u32 = 1;
    pub const CHAR: u32 = 2;
    pub const INT: u32 = 3;
    pub const LONG: u32 = 4;
    pub const DOUBLE: u32 = 5;
    pub const BOOLEAN: u32 = 6;
    pub const INTEGER: u32 = 7;
    pub const LONG_BOX: u32 = 8;
    pub const BYTE_BOX: u32 = 9;
    pub const BOOLEAN_BOX: u32 = 10;
    pub const STRING: u32 = 11;
    pub const OBJECT: u32 = 12;
    pub const NUMBER: u32 = 13;
    pub const LIST_STRING: u32 = 14;
    pub const ARRAY_LIST_STRING: u32 = 15;
    pub const RAW_ARRAY_LIST: u32 = 16;
    pub const LIST_INTEGER: u32 = 17;
    pub const LIST_NUMBER: u32 = 18;
    pub const LIST_EXT_NUMBER: u32 = 19;
    pub const LIST_SUPER_INTEGER: u32 = 20;
    pub const INTS: u32 = 21;
    pub const STRINGS: u32 = 22;
    pub const RAW_LIST: u32 = 23;
    pub const COMPARABLE: u32 = 24;
    pub const RUNTIME: u32 = 25;
    /// The local each test declares or assigns: its type set per test.
    pub const TARGET: u32 = 26;
}

fn table(w: &World<'_>, target: JType) -> Vec<LocalDecl> {
    let s = w.string();
    let integer = w.class("Ljava/lang/Integer;");
    let number = w.class("Ljava/lang/Number;");
    let list = |a: JTypeArg| w.generic("Ljava/util/List;", vec![a]);
    common::locals(&[
        JType::BYTE,
        JType::SHORT,
        JType::CHAR,
        JType::INT,
        JType::LONG,
        JType::DOUBLE,
        JType::BOOLEAN,
        integer.clone(),
        w.class("Ljava/lang/Long;"),
        w.class("Ljava/lang/Byte;"),
        w.class("Ljava/lang/Boolean;"),
        s.clone(),
        w.object(),
        number.clone(),
        list(arg(s.clone())),
        w.generic("Ljava/util/ArrayList;", vec![arg(s.clone())]),
        w.class("Ljava/util/ArrayList;"),
        list(arg(integer.clone())),
        list(arg(number.clone())),
        list(JTypeArg::Extends(number)),
        list(JTypeArg::Super(integer)),
        JType::INT.array_of(),
        s.array_of(),
        w.class("Ljava/util/List;"),
        w.class("Ljava/lang/Comparable;"),
        w.class("Ljava/lang/RuntimeException;"),
        target,
    ])
}

/// Checks `stmts` with the table (`TARGET` of type `target`) in a static method of
/// Generics returning `ret`; the error kind, if any.
fn run(w: &World<'_>, target: JType, ret: &JType, stmts: Vec<Stmt>) -> Option<TypeErrorKind> {
    let facts = w.facts();
    let body = Body {
        stmts,
        locals: table(w, target),
    };
    let scope = Scope::new(&facts, w.ty(G))
        .with_method(w.method(&format!("{G}->size(Ljava/util/List;)I")), true)
        .with_return(ret);
    check_types(&body, &scope).err().map(|e| e.kind)
}

/// `TARGET = <value>` declared with an initialiser.
fn declare(
    w: &World<'_>,
    target: JType,
    value: impl FnOnce(&[LocalDecl]) -> Expr,
) -> Option<TypeErrorKind> {
    let ls = table(w, target.clone());
    let v = value(&ls);
    run(
        w,
        target,
        &JType::VOID,
        vec![Stmt::Declare {
            local: LocalId(l::TARGET),
            init: Some(v),
        }],
    )
}

fn generics(test: &str, f: impl FnOnce(&World<'_>)) {
    let _ = with_program("java-generics", test, |p| {
        let w = World::new(p);
        f(&w);
    });
}

const ASSIGN: Option<TypeErrorKind> = Some(TypeErrorKind::Assignment);

#[test]
fn assignment_compatibility_of_primitives_and_boxes() {
    generics("assignment of primitives", |w| {
        let integer = w.class("Ljava/lang/Integer;");
        let ok = |t: JType, v: &dyn Fn(&[LocalDecl]) -> Expr| declare(w, t, |ls| v(ls));
        assert_eq!(ok(JType::INT, &|_| int(5)), None);
        assert_eq!(ok(JType::BYTE, &|_| int(100)), None, "constant narrowing");
        assert_eq!(ok(JType::BYTE, &|_| int(200)), ASSIGN, "200 is no byte");
        assert_eq!(ok(JType::CHAR, &|_| int(65)), None);
        assert_eq!(ok(JType::CHAR, &|_| int(-1)), ASSIGN);
        assert_eq!(
            ok(JType::SHORT, &|_| bin(JBinOp::Mul, int(100), int(300))),
            None,
            "a constant expression"
        );
        assert_eq!(
            ok(JType::BYTE, &|ls| local(l::INT, ls)),
            ASSIGN,
            "not a constant"
        );
        assert_eq!(ok(JType::SHORT, &|ls| local(l::BYTE, ls)), None, "widening");
        assert_eq!(ok(JType::INT, &|ls| local(l::CHAR, ls)), None);
        assert_eq!(ok(JType::CHAR, &|ls| local(l::SHORT, ls)), ASSIGN);
        assert_eq!(ok(JType::LONG, &|ls| local(l::INT, ls)), None);
        assert_eq!(ok(JType::INT, &|ls| local(l::LONG, ls)), ASSIGN);
        assert_eq!(ok(JType::DOUBLE, &|ls| local(l::LONG, ls)), None);
        assert_eq!(ok(JType::BOOLEAN, &|_| int(1)), ASSIGN);
        assert_eq!(ok(JType::INT, &|_| boolean(true)), ASSIGN);
        // Boxing and unboxing.
        assert_eq!(ok(integer.clone(), &|_| int(5)), None);
        assert_eq!(
            ok(w.class("Ljava/lang/Long;"), &|_| int(5)),
            ASSIGN,
            "int boxes to Integer"
        );
        assert_eq!(ok(w.class("Ljava/lang/Long;"), &|_| long(5)), None);
        assert_eq!(
            ok(w.class("Ljava/lang/Byte;"), &|_| int(5)),
            None,
            "narrowing then boxing"
        );
        assert_eq!(ok(w.class("Ljava/lang/Byte;"), &|_| int(500)), ASSIGN);
        assert_eq!(ok(w.object(), &|_| int(5)), None);
        assert_eq!(
            ok(w.class("Ljava/lang/Number;"), &|ls| local(l::DOUBLE, ls)),
            None
        );
        assert_eq!(ok(JType::INT, &|ls| local(l::INTEGER, ls)), None);
        assert_eq!(
            ok(JType::LONG, &|ls| local(l::INTEGER, ls)),
            None,
            "unboxing then widening"
        );
        assert_eq!(ok(JType::INT, &|ls| local(l::LONG_BOX, ls)), ASSIGN);
        assert_eq!(ok(JType::INT, &|ls| local(l::OBJECT, ls)), ASSIGN);
        assert_eq!(ok(JType::INT, &|_| null()), ASSIGN);
        assert_eq!(ok(integer, &|_| null()), None);
    });
}

#[test]
fn assignment_compatibility_of_references_and_generics() {
    generics("assignment of references", |w| {
        let s = w.string();
        let list = |a: JTypeArg| w.generic("Ljava/util/List;", vec![a]);
        let integer = w.class("Ljava/lang/Integer;");
        let number = w.class("Ljava/lang/Number;");
        let d = |t: JType, i: u32| declare(w, t, |ls| local(i, ls));
        assert_eq!(d(s.clone(), l::OBJECT), ASSIGN);
        assert_eq!(d(w.object(), l::STRING), None);
        assert_eq!(
            d(w.class("Ljava/lang/Comparable;"), l::STRING),
            None,
            "an interface"
        );
        assert_eq!(d(w.string(), l::COMPARABLE), ASSIGN);
        assert_eq!(d(list(arg(s.clone())), l::ARRAY_LIST_STRING), None);
        assert_eq!(
            d(list(arg(s.clone())), l::RAW_ARRAY_LIST),
            None,
            "unchecked conversion"
        );
        assert_eq!(d(list(arg(s.clone())), l::LIST_INTEGER), ASSIGN);
        assert_eq!(
            d(list(arg(number.clone())), l::LIST_INTEGER),
            ASSIGN,
            "invariance"
        );
        assert_eq!(
            d(list(JTypeArg::Extends(number.clone())), l::LIST_INTEGER),
            None
        );
        assert_eq!(
            d(list(JTypeArg::Super(integer.clone())), l::LIST_NUMBER),
            None
        );
        assert_eq!(
            d(list(JTypeArg::Super(number.clone())), l::LIST_INTEGER),
            ASSIGN
        );
        assert_eq!(d(list(JTypeArg::Any), l::LIST_STRING), None);
        assert_eq!(d(list(arg(number)), l::LIST_EXT_NUMBER), ASSIGN);
        assert_eq!(
            d(w.class("Ljava/util/List;"), l::LIST_STRING),
            None,
            "to raw"
        );
        assert_eq!(d(JType::INT.array_of(), l::INTS), None);
        assert_eq!(
            d(JType::LONG.array_of(), l::INTS),
            ASSIGN,
            "primitive arrays are invariant"
        );
        assert_eq!(
            d(w.object().array_of(), l::STRINGS),
            None,
            "reference arrays are covariant"
        );
        assert_eq!(d(w.class("Ljava/lang/Cloneable;"), l::INTS), None);
        assert_eq!(d(w.object(), l::INTS), None);
        assert_eq!(d(s.array_of(), l::OBJECT), ASSIGN);
        // Array initialisers, element by element.
        let arr = |items: Vec<Expr>| Expr::synth(ExprKind::ArrayLit(items), JType::Null);
        assert_eq!(
            declare(w, JType::INT.array_of(), |_| arr(vec![int(1), int(2)])),
            None
        );
        assert_eq!(
            declare(w, JType::BYTE.array_of(), |_| arr(vec![int(1), int(300)])),
            ASSIGN
        );
        assert_eq!(
            declare(w, w.string().array_of(), |ls| arr(vec![
                local(l::STRING, ls),
                null()
            ])),
            None
        );
    });
}

#[test]
fn conditionals_lambdas_and_plain_assignments() {
    generics("conditionals", |w| {
        let comparable = w.class("Ljava/lang/Comparable;");
        // A reference conditional in an assignment context: each operand against the target
        // (the lub of Integer and String would be Object).
        assert_eq!(
            declare(w, comparable, |ls| cond(
                local(l::BOOLEAN, ls),
                local(l::INTEGER, ls),
                local(l::STRING, ls)
            )),
            None
        );
        assert_eq!(
            declare(w, w.string(), |ls| cond(
                local(l::BOOLEAN, ls),
                local(l::INTEGER, ls),
                local(l::STRING, ls)
            )),
            ASSIGN
        );
        // A numeric conditional is typed as a whole.
        assert_eq!(
            declare(w, JType::INT, |ls| cond(
                local(l::BOOLEAN, ls),
                int(1),
                long(2)
            )),
            ASSIGN
        );
        assert_eq!(
            declare(w, JType::INT, |ls| cond(
                local(l::BOOLEAN, ls),
                local(l::INTEGER, ls),
                int(2)
            )),
            None
        );
        // A lambda's type is its target's: not checked.
        let lambda = Expr::synth(
            ExprKind::Lambda {
                params: vec![],
                typed_params: false,
                body: LambdaBody::Expr(Box::new(int(1))),
                origin: dexrs_ast::LambdaOrigin::Impl(MethodId(0)),
            },
            JType::Null,
        );
        assert_eq!(
            declare(w, w.class("Ljava/lang/Runnable;"), |_| lambda),
            None
        );
        // Plain assignment statements.
        let ls = table(w, JType::SHORT);
        let stmt = |t: Expr, v: Expr| Stmt::Expr(assign(t, v));
        assert_eq!(
            run(
                w,
                JType::SHORT,
                &JType::VOID,
                vec![stmt(local(l::TARGET, &ls), int(7))]
            ),
            None
        );
        assert_eq!(
            run(
                w,
                JType::SHORT,
                &JType::VOID,
                vec![stmt(local(l::TARGET, &ls), local(l::INT, &ls))]
            ),
            ASSIGN
        );
        // Compound assignment: the operands of the operator, the narrowing is implicit.
        let compound = |t: Expr, op, v: Expr| {
            Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(t),
                    op: Some(op),
                    value: Box::new(v),
                },
                JType::Null,
            ))
        };
        assert_eq!(
            run(
                w,
                JType::SHORT,
                &JType::VOID,
                vec![compound(
                    local(l::TARGET, &ls),
                    JBinOp::Add,
                    local(l::LONG, &ls)
                )]
            ),
            None
        );
        assert_eq!(
            run(
                w,
                JType::SHORT,
                &JType::VOID,
                vec![compound(local(l::TARGET, &ls), JBinOp::Add, boolean(true))]
            ),
            Some(TypeErrorKind::Operand)
        );
        assert_eq!(
            run(
                w,
                JType::SHORT,
                &JType::VOID,
                vec![compound(
                    local(l::STRING, &ls),
                    JBinOp::Add,
                    local(l::INT, &ls)
                )]
            ),
            None,
            "s += i concatenates"
        );
    });
}

#[test]
fn returns_are_checked_against_the_method_but_not_inside_lambdas() {
    generics("returns", |w| {
        let r = |ret: &JType, e: Expr| run(w, JType::INT, ret, vec![Stmt::Return(Some(e))]);
        assert_eq!(r(&w.string(), null()), None);
        assert_eq!(r(&JType::LONG, int(5)), None);
        assert_eq!(r(&JType::INT, long(5)), Some(TypeErrorKind::Return));
        assert_eq!(
            r(&JType::BYTE, int(5)),
            None,
            "constant narrowing applies to return"
        );
        let lambda = Expr::synth(
            ExprKind::Lambda {
                params: vec![],
                typed_params: false,
                body: LambdaBody::Block(vec![Stmt::Return(Some(long(5)))]),
                origin: dexrs_ast::LambdaOrigin::Impl(MethodId(0)),
            },
            w.class("Ljava/util/function/Supplier;"),
        );
        assert_eq!(
            run(w, JType::INT, &JType::VOID, vec![Stmt::Expr(lambda)]),
            None,
            "a lambda's return is its own"
        );
    });
}

#[test]
fn arguments_follow_the_parameters_seen_through_the_receiver() {
    generics("arguments", |w| {
        let ls = table(w, JType::INT);
        let l = |i| local(i, &ls);
        let iface = InvokeKind::Interface;
        let st = InvokeKind::Static;
        let obj = w.object();
        let get = w.method("Ljava/util/List;->get(I)Ljava/lang/Object;");
        let add = w.method("Ljava/util/List;->add(Ljava/lang/Object;)Z");
        let e = |x: Expr| run(w, JType::INT, &JType::VOID, vec![Stmt::Expr(x)]);
        let arg_err = |i| Some(TypeErrorKind::Argument { index: i });
        assert_eq!(
            e(call(
                Some(l(l::LIST_STRING)),
                get,
                iface,
                vec![l(l::SHORT)],
                obj.clone()
            )),
            None
        );
        assert_eq!(
            e(call(
                Some(l(l::LIST_STRING)),
                get,
                iface,
                vec![l(l::LONG)],
                obj.clone()
            )),
            arg_err(0)
        );
        assert_eq!(
            e(call(
                Some(l(l::LIST_STRING)),
                get,
                iface,
                vec![l(l::INTEGER)],
                obj.clone()
            )),
            None
        );
        assert_eq!(
            e(call(
                Some(l(l::LIST_STRING)),
                add,
                iface,
                vec![l(l::STRING)],
                JType::BOOLEAN
            )),
            None
        );
        assert_eq!(
            e(call(
                Some(l(l::LIST_STRING)),
                add,
                iface,
                vec![l(l::INTEGER)],
                JType::BOOLEAN
            )),
            arg_err(0),
            "List<String>.add takes a String"
        );
        assert_eq!(
            e(call(
                Some(l(l::RAW_LIST)),
                add,
                iface,
                vec![l(l::INTEGER)],
                JType::BOOLEAN
            )),
            None,
            "a raw receiver takes the erasure"
        );
        assert_eq!(
            e(call(
                Some(l(l::LIST_EXT_NUMBER)),
                add,
                iface,
                vec![l(l::INTEGER)],
                JType::BOOLEAN
            )),
            arg_err(0),
            "nothing but null fits List<? extends Number>.add"
        );
        assert_eq!(
            e(call(
                Some(l(l::LIST_SUPER_INTEGER)),
                add,
                iface,
                vec![l(l::INTEGER)],
                JType::BOOLEAN
            )),
            None
        );
        assert_eq!(
            e(call(
                Some(l(l::LIST_SUPER_INTEGER)),
                add,
                iface,
                vec![int(3)],
                JType::BOOLEAN
            )),
            None,
            "boxing in an invocation context"
        );
        assert_eq!(
            e(call(
                Some(l(l::LIST_SUPER_INTEGER)),
                add,
                iface,
                vec![l(l::NUMBER)],
                JType::BOOLEAN
            )),
            arg_err(0),
            "a Number is not below Integer"
        );
        assert_eq!(
            e(call(
                Some(l(l::LIST_EXT_NUMBER)),
                add,
                iface,
                vec![null()],
                JType::BOOLEAN
            )),
            None,
            "null fits a capture"
        );
        assert_eq!(
            e(call(
                Some(l(l::LIST_EXT_NUMBER)),
                get,
                iface,
                vec![int(0)],
                obj.clone()
            )),
            None,
            "a parameter that names no variable is untouched"
        );
        let sum = w.method(&format!("{G}->sum(Ljava/util/List;)D"));
        let fill = w.method(&format!("{G}->fill(Ljava/util/List;I)V"));
        assert_eq!(
            e(call(None, sum, st, vec![l(l::LIST_INTEGER)], JType::DOUBLE)),
            None
        );
        assert_eq!(
            e(call(None, sum, st, vec![l(l::LIST_STRING)], JType::DOUBLE)),
            arg_err(0)
        );
        assert_eq!(
            e(call(
                None,
                fill,
                st,
                vec![l(l::LIST_NUMBER), int(1)],
                JType::VOID
            )),
            None
        );
        assert_eq!(
            e(call(
                None,
                fill,
                st,
                vec![l(l::LIST_STRING), int(1)],
                JType::VOID
            )),
            arg_err(0)
        );
        assert_eq!(
            e(call(
                None,
                fill,
                st,
                vec![l(l::LIST_NUMBER), l(l::LONG)],
                JType::VOID
            )),
            arg_err(1),
            "no constant narrowing for arguments"
        );
        assert_eq!(
            e(call(
                None,
                fill,
                st,
                vec![l(l::LIST_NUMBER), int(1), int(2)],
                JType::VOID
            )),
            None,
            "an arity a pass changed is not judged"
        );
        // Generic methods: arguments against the bound type parameters.
        let max = w.method(&format!("{G}->max(Ljava/util/List;)Ljava/lang/Comparable;"));
        assert_eq!(
            e(call(
                None,
                max,
                st,
                vec![l(l::LIST_INTEGER)],
                w.class("Ljava/lang/Comparable;")
            )),
            None
        );
        // Variable arity: elements, or the array itself.
        let list_of = w.method(&format!("{G}->listOf([Ljava/lang/Object;)Ljava/util/List;"));
        let raw = w.class("Ljava/util/List;");
        assert_eq!(
            e(call(
                None,
                list_of,
                st,
                vec![l(l::STRING), int(1)],
                raw.clone()
            )),
            None
        );
        assert_eq!(
            e(call(None, list_of, st, vec![l(l::STRINGS)], raw.clone())),
            None
        );
        assert_eq!(e(call(None, list_of, st, vec![], raw)), None);
        // Constructors through `new`, with the created type's arguments.
        let array_list = w.method("Ljava/util/ArrayList;-><init>()V");
        assert_eq!(
            e(new_obj(
                w.class("Ljava/util/ArrayList;"),
                array_list,
                vec![]
            )),
            None
        );
        let box_ctor = w.method("Lfx/java/generics/Generics$Box;-><init>(Ljava/lang/Object;)V");
        let box_string = w.generic("Lfx/java/generics/Generics$Box;", vec![arg(w.string())]);
        assert_eq!(
            e(new_obj(box_string.clone(), box_ctor, vec![l(l::STRING)])),
            None
        );
        assert_eq!(
            e(new_obj(box_string, box_ctor, vec![l(l::INTEGER)])),
            arg_err(0),
            "new Box<String>(Integer)"
        );
        assert_eq!(
            e(new_obj(
                w.class("Lfx/java/generics/Generics$Box;"),
                box_ctor,
                vec![l(l::INTEGER)]
            )),
            None,
            "a raw creation takes the erasure"
        );
    });
}

#[test]
fn operand_rules() {
    generics("operands", |w| {
        let ls = table(w, JType::INT);
        let l = |i| local(i, &ls);
        let e = |x: Expr| {
            run(
                w,
                JType::INT,
                &JType::VOID,
                vec![Stmt::Expr(assign(l(l::OBJECT), x))],
            )
        };
        let op = Some(TypeErrorKind::Operand);
        assert_eq!(e(un(JUnOp::Not, l(l::INT))), op);
        assert_eq!(e(un(JUnOp::Not, l(l::BOOLEAN_BOX))), None);
        assert_eq!(e(un(JUnOp::Neg, l(l::BOOLEAN))), op);
        assert_eq!(e(un(JUnOp::BitNot, l(l::DOUBLE))), op);
        assert_eq!(e(un(JUnOp::BitNot, l(l::BYTE_BOX))), None);
        assert_eq!(e(bin(JBinOp::Add, l(l::BOOLEAN), l(l::INT))), op);
        assert_eq!(
            e(bin(JBinOp::Add, l(l::STRING), l(l::BOOLEAN))),
            None,
            "concatenation"
        );
        assert_eq!(e(bin(JBinOp::Sub, l(l::STRING), l(l::INT))), op);
        assert_eq!(e(bin(JBinOp::Shl, l(l::INT), long(2))), None);
        assert_eq!(e(bin(JBinOp::Shl, l(l::DOUBLE), int(2))), op);
        assert_eq!(e(bin(JBinOp::And, l(l::BOOLEAN), l(l::BOOLEAN_BOX))), None);
        assert_eq!(e(bin(JBinOp::And, l(l::BOOLEAN), l(l::INT))), op);
        assert_eq!(e(bin(JBinOp::Xor, l(l::LONG), l(l::INTEGER))), None);
        assert_eq!(e(bin(JBinOp::CondOr, l(l::BOOLEAN), l(l::INT))), op);
        assert_eq!(e(bin(JBinOp::Lt, l(l::INTEGER), l(l::DOUBLE))), None);
        assert_eq!(e(bin(JBinOp::Lt, l(l::OBJECT), l(l::INT))), op);
        assert_eq!(e(bin(JBinOp::Eq, l(l::INT), l(l::BOOLEAN))), op);
        assert_eq!(e(bin(JBinOp::Eq, l(l::INT), l(l::OBJECT))), op);
        assert_eq!(e(bin(JBinOp::Eq, l(l::INT), l(l::LONG_BOX))), None);
        assert_eq!(e(bin(JBinOp::Eq, l(l::STRING), l(l::OBJECT))), None);
        assert_eq!(e(bin(JBinOp::Ne, l(l::STRING), null())), None);
        // Conditions.
        let cond_err = Some(TypeErrorKind::Condition);
        let iff = |c: Expr| Stmt::If {
            cond: c,
            then: vec![],
            else_: vec![],
        };
        let s = |st: Stmt| run(w, JType::INT, &JType::VOID, vec![st]);
        assert_eq!(s(iff(l(l::INT))), cond_err);
        assert_eq!(s(iff(l(l::BOOLEAN))), None);
        assert_eq!(s(iff(l(l::BOOLEAN_BOX))), None);
        assert_eq!(
            s(Stmt::While {
                cond: l(l::STRING),
                body: vec![],
                label: None
            }),
            cond_err
        );
        assert_eq!(e(cond(l(l::INT), int(1), int(2))), cond_err);
        // Array accesses.
        let index = |a: Expr, i: Expr| {
            Expr::synth(
                ExprKind::ArrayIndex {
                    arr: Box::new(a),
                    idx: Box::new(i),
                },
                JType::Null,
            )
        };
        assert_eq!(e(index(l(l::INTS), l(l::CHAR))), None);
        assert_eq!(e(index(l(l::INTS), l(l::LONG))), Some(TypeErrorKind::Index));
        assert_eq!(e(index(l(l::OBJECT), int(0))), Some(TypeErrorKind::Index));
        // throw, switch, synchronized.
        assert_eq!(s(Stmt::Throw(l(l::RUNTIME))), None);
        assert_eq!(s(Stmt::Throw(l(l::STRING))), Some(TypeErrorKind::Throw));
        assert_eq!(s(Stmt::Throw(null())), None);
        let switch = |subject: Expr| Stmt::Switch {
            subject,
            cases: vec![Case {
                labels: vec![],
                is_default: true,
                body: vec![],
            }],
        };
        assert_eq!(s(switch(l(l::CHAR))), None);
        assert_eq!(s(switch(l(l::INTEGER))), None);
        assert_eq!(s(switch(l(l::STRING))), None);
        assert_eq!(s(switch(l(l::LONG))), Some(TypeErrorKind::SwitchSubject));
        assert_eq!(s(switch(l(l::OBJECT))), Some(TypeErrorKind::SwitchSubject));
        assert_eq!(
            s(Stmt::Synchronized {
                lock: l(l::INT),
                body: vec![]
            }),
            op
        );
        // Casts.
        let c = |t: JType, x: Expr| e(cast(t, x));
        let cast_err = Some(TypeErrorKind::Cast);
        assert_eq!(c(JType::INT, l(l::BOOLEAN)), cast_err);
        assert_eq!(c(JType::BOOLEAN, l(l::INT)), cast_err);
        assert_eq!(c(JType::BYTE, l(l::DOUBLE)), None);
        assert_eq!(
            c(JType::INT, l(l::OBJECT)),
            None,
            "checked cast, then unboxing"
        );
        assert_eq!(c(JType::INT, l(l::NUMBER)), None);
        assert_eq!(c(JType::INT, l(l::STRING)), cast_err);
        assert_eq!(
            c(JType::LONG, l(l::INTEGER)),
            None,
            "unboxing, then widening"
        );
        assert_eq!(c(JType::INT, l(l::LONG_BOX)), cast_err);
        assert_eq!(c(w.object(), l(l::INT)), None);
        assert_eq!(c(w.class("Ljava/lang/Long;"), l(l::INT)), cast_err);
        assert_eq!(
            c(w.string(), l(l::INTEGER)),
            cast_err,
            "two unrelated classes"
        );
        assert_eq!(c(w.string(), l(l::OBJECT)), None);
        assert_eq!(
            c(w.class("Ljava/lang/Runnable;"), l(l::STRING)),
            None,
            "an interface"
        );
    });
}

#[test]
fn for_each_loops() {
    generics("for-each", |w| {
        let fe = |var: JType, iter: u32| {
            let ls = table(w, var.clone());
            run(
                w,
                var,
                &JType::VOID,
                vec![Stmt::ForEach {
                    var: LocalId(l::TARGET),
                    iter: local(iter, &ls),
                    body: vec![],
                    label: None,
                }],
            )
        };
        let it = Some(TypeErrorKind::Iteration);
        assert_eq!(fe(w.string(), l::LIST_STRING), None);
        assert_eq!(fe(w.object(), l::LIST_STRING), None);
        assert_eq!(
            fe(w.string(), l::RAW_LIST),
            it,
            "a raw Iterable yields Object"
        );
        assert_eq!(fe(w.object(), l::RAW_LIST), None);
        assert_eq!(fe(w.class("Ljava/lang/Number;"), l::LIST_EXT_NUMBER), None);
        assert_eq!(fe(JType::INT, l::LIST_INTEGER), None, "unboxing");
        assert_eq!(fe(JType::INT, l::INTS), None);
        assert_eq!(fe(JType::LONG, l::INTS), None, "widening");
        assert_eq!(fe(JType::BYTE, l::INTS), it);
        assert_eq!(fe(w.object(), l::INT), it);
        assert_eq!(fe(w.object(), l::STRING), it, "a String is not Iterable");
    });
}

#[test]
fn what_cannot_be_decided_passes() {
    generics("undecided", |w| {
        // A raw node's type is its own; a call of a method with no id is not judged.
        let ls = table(w, JType::INT);
        let raw = Expr::synth(
            ExprKind::CallSite {
                site: dexrs_model::CallSiteId {
                    dex: dexrs_model::DexId(0),
                    index: dexrs_model::CallSiteIdx(0),
                },
                args: vec![local(l::INT, &ls)],
            },
            w.object(),
        );
        assert_eq!(declare(w, w.string(), |_| raw), None);
        // An unknown local passes.
        let stray = Expr::local(LocalId(500), w.object());
        assert_eq!(declare(w, w.string(), |_| stray), None);
        // check_expr: a field initialiser against the field's type.
        let facts = w.facts();
        let scope = Scope::new(&facts, w.ty(G));
        assert!(check_expr(&int(1), Some(&JType::LONG), &scope).is_ok());
        let err = check_expr(&long(1), Some(&JType::INT), &scope).unwrap_err();
        assert_eq!(err.kind, TypeErrorKind::Assignment);
        assert_eq!(err.expected, Some(JType::INT));
        assert_eq!(err.found, Some(JType::LONG));
        assert!(check_expr(&string_lit(w, "x"), None, &scope).is_ok());
    });
}

#[test]
fn hostile_depths_neither_overflow_nor_hang() {
    // Expressions and statements nested far past what verify accepts, checked and typed on
    // a 2 MiB thread (a rayon worker's stack) in whatever build the test runs.
    generics("depth", |w| {
        let facts = w.facts();
        let g = w.ty(G);
        let ls = table(w, JType::INT);
        std::thread::scope(|s| {
            std::thread::Builder::new()
                .stack_size(2 << 20)
                .spawn_scoped(s, || {
                    let mut e = local(l::INT, &ls);
                    for i in 0..3_000 {
                        e = if i % 2 == 0 {
                            un(JUnOp::Neg, e)
                        } else {
                            bin(JBinOp::Add, e, int(1))
                        };
                    }
                    let scope = Scope::new(&facts, g);
                    let t = std::time::Instant::now();
                    // A deep expression: the checker's walk and the typing of each operand
                    // stack up.
                    let deep_expr = Body {
                        stmts: vec![Stmt::Expr(assign(local(l::INT, &ls), e))],
                        locals: ls.clone(),
                    };
                    let _ = check_types(&deep_expr, &scope);
                    if let Some(Stmt::Expr(x)) = deep_expr.stmts.first() {
                        let _ = dexrs_idioms::java_type(x, &scope.with_locals(&ls));
                    }
                    // Deep statements.
                    let mut stmts = vec![Stmt::Return(None)];
                    for _ in 0..3_000 {
                        stmts = vec![Stmt::If {
                            cond: local(l::BOOLEAN, &ls),
                            then: stmts,
                            else_: vec![],
                        }];
                    }
                    let deep_stmts = Body {
                        stmts,
                        locals: ls.clone(),
                    };
                    let _ = check_types(&deep_stmts, &scope);
                    assert!(
                        dexrs_idioms::walk::node_count(&deep_stmts.stmts) < 3_000,
                        "walks stop at their depth"
                    );
                    assert!(t.elapsed().as_secs() < 30, "{:?}", t.elapsed());
                    // Take the trees apart iteratively: the derived Drop recurses.
                    let mut stmts = deep_stmts.stmts;
                    while let Some(Stmt::If { then, .. }) = stmts.pop() {
                        stmts = then;
                    }
                    let mut stmts = deep_expr.stmts;
                    let Some(Stmt::Expr(Expr {
                        kind: ExprKind::Assign { value, .. },
                        ..
                    })) = stmts.pop()
                    else {
                        return;
                    };
                    let mut cur = *value;
                    loop {
                        cur = match cur.kind {
                            ExprKind::Unary { e, .. } => *e,
                            ExprKind::Binary { l, .. } => *l,
                            _ => break,
                        };
                    }
                })
                .unwrap()
                .join()
                .unwrap();
        });
    });
}

#[test]
fn type_variables_with_unknown_or_unit_bounds() {
    generics("type variable bounds", |w| {
        let facts = w.facts();
        let g = w.ty(G);
        let size = w.method(&format!("{G}->size(Ljava/util/List;)I"));
        // A variable nothing describes: its bounds are unknown, so nothing about it fails.
        let unknown = dexrs_ast::JType::TypeVar {
            owner: dexrs_ast::JTypeVarOwner::Class(g),
            index: 3,
            name: "Q".into(),
        };
        // A variable of a method of the unit, bounded by Integer in its declaration only.
        let n = dexrs_ast::JType::TypeVar {
            owner: dexrs_ast::JTypeVarOwner::Method(size),
            index: 0,
            name: "N".into(),
        };
        let integer = w.class("Ljava/lang/Integer;");
        let mut method = dexrs_ast::MethodAst::new(
            size,
            dexrs_ast::MethodKind::Static,
            dexrs_model::AccessFlags::STATIC,
            JType::VOID,
        );
        method.type_params.push(dexrs_ast::JTypeParam {
            name: "N".into(),
            bounds: vec![integer],
        });
        method.body.locals = common::locals(&[
            unknown.clone(),
            n.clone(),
            w.string(),
            JType::INT,
            JType::LONG,
            w.class("Ljava/lang/Number;"),
        ]);
        let mut class = dexrs_ast::ClassAst::new(ClassId(0), g, dexrs_model::AccessFlags::PUBLIC);
        class.members.push(dexrs_ast::MemberAst::Method(method));
        let unit = dexrs_ast::UnitAst::new(ClassId(0), vec![class]);
        let (class, method) = unit.method(size).unwrap();
        let scope = Scope::for_method(&facts, &unit, class, method);
        let ls = &method.body.locals;
        let decl = |target: u32, value: u32| Body {
            stmts: vec![Stmt::Expr(assign(local(target, ls), local(value, ls)))],
            locals: ls.clone(),
        };
        let check = |b: Body| check_types(&b, &scope).err().map(|e| e.kind);
        assert_eq!(check(decl(2, 0)), None, "unknown bounds: String = Q passes");
        assert_eq!(check(decl(3, 0)), None, "unknown bounds: int = Q passes");
        assert_eq!(check(decl(3, 1)), None, "N extends Integer unboxes to int");
        assert_eq!(check(decl(4, 1)), None, "and widens to long");
        assert_eq!(check(decl(5, 1)), None, "N is a Number");
        assert_eq!(check(decl(2, 1)), ASSIGN, "N is no String");
    });
}

/// `t op= v` as a statement.
fn compound(t: Expr, op: JBinOp, v: Expr) -> Stmt {
    Stmt::Expr(Expr::synth(
        ExprKind::Assign {
            target: Box::new(t),
            op: Some(op),
            value: Box::new(v),
        },
        JType::Null,
    ))
}

#[test]
fn compound_assignment_casts_back_to_the_variable() {
    // Each case was compiled with javac --release 17: `x op= v` is `x = (T) (x op v)`, and
    // a box type T casts back only from its own primitive (JLS §15.26.2, §5.5).
    generics("compound assignment", |w| {
        let c = |target: JType, op: JBinOp, v: &dyn Fn(&[LocalDecl]) -> Expr| {
            let ls = table(w, target.clone());
            run(
                w,
                target,
                &JType::VOID,
                vec![compound(local(l::TARGET, &ls), op, v(&ls))],
            )
        };
        let short_box = w.class("Ljava/lang/Short;");
        let integer = w.class("Ljava/lang/Integer;");
        let boolean_box = w.class("Ljava/lang/Boolean;");
        // Rejected by javac: int cannot be converted to Short, long to Integer, int to
        // Character, int to Byte, double to Float.
        assert_eq!(c(short_box.clone(), JBinOp::Add, &|_| int(1)), ASSIGN);
        assert_eq!(c(integer.clone(), JBinOp::Add, &|_| long(1)), ASSIGN);
        assert_eq!(
            c(w.class("Ljava/lang/Character;"), JBinOp::Add, &|_| int(1)),
            ASSIGN
        );
        assert_eq!(
            c(w.class("Ljava/lang/Byte;"), JBinOp::Shl, &|_| int(1)),
            ASSIGN
        );
        assert_eq!(
            c(w.class("Ljava/lang/Float;"), JBinOp::Add, &|ls| local(
                l::DOUBLE,
                ls
            )),
            ASSIGN
        );
        assert_eq!(c(short_box.clone(), JBinOp::And, &|_| int(1)), ASSIGN);
        // Accepted by javac.
        assert_eq!(c(integer.clone(), JBinOp::Add, &|_| int(1)), None);
        assert_eq!(
            c(w.class("Ljava/lang/Long;"), JBinOp::Add, &|_| int(1)),
            None
        );
        assert_eq!(
            c(integer.clone(), JBinOp::Shl, &|_| long(1)),
            None,
            "a shift has the left operand's promoted type"
        );
        assert_eq!(
            c(w.class("Ljava/lang/Double;"), JBinOp::Add, &|_| int(1)),
            None
        );
        assert_eq!(
            c(boolean_box.clone(), JBinOp::And, &|_| boolean(true)),
            None
        );
        assert_eq!(
            c(boolean_box, JBinOp::Xor, &|ls| local(l::BOOLEAN_BOX, ls)),
            None
        );
        assert_eq!(
            c(JType::SHORT, JBinOp::Add, &|_| long(1)),
            None,
            "a primitive variable narrows implicitly"
        );
        assert_eq!(
            c(integer, JBinOp::Add, &|_| boolean(true)),
            Some(TypeErrorKind::Operand),
            "the operand rules still come first"
        );
        // `s++` on a Short is not a compound assignment: javac accepts it.
        let ls = table(w, short_box.clone());
        assert_eq!(
            run(
                w,
                short_box,
                &JType::VOID,
                vec![Stmt::Expr(un(JUnOp::PostInc, local(l::TARGET, &ls)))]
            ),
            None
        );
    });
}

#[test]
fn compound_concatenation_needs_only_a_string_target() {
    generics("compound concatenation", |w| {
        let c = |target: JType, v: &dyn Fn(&[LocalDecl]) -> Expr| {
            let ls = table(w, target.clone());
            run(
                w,
                target,
                &JType::VOID,
                vec![compound(local(l::TARGET, &ls), JBinOp::Add, v(&ls))],
            )
        };
        // javac --release 17 accepts `Object o; o += "b"` and `CharSequence cs; cs += "b"`.
        assert_eq!(c(w.object(), &|_| string_lit(w, "b")), None);
        assert_eq!(
            c(w.class("Ljava/lang/CharSequence;"), &|_| string_lit(w, "b")),
            None
        );
        assert_eq!(
            c(
                w.generic("Ljava/lang/Comparable;", vec![arg(w.string())]),
                &|_| string_lit(w, "b")
            ),
            None
        );
        assert_eq!(c(w.string(), &|ls| local(l::INT, ls)), None);
        // and rejects `Integer i; i += "b"` (String cannot be converted to Integer) and
        // `Object o; o += 1` (bad operand types).
        assert_eq!(
            c(w.class("Ljava/lang/Integer;"), &|_| string_lit(w, "b")),
            ASSIGN
        );
        assert_eq!(c(w.object(), &|_| int(1)), Some(TypeErrorKind::Operand));
    });
}

#[test]
fn array_creations_check_their_initialisers() {
    generics("new array initialisers", |w| {
        let new_array = |ty: JType, items: Vec<Expr>| {
            Expr::synth(
                ExprKind::NewArray {
                    ty: ty.clone(),
                    dims: vec![],
                    init: Some(items),
                },
                ty,
            )
        };
        let bytes = JType::BYTE.array_of();
        // javac rejects both (possible lossy conversion; int cannot be converted to String).
        assert_eq!(
            declare(w, bytes.clone(), |_| new_array(
                bytes.clone(),
                vec![int(1000)]
            )),
            ASSIGN
        );
        assert_eq!(
            declare(w, w.string().array_of(), |_| new_array(
                w.string().array_of(),
                vec![int(1)]
            )),
            ASSIGN
        );
        assert_eq!(
            declare(w, bytes.clone(), |_| new_array(
                bytes.clone(),
                vec![int(1), int(-128)]
            )),
            None
        );
        // Wherever the creation stands, and nested initialisers element by element.
        assert_eq!(
            run(
                w,
                JType::INT,
                &JType::VOID,
                vec![Stmt::Expr(new_array(bytes.clone(), vec![int(200)]))]
            ),
            ASSIGN
        );
        let ints2 = JType::INT.array_of().array_of();
        let lit = |items: Vec<Expr>| Expr::synth(ExprKind::ArrayLit(items), JType::Null);
        assert_eq!(
            declare(w, ints2.clone(), |_| new_array(
                ints2.clone(),
                vec![lit(vec![int(1), int(2)]), lit(vec![])]
            )),
            None
        );
        assert_eq!(
            declare(w, ints2.clone(), |_| new_array(
                ints2.clone(),
                vec![lit(vec![int(1), long(2)])]
            )),
            ASSIGN
        );
    });
}

#[test]
fn a_null_operand_keeps_a_conditional_standalone() {
    // javac --release 17 compiles `int x = c ? 1 : null` and `long x = c ? 1 : null`: the
    // conditional is a standalone Integer, then unboxed.
    generics("conditional with null", |w| {
        let d = |t: JType, yes: &dyn Fn(&[LocalDecl]) -> Expr| {
            declare(w, t, |ls| cond(local(l::BOOLEAN, ls), yes(ls), null()))
        };
        assert_eq!(d(JType::INT, &|_| int(1)), None);
        assert_eq!(d(JType::LONG, &|_| int(1)), None);
        assert_eq!(d(JType::BOOLEAN, &|_| boolean(true)), None);
        assert_eq!(d(JType::INT, &|ls| local(l::INTEGER, ls)), None);
        assert_eq!(
            d(w.string(), &|_| int(1)),
            ASSIGN,
            "an Integer is no String"
        );
        // Without a primitive operand it stays a reference conditional, operand by operand.
        assert_eq!(d(w.string(), &|ls| local(l::STRING, ls)), None);
    });
}

#[test]
fn diamond_creations_take_the_erasure() {
    // `Box<?> b = new Box<>("x")` and `Box<? extends Number> c = new Box<>(i)`: javac infers
    // the diamond's arguments, so no capture stands in the constructor's parameters.
    generics("diamond", |w| {
        let box_ctor = w.method(&format!("{BOX}-><init>(Ljava/lang/Object;)V"));
        let any = w.generic(BOX, vec![JTypeArg::Any]);
        let ext = w.generic(BOX, vec![JTypeArg::Extends(w.class("Ljava/lang/Number;"))]);
        assert_eq!(
            declare(w, any.clone(), |_| new_obj(
                any.clone(),
                box_ctor,
                vec![string_lit(w, "x")]
            )),
            None
        );
        assert_eq!(
            declare(w, ext.clone(), |ls| new_obj(
                ext.clone(),
                box_ctor,
                vec![local(l::INTEGER, ls)]
            )),
            None
        );
    });
}

#[test]
fn generic_results_are_typed_against_their_target() {
    generics("target typing", |w| {
        let st = InvokeKind::Static;
        let list_of = w.method(&format!("{G}->listOf([Ljava/lang/Object;)Ljava/util/List;"));
        let raw = w.class("Ljava/util/List;");
        let list = |a: JType| w.generic("Ljava/util/List;", vec![arg(a)]);
        let integer = w.class("Ljava/lang/Integer;");
        let number = w.class("Ljava/lang/Number;");
        // javac --release 17 compiles both: T comes from the target too (JLS §18.5.2).
        assert_eq!(
            declare(w, list(number.clone()), |_| call(
                None,
                list_of,
                st,
                vec![int(1), int(2)],
                raw.clone()
            )),
            None
        );
        assert_eq!(
            declare(w, list(w.object()), |_| call(
                None,
                list_of,
                st,
                vec![string_lit(w, "a"), string_lit(w, "b")],
                raw.clone()
            )),
            None
        );
        // A receiver is standalone: `listOf(1, 2).get(0)` is an Integer, which javac does not
        // let a String take.
        let get = w.method("Ljava/util/List;->get(I)Ljava/lang/Object;");
        let first = || {
            call(
                Some(call(None, list_of, st, vec![int(1), int(2)], raw.clone())),
                get,
                InvokeKind::Interface,
                vec![int(0)],
                w.object(),
            )
        };
        assert_eq!(declare(w, w.string(), |_| first()), ASSIGN);
        assert_eq!(declare(w, integer.clone(), |_| first()), None);
        // Explicit type arguments decide: `Generics.<Integer>listOf(1)` is no List<Number>.
        let explicit = Expr::synth(
            ExprKind::Call {
                recv: None,
                target: dexrs_ir::InvokeTarget::Method(list_of),
                kind: st,
                type_args: vec![integer],
                args: vec![int(1)],
            },
            raw,
        );
        assert_eq!(declare(w, list(number), |_| explicit), ASSIGN);
    });
}

#[test]
fn a_super_wildcard_bounds_its_variable_from_above() {
    // `static <T> T pick(List<T> l, Comparator<? super T> c)`: `Integer m = pick(ints,
    // numberComparator)` compiles with T = Integer (javac --release 17).
    generics("super wildcard", |w| {
        let facts = w.facts();
        let g = w.ty(G);
        let pick = w.method(&format!("{G}->size(Ljava/util/List;)I"));
        let other = w.method(&format!("{G}->sum(Ljava/util/List;)D"));
        let t = JType::TypeVar {
            owner: JTypeVarOwner::Method(pick),
            index: 0,
            name: "T".into(),
        };
        let comparator = |a: JTypeArg| w.generic("Ljava/util/Comparator;", vec![a]);
        let list = |a: JType| w.generic("Ljava/util/List;", vec![arg(a)]);
        let mut method = MethodAst::new(pick, MethodKind::Static, AccessFlags::STATIC, t.clone());
        method.type_params.push(JTypeParam {
            name: "T".into(),
            bounds: vec![],
        });
        method.body.locals = common::locals(&[list(t.clone()), comparator(JTypeArg::Super(t))]);
        method.params = (0..2)
            .map(|i| dexrs_ast::JParam {
                local: LocalId(i),
                annotations: vec![],
            })
            .collect();
        let mut class = ClassAst::new(ClassId(0), g, AccessFlags::PUBLIC);
        class.members.push(MemberAst::Method(method));
        let unit = UnitAst::new(ClassId(0), vec![class]);
        let integer = w.class("Ljava/lang/Integer;");
        let ls = common::locals(&[
            list(integer.clone()),
            comparator(arg(w.class("Ljava/lang/Number;"))),
            comparator(arg(w.object())),
            comparator(arg(w.string())),
            integer.clone(),
        ]);
        let scope = Scope::new(&facts, g)
            .with_unit(&unit)
            .with_method(other, true)
            .with_locals(&ls);
        let picked = |cmp: u32| {
            call(
                None,
                pick,
                InvokeKind::Static,
                vec![local(0, &ls), local(cmp, &ls)],
                w.object(),
            )
        };
        let check = |cmp: u32| {
            let body = Body {
                stmts: vec![Stmt::Declare {
                    local: LocalId(4),
                    init: Some(picked(cmp)),
                }],
                locals: ls.clone(),
            };
            check_types(&body, &scope).err().map(|e| e.kind)
        };
        assert_eq!(java_type(&picked(1), &scope), integer);
        assert_eq!(check(1), None, "Comparator<Number>");
        assert_eq!(check(2), None, "Comparator<Object>");
        // javac rejects a Comparator<String>; an upper bound that fails leaves T unbound, so
        // nothing is claimed about it.
        assert_eq!(check(3), None);
    });
}

#[test]
fn errors_name_the_statement_that_holds_them() {
    generics("statement index", |w| {
        let facts = w.facts();
        let scope = Scope::new(&facts, w.ty(G));
        let s = w.string();
        let map = w.generic(
            "Ljava/util/Map;",
            vec![arg(s.clone()), arg(w.class("Ljava/lang/Integer;"))],
        );
        let ls = common::locals(&[map, JType::SHORT, JType::INT]);
        let put = w
            .method("Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;");
        // map.put(() -> { return; return; }, "x"): the lambda's statements are 1 and 2, the
        // bad argument is in statement 0.
        let lambda = Expr::synth(
            ExprKind::Lambda {
                params: vec![],
                typed_params: false,
                body: LambdaBody::Block(vec![Stmt::Return(None), Stmt::Return(None)]),
                origin: dexrs_ast::LambdaOrigin::Impl(MethodId(0)),
            },
            w.class("Ljava/lang/Runnable;"),
        );
        let body = Body {
            stmts: vec![Stmt::Expr(call(
                Some(local(0, &ls)),
                put,
                InvokeKind::Interface,
                vec![lambda, string_lit(w, "x")],
                w.object(),
            ))],
            locals: ls.clone(),
        };
        let e = check_types(&body, &scope).unwrap_err();
        assert_eq!(e.kind, TypeErrorKind::Argument { index: 1 });
        assert_eq!(e.stmt, 0);
        // for (int i = 0; ; s = i) {}: the update belongs to the for statement (0), not to
        // its initialiser (1).
        let body = Body {
            stmts: vec![
                Stmt::Expr(int(0)),
                Stmt::For {
                    init: vec![Stmt::Declare {
                        local: LocalId(2),
                        init: Some(int(0)),
                    }],
                    cond: None,
                    update: vec![assign(local(1, &ls), local(2, &ls))],
                    body: vec![Stmt::Return(None)],
                    label: None,
                },
            ],
            locals: ls,
        };
        let e = check_types(&body, &scope).unwrap_err();
        assert_eq!(e.kind, TypeErrorKind::Assignment);
        assert_eq!(e.stmt, 1);
    });
}

#[test]
fn the_check_runs_under_a_budget() {
    generics("budget", |w| {
        let facts = w.facts();
        let scope = Scope::new(&facts, w.ty(G));
        let ls = table(w, w.object());
        let body = Body {
            stmts: vec![Stmt::Declare {
                local: LocalId(l::TARGET),
                init: Some(cond(
                    local(l::BOOLEAN, &ls),
                    local(l::INTEGER, &ls),
                    local(l::STRING, &ls),
                )),
            }],
            locals: ls,
        };
        let mut fuel = Fuel::new(0);
        let e = check_types_with_fuel(&body, &scope, &mut fuel).unwrap_err();
        assert_eq!(e.kind, TypeErrorKind::Budget);
        assert_eq!(e.fallback_reason(), "budget");
        assert!(fuel.is_exhausted());
        let mut fuel = Fuel::new(10_000);
        assert_eq!(check_types_with_fuel(&body, &scope, &mut fuel), Ok(()));
        let spent = 10_000 - fuel.remaining();
        assert!(spent > 0);
        // Exactly enough is enough; one unit less is not.
        let mut exact = Fuel::new(spent);
        assert_eq!(check_types_with_fuel(&body, &scope, &mut exact), Ok(()));
        assert_eq!(exact.remaining(), 0);
        let mut short = Fuel::new(spent - 1);
        assert_eq!(
            check_types_with_fuel(&body, &scope, &mut short).map_err(|e| e.kind),
            Err(TypeErrorKind::Budget)
        );
        // A sure error found within the budget is reported as itself.
        assert_eq!(
            run(
                w,
                JType::INT,
                &JType::VOID,
                vec![Stmt::Return(Some(long(1)))]
            ),
            None,
            "a void method returns nothing to check"
        );
        let ret = |e: Expr| Body {
            stmts: vec![Stmt::Return(Some(e))],
            locals: vec![],
        };
        let scope_int = scope.with_return(&JType::INT);
        assert_eq!(
            check_types_with_fuel(&ret(long(1)), &scope_int, &mut Fuel::new(10_000))
                .map_err(|e| e.kind),
            Err(TypeErrorKind::Return)
        );
    });
}

/// Runs `f` on a thread with a 2 MiB stack (a rayon worker's) and fails when it takes
/// longer than `limit`. An exponential never finishes, so the limits are generous: the
/// machine running the tests is often loaded, and a debug build is slow.
fn bounded(limit: Duration, what: &str, f: impl FnOnce() + Send) {
    std::thread::scope(|s| {
        let t = Instant::now();
        std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn_scoped(s, f)
            .unwrap()
            .join()
            .unwrap();
        let took = t.elapsed();
        assert!(took < limit, "{what} took {took:?}");
    });
}

#[test]
fn hostile_nested_generic_calls_are_typed_in_linear_time() {
    generics("nested generic calls", |w| {
        let facts = w.facts();
        let g = w.ty(G);
        let st = InvokeKind::Static;
        let list_of = w.method(&format!("{G}->listOf([Ljava/lang/Object;)Ljava/util/List;"));
        let to_array = w.method(&format!(
            "{G}->toArray(Ljava/util/List;[Ljava/lang/Object;)[Ljava/lang/Object;"
        ));
        let raw = w.class("Ljava/util/List;");
        let ls = table(w, w.object());
        let scope = Scope::new(&facts, g).with_locals(&ls);
        // listOf(listOf(..listOf(s)..)): the variable-arity slot used to be typed twice per
        // level, 2^depth in all.
        let nest = |depth: usize| {
            let mut e = local(l::STRING, &ls);
            for _ in 0..depth {
                e = call(None, list_of, st, vec![e], raw.clone());
            }
            e
        };
        let list = |a: JType| w.generic("Ljava/util/List;", vec![arg(a)]);
        assert_eq!(java_type(&nest(3), &scope), list(list(list(w.string()))));
        bounded(Duration::from_secs(20), "40 nested listOf", || {
            let e = nest(40);
            let _ = java_type(&e, &scope);
            let body = Body {
                stmts: vec![Stmt::Declare {
                    local: LocalId(l::TARGET),
                    init: Some(e),
                }],
                locals: ls.clone(),
            };
            assert_eq!(check_types(&body, &scope), Ok(()));
        });
        // toArray(xs, toArray(xs, ..a..)) at depths verify accepts and past them.
        for depth in [150, 450] {
            bounded(
                Duration::from_secs(20),
                &format!("{depth} nested toArray"),
                || {
                    let mut e = local(l::STRINGS, &ls);
                    for _ in 0..depth {
                        e = call(
                            None,
                            to_array,
                            st,
                            vec![local(l::LIST_STRING, &ls), e],
                            w.object().array_of(),
                        );
                    }
                    if depth < 200 {
                        assert_eq!(java_type(&e, &scope), w.string().array_of());
                    }
                    let body = Body {
                        stmts: vec![Stmt::Declare {
                            local: LocalId(l::TARGET),
                            init: Some(e),
                        }],
                        locals: ls.clone(),
                    };
                    let r = check_types(&body, &scope);
                    if depth < 200 {
                        assert_eq!(r, Ok(()));
                    }
                    drop_nested(body.stmts);
                },
            );
        }
    });
}

/// Takes a deep chain of nested calls apart iteratively: the derived `Drop` recurses.
fn drop_nested(mut stmts: Vec<Stmt>) {
    let Some(Stmt::Declare { init: Some(e), .. }) = stmts.pop() else {
        return;
    };
    let mut cur = e;
    while let ExprKind::Call { mut args, .. } = cur.kind {
        match args.pop() {
            Some(next) => cur = next,
            None => break,
        }
    }
}

/// A unit of class `Generics` holding a static method `m` with the type parameters
/// `params` (each with its bounds), returning void.
fn unit_with_type_params(w: &World<'_>, m: MethodId, params: Vec<(&str, Vec<JType>)>) -> UnitAst {
    let mut method = MethodAst::new(m, MethodKind::Static, AccessFlags::STATIC, JType::VOID);
    method.type_params = params
        .into_iter()
        .map(|(name, bounds)| JTypeParam {
            name: name.into(),
            bounds,
        })
        .collect();
    let mut class = ClassAst::new(ClassId(0), w.ty(G), AccessFlags::PUBLIC);
    class.members.push(MemberAst::Method(method));
    UnitAst::new(ClassId(0), vec![class])
}

#[test]
fn hostile_type_variable_bounds_do_not_blow_up_subtyping() {
    generics("cyclic bounds", |w| {
        let facts = w.facts();
        let g = w.ty(G);
        let m = w.method(&format!("{G}->size(Ljava/util/List;)I"));
        let var = |i: u16, name: &str| JType::TypeVar {
            owner: JTypeVarOwner::Method(m),
            index: i,
            name: name.into(),
        };
        let integer = w.class("Ljava/lang/Integer;");
        // <N extends N & N>, <A extends B & B, B extends A & A>, and a chain of 64
        // variables each bounded by the next two (no cycle, 2^64 paths).
        let shapes: Vec<(&str, UnitAst, JType)> = vec![
            (
                "self",
                unit_with_type_params(w, m, vec![("N", vec![var(0, "N"), var(0, "N")])]),
                var(0, "N"),
            ),
            (
                "mutual",
                unit_with_type_params(
                    w,
                    m,
                    vec![
                        ("A", vec![var(1, "B"), var(1, "B")]),
                        ("B", vec![var(0, "A"), var(0, "A")]),
                    ],
                ),
                var(0, "A"),
            ),
            (
                "chain",
                unit_with_type_params(
                    w,
                    m,
                    (0..66u16)
                        .map(|i| {
                            let bounds = if i < 64 {
                                vec![var(i + 1, "V"), var(i + 2, "V")]
                            } else {
                                vec![integer.clone()]
                            };
                            ("V", bounds)
                        })
                        .collect(),
                ),
                var(0, "V"),
            ),
        ];
        for (what, unit, v) in &shapes {
            let ls = common::locals(&[v.clone(), w.string(), JType::BOOLEAN, w.object()]);
            let scope = Scope::new(&facts, g)
                .with_unit(unit)
                .with_method(m, true)
                .with_locals(&ls);
            bounded(Duration::from_secs(20), what, || {
                let c = cond(local(2, &ls), local(0, &ls), local(1, &ls));
                let _ = java_type(&c, &scope);
                let decl = |target: u32| Body {
                    stmts: vec![Stmt::Declare {
                        local: LocalId(target),
                        init: Some(local(0, &ls)),
                    }],
                    locals: ls.clone(),
                };
                let r = check_types(&decl(1), &scope).map_err(|e| e.kind);
                if *what == "chain" {
                    assert_eq!(r, Err(TypeErrorKind::Budget), "{what}: String = v");
                } else {
                    assert_eq!(r, Ok(()), "{what}: undecided, so not rejected");
                }
                assert_eq!(check_types(&decl(3), &scope), Ok(()), "{what}: Object = v");
            });
        }
    });
}

#[test]
fn hostile_type_variable_bounds_from_a_signature() {
    // tests/data/hostile.dex: `<N::TN;:TN;>(TN;Z)Ljava/lang/String;` and
    // `<A::TB;:TB;B::TA;:TA;>(TA;Z)Ljava/lang/String;`, kept by dexrs-types.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hostile.dex");
    let _ = with_program_at(&path, "signature bounds", |p| {
        let w = World::new(p);
        let facts = w.facts();
        let hostile = w.ty("Lp/Hostile;");
        for name in ["self", "pair"] {
            let m = w.method(&format!(
                "Lp/Hostile;->{name}(Ljava/lang/Object;Z)Ljava/lang/String;"
            ));
            assert!(w.sigs.ignored().is_empty());
            let bounds = w
                .sigs
                .type_param(dexrs_types::TypeVar {
                    owner: dexrs_types::TypeVarOwner::Method(m),
                    index: 0,
                })
                .map(|p| p.bounds.len());
            assert_eq!(bounds, Some(2), "{name}: the signature is kept");
            let v = JType::TypeVar {
                owner: JTypeVarOwner::Method(m),
                index: 0,
                name: "N".into(),
            };
            let ls = common::locals(&[v, w.string(), JType::BOOLEAN, w.object()]);
            let scope = Scope::new(&facts, hostile)
                .with_method(m, true)
                .with_locals(&ls);
            bounded(Duration::from_secs(20), name, || {
                let c = cond(local(2, &ls), local(0, &ls), local(1, &ls));
                let _ = java_type(&c, &scope);
                let decl = |target: u32| Body {
                    stmts: vec![Stmt::Declare {
                        local: LocalId(target),
                        init: Some(local(0, &ls)),
                    }],
                    locals: ls.clone(),
                };
                assert_eq!(check_types(&decl(1), &scope), Ok(()), "{name}: String = n");
                assert_eq!(check_types(&decl(3), &scope), Ok(()), "{name}: Object = n");
                let ret = scope.with_return(&ls[1].ty);
                let returned = Body {
                    stmts: vec![Stmt::Return(Some(local(0, &ls)))],
                    locals: ls.clone(),
                };
                assert_eq!(check_types(&returned, &ret), Ok(()), "{name}: return n");
            });
        }
    });
}

#[test]
fn hostile_large_classes_are_typed_without_scanning() {
    // One class with 60,000 static int fields and one method storing into each: every
    // field access looks the field up in the unit.
    generics("large class", |w| {
        let facts = w.facts();
        let n: u32 = 60_000;
        let m = w.method(&format!("{G}->size(Ljava/util/List;)I"));
        let mut class = ClassAst::new(ClassId(0), w.ty(G), AccessFlags::PUBLIC);
        for i in 0..n {
            class.members.push(MemberAst::Field(FieldAst::new(
                FieldId(1_000_000 + i),
                AccessFlags::STATIC,
                JType::INT,
            )));
        }
        let mut method = MethodAst::new(m, MethodKind::Static, AccessFlags::STATIC, JType::VOID);
        method.body.stmts = (0..n)
            .map(|i| {
                Stmt::Expr(assign(
                    field(None, FieldId(1_000_000 + i), JType::INT),
                    int(1),
                ))
            })
            .collect();
        // The last store is bad: `f = true`.
        method.body.stmts.push(Stmt::Expr(assign(
            field(None, FieldId(1_000_000), JType::INT),
            boolean(true),
        )));
        class.members.push(MemberAst::Method(method));
        let unit = UnitAst::new(ClassId(0), vec![class]);
        let (class, method) = unit.method(m).unwrap();
        bounded(Duration::from_secs(30), "60,000 stores", || {
            let scope = Scope::for_method(&facts, &unit, class, method);
            let e = check_types(&method.body, &scope).unwrap_err();
            assert_eq!(e.kind, TypeErrorKind::Assignment);
            assert_eq!(e.stmt, n);
            // The same with an index the unit's scopes share.
            let index = UnitIndex::new(&unit);
            let scope = Scope::for_method(&facts, &unit, class, method).with_index(&index);
            let e = check_types(&method.body, &scope).unwrap_err();
            assert_eq!(e.stmt, n);
        });
    });
}
