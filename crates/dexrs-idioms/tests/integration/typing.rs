//! `java_type` on hand-built expressions over the ids of real fixtures and the
//! platform-matched class set: every JLS rule it implements (literals, promotion, string
//! concatenation, shifts, comparisons, unary operators, the table of §15.25, member types
//! with substitution through the receiver's type arguments, method type parameters,
//! `this`, `super` and outer instances, class literals, arrays, `getClass`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::print_stderr,
    reason = "tests assert on inputs they built themselves"
)]

use super::common;

use common::{
    World, arg, bin, boolean, call, cast, cond, field, int, local, locals, long, null, string_lit,
    un, with_program,
};
use dexrs_ast::{
    Expr, ExprKind, JBinOp, JType, JTypeArg, JTypeVarOwner, JUnOp, LambdaBody, Literal,
};
use dexrs_idioms::{Scope, java_type, java_type_with_fuel};
use dexrs_ir::{Fuel, FuelExhausted};
use dexrs_model::{AccessFlags, ClassId, InvokeKind, Prim};

const G: &str = "Lfx/java/generics/Generics;";
const BOX: &str = "Lfx/java/generics/Generics$Box;";
const PAIR: &str = "Lfx/java/generics/Generics$Pair;";
const REF: &str = "Lfx/java/generics/Generics$Box$Ref;";

/// The local table every test of `generics` uses.
struct Types {
    byte: u32,
    short: u32,
    char_: u32,
    int: u32,
    long: u32,
    float: u32,
    double: u32,
    integer: u32,
    long_box: u32,
    boolean: u32,
    boolean_box: u32,
    string: u32,
    object: u32,
    list_string: u32,
    array_list_string: u32,
    raw_list: u32,
    map: u32,
    box_string: u32,
    box_number: u32,
    pair: u32,
    short_box: u32,
    byte_box: u32,
    double_box: u32,
    strings: u32,
    list_integer: u32,
    list_list_string: u32,
    function: u32,
    raw_function: u32,
    integers: u32,
    raw_box: u32,
    box_t: u32,
}

const T: Types = Types {
    byte: 0,
    short: 1,
    char_: 2,
    int: 3,
    long: 4,
    float: 5,
    double: 6,
    integer: 7,
    long_box: 8,
    boolean: 9,
    boolean_box: 10,
    string: 11,
    object: 12,
    list_string: 13,
    array_list_string: 14,
    raw_list: 15,
    map: 16,
    box_string: 17,
    box_number: 18,
    pair: 19,
    short_box: 20,
    byte_box: 21,
    double_box: 22,
    strings: 23,
    list_integer: 24,
    list_list_string: 25,
    function: 26,
    raw_function: 27,
    integers: 28,
    raw_box: 29,
    box_t: 30,
};

fn table(w: &World<'_>) -> Vec<dexrs_ast::LocalDecl> {
    let s = w.string();
    let integer = w.class("Ljava/lang/Integer;");
    let list_string = w.generic("Ljava/util/List;", vec![arg(s.clone())]);
    let box_t = JType::TypeVar {
        owner: JTypeVarOwner::Class(w.ty(BOX)),
        index: 0,
        name: "T".into(),
    };
    locals(&[
        JType::BYTE,
        JType::SHORT,
        JType::CHAR,
        JType::INT,
        JType::LONG,
        JType::FLOAT,
        JType::DOUBLE,
        integer.clone(),
        w.class("Ljava/lang/Long;"),
        JType::BOOLEAN,
        w.class("Ljava/lang/Boolean;"),
        s.clone(),
        w.object(),
        list_string.clone(),
        w.generic("Ljava/util/ArrayList;", vec![arg(s.clone())]),
        w.class("Ljava/util/List;"),
        w.generic(
            "Ljava/util/Map;",
            vec![
                arg(s.clone()),
                arg(w.generic("Ljava/util/List;", vec![arg(integer.clone())])),
            ],
        ),
        w.generic(BOX, vec![arg(s.clone())]),
        w.generic(BOX, vec![JTypeArg::Extends(w.class("Ljava/lang/Number;"))]),
        w.generic(PAIR, vec![arg(s.clone()), arg(integer.clone())]),
        w.class("Ljava/lang/Short;"),
        w.class("Ljava/lang/Byte;"),
        w.class("Ljava/lang/Double;"),
        s.clone().array_of(),
        w.generic("Ljava/util/List;", vec![arg(integer.clone())]),
        w.generic("Ljava/util/List;", vec![arg(list_string)]),
        w.generic(
            "Ljava/util/function/Function;",
            vec![arg(s.clone()), arg(integer.clone())],
        ),
        w.class("Ljava/util/function/Function;"),
        integer.array_of(),
        w.class(BOX),
        w.generic(BOX, vec![arg(box_t)]),
    ])
}

fn generics(test: &str, f: impl FnOnce(&World<'_>)) {
    let _ = with_program("java-generics", test, |p| {
        let w = World::new(p);
        f(&w);
    });
}

#[test]
fn literals_locals_and_simple_forms() {
    generics("literals", |w| {
        let facts = w.facts();
        let ls = table(w);
        let scope = Scope::new(&facts, w.ty(G)).with_locals(&ls);
        let ty = |e: &Expr| java_type(e, &scope);
        assert_eq!(ty(&int(1)), JType::INT);
        assert_eq!(ty(&long(1)), JType::LONG);
        assert_eq!(ty(&boolean(true)), JType::BOOLEAN);
        assert_eq!(ty(&Expr::lit(Literal::Char(65), JType::INT)), JType::CHAR);
        assert_eq!(ty(&Expr::lit(Literal::Byte(-5), JType::INT)), JType::BYTE);
        assert_eq!(ty(&Expr::lit(Literal::Short(5), JType::INT)), JType::SHORT);
        assert_eq!(
            ty(&Expr::lit(Literal::float(1.5), JType::INT)),
            JType::FLOAT
        );
        assert_eq!(
            ty(&Expr::lit(Literal::double(1.5), JType::INT)),
            JType::DOUBLE
        );
        assert_eq!(ty(&string_lit(w, "x")), w.string());
        assert_eq!(ty(&null()), JType::Null);
        assert_eq!(ty(&local(T.map, &ls)), ls[T.map as usize].ty);
        assert_eq!(
            ty(&Expr::synth(
                ExprKind::ArrayIndex {
                    arr: Box::new(local(T.strings, &ls)),
                    idx: Box::new(int(0)),
                },
                JType::Null
            )),
            w.string()
        );
        assert_eq!(
            ty(&Expr::synth(
                ExprKind::ArrayLength(Box::new(local(T.strings, &ls))),
                JType::Null
            )),
            JType::INT
        );
        assert_eq!(
            ty(&common::assign(local(T.long, &ls), int(1))),
            JType::LONG,
            "an assignment has its variable's type"
        );
        assert_eq!(ty(&cast(JType::SHORT, local(T.int, &ls))), JType::SHORT);
        assert_eq!(
            ty(&Expr::synth(
                ExprKind::InstanceOf {
                    e: Box::new(local(T.object, &ls)),
                    ty: w.string()
                },
                JType::Null
            )),
            JType::BOOLEAN
        );
        // A lambda's type is its target's: the one the expression carries.
        let fun = ls[T.function as usize].ty.clone();
        let lambda = Expr::synth(
            ExprKind::Lambda {
                params: vec![],
                typed_params: false,
                body: LambdaBody::Expr(Box::new(int(1))),
                origin: dexrs_ast::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
            },
            fun.clone(),
        );
        assert_eq!(ty(&lambda), fun);
        // Class literals: boxed primitives, Void, the erasure of a reference type.
        let class = |t: JType| Expr::synth(ExprKind::ClassLit(t), JType::Null);
        let class_of = |t: JType| w.generic("Ljava/lang/Class;", vec![arg(t)]);
        assert_eq!(
            ty(&class(JType::INT)),
            class_of(w.class("Ljava/lang/Integer;"))
        );
        assert_eq!(
            ty(&class(JType::VOID)),
            class_of(w.class("Ljava/lang/Void;"))
        );
        assert_eq!(ty(&class(w.string())), class_of(w.string()));
        assert_eq!(
            ty(&class(ls[T.list_string as usize].ty.clone())),
            class_of(w.class("Ljava/util/List;"))
        );
    });
}

#[test]
fn numeric_promotion_concatenation_shifts_and_comparisons() {
    generics("promotion", |w| {
        let facts = w.facts();
        let ls = table(w);
        let scope = Scope::new(&facts, w.ty(G)).with_locals(&ls);
        let l = |i| local(i, &ls);
        let ty = |e: &Expr| java_type(e, &scope);
        let b = |op, x, y| ty(&bin(op, x, y));
        // Binary numeric promotion (JLS §5.6), boxes unboxed first.
        assert_eq!(b(JBinOp::Add, l(T.byte), l(T.short)), JType::INT);
        assert_eq!(b(JBinOp::Mul, l(T.char_), l(T.char_)), JType::INT);
        assert_eq!(b(JBinOp::Sub, l(T.int), l(T.long)), JType::LONG);
        assert_eq!(b(JBinOp::Div, l(T.long), l(T.float)), JType::FLOAT);
        assert_eq!(b(JBinOp::Rem, l(T.float), l(T.double)), JType::DOUBLE);
        assert_eq!(b(JBinOp::Add, l(T.integer), l(T.int)), JType::INT);
        assert_eq!(b(JBinOp::Add, l(T.integer), l(T.long_box)), JType::LONG);
        // String concatenation (§15.18.1).
        assert_eq!(b(JBinOp::Add, l(T.string), l(T.int)), w.string());
        assert_eq!(b(JBinOp::Add, l(T.int), l(T.string)), w.string());
        assert_eq!(b(JBinOp::Add, l(T.object), string_lit(w, "x")), w.string());
        assert_eq!(b(JBinOp::Add, l(T.string), null()), w.string());
        // Shifts: the left operand's promoted type (§15.19).
        assert_eq!(b(JBinOp::Shl, l(T.long), l(T.int)), JType::LONG);
        assert_eq!(b(JBinOp::Shr, l(T.byte), l(T.long)), JType::INT);
        assert_eq!(b(JBinOp::Ushr, l(T.integer), int(2)), JType::INT);
        // Comparisons and conditional operators are boolean.
        assert_eq!(b(JBinOp::Lt, l(T.int), l(T.long)), JType::BOOLEAN);
        assert_eq!(b(JBinOp::Eq, l(T.object), null()), JType::BOOLEAN);
        assert_eq!(
            b(JBinOp::CondAnd, l(T.boolean), l(T.boolean_box)),
            JType::BOOLEAN
        );
        // `&`, `|`, `^`: boolean on booleans, promotion on integers (§15.22).
        assert_eq!(
            b(JBinOp::And, l(T.boolean), l(T.boolean_box)),
            JType::BOOLEAN
        );
        assert_eq!(b(JBinOp::Or, l(T.int), l(T.long)), JType::LONG);
        assert_eq!(b(JBinOp::Xor, l(T.char_), l(T.byte)), JType::INT);
        // Unary operators (§15.15).
        assert_eq!(ty(&un(JUnOp::Neg, l(T.byte))), JType::INT);
        assert_eq!(ty(&un(JUnOp::BitNot, l(T.char_))), JType::INT);
        assert_eq!(ty(&un(JUnOp::Plus, l(T.short))), JType::INT);
        assert_eq!(ty(&un(JUnOp::Neg, l(T.double))), JType::DOUBLE);
        assert_eq!(ty(&un(JUnOp::Neg, l(T.integer))), JType::INT);
        assert_eq!(ty(&un(JUnOp::Not, l(T.boolean_box))), JType::BOOLEAN);
        assert_eq!(
            ty(&un(JUnOp::PostInc, l(T.integer))),
            w.class("Ljava/lang/Integer;"),
            "an increment has its variable's type"
        );
        assert_eq!(ty(&un(JUnOp::PreDec, l(T.byte))), JType::BYTE);
    });
}

#[test]
fn conditional_expressions_follow_the_table_of_15_25() {
    generics("conditional", |w| {
        let facts = w.facts();
        let ls = table(w);
        let scope = Scope::new(&facts, w.ty(G)).with_locals(&ls);
        let l = |i| local(i, &ls);
        let c = |t, e| java_type(&cond(l(T.boolean), t, e), &scope);
        let integer = w.class("Ljava/lang/Integer;");
        // The same type.
        assert_eq!(c(l(T.string), l(T.string)), w.string());
        // Boolean conditionals.
        assert_eq!(c(l(T.boolean), l(T.boolean_box)), JType::BOOLEAN);
        assert_eq!(
            c(l(T.boolean_box), l(T.boolean_box)),
            w.class("Ljava/lang/Boolean;")
        );
        // Numeric conditionals: a primitive and its box.
        assert_eq!(c(l(T.int), l(T.integer)), JType::INT);
        assert_eq!(c(l(T.integer), l(T.int)), JType::INT);
        // byte and short, boxed or not.
        assert_eq!(c(l(T.byte), l(T.short)), JType::SHORT);
        assert_eq!(c(l(T.byte_box), l(T.short)), JType::SHORT);
        assert_eq!(c(l(T.short), l(T.byte)), JType::SHORT);
        // A narrow type and an int constant it can represent, either side, boxed or not.
        assert_eq!(c(l(T.byte), int(100)), JType::BYTE);
        assert_eq!(c(int(100), l(T.byte)), JType::BYTE);
        assert_eq!(c(l(T.byte), int(200)), JType::INT);
        assert_eq!(c(l(T.char_), int(65)), JType::CHAR);
        assert_eq!(c(l(T.char_), int(-1)), JType::INT);
        assert_eq!(c(l(T.short_box), int(5)), JType::SHORT);
        assert_eq!(
            c(l(T.byte), bin(JBinOp::Add, int(100), int(27))),
            JType::BYTE,
            "a constant expression, not only a literal"
        );
        assert_eq!(
            c(l(T.byte), bin(JBinOp::Add, int(100), int(28))),
            JType::INT
        );
        assert_eq!(c(l(T.byte), l(T.int)), JType::INT, "not a constant");
        // Otherwise binary numeric promotion.
        assert_eq!(c(l(T.int), l(T.long)), JType::LONG);
        assert_eq!(c(l(T.integer), l(T.double_box)), JType::DOUBLE);
        assert_eq!(c(l(T.char_), l(T.int)), JType::INT);
        assert_eq!(c(l(T.char_), l(T.byte)), JType::INT);
        // Reference conditionals: lub of the boxed operands.
        assert_eq!(c(l(T.int), null()), integer);
        assert_eq!(c(null(), l(T.string)), w.string());
        assert_eq!(
            c(l(T.array_list_string), l(T.list_string)),
            ls[T.list_string as usize].ty
        );
        assert_eq!(
            c(l(T.integer), l(T.long_box)),
            JType::LONG,
            "two numeric boxes"
        );
        assert_eq!(c(l(T.integer), l(T.string)), w.object());
        assert_eq!(
            c(l(T.integer), l(T.double_box)),
            JType::DOUBLE,
            "Integer and Double are a numeric conditional"
        );
        assert_eq!(
            c(l(T.integer), l(T.object)),
            w.object(),
            "Object is a supertype of Integer"
        );
    });
}

#[test]
fn members_substitute_the_receivers_type_arguments() {
    generics("members", |w| {
        let facts = w.facts();
        let ls = table(w);
        let scope = Scope::new(&facts, w.ty(G)).with_locals(&ls);
        let l = |i| local(i, &ls);
        let ty = |e: &Expr| java_type(e, &scope);
        let object = w.object();
        let integer = w.class("Ljava/lang/Integer;");
        let get = w.method("Ljava/util/List;->get(I)Ljava/lang/Object;");
        let iface = InvokeKind::Interface;
        assert_eq!(
            ty(&call(
                Some(l(T.list_string)),
                get,
                iface,
                vec![int(0)],
                object.clone()
            )),
            w.string()
        );
        assert_eq!(
            ty(&call(
                Some(l(T.array_list_string)),
                get,
                iface,
                vec![int(0)],
                object.clone()
            )),
            w.string(),
            "the receiver's view of the declaring interface"
        );
        assert_eq!(
            ty(&call(
                Some(l(T.raw_list)),
                get,
                iface,
                vec![int(0)],
                object.clone()
            )),
            object,
            "a raw receiver gives the erasure"
        );
        let put = w
            .method("Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;");
        assert_eq!(
            ty(&call(
                Some(l(T.map)),
                put,
                iface,
                vec![l(T.string), null()],
                object.clone()
            )),
            w.generic("Ljava/util/List;", vec![arg(integer.clone())])
        );
        let iterator = w.method("Ljava/util/List;->iterator()Ljava/util/Iterator;");
        let next = w.method("Ljava/util/Iterator;->next()Ljava/lang/Object;");
        let it = call(
            Some(l(T.list_string)),
            iterator,
            iface,
            vec![],
            w.class("Ljava/util/Iterator;"),
        );
        assert_eq!(
            ty(&it),
            w.generic("Ljava/util/Iterator;", vec![arg(w.string())])
        );
        assert_eq!(
            ty(&call(Some(it), next, iface, vec![], object.clone())),
            w.string()
        );
        let box_get = w.method(&format!("{BOX}->get()Ljava/lang/Object;"));
        let virt = InvokeKind::Virtual;
        assert_eq!(
            ty(&call(
                Some(l(T.box_string)),
                box_get,
                virt,
                vec![],
                object.clone()
            )),
            w.string()
        );
        assert_eq!(
            ty(&call(
                Some(l(T.box_number)),
                box_get,
                virt,
                vec![],
                object.clone()
            )),
            w.class("Ljava/lang/Number;"),
            "a wildcard argument gives its bound at a type position"
        );
        assert_eq!(
            ty(&call(
                Some(l(T.raw_box)),
                box_get,
                virt,
                vec![],
                object.clone()
            )),
            object
        );
        // An inherited method seen through a subclass's generic superclass.
        let pair_get = w.method(&format!("{PAIR}->get()Ljava/lang/Object;"));
        assert_eq!(
            ty(&call(
                Some(l(T.pair)),
                pair_get,
                virt,
                vec![],
                object.clone()
            )),
            w.string()
        );
        // Fields.
        let second = w.field(&format!("{PAIR}->second:Ljava/lang/Object;"));
        assert_eq!(ty(&field(Some(l(T.pair)), second, object.clone())), integer);
        let value = w.field(&format!("{BOX}->value:Ljava/lang/Object;"));
        assert_eq!(
            ty(&field(Some(l(T.box_string)), value, object.clone())),
            w.string()
        );
        assert_eq!(
            ty(&field(Some(l(T.raw_box)), value, object.clone())),
            object
        );
        // A type naming a variable out of scope is erased: Box's T is not in scope in
        // Generics.
        assert_eq!(ty(&field(Some(l(T.box_t)), value, object.clone())), object);
        let names = w.field(&format!("{G}->names:Ljava/util/List;"));
        let this = Expr::synth(ExprKind::This, w.class(G));
        assert_eq!(
            ty(&field(Some(this), names, w.class("Ljava/util/List;"))),
            ls[T.list_string as usize].ty
        );
    });
}

#[test]
fn method_type_parameters_are_inferred_from_the_arguments() {
    generics("method type parameters", |w| {
        let facts = w.facts();
        let ls = table(w);
        let scope = Scope::new(&facts, w.ty(G)).with_locals(&ls);
        let l = |i| local(i, &ls);
        let ty = |e: &Expr| java_type(e, &scope);
        let integer = w.class("Ljava/lang/Integer;");
        let list_of = |t: JType| w.generic("Ljava/util/List;", vec![arg(t)]);
        let st = InvokeKind::Static;
        let max = w.method(&format!("{G}->max(Ljava/util/List;)Ljava/lang/Comparable;"));
        assert_eq!(
            ty(&call(
                None,
                max,
                st,
                vec![l(T.list_integer)],
                w.class("Ljava/lang/Comparable;")
            )),
            integer
        );
        let list_of_m = w.method(&format!("{G}->listOf([Ljava/lang/Object;)Ljava/util/List;"));
        let raw_list = w.class("Ljava/util/List;");
        assert_eq!(
            ty(&call(
                None,
                list_of_m,
                st,
                vec![l(T.integer), l(T.integer)],
                raw_list.clone()
            )),
            list_of(integer.clone()),
            "variable arity: each argument binds T"
        );
        assert_eq!(
            ty(&call(
                None,
                list_of_m,
                st,
                vec![int(1), int(2)],
                raw_list.clone()
            )),
            list_of(integer.clone()),
            "a primitive argument binds its box"
        );
        assert_eq!(
            ty(&call(
                None,
                list_of_m,
                st,
                vec![l(T.integers)],
                raw_list.clone()
            )),
            list_of(integer.clone()),
            "an array passed to the variable-arity parameter"
        );
        let explicit = Expr::synth(
            ExprKind::Call {
                recv: None,
                target: dexrs_ir::InvokeTarget::Method(list_of_m),
                kind: st,
                type_args: vec![integer.clone()],
                args: vec![],
            },
            raw_list.clone(),
        );
        assert_eq!(
            ty(&explicit),
            list_of(integer.clone()),
            "explicit type arguments"
        );
        assert_eq!(
            ty(&call(None, list_of_m, st, vec![], raw_list.clone())),
            raw_list,
            "an unbound variable in a type argument leaves the class raw"
        );
        let to_array = w.method(&format!(
            "{G}->toArray(Ljava/util/List;[Ljava/lang/Object;)[Ljava/lang/Object;"
        ));
        assert_eq!(
            ty(&call(
                None,
                to_array,
                st,
                vec![l(T.list_integer), l(T.integers)],
                w.object().array_of()
            )),
            integer.clone().array_of()
        );
        let index = w.method(&format!("{G}->index(Ljava/util/List;)Ljava/util/Map;"));
        assert_eq!(
            ty(&call(
                None,
                index,
                st,
                vec![l(T.list_list_string)],
                w.class("Ljava/util/Map;")
            )),
            w.class("Ljava/util/Map;"),
            "K stays unbound: Map<K, V> is raw"
        );
        let map = w.method(&format!(
            "{BOX}->map(Ljava/util/function/Function;)L{};",
            &BOX[1..BOX.len() - 1]
        ));
        assert_eq!(
            ty(&call(
                Some(l(T.box_string)),
                map,
                InvokeKind::Virtual,
                vec![l(T.function)],
                w.class(BOX)
            )),
            w.generic(BOX, vec![arg(integer.clone())]),
            "R from Function<? super T, ? extends R>"
        );
        assert_eq!(
            ty(&call(
                Some(l(T.box_string)),
                map,
                InvokeKind::Virtual,
                vec![l(T.raw_function)],
                w.class(BOX)
            )),
            w.class(BOX),
            "a raw argument binds nothing"
        );
    });
}

#[test]
fn this_super_and_outer_instances() {
    generics("this and super", |w| {
        let facts = w.facts();
        let box_t = JType::TypeVar {
            owner: JTypeVarOwner::Class(w.ty(BOX)),
            index: 0,
            name: "T".into(),
        };
        let this = |c: &str| Expr::synth(ExprKind::This, w.class(c));
        let scope = Scope::new(&facts, w.ty(BOX));
        assert_eq!(
            java_type(&this(BOX), &scope),
            w.generic(BOX, vec![arg(box_t.clone())])
        );
        let value = w.field(&format!("{BOX}->value:Ljava/lang/Object;"));
        assert_eq!(
            java_type(&field(Some(this(BOX)), value, w.object()), &scope),
            box_t
        );
        let pair = Scope::new(&facts, w.ty(PAIR));
        let a = JType::TypeVar {
            owner: JTypeVarOwner::Class(w.ty(PAIR)),
            index: 0,
            name: "A".into(),
        };
        assert_eq!(
            java_type(&Expr::synth(ExprKind::Super, JType::Null), &pair),
            w.generic(BOX, vec![arg(a.clone())])
        );
        let box_get = w.method(&format!("{BOX}->get()Ljava/lang/Object;"));
        let sup = Expr::synth(ExprKind::Super, JType::Null);
        assert_eq!(
            java_type(
                &call(Some(sup), box_get, InvokeKind::Super, vec![], w.object()),
                &pair
            ),
            a,
            "super.get() in Pair<A, B> extends Box<A>"
        );
        // In the inner class Box.Ref, Box.this and its field keep Box's T in scope.
        let inner = Scope::new(&facts, w.ty(REF));
        let outer = Expr::synth(ExprKind::OuterThis(w.ty(BOX)), w.class(BOX));
        assert_eq!(
            java_type(&outer, &inner),
            w.generic(BOX, vec![arg(box_t.clone())])
        );
        assert_eq!(
            java_type(&field(Some(outer), value, w.object()), &inner),
            box_t
        );
    });
}

#[test]
fn get_class_is_bounded_by_the_receivers_erasure() {
    let _ = with_program("java-java17.r8", "getClass", |p| {
        let w = World::new(p);
        let facts = w.facts();
        let ls = common::locals(&[
            w.string(),
            w.generic("Ljava/util/List;", vec![arg(w.string())]),
        ]);
        let scope = Scope::new(&facts, w.object().class_id().unwrap()).with_locals(&ls);
        let get_class = w.method("Ljava/lang/Object;->getClass()Ljava/lang/Class;");
        let class = w.class("Ljava/lang/Class;");
        let gc = |i| {
            call(
                Some(local(i, &ls)),
                get_class,
                InvokeKind::Virtual,
                vec![],
                class.clone(),
            )
        };
        assert_eq!(
            java_type(&gc(0), &scope),
            w.generic("Ljava/lang/Class;", vec![JTypeArg::Extends(w.string())])
        );
        assert_eq!(
            java_type(&gc(1), &scope),
            w.generic(
                "Ljava/lang/Class;",
                vec![JTypeArg::Extends(w.class("Ljava/util/List;"))]
            ),
            "the erasure of List<String>"
        );
    });
}

#[test]
fn what_the_rules_cannot_type_keeps_its_own_type() {
    generics("fallback", |w| {
        let facts = w.facts();
        let scope = Scope::new(&facts, w.ty(G));
        let carried = w.class("Ljava/lang/Runnable;");
        let raw = Expr::synth(
            ExprKind::MethodHandleConst(dexrs_model::MethodHandleId {
                dex: dexrs_model::DexId(0),
                index: dexrs_model::MethodHandleIdx(0),
            }),
            carried.clone(),
        );
        assert_eq!(java_type(&raw, &scope), carried);
        // A local outside the table.
        let stray = Expr::local(dexrs_ast::LocalId(99), JType::Prim(Prim::Short));
        assert_eq!(java_type(&stray, &scope), JType::SHORT);
    });
}

#[test]
fn an_interface_super_call_sees_the_interface_through_the_class() {
    // `class C implements Visitor<String>` calling `Visitor.super.visitAll(xs)` (printed so
    // because the method's reference names a direct superinterface): `List<String>`, as
    // javac types it, not the erasure through the superclass Object.
    generics("Iface.super", |w| {
        let facts = w.facts();
        let visitor = "Lfx/java/generics/Generics$Visitor;";
        let leaf = w.ty("Lfx/java/generics/Generics$Leaf;");
        let mut class = dexrs_ast::ClassAst::new(ClassId(0), leaf, AccessFlags::PUBLIC);
        class.interfaces = vec![w.generic(visitor, vec![arg(w.string())])];
        let unit = dexrs_ast::UnitAst::new(ClassId(0), vec![class]);
        let scope = Scope::new(&facts, leaf).with_unit(&unit);
        let visit_all = w.method(&format!(
            "{visitor}->visitAll(Ljava/util/List;)Ljava/util/List;"
        ));
        let sup = Expr::synth(ExprKind::Super, JType::Null);
        let e = call(
            Some(sup),
            visit_all,
            InvokeKind::Super,
            vec![null()],
            w.class("Ljava/util/List;"),
        );
        assert_eq!(
            java_type(&e, &scope),
            w.generic("Ljava/util/List;", vec![arg(w.string())])
        );
    });
}

#[test]
fn typing_with_fuel_charges_it_and_reports_running_out() {
    generics("fuel", |w| {
        let facts = w.facts();
        let ls = table(w);
        let scope = Scope::new(&facts, w.ty(G)).with_locals(&ls);
        let e = cond(local(T.boolean, &ls), local(T.integer, &ls), int(2));
        let mut fuel = Fuel::new(1_000);
        assert_eq!(java_type_with_fuel(&e, &scope, &mut fuel), Ok(JType::INT));
        let spent = 1_000 - fuel.remaining();
        assert!(spent > 0);
        assert_eq!(
            java_type_with_fuel(&e, &scope, &mut Fuel::new(spent)),
            Ok(JType::INT),
            "exactly enough"
        );
        let mut short = Fuel::new(spent - 1);
        assert_eq!(
            java_type_with_fuel(&e, &scope, &mut short),
            Err(FuelExhausted)
        );
        assert!(short.is_exhausted());
        assert_eq!(java_type(&e, &scope), JType::INT);
    });
}
