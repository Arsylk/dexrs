//! Positive and negative tests of each expression pass and of legalise on hand-built units,
//! with the semantic edge cases the conditions guard: a `char[]` in a concatenation, a
//! builder that may start from null, switches whose subject may be null, boxing that would
//! retype a conditional, narrowing in compound assignment, and a captured variable assigned
//! twice.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stderr,
    clippy::too_many_lines,
    reason = "tests assert on inputs they built themselves"
)]

use super::expr_common;

use std::collections::BTreeMap;

use dexrs_ast::{
    Case, CaseLabel, CatchClause, Expr, ExprKind, JBinOp, JType, JTypeArg, LabelId, LambdaBody,
    Literal, LocalId, MethodKind, Stmt, TryResource, UnitAst,
};
use dexrs_idioms::{LEGALISE, MethodThrows, UnitFacts};
use dexrs_model::{InvokeKind, MethodId};
use expr_common::hand::{
    Hand, assign, bin, body, call, cast, declare, inc, index, int, lift, local, new_obj, run,
};

const SB: &str = "Ljava/lang/StringBuilder;";

fn with(fixture: &str, class: &str, f: impl FnOnce(&Hand<'_>)) {
    with_throws(fixture, class, BTreeMap::new(), f);
}

fn with_throws(
    fixture: &str,
    class: &str,
    throws: BTreeMap<MethodId, MethodThrows>,
    f: impl FnOnce(&Hand<'_>),
) {
    expr_common::with_fixture(fixture, "expr_passes", |program| {
        let h = Hand::new(program, class, throws);
        f(&h);
    });
}

// ---------------------------------------------------------------------------------------
// String concat

/// `new StringBuilder().append(..)…toString()` of the given appends.
fn chain(h: &Hand<'_>, appends: Vec<(&str, Expr)>) -> Expr {
    let sb = h.class(SB);
    let mut cur = new_obj(sb.clone(), h.m(&format!("{SB}-><init>()V")), vec![]);
    for (d, a) in appends {
        let m = h.m(&format!("{SB}->append({d}){SB}"));
        cur = call(m, InvokeKind::Virtual, Some(cur), vec![a], sb.clone());
    }
    let ts = h.m(&format!("{SB}->toString()Ljava/lang/String;"));
    call(ts, InvokeKind::Virtual, Some(cur), vec![], h.string())
}

#[test]
fn concat_folds_a_builder_chain() {
    with("java-strings", "Lfx/java/strings/Strings;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let s = h.string();
        let m = h.m("Lfx/java/strings/Strings;->concat(Ljava/lang/String;IJCZLjava/lang/Object;DF)Ljava/lang/String;");
        let e = chain(
            h,
            vec![
                ("Ljava/lang/String;", local(0, s.clone())),
                ("I", local(1, JType::INT)),
                ("C", local(2, JType::CHAR)),
            ],
        );
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            s.clone(),
            vec![s.clone(), JType::INT, JType::CHAR],
            vec![],
            vec![Stmt::Return(Some(e))],
        );
        assert!(run("string concat", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("return str + i + c;"), "{java}");

        // An int first: `""` makes it a concatenation, not an addition.
        let e = chain(
            h,
            vec![("I", local(1, JType::INT)), ("C", local(2, JType::CHAR))],
        );
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            s.clone(),
            vec![s.clone(), JType::INT, JType::CHAR],
            vec![],
            vec![Stmt::Return(Some(e))],
        );
        assert!(run("string concat", &mut unit, &facts));
        assert!(
            h.java(&unit).contains("return \"\" + i + c;"),
            "{}",
            h.java(&unit)
        );

        // A char given to append(int) prints its number: the operand is cast.
        let e = chain(
            h,
            vec![
                ("Ljava/lang/String;", local(0, s.clone())),
                ("I", local(2, JType::CHAR)),
            ],
        );
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            s.clone(),
            vec![s.clone(), JType::INT, JType::CHAR],
            vec![],
            vec![Stmt::Return(Some(e))],
        );
        assert!(run("string concat", &mut unit, &facts));
        assert!(
            h.java(&unit).contains("return str + (int) c;"),
            "{}",
            h.java(&unit)
        );
    });
}

#[test]
fn concat_leaves_char_arrays_and_maybe_null_starts_alone() {
    with("java-strings", "Lfx/java/strings/Strings;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let s = h.string();
        let chars = JType::CHAR.array_of();
        let m = h.m("Lfx/java/strings/Strings;->builder(Ljava/lang/String;[C)Ljava/lang/String;");
        // append(char[]) appends the characters; `+` would append the array's toString().
        let e = chain(
            h,
            vec![
                ("Ljava/lang/String;", local(0, s.clone())),
                ("[C", local(1, chars.clone())),
            ],
        );
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            s.clone(),
            vec![s.clone(), chars.clone()],
            vec![],
            vec![Stmt::Return(Some(e))],
        );
        assert!(!run("string concat", &mut unit, &facts));
        assert!(h.java(&unit).contains(".append(arr)"), "{}", h.java(&unit));

        // new StringBuilder(int) is no concatenation.
        let sb = h.class(SB);
        let cap = new_obj(sb.clone(), h.m(&format!("{SB}-><init>(I)V")), vec![int(16)]);
        let app = call(
            h.m(&format!("{SB}->append(Ljava/lang/String;){SB}")),
            InvokeKind::Virtual,
            Some(cap),
            vec![local(0, s.clone())],
            sb,
        );
        let e = call(
            h.m(&format!("{SB}->toString()Ljava/lang/String;")),
            InvokeKind::Virtual,
            Some(app),
            vec![],
            s.clone(),
        );
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            s.clone(),
            vec![s.clone(), chars],
            vec![],
            vec![Stmt::Return(Some(e))],
        );
        assert!(!run("string concat", &mut unit, &facts));
    });
}

#[test]
fn concat_folds_the_statement_form_and_its_temporaries() {
    with("java-strings", "Lfx/java/strings/Strings;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let s = h.string();
        let sb = h.class(SB);
        let m = h.m("Lfx/java/strings/Strings;->repeat(Ljava/lang/String;I)Ljava/lang/String;");
        let len = h.m("Ljava/lang/String;->length()I");
        let append_s = h.m(&format!("{SB}->append(Ljava/lang/String;){SB}"));
        let append_i = h.m(&format!("{SB}->append(I){SB}"));
        // int t = s.length(); StringBuilder b = new StringBuilder(); b.append(s);
        // b.append(t); return b.toString();
        let stmts = vec![
            declare(
                2,
                call(
                    len,
                    InvokeKind::Virtual,
                    Some(local(0, s.clone())),
                    vec![],
                    JType::INT,
                ),
            ),
            declare(
                3,
                new_obj(sb.clone(), h.m(&format!("{SB}-><init>()V")), vec![]),
            ),
            Stmt::Expr(call(
                append_s,
                InvokeKind::Virtual,
                Some(local(3, sb.clone())),
                vec![local(0, s.clone())],
                sb.clone(),
            )),
            Stmt::Expr(call(
                append_i,
                InvokeKind::Virtual,
                Some(local(3, sb.clone())),
                vec![local(2, JType::INT)],
                sb.clone(),
            )),
            Stmt::Return(Some(call(
                h.m(&format!("{SB}->toString()Ljava/lang/String;")),
                InvokeKind::Virtual,
                Some(local(3, sb.clone())),
                vec![],
                s.clone(),
            ))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            s.clone(),
            vec![s.clone(), JType::INT],
            vec![JType::INT, sb],
            stmts,
        );
        assert!(run("string concat", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("return str + str.length();"), "{java}");
        assert_eq!(body(&unit).len(), 1);
    });
}

/// `StringBuilder b = new StringBuilder(); b.append(n); .. (count times) return
/// b.toString();`: d8's release form of a long concatenation (a `toString()` of a class with
/// many fields), in a unit of Strings.repeat(String, int).
fn release_chain_unit(h: &Hand<'_>, count: usize) -> UnitAst {
    let s = h.string();
    let sb = h.class(SB);
    let m = h.m("Lfx/java/strings/Strings;->repeat(Ljava/lang/String;I)Ljava/lang/String;");
    let append_i = h.m(&format!("{SB}->append(I){SB}"));
    let mut stmts = Vec::with_capacity(count + 2);
    stmts.push(declare(
        2,
        new_obj(sb.clone(), h.m(&format!("{SB}-><init>()V")), vec![]),
    ));
    for _ in 0..count {
        stmts.push(Stmt::Expr(call(
            append_i,
            InvokeKind::Virtual,
            Some(local(2, sb.clone())),
            vec![local(1, JType::INT)],
            sb.clone(),
        )));
    }
    stmts.push(Stmt::Return(Some(call(
        h.m(&format!("{SB}->toString()Ljava/lang/String;")),
        InvokeKind::Virtual,
        Some(local(2, sb.clone())),
        vec![],
        s.clone(),
    ))));
    h.unit(
        m,
        MethodKind::Static,
        s.clone(),
        vec![s, JType::INT],
        vec![sb],
        stmts,
    )
}

#[test]
fn concat_folds_no_chain_deeper_than_the_nesting_limit() {
    with("java-strings", "Lfx/java/strings/Strings;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        // 150 appends fold into one `+` of 151 levels, which verifies.
        let mut unit = release_chain_unit(h, 150);
        assert!(run("string concat", &mut unit, &facts));
        assert_eq!(body(&unit).len(), 1);
        let m = &unit.classes[0].members[0];
        let dexrs_ast::MemberAst::Method(m) = m else {
            panic!("method");
        };
        assert_eq!(dexrs_ast::verify(&m.body, MethodKind::Static), Ok(()));
        // 300 appends would nest past dexrs_ast::MAX_DEPTH (the method then fell to tier 3):
        // the statements stay, ordinary Java.
        let mut unit = release_chain_unit(h, 300);
        assert!(!run("string concat", &mut unit, &facts));
        assert_eq!(body(&unit).len(), 302);
        // 10,000 appends: no fold, and no tree deep enough to overflow the stack when the
        // driver, the guard or the printer clones, hashes, drops or prints the unit.
        let mut unit = release_chain_unit(h, 10_000);
        let report = dexrs_idioms::run_idioms(
            &mut unit,
            &facts,
            dexrs_idioms::IdiomTarget::Java,
            &mut dexrs_ir::Fuel::new(1 << 32),
        );
        assert!(!report.budget_exhausted);
        assert_eq!(body(&unit).len(), 10_002);
        assert!(h.java(&unit).contains(".append("));
    });
}

// ---------------------------------------------------------------------------------------
// String switch

/// `int i; L: { switch (s.hashCode()) { case H: if (!s.equals(lit)) break; i = k; break L;
/// .. default: } i = -1; } switch (i) { case k: return k; .. default: return -1; }`
fn string_switch_body(h: &Hand<'_>, cases: &[(&str, i32, i32)], guard: bool) -> Vec<Stmt> {
    let s = h.string();
    let hash = h.m("Ljava/lang/String;->hashCode()I");
    let equals = h.m("Ljava/lang/String;->equals(Ljava/lang/Object;)Z");
    let label = LabelId(0);
    let mut hash_cases = Vec::new();
    for (lit, key, index) in cases {
        let test = call(
            equals,
            InvokeKind::Virtual,
            Some(local(0, s.clone())),
            vec![h.s(lit)],
            JType::BOOLEAN,
        );
        hash_cases.push(Case {
            labels: vec![CaseLabel::Lit(Literal::Int(*key))],
            is_default: false,
            body: vec![
                Stmt::If {
                    cond: Expr::synth(
                        ExprKind::Unary {
                            op: dexrs_ast::JUnOp::Not,
                            e: Box::new(test),
                        },
                        JType::BOOLEAN,
                    ),
                    then: vec![Stmt::Break(None)],
                    else_: vec![],
                },
                assign(local(1, JType::INT), int(*index)),
                Stmt::Break(Some(label)),
            ],
        });
    }
    hash_cases.push(Case {
        labels: vec![],
        is_default: true,
        body: vec![],
    });
    let hash_switch = Stmt::Switch {
        subject: call(
            hash,
            InvokeKind::Virtual,
            Some(local(0, s.clone())),
            vec![],
            JType::INT,
        ),
        cases: hash_cases,
    };
    let inner = if guard {
        // A null check of its own: a null `s` skips the switch instead of throwing.
        Stmt::If {
            cond: bin(
                JBinOp::Ne,
                local(0, s.clone()),
                Expr::lit(Literal::Null, JType::Null),
                JType::BOOLEAN,
            ),
            then: vec![hash_switch],
            else_: vec![],
        }
    } else {
        hash_switch
    };
    let mut index_cases: Vec<Case> = cases
        .iter()
        .map(|(_, _, k)| Case {
            labels: vec![CaseLabel::Lit(Literal::Int(*k))],
            is_default: false,
            body: vec![Stmt::Return(Some(int(*k)))],
        })
        .collect();
    index_cases.push(Case {
        labels: vec![],
        is_default: true,
        body: vec![Stmt::Return(Some(int(-1)))],
    });
    vec![
        Stmt::Declare {
            local: LocalId(1),
            init: None,
        },
        Stmt::Labeled {
            label,
            stmt: Box::new(Stmt::Nested(vec![
                inner,
                assign(local(1, JType::INT), int(-1)),
            ])),
        },
        Stmt::Switch {
            subject: local(1, JType::INT),
            cases: index_cases,
        },
    ]
}

#[test]
fn string_switch_runs_the_hash_switch() {
    with("java-switches", "Lfx/java/switches/Switches;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let m = h.m("Lfx/java/switches/Switches;->onString(Ljava/lang/String;)I");
        // "Aa" and "BB" share the hash 2112.
        let body_stmts = string_switch_body(
            h,
            &[("one", 110_182, 0), ("Aa", 2112, 1), ("BB", 2112, 2)],
            false,
        );
        // The two colliding strings share a case: rebuild it as d8 does.
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![h.string()],
            vec![JType::INT],
            body_stmts,
        );
        assert!(run("string switch", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("switch (str) {"), "{java}");
        assert!(
            java.contains("case \"one\":")
                && java.contains("case \"Aa\":")
                && java.contains("case \"BB\":"),
            "{java}"
        );
        assert!(!java.contains("hashCode"), "{java}");
        assert!(
            !java.contains("int i;"),
            "the dead index declaration goes: {java}"
        );
    });
}

#[test]
fn string_switch_leaves_wrong_hashes_and_guarded_subjects_alone() {
    with("java-switches", "Lfx/java/switches/Switches;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let m = h.m("Lfx/java/switches/Switches;->onString(Ljava/lang/String;)I");
        // A null `s` skips the guarded hash switch; `switch (s)` would throw.
        let stmts = string_switch_body(h, &[("one", 110_182, 0)], true);
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![h.string()],
            vec![JType::INT],
            stmts,
        );
        assert!(!run("string switch", &mut unit, &facts));
        // A test under a key that is not the literal's hash is dead code: "one" never
        // reaches index 0, so `switch (s)` must send it where the original does, to the
        // default group, and the group of index 0 (which nothing reaches) goes.
        let stmts = string_switch_body(h, &[("one", 7, 0)], false);
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![h.string()],
            vec![JType::INT],
            stmts,
        );
        assert!(run("string switch", &mut unit, &facts));
        let java = h.java(&unit);
        let one = java.find("case \"one\":").expect("case \"one\"");
        assert!(
            java[one..].contains("return -1;") && !java.contains("return 0;"),
            "{java}"
        );
        // The index read elsewhere stays.
        let mut stmts = string_switch_body(h, &[("one", 110_182, 0)], false);
        stmts.push(Stmt::Return(Some(local(1, JType::INT))));
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![h.string()],
            vec![JType::INT],
            stmts,
        );
        assert!(!run("string switch", &mut unit, &facts));
    });
}

#[test]
fn string_switch_charges_an_attempt_that_fails_late() {
    with("java-switches", "Lfx/java/switches/Switches;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let m = h.m("Lfx/java/switches/Switches;->onString(Ljava/lang/String;)I");
        // 100 literals; the last one's case holds a statement the interpreter rejects, so
        // the attempt fails after every other run (before, none of it was charged).
        let names: Vec<String> = (0..100).map(|i| format!("lit{i}")).collect();
        let cases: Vec<(&str, i32, i32)> = names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let units: Vec<u16> = n.encode_utf16().collect();
                let hash = units
                    .iter()
                    .fold(0i32, |h, &c| h.wrapping_mul(31).wrapping_add(i32::from(c)));
                (n.as_str(), hash, i32::try_from(i).unwrap())
            })
            .collect();
        let mut stmts = string_switch_body(h, &cases, false);
        let Stmt::Labeled { stmt, .. } = &mut stmts[1] else {
            panic!("shape");
        };
        let Stmt::Nested(list) = &mut **stmt else {
            panic!("shape");
        };
        let Some(Stmt::Switch { cases: hash, .. }) = list.first_mut() else {
            panic!("shape");
        };
        hash[99].body.insert(1, Stmt::Return(Some(int(9))));
        let nodes = dexrs_idioms::walk::node_count(&stmts) as u64;
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![h.string()],
            vec![JType::INT],
            stmts,
        );
        let pass = dexrs_idioms::expr::passes()
            .into_iter()
            .find(|p| p.name() == "string switch")
            .unwrap();
        let mut fuel = dexrs_ir::Fuel::new(1 << 40);
        assert!(!pass.run(&mut unit, &facts, &mut fuel));
        let spent = (1u64 << 40) - fuel.remaining();
        // Beyond the copy and nesting walks of the body (3 visits), the hash region's walk and
        // at least two steps per literal.
        assert!(spent > 3 * nodes + 200, "{spent} for {nodes} nodes");
    });
}

// ---------------------------------------------------------------------------------------
// Enum switch

#[test]
fn enum_switch_maps_ordinals_through_clinit() {
    with("java-switches", "Lfx/java/switches/Switches;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let color = h.class("Lfx/java/switches/Switches$Color;");
        let m = h.m("Lfx/java/switches/Switches;->onEnum(Lfx/java/switches/Switches$Color;)I");
        let ordinal = h.m("Lfx/java/switches/Switches$Color;->ordinal()I");
        let sw = |keys: &[i32]| Stmt::Switch {
            subject: call(
                ordinal,
                InvokeKind::Virtual,
                Some(local(0, color.clone())),
                vec![],
                JType::INT,
            ),
            cases: keys
                .iter()
                .map(|k| Case {
                    labels: vec![CaseLabel::Lit(Literal::Int(*k))],
                    is_default: false,
                    body: vec![Stmt::Return(Some(int(*k)))],
                })
                .chain([Case {
                    labels: vec![],
                    is_default: true,
                    body: vec![Stmt::Return(Some(int(-1)))],
                }])
                .collect(),
        };
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![color.clone()],
            vec![],
            vec![sw(&[0, 1])],
        );
        assert!(run("enum switch", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(
            java.contains("switch (color) {")
                && java.contains("case RED:")
                && java.contains("case GREEN:"),
            "{java}"
        );
        // An ordinal no constant has: left alone.
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![color.clone()],
            vec![],
            vec![sw(&[0, 9])],
        );
        assert!(!run("enum switch", &mut unit, &facts));
    });
}

// ---------------------------------------------------------------------------------------
// Boxing

#[test]
fn boxing_drops_conversions_java_inserts() {
    with("java-java17", "Lfx/java/java17/Asserts;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let integer = h.class("Ljava/lang/Integer;");
        let object = h.class("Ljava/lang/Object;");
        let value_of = h.m("Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;");
        let int_value = h.m("Ljava/lang/Integer;->intValue()I");
        let m = h.m("Lfx/java/java17/Asserts;->checkedDivide(II)I");
        let stmts = vec![
            declare(
                2,
                call(
                    value_of,
                    InvokeKind::Static,
                    None,
                    vec![local(0, JType::INT)],
                    integer.clone(),
                ),
            ),
            declare(
                3,
                call(
                    int_value,
                    InvokeKind::Virtual,
                    Some(local(1, integer.clone())),
                    vec![],
                    JType::INT,
                ),
            ),
            Stmt::Return(Some(bin(
                JBinOp::Add,
                call(
                    int_value,
                    InvokeKind::Virtual,
                    Some(local(1, integer.clone())),
                    vec![],
                    JType::INT,
                ),
                local(3, JType::INT),
                JType::INT,
            ))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![JType::INT, integer.clone()],
            vec![object, JType::INT],
            stmts,
        );
        assert!(run("boxing", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(
            !java.contains("valueOf") && !java.contains("intValue"),
            "{java}"
        );
    });
}

#[test]
fn boxing_keeps_what_would_retype_or_compare_references() {
    with("java-java17", "Lfx/java/java17/Asserts;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let integer = h.class("Ljava/lang/Integer;");
        let value_of = h.m("Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;");
        let int_value = h.m("Ljava/lang/Integer;->intValue()I");
        let m = h.m("Lfx/java/java17/Asserts;->checkedDivide(II)I");
        // Integer r = c ? Integer.valueOf(x) : n; dropping the box makes the conditional
        // numeric, which unboxes a null n.
        let cond = Expr::synth(
            ExprKind::Cond {
                c: Box::new(local(0, JType::BOOLEAN)),
                t: Box::new(call(
                    value_of,
                    InvokeKind::Static,
                    None,
                    vec![local(1, JType::INT)],
                    integer.clone(),
                )),
                e: Box::new(local(2, integer.clone())),
            },
            integer.clone(),
        );
        // a.intValue() == b.intValue(): unboxing both would compare references.
        let eq = bin(
            JBinOp::Eq,
            call(
                int_value,
                InvokeKind::Virtual,
                Some(local(2, integer.clone())),
                vec![],
                JType::INT,
            ),
            call(
                int_value,
                InvokeKind::Virtual,
                Some(local(3, integer.clone())),
                vec![],
                JType::INT,
            ),
            JType::BOOLEAN,
        );
        let stmts = vec![
            declare(4, cond),
            Stmt::If {
                cond: eq,
                then: vec![Stmt::Return(Some(int(1)))],
                else_: vec![],
            },
            Stmt::Return(Some(int(0))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![JType::BOOLEAN, JType::INT, integer.clone(), integer.clone()],
            vec![integer],
            stmts,
        );
        run("boxing", &mut unit, &facts);
        let java = h.java(&unit);
        assert!(
            java.contains("Integer.valueOf(i)"),
            "the conditional keeps its box: {java}"
        );
        assert!(
            java.matches("intValue()").count() == 1,
            "one side keeps its unboxing: {java}"
        );
    });
}

// ---------------------------------------------------------------------------------------
// Compound assignment

#[test]
fn compound_assignment_and_increments() {
    with("java-java17", "Lfx/java/java17/Asserts;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let m = h.m("Lfx/java/java17/Asserts;->checkedDivide(II)I");
        let stmts = vec![
            assign(
                local(0, JType::INT),
                bin(
                    JBinOp::Mul,
                    local(0, JType::INT),
                    local(1, JType::INT),
                    JType::INT,
                ),
            ),
            assign(
                local(0, JType::INT),
                bin(JBinOp::Add, local(0, JType::INT), int(1), JType::INT),
            ),
            assign(
                local(0, JType::INT),
                bin(JBinOp::Add, local(0, JType::INT), int(-3), JType::INT),
            ),
            // byte: (byte) (b + 1) is the implicit narrowing of b++.
            assign(
                local(2, JType::BYTE),
                cast(
                    JType::BYTE,
                    bin(JBinOp::Add, local(2, JType::BYTE), int(1), JType::INT),
                ),
            ),
            Stmt::Return(Some(local(0, JType::INT))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![JType::INT, JType::INT],
            vec![JType::BYTE],
            stmts,
        );
        assert!(run("compound assignment", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("i *= i2;"), "{java}");
        assert!(java.contains("i++;"), "{java}");
        assert!(java.contains("i -= 3;"), "{java}");
        assert!(java.contains("b++;"), "{java}");
    });
}

#[test]
fn compound_assignment_keeps_other_narrowings_and_reordered_effects() {
    with("java-java17", "Lfx/java/java17/Asserts;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let m = h.m("Lfx/java/java17/Asserts;->checkedDivide(II)I");
        let abs = h.m("Ljava/lang/Math;->abs(I)I");
        let stmts = vec![
            // int x = (short) (x + 1): the cast is not x's type, `x += 1` would not narrow.
            assign(
                local(0, JType::INT),
                cast(
                    JType::SHORT,
                    bin(JBinOp::Add, local(0, JType::INT), int(1), JType::INT),
                ),
            ),
            // x = Math.abs(y) + x: commuting would read x before the call.
            assign(
                local(0, JType::INT),
                bin(
                    JBinOp::Add,
                    call(
                        abs,
                        InvokeKind::Static,
                        None,
                        vec![local(1, JType::INT)],
                        JType::INT,
                    ),
                    local(0, JType::INT),
                    JType::INT,
                ),
            ),
            // x = x - y does not commute.
            assign(
                local(1, JType::INT),
                bin(
                    JBinOp::Sub,
                    local(0, JType::INT),
                    local(1, JType::INT),
                    JType::INT,
                ),
            ),
            Stmt::Return(Some(local(0, JType::INT))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![JType::INT, JType::INT],
            vec![],
            stmts,
        );
        assert!(!run("compound assignment", &mut unit, &facts));
    });
}

// ---------------------------------------------------------------------------------------
// Array initialisers

fn new_int_array(n: i32) -> Expr {
    Expr::synth(
        ExprKind::NewArray {
            ty: JType::INT.array_of(),
            dims: vec![int(n)],
            init: None,
        },
        JType::INT.array_of(),
    )
}

#[test]
fn array_initialisers_fold_stores() {
    with("java-arrays", "Lfx/java/arrays/Arrays;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let arr = JType::INT.array_of();
        let m = h.m("Lfx/java/arrays/Arrays;->fillInts()[I");
        let store = |i: i32, v: Expr| assign(index(local(0, arr.clone()), int(i), JType::INT), v);
        let stmts = vec![
            declare(0, new_int_array(3)),
            store(0, int(1)),
            store(2, int(3)),
            Stmt::Return(Some(local(0, arr.clone()))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            arr.clone(),
            vec![],
            vec![arr.clone()],
            stmts,
        );
        assert!(run("array initialisers", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("return new int[]{1, 0, 3};"), "{java}");
    });
}

#[test]
fn array_initialisers_stop_where_the_array_escapes() {
    with("java-arrays", "Lfx/java/arrays/Arrays;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let arr = JType::INT.array_of();
        let m = h.m("Lfx/java/arrays/Arrays;->fillInts()[I");
        let abs = h.m("Ljava/lang/Character;->toUpperCase(C)C");
        let store = |i: i32, v: Expr| assign(index(local(0, arr.clone()), int(i), JType::INT), v);
        // a[1] = a[0] reads the array: the fold stops before it.
        let stmts = vec![
            declare(0, new_int_array(2)),
            store(0, int(1)),
            store(1, index(local(0, arr.clone()), int(0), JType::INT)),
            Stmt::Return(Some(local(0, arr.clone()))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            arr.clone(),
            vec![],
            vec![arr.clone()],
            stmts,
        );
        assert!(run("array initialisers", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(
            java.contains("{1, 0}") && java.contains("[1] = arr[0];"),
            "{java}"
        );
        // Stores out of order with effects keep their order.
        let call_abs = |x| {
            call(
                abs,
                InvokeKind::Static,
                None,
                vec![Expr::lit(Literal::Char(x), JType::CHAR)],
                JType::CHAR,
            )
        };
        let stmts = vec![
            declare(0, new_int_array(2)),
            store(1, call_abs(1)),
            store(0, call_abs(2)),
            Stmt::Return(Some(local(0, arr.clone()))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            arr.clone(),
            vec![],
            vec![arr.clone()],
            stmts,
        );
        assert!(!run("array initialisers", &mut unit, &facts));
    });
}

// ---------------------------------------------------------------------------------------
// Class literals

#[test]
fn class_literals_replace_type_fields() {
    with("java-types", "Lfx/java/types/Types;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let class = h.class("Ljava/lang/Class;");
        let m = h.m("Lfx/java/types/Types;->boolOps(ZZ)Z");
        let ty = h.f("Ljava/lang/Integer;->TYPE:Ljava/lang/Class;");
        let stmts = vec![Stmt::Return(Some(Expr::synth(
            ExprKind::Field {
                obj: None,
                field: ty,
            },
            class.clone(),
        )))];
        let mut unit = h.unit(m, MethodKind::Static, class, vec![], vec![], stmts);
        assert!(run("class literals", &mut unit, &facts));
        assert!(
            h.java(&unit).contains("return int.class;"),
            "{}",
            h.java(&unit)
        );
        assert!(
            !run("class literals", &mut unit, &facts),
            "nothing more to do"
        );
    });
}

// ---------------------------------------------------------------------------------------
// Assert

#[test]
fn assert_leaves_the_code_alone_without_an_assert_statement() {
    with("java-java17", "Lfx/java/java17/Asserts;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let m = h.m("Lfx/java/java17/Asserts;->positive(I)I");
        let disabled = h.f("Lfx/java/java17/Asserts;->$assertionsDisabled:Z");
        let stmts = vec![
            Stmt::If {
                cond: Expr::synth(
                    ExprKind::Unary {
                        op: dexrs_ast::JUnOp::Not,
                        e: Box::new(Expr::synth(
                            ExprKind::Field {
                                obj: None,
                                field: disabled,
                            },
                            JType::BOOLEAN,
                        )),
                    },
                    JType::BOOLEAN,
                ),
                then: vec![],
                else_: vec![],
            },
            Stmt::Return(Some(local(0, JType::INT))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![JType::INT],
            vec![],
            stmts,
        );
        assert!(!run("assert", &mut unit, &facts));
    });
}

// ---------------------------------------------------------------------------------------
// Try-with-resources

/// javac's expansion over resource local 0 (a parameter), body `i = r.value();`.
fn expansion(h: &Hand<'_>, body_extra: Vec<Stmt>, checked: bool) -> Vec<Stmt> {
    let res = h.class("Lfx/java/trycatch/TryCatch$Res;");
    let throwable = h.class("Ljava/lang/Throwable;");
    let value = h.m("Lfx/java/trycatch/TryCatch$Res;->value()I");
    let close = h.m("Lfx/java/trycatch/TryCatch$Res;->close()V");
    let add = h.m("Ljava/lang/Throwable;->addSuppressed(Ljava/lang/Throwable;)V");
    let r = || local(0, res.clone());
    let close_stmt = || {
        Stmt::Expr(call(
            close,
            InvokeKind::Virtual,
            Some(r()),
            vec![],
            JType::VOID,
        ))
    };
    let guarded = |s: Stmt| {
        if checked {
            Stmt::If {
                cond: bin(
                    JBinOp::Ne,
                    r(),
                    Expr::lit(Literal::Null, JType::Null),
                    JType::BOOLEAN,
                ),
                then: vec![s],
                else_: vec![],
            }
        } else {
            s
        }
    };
    let suppress = Stmt::Try {
        resources: vec![],
        body: vec![close_stmt()],
        catches: vec![CatchClause {
            types: vec![throwable.clone()],
            param: LocalId(3),
            body: vec![Stmt::Expr(call(
                add,
                InvokeKind::Virtual,
                Some(local(2, throwable.clone())),
                vec![local(3, throwable.clone())],
                JType::VOID,
            ))],
        }],
        finally: None,
    };
    let mut body = vec![assign(
        local(1, JType::INT),
        call(value, InvokeKind::Virtual, Some(r()), vec![], JType::INT),
    )];
    body.extend(body_extra);
    vec![
        Stmt::Declare {
            local: LocalId(1),
            init: None,
        },
        Stmt::Try {
            resources: vec![],
            body,
            catches: vec![CatchClause {
                types: vec![throwable.clone()],
                param: LocalId(2),
                body: vec![guarded(suppress), Stmt::Throw(local(2, throwable))],
            }],
            finally: None,
        },
        guarded(close_stmt()),
        Stmt::Return(Some(local(1, JType::INT))),
    ]
}

#[test]
fn try_with_resources_recognises_the_expansion() {
    with("java-trycatch", "Lfx/java/trycatch/TryCatch;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let res = h.class("Lfx/java/trycatch/TryCatch$Res;");
        let throwable = h.class("Ljava/lang/Throwable;");
        let m = h.m("Lfx/java/trycatch/TryCatch;->oneResource(Lfx/java/trycatch/TryCatch$Res;)I");
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![res.clone()],
            vec![JType::INT, throwable.clone(), throwable.clone()],
            expansion(h, vec![], true),
        );
        assert!(run("try-with-resources", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("try (res) {"), "{java}");
        assert!(
            !java.contains("addSuppressed") && !java.contains(".close()"),
            "{java}"
        );
        assert!(
            matches!(&body(&unit)[1], Stmt::Try { resources, .. } if resources == &vec![TryResource { local: LocalId(0), init: None }])
        );
    });
}

#[test]
fn try_with_resources_needs_a_body_without_jumps_and_a_null_check() {
    with("java-trycatch", "Lfx/java/trycatch/TryCatch;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let res = h.class("Lfx/java/trycatch/TryCatch$Res;");
        let throwable = h.class("Ljava/lang/Throwable;");
        let m = h.m("Lfx/java/trycatch/TryCatch;->oneResource(Lfx/java/trycatch/TryCatch$Res;)I");
        let locals = vec![JType::INT, throwable.clone(), throwable.clone()];
        // A return inside the body leaves without the one close after the statement.
        let stmts = expansion(h, vec![Stmt::Return(Some(int(0)))], true);
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![res.clone()],
            locals.clone(),
            stmts,
        );
        assert!(!run("try-with-resources", &mut unit, &facts));
        // No null check, and a resource that is not an instance creation: a null resource
        // would throw at the close, where the statement would skip it.
        let stmts = expansion(h, vec![], false);
        let mut unit = h.unit(m, MethodKind::Static, JType::INT, vec![res], locals, stmts);
        assert!(!run("try-with-resources", &mut unit, &facts));
    });
}

/// The extern call (`docs/DEOBF.md` §2.2) of method `name` with descriptor `descriptor` of
/// framework class `class`, on `recv`.
fn extern_call(
    class: dexrs_model::TypeId,
    name: &str,
    descriptor: &str,
    kind: InvokeKind,
    recv: Option<Expr>,
    ty: JType,
) -> Expr {
    Expr::synth(
        ExprKind::ExternCall {
            class,
            name: name.into(),
            descriptor: descriptor.into(),
            kind,
            recv: recv.map(Box::new),
            args: vec![],
            type_args: vec![],
        },
        ty,
    )
}

#[test]
fn try_with_resources_counts_an_extern_call_on_the_resource_as_its_dereference() {
    // R8 drops the normal exit's null check where the body dereferences the resource first;
    // an extern call on it (a framework method the program has no id for) dereferences it
    // like a call does.
    with("java-trycatch", "Lfx/java/trycatch/TryCatch;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let res = h.class("Lfx/java/trycatch/TryCatch$Res;");
        let throwable = h.class("Ljava/lang/Throwable;");
        let closeable = h.ty("Ljava/lang/AutoCloseable;");
        let m = h.m("Lfx/java/trycatch/TryCatch;->oneResource(Lfx/java/trycatch/TryCatch$Res;)I");
        let locals = vec![JType::INT, throwable.clone(), throwable];
        // The expansion with its null checks, the normal exit's then dropped, and the body's
        // first statement `r.close()` as an extern call (first) or a read of nothing.
        let shape = |first: Option<Expr>| {
            let mut stmts = expansion(h, vec![], true);
            if let Some(Stmt::If { then, .. }) = stmts.get(2).cloned() {
                stmts[2] = then[0].clone();
            }
            if let Some(Stmt::Try { body, .. }) = stmts.get_mut(1) {
                match first {
                    Some(e) => body.insert(0, Stmt::Expr(e)),
                    None => body.insert(0, assign(local(1, JType::INT), int(1))),
                }
            }
            stmts
        };
        let deref = extern_call(
            closeable,
            "close",
            "()V",
            InvokeKind::Interface,
            Some(local(0, res.clone())),
            JType::VOID,
        );
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![res.clone()],
            locals.clone(),
            shape(Some(deref)),
        );
        assert!(
            run("try-with-resources", &mut unit, &facts),
            "{}",
            h.java(&unit)
        );
        assert!(h.java(&unit).contains("try (res) {"), "{}", h.java(&unit));
        // Without the dereference first, a null resource would throw at the close the
        // statement skips: no statement.
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![res],
            locals,
            shape(None),
        );
        assert!(
            !run("try-with-resources", &mut unit, &facts),
            "{}",
            h.java(&unit)
        );
    });
}

#[test]
fn legalise_counts_what_an_extern_call_declares_for_a_catch_clause() {
    // `AutoCloseable.close()` declares Exception, a superclass of the IOException caught: as
    // a call, an extern call of it needs no `if (false) { throw (IOException) null; }`.
    with("java-trycatch", "Lfx/java/trycatch/TryCatch;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let res = h.class("Lfx/java/trycatch/TryCatch$Res;");
        let ioe = h.class("Ljava/io/IOException;");
        let closeable = h.ty("Ljava/lang/AutoCloseable;");
        let m = h.m("Lfx/java/trycatch/TryCatch;->oneResource(Lfx/java/trycatch/TryCatch$Res;)I");
        let stmts = vec![
            Stmt::Try {
                resources: vec![],
                body: vec![Stmt::Expr(extern_call(
                    closeable,
                    "close",
                    "()V",
                    InvokeKind::Interface,
                    Some(local(0, res.clone())),
                    JType::VOID,
                ))],
                catches: vec![CatchClause {
                    types: vec![ioe.clone()],
                    param: LocalId(1),
                    body: vec![Stmt::Return(Some(int(-1)))],
                }],
                finally: None,
            },
            Stmt::Return(Some(int(0))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![res],
            vec![ioe],
            stmts,
        );
        run(LEGALISE, &mut unit, &facts);
        assert!(!h.java(&unit).contains("if (false)"), "{}", h.java(&unit));
    });
}

// ---------------------------------------------------------------------------------------
// For loops and for-each

#[test]
fn for_loops_need_an_update_no_continue_skips() {
    with("java-loops", "Lfx/java/loops/Loops;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let m = h.m("Lfx/java/loops/Loops;->sumTo(I)I");
        let lt = |a, b| bin(JBinOp::Lt, a, b, JType::BOOLEAN);
        let loop_with = |extra: Vec<Stmt>| {
            let mut body = extra;
            body.push(assign(
                local(1, JType::INT),
                bin(
                    JBinOp::Add,
                    local(1, JType::INT),
                    local(2, JType::INT),
                    JType::INT,
                ),
            ));
            body.push(inc(local(2, JType::INT)));
            vec![
                declare(1, int(0)),
                declare(2, int(0)),
                Stmt::While {
                    cond: lt(local(2, JType::INT), local(0, JType::INT)),
                    body,
                    label: None,
                },
                Stmt::Return(Some(local(1, JType::INT))),
            ]
        };
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![JType::INT],
            vec![JType::INT, JType::INT],
            loop_with(vec![]),
        );
        assert!(run("for loops", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("for (int i3 = 0; i3 < i; i3++) {"), "{java}");
        // A continue would run the update in a for loop and skips it in the while loop.
        let cont = Stmt::If {
            cond: lt(local(0, JType::INT), int(3)),
            then: vec![Stmt::Continue(None)],
            else_: vec![],
        };
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![JType::INT],
            vec![JType::INT, JType::INT],
            loop_with(vec![cont]),
        );
        assert!(!run("for loops", &mut unit, &facts));
    });
}

#[test]
fn for_each_over_arrays_and_iterables() {
    with("java-loops", "Lfx/java/loops/Loops;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let longs = JType::LONG.array_of();
        let m = h.m("Lfx/java/loops/Loops;->totalLongs([J)J");
        // int len = xs.length; for (int i = 0; i < len; i++) { t += xs[i]; }
        let for_loop = |extra_read: bool| {
            let mut body = vec![Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(local(1, JType::LONG)),
                    op: Some(JBinOp::Add),
                    value: Box::new(index(
                        local(0, longs.clone()),
                        local(3, JType::INT),
                        JType::LONG,
                    )),
                },
                JType::LONG,
            ))];
            if extra_read {
                body.push(assign(
                    local(1, JType::LONG),
                    Expr::synth(
                        ExprKind::Cast {
                            ty: JType::LONG,
                            e: Box::new(local(3, JType::INT)),
                        },
                        JType::LONG,
                    ),
                ));
            }
            vec![
                declare(1, Expr::lit(Literal::Long(0), JType::LONG)),
                declare(
                    2,
                    Expr::synth(
                        ExprKind::ArrayLength(Box::new(local(0, longs.clone()))),
                        JType::INT,
                    ),
                ),
                Stmt::For {
                    init: vec![declare(3, int(0))],
                    cond: Some(bin(
                        JBinOp::Lt,
                        local(3, JType::INT),
                        local(2, JType::INT),
                        JType::BOOLEAN,
                    )),
                    update: vec![Expr::synth(
                        ExprKind::Unary {
                            op: dexrs_ast::JUnOp::PostInc,
                            e: Box::new(local(3, JType::INT)),
                        },
                        JType::INT,
                    )],
                    body,
                    label: None,
                },
                Stmt::Return(Some(local(1, JType::LONG))),
            ]
        };
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::LONG,
            vec![longs.clone()],
            vec![JType::LONG, JType::INT, JType::INT],
            for_loop(false),
        );
        assert!(run("for-each", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("for (long j2 : arr) {"), "{java}");
        // The index read in the body: it is no for-each.
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::LONG,
            vec![longs.clone()],
            vec![JType::LONG, JType::INT, JType::INT],
            for_loop(true),
        );
        assert!(!run("for-each", &mut unit, &facts));

        // Iterator<Integer> it = xs.iterator(); while (it.hasNext()) { t += ((Integer) it.next()).intValue(); }
        let list = h.program.symbols().lookup_type("Ljava/util/List;").unwrap();
        let integer = h.class("Ljava/lang/Integer;");
        let list_t = JType::generic(list, vec![JTypeArg::Type(integer.clone())]);
        let iter_t = JType::generic(
            h.ty("Ljava/util/Iterator;"),
            vec![JTypeArg::Type(integer.clone())],
        );
        let m = h.m("Lfx/java/loops/Loops;->total(Ljava/util/List;)I");
        let iterator = h.m("Ljava/util/List;->iterator()Ljava/util/Iterator;");
        let has_next = h.m("Ljava/util/Iterator;->hasNext()Z");
        let next = h.m("Ljava/util/Iterator;->next()Ljava/lang/Object;");
        let int_value = h.m("Ljava/lang/Integer;->intValue()I");
        let stmts = vec![
            declare(1, int(0)),
            declare(
                2,
                call(
                    iterator,
                    InvokeKind::Interface,
                    Some(local(0, list_t.clone())),
                    vec![],
                    iter_t.clone(),
                ),
            ),
            Stmt::While {
                cond: call(
                    has_next,
                    InvokeKind::Interface,
                    Some(local(2, iter_t.clone())),
                    vec![],
                    JType::BOOLEAN,
                ),
                body: vec![assign(
                    local(1, JType::INT),
                    bin(
                        JBinOp::Add,
                        local(1, JType::INT),
                        call(
                            int_value,
                            InvokeKind::Virtual,
                            Some(cast(
                                integer.clone(),
                                call(
                                    next,
                                    InvokeKind::Interface,
                                    Some(local(2, iter_t.clone())),
                                    vec![],
                                    h.class("Ljava/lang/Object;"),
                                ),
                            )),
                            vec![],
                            JType::INT,
                        ),
                        JType::INT,
                    ),
                )],
                label: None,
            },
            Stmt::Return(Some(local(1, JType::INT))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![list_t.clone()],
            vec![JType::INT, iter_t.clone()],
            stmts.clone(),
        );
        assert!(run("for-each", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(
            java.contains("for (Integer ") && java.contains(" : list) {"),
            "{java}"
        );
        // The iterator read after the loop: it is used by more than the loop.
        let mut stmts = stmts;
        let ret = stmts.pop().unwrap();
        stmts.push(Stmt::Expr(call(
            has_next,
            InvokeKind::Interface,
            Some(local(2, iter_t.clone())),
            vec![],
            JType::BOOLEAN,
        )));
        stmts.push(ret);
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![list_t],
            vec![JType::INT, iter_t],
            stmts,
        );
        assert!(!run("for-each", &mut unit, &facts));
    });
}

#[test]
fn for_each_keeps_the_declarations_conversion_over_a_raw_iterable() {
    // mobywatel b3.w.g: `Iterator<Integer> it = list.iterator(); while (it.hasNext()) {
    // Integer x = it.next(); t += x.intValue(); }` over a raw `List`: the loop's element is
    // an Object, so the declaration keeps the conversion as a cast, `Integer x = (Integer)
    // obj;`, which the bytecode's check-cast performed.
    with("java-loops", "Lfx/java/loops/Loops;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let list = h.program.symbols().lookup_type("Ljava/util/List;").unwrap();
        let integer = h.class("Ljava/lang/Integer;");
        let raw_list = JType::class(list);
        let iter_t = JType::generic(
            h.ty("Ljava/util/Iterator;"),
            vec![JTypeArg::Type(integer.clone())],
        );
        let m = h.m("Lfx/java/loops/Loops;->total(Ljava/util/List;)I");
        let iterator = h.m("Ljava/util/List;->iterator()Ljava/util/Iterator;");
        let has_next = h.m("Ljava/util/Iterator;->hasNext()Z");
        let next = h.m("Ljava/util/Iterator;->next()Ljava/lang/Object;");
        let int_value = h.m("Ljava/lang/Integer;->intValue()I");
        let stmts = vec![
            declare(1, int(0)),
            declare(
                2,
                call(
                    iterator,
                    InvokeKind::Interface,
                    Some(local(0, raw_list.clone())),
                    vec![],
                    iter_t.clone(),
                ),
            ),
            Stmt::While {
                cond: call(
                    has_next,
                    InvokeKind::Interface,
                    Some(local(2, iter_t.clone())),
                    vec![],
                    JType::BOOLEAN,
                ),
                body: vec![
                    declare(
                        3,
                        call(
                            next,
                            InvokeKind::Interface,
                            Some(local(2, iter_t.clone())),
                            vec![],
                            integer.clone(),
                        ),
                    ),
                    assign(
                        local(1, JType::INT),
                        bin(
                            JBinOp::Add,
                            local(1, JType::INT),
                            call(
                                int_value,
                                InvokeKind::Virtual,
                                Some(local(3, integer.clone())),
                                vec![],
                                JType::INT,
                            ),
                            JType::INT,
                        ),
                    ),
                ],
                label: None,
            },
            Stmt::Return(Some(local(1, JType::INT))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![raw_list],
            vec![JType::INT, iter_t, integer],
            stmts,
        );
        assert!(run("for-each", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("for (Object "), "{java}");
        assert!(java.contains(" = (Integer) obj;"), "{java}");
    });
}

// ---------------------------------------------------------------------------------------
// Generic casts

#[test]
fn generic_casts_drop_restated_erasures_only() {
    with("java-generics", "Lfx/java/generics/Generics;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let list = h.ty("Ljava/util/List;");
        let string = h.string();
        let object = h.class("Ljava/lang/Object;");
        let list_s = JType::generic(list, vec![JTypeArg::Type(string.clone())]);
        let get = h.m("Ljava/util/List;->get(I)Ljava/lang/Object;");
        let m = h.m("Lfx/java/generics/Generics;->fill(Ljava/util/List;I)V");
        let got = || {
            call(
                get,
                InvokeKind::Interface,
                Some(local(0, list_s.clone())),
                vec![int(0)],
                object.clone(),
            )
        };
        let stmts = vec![
            declare(2, cast(string.clone(), got())),
            declare(3, cast(string.clone(), local(1, object.clone()))),
            Stmt::Return(Some(int(0))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![list_s.clone(), object.clone()],
            vec![string.clone(), string],
            stmts,
        );
        assert!(run("generic casts", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("= list.get(0);"), "{java}");
        assert!(
            java.contains("= (String) obj;"),
            "a real cast stays: {java}"
        );
    });
}

#[test]
fn generic_casts_keeps_erasure_cast_in_null_comparison_and_object_slot() {
    with("java-generics", "Lfx/java/generics/Generics;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let list = h.ty("Ljava/util/List;");
        let string = h.string();
        let object = h.class("Ljava/lang/Object;");
        let list_s = JType::generic(list, vec![JTypeArg::Type(string.clone())]);
        let get = h.m("Ljava/util/List;->get(I)Ljava/lang/Object;");
        let m = h.m("Lfx/java/generics/Generics;->fill(Ljava/util/List;I)V");
        let got = || {
            call(
                get,
                InvokeKind::Interface,
                Some(local(0, list_s.clone())),
                vec![int(0)],
                object.clone(),
            )
        };
        let eq_null = Expr::new(
            ExprKind::Binary {
                op: dexrs_ast::JBinOp::Eq,
                l: Box::new(cast(string.clone(), got())),
                r: Box::new(Expr::lit(Literal::Null, JType::Null)),
            },
            JType::BOOLEAN,
            None,
        );
        let stmts = vec![
            Stmt::If {
                cond: eq_null,
                then: vec![Stmt::Return(Some(int(1)))],
                else_: vec![],
            },
            declare(1, cast(string.clone(), got())),
            declare(2, cast(string.clone(), got())),
            Stmt::Return(Some(int(0))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![list_s.clone()],
            vec![object, string],
            stmts,
        );
        assert!(run("generic casts", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(
            java.contains("if (((String) list.get(0)) == null)")
                || java.contains("if ((String) list.get(0) == null)"),
            "erasure cast in == null must stay so javac keeps checkcast: {java}"
        );
        assert!(
            java.contains("Object obj = (String) list.get(0);"),
            "erasure cast in Object slot must stay so javac keeps checkcast: {java}"
        );
        assert!(
            java.contains("String str = list.get(0);"),
            "erasure cast in String slot is still dropped because javac re-emits checkcast: {java}"
        );
    });
}

// ---------------------------------------------------------------------------------------
// Legalise

#[test]
fn legalise_narrows_slots_and_tests_ints_as_booleans() {
    with("java-java17", "Lfx/java/java17/Asserts;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let m = h.m("Lfx/java/java17/Asserts;->checkedDivide(II)I");
        let stmts = vec![
            declare(2, local(0, JType::INT)),
            Stmt::If {
                cond: local(1, JType::INT),
                then: vec![Stmt::Return(Some(int(1)))],
                else_: vec![],
            },
            declare(3, int(5)),
            Stmt::Return(Some(local(2, JType::BYTE))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![JType::INT, JType::INT],
            vec![JType::BYTE, JType::BYTE],
            stmts,
        );
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("= (byte) i;"), "{java}");
        assert!(java.contains("if (i2 != 0) {"), "{java}");
        assert!(
            !java.contains("(byte) 5"),
            "a fitting constant needs no cast: {java}"
        );
        assert!(!run(LEGALISE, &mut unit, &facts), "legalise is idempotent");
    });
}

#[test]
fn legalise_casts_ambiguous_null_arguments() {
    with("java-strings", "Lfx/java/strings/Strings;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let sb = h.class(SB);
        let m = h.m("Lfx/java/strings/Strings;->repeat(Ljava/lang/String;I)Ljava/lang/String;");
        let append = h.m(&format!("{SB}->append(Ljava/lang/String;){SB}"));
        let stmts = vec![
            Stmt::Expr(call(
                append,
                InvokeKind::Virtual,
                Some(local(2, sb.clone())),
                vec![Expr::lit(Literal::Null, JType::Null)],
                sb.clone(),
            )),
            Stmt::Expr(call(
                append,
                InvokeKind::Virtual,
                Some(local(2, sb.clone())),
                vec![local(0, h.string())],
                sb.clone(),
            )),
            Stmt::Return(Some(h.s(""))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            h.string(),
            vec![h.string(), JType::INT],
            vec![sb],
            stmts,
        );
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("append((String) null)"), "{java}");
        assert!(
            java.contains("append(str)"),
            "an exact argument needs no cast: {java}"
        );
    });
}

#[test]
fn legalise_copies_a_captured_variable_assigned_twice() {
    with("java-java17", "Lfx/java/java17/Asserts;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let runnable = h.class("Ljava/lang/Runnable;");
        let abs = h.m("Ljava/lang/Math;->abs(I)I");
        let m = h
            .program
            .symbols()
            .method_ids()
            .find(|m| {
                let s = h.program.symbols().get_method(*m).unwrap();
                h.program.symbols().type_desc(s.class) == "Lfx/java/java17/Asserts;"
                    && h.program.symbols().get_string(s.name) != Some("<init>")
                    && h.program.symbols().get_string(s.name) != Some("<clinit>")
            })
            .unwrap();
        let lambda = Expr::synth(
            ExprKind::Lambda {
                params: vec![],
                typed_params: false,
                body: LambdaBody::Expr(Box::new(call(
                    abs,
                    InvokeKind::Static,
                    None,
                    vec![local(0, JType::INT)],
                    JType::INT,
                ))),
                origin: dexrs_ast::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
            },
            runnable.clone(),
        );
        let stmts = vec![
            declare(0, int(1)),
            assign(local(0, JType::INT), int(2)),
            declare(1, lambda),
            Stmt::Return(None),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::VOID,
            vec![],
            vec![JType::INT, runnable],
            stmts,
        );
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("final int "), "{java}");
        let stmts = body(&unit);
        let Stmt::Declare {
            local: copy,
            init: Some(init),
        } = &stmts[2]
        else {
            panic!("a copy before the capture: {java}");
        };
        assert!(matches!(init.kind, ExprKind::Local(LocalId(0))));
        let mut reads_copy = false;
        dexrs_idioms::walk::for_each_expr(&stmts[3..], &mut |e| {
            reads_copy |= e.kind == ExprKind::Local(*copy);
        });
        assert!(reads_copy, "the lambda reads the copy: {java}");
    });
}

#[test]
fn legalise_marks_catches_of_exceptions_never_thrown() {
    with("java-trycatch", "Lfx/java/trycatch/TryCatch;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let res = h.class("Lfx/java/trycatch/TryCatch$Res;");
        let ioe = h.class("Ljava/io/IOException;");
        let close = h.m("Lfx/java/trycatch/TryCatch$Res;->close()V");
        let m = h.m("Lfx/java/trycatch/TryCatch;->oneResource(Lfx/java/trycatch/TryCatch$Res;)I");
        let try_with = |body: Vec<Stmt>| Stmt::Try {
            resources: vec![],
            body,
            catches: vec![CatchClause {
                types: vec![ioe.clone()],
                param: LocalId(1),
                body: vec![Stmt::Return(Some(int(-1)))],
            }],
            finally: None,
        };
        let stmts = vec![try_with(vec![]), Stmt::Return(Some(int(0)))];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![res.clone()],
            vec![ioe.clone()],
            stmts,
        );
        assert!(run(LEGALISE, &mut unit, &facts));
        assert!(h.java(&unit).contains("if (false) {"), "{}", h.java(&unit));
        assert!(!run(LEGALISE, &mut unit, &facts), "once");
        // The body calls a method declaring IOException: nothing to add.
        let stmts = vec![
            try_with(vec![Stmt::Expr(call(
                close,
                InvokeKind::Virtual,
                Some(local(0, res.clone())),
                vec![],
                JType::VOID,
            ))]),
            Stmt::Return(Some(int(0))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![res],
            vec![ioe],
            stmts,
        );
        assert!(!run(LEGALISE, &mut unit, &facts));
    });
}

#[test]
fn legalise_rethrows_undeclarable_exceptions_through_the_helper() {
    expr_common::with_fixture("java-trycatch", "expr_passes", |program| {
        let m = program
            .symbols()
            .lookup_method_desc("Lfx/java/trycatch/TryCatch;->simple(Ljava/lang/String;)I")
            .unwrap();
        let ioe = program
            .symbols()
            .lookup_type("Ljava/io/IOException;")
            .unwrap();
        let mut throws = BTreeMap::new();
        throws.insert(
            m,
            MethodThrows {
                undeclarable: vec![ioe].into_boxed_slice(),
                raised: vec![ioe].into_boxed_slice(),
                ..MethodThrows::default()
            },
        );
        let h = Hand::new(program, "Lfx/java/trycatch/TryCatch;", throws);
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let res = h.class("Lfx/java/trycatch/TryCatch$Res;");
        let close = h.m("Lfx/java/trycatch/TryCatch$Res;->close()V");
        let stmts = vec![
            Stmt::Expr(call(
                close,
                InvokeKind::Virtual,
                Some(local(0, res.clone())),
                vec![],
                JType::VOID,
            )),
            Stmt::Return(Some(int(0))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Instance,
            JType::INT,
            vec![res],
            vec![],
            stmts,
        );
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(
            java.contains("throw dexrs$sneaky(e);") || java.contains("throw dexrs$sneaky("),
            "{java}"
        );
        assert!(
            java.contains("RuntimeException dexrs$sneaky(Throwable"),
            "{java}"
        );
        assert!(!run(LEGALISE, &mut unit, &facts), "wrapped once");
    });
}

#[test]
fn legalise_rethrows_what_a_lambda_may_not_declare() {
    // `Runnable r = () -> res.close();`: run() declares nothing, so the lambda's body, not
    // the method's, takes the wrapper, whatever the plan says of the method. A handler for
    // Exception around the lambda does not cover its body.
    expr_common::with_fixture("java-trycatch", "expr_passes", |program| {
        let m = program
            .symbols()
            .lookup_method_desc("Lfx/java/trycatch/TryCatch;->simple(Ljava/lang/String;)I")
            .unwrap();
        let h = Hand::new(program, "Lfx/java/trycatch/TryCatch;", BTreeMap::new());
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let runnable = h.class("Ljava/lang/Runnable;");
        let res = h.class("Lfx/java/trycatch/TryCatch$Res;");
        let close = call(
            h.m("Lfx/java/trycatch/TryCatch$Res;->close()V"),
            InvokeKind::Virtual,
            Some(local(0, res.clone())),
            vec![],
            JType::VOID,
        );
        let lambda = Expr::synth(
            ExprKind::Lambda {
                params: vec![],
                typed_params: false,
                body: dexrs_ast::LambdaBody::Expr(Box::new(close)),
                origin: dexrs_ast::LambdaOrigin::Impl(m),
            },
            runnable.clone(),
        );
        let stmts = vec![
            Stmt::Declare {
                local: LocalId(1),
                init: Some(lambda),
            },
            Stmt::Return(Some(int(0))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![res],
            vec![runnable],
            stmts,
        );
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("() -> {\n            try {"), "{java}");
        assert!(java.contains("} catch (IOException "), "{java}");
        assert_eq!(java.matches("throw dexrs$sneaky(").count(), 1, "{java}");
        assert!(!run(LEGALISE, &mut unit, &facts), "wrapped once");
    });
}

// ---------------------------------------------------------------------------------------
// Shapes no fixture has: tests/data/expr_shapes.dex (sources in tests/data/expr_shapes/)

/// Runs `f` over the structured unit of `Lx/User;` of `tests/data/expr_shapes.dex` with its
/// facts and a printer.
fn with_shapes(f: impl FnOnce(&mut UnitAst, &UnitFacts<'_>, &dyn Fn(&UnitAst) -> String)) {
    expr_common::with_data("expr_shapes", "expr_passes", |program| {
        let built = expr_common::build(program, Some("Lx/User;"));
        assert_eq!(built.units.len(), 1, "one unit: User with its map class");
        let u = &built.units[0];
        let lift = |m| expr_common::lift_one(program, m);
        let facts = expr_common::facts(program, &built, u, &lift);
        let mut unit = u.unit.clone();
        let java = |unit: &UnitAst| expr_common::java(program, &built.plan, unit);
        f(&mut unit, &facts, &java);
    });
}

/// The printed lines of method `name` of `java` (its header to the closing brace).
fn method_text(java: &str, name: &str) -> String {
    let mut out = String::new();
    let mut on = false;
    for line in java.lines() {
        if line.starts_with("    ") && !line.starts_with("     ") && line.ends_with('{') {
            on = line.contains(&format!(" {name}("));
        }
        if on {
            out.push_str(line);
            out.push('\n');
            if line == "    }" {
                on = false;
            }
        }
    }
    out
}

#[test]
fn legalise_casts_the_receiver_of_a_hidden_field() {
    with_shapes(|unit, facts, java| {
        let before = java(unit);
        assert!(
            method_text(&before, "hidden").contains("return b.f;"),
            "{before}"
        );
        assert!(run(LEGALISE, unit, facts));
        let after = java(unit);
        // B declares its own f: `b.f` would read it, A's needs the cast.
        assert!(
            method_text(&after, "hidden").contains("return ((A) b).f;"),
            "{after}"
        );
        // A.f through an A and B.f through a B find the field they name.
        let plain = method_text(&after, "plain");
        assert!(
            plain.contains("a.f + b.f") && !plain.contains("((A)"),
            "{after}"
        );
        assert!(!run(LEGALISE, unit, facts), "legalise is idempotent");
    });
}

#[test]
fn enum_switch_maps_cases_through_a_switch_map_class() {
    with_shapes(|unit, facts, java| {
        assert!(run("enum switch", unit, facts));
        let after = java(unit);
        let on_e = method_text(&after, "onE");
        assert!(
            on_e.contains("switch (e) {")
                && on_e.contains("case A:")
                && on_e.contains("case C:")
                && !on_e.contains("$SwitchMap$"),
            "{after}"
        );
        // Case key 3 is stored by no `map[E.X.ordinal()] = 3`: left alone.
        let unmapped = method_text(&after, "onEUnmapped");
        assert!(unmapped.contains("$SwitchMap$"), "{after}");
        // tamper() stores into User$2's array: the map class is not otherwise unused, so
        // its <clinit> does not tell what the switch sees.
        let tampered = method_text(&after, "onETampered");
        assert!(
            tampered.contains("$SwitchMap$") && tampered.contains("case 1:"),
            "{after}"
        );
        assert!(!run("enum switch", unit, facts), "nothing more to do");
    });
}

#[test]
fn concat_folds_make_concat_with_constants() {
    with_shapes(|unit, facts, java| {
        assert!(run("string concat", unit, facts));
        let after = java(unit);
        // The recipe's text, its \1 arguments in order and its \2 constant.
        assert!(
            method_text(&after, "concat").contains("return \"x=\" + i + \", \" + str + \"!\";"),
            "{after}"
        );
        // No String first: "" keeps `i + c` a concatenation instead of an addition.
        assert!(
            method_text(&after, "numbers").contains("return \"\" + i + c;"),
            "{after}"
        );
        // A recipe naming more arguments than the call site passes stays raw.
        let broken = method_text(&after, "broken");
        assert!(
            broken.contains("invoke-custom") && !broken.contains(" + "),
            "{after}"
        );
    });
}

#[test]
fn class_literals_leave_fields_that_only_look_like_type_alone() {
    with_shapes(|unit, facts, java| {
        assert!(run("class literals", unit, facts));
        let after = java(unit);
        assert!(
            method_text(&after, "intClass").contains("return int.class;"),
            "{after}"
        );
        assert!(
            method_text(&after, "voidClass").contains("return void.class;"),
            "{after}"
        );
        // Kind is no box class: its TYPE is an ordinary field.
        assert!(
            method_text(&after, "kindType").contains("return Kind.TYPE;"),
            "{after}"
        );
        assert!(
            method_text(&after, "maxInt").contains("Integer.MAX_VALUE"),
            "{after}"
        );
    });
}

// ---------------------------------------------------------------------------------------
// Registry

#[test]
fn every_row_of_this_unit_is_registered_under_its_name() {
    let rows = [
        "string concat",
        "string switch",
        "enum switch",
        "boxing",
        "compound assignment",
        "array initialisers",
        "class literals",
        "assert",
        "try-with-resources",
        "for loops",
        "for-each",
        "generic casts",
    ];
    let names: Vec<&str> = dexrs_idioms::expr::passes()
        .iter()
        .map(|p| p.name())
        .collect();
    assert_eq!(names, rows, "registered in table order, one pass per row");
    let common: Vec<&str> = dexrs_idioms::common_passes()
        .iter()
        .map(|p| p.name())
        .collect();
    for r in rows {
        assert!(dexrs_idioms::COMMON_ORDER.contains(&r), "{r}");
        assert!(common.contains(&r), "{r} runs in the fixpoint");
    }
    let legalise = dexrs_idioms::legalise_pass().expect("legalise is registered");
    assert_eq!(legalise.name(), LEGALISE);
    assert!(!common.contains(&LEGALISE), "legalise is not in the list");
}

// ---------------------------------------------------------------------------------------
// Review shapes: tests/data/review_shapes.dex (javac 25 --release 17, d8 --debug) and
// review_shapes.release.dex (d8 --release), built from tests/data/review_shapes/y

/// Runs `f` on the unit of class `top` of the review shapes after the whole idiom list and
/// legalise ([`dexrs_idioms::run_idioms`]), with the unit's Java.
fn with_review(
    release: bool,
    top: &str,
    f: impl FnOnce(&UnitAst, &dexrs_model::Program<'_>, &str),
) {
    let name = if release {
        "review_shapes.release"
    } else {
        "review_shapes"
    };
    expr_common::with_data(name, "expr_passes", |program| {
        let built = expr_common::build(program, Some(top));
        assert_eq!(built.units.len(), 1, "one unit for {top}");
        let u = &built.units[0];
        let lift = |m| expr_common::lift_one(program, m);
        let facts = expr_common::facts(program, &built, u, &lift);
        let mut unit = u.unit.clone();
        let report = dexrs_idioms::run_idioms(
            &mut unit,
            &facts,
            dexrs_idioms::IdiomTarget::Java,
            &mut dexrs_ir::Fuel::new(1 << 32),
        );
        assert!(!report.budget_exhausted);
        let java = expr_common::java(program, &built.plan, &unit);
        f(&unit, program, &java);
    });
}

#[test]
fn for_each_keeps_a_narrowing_cast_of_the_element() {
    // `Object o = (String) arr[i];` / `Object o = (String) it.next();`: the enhanced for
    // converts to Object only, so the checkcast (and its ClassCastException) stays. (d8's
    // release build types the variable String and keeps while loops; the cast stays too.)
    for release in [false, true] {
        with_review(release, "Ly/Loops;", |_, _, java| {
            for name in ["arr", "iter"] {
                let text = method_text(java, name);
                assert!(
                    release || text.contains("for (Object "),
                    "{release} {name}: {java}"
                );
                assert!(text.contains(" = (String) "), "{release} {name}: {java}");
            }
        });
    }
}

#[test]
fn legalise_casts_arguments_a_generic_method_infers_its_type_from() {
    // `<T> m(T)` next to `m(String)`: the call of the generic one keeps `(Object) "s"`.
    for release in [false, true] {
        with_review(release, "Ly/Overloads;", |_, _, java| {
            assert!(
                method_text(java, "gen").contains("return m((Object) \"s\");"),
                "{release}: {java}"
            );
        });
    }
}

#[test]
fn overload_sets_include_the_printed_receivers_overloads() {
    // Base.foo(Object) called on `new Derived()`, which declares foo(int) and foo(String):
    // the box stays (foo(int) would take i) and the String argument is cast to Object.
    for release in [false, true] {
        with_review(release, "Ly/Overloads;", |_, _, java| {
            let recv = method_text(java, "recv");
            assert!(recv.contains(".foo((Object) \"s\")"), "{release}: {java}");
            let boxed = method_text(java, "box");
            assert!(
                boxed.contains(".foo(Integer.valueOf(i"),
                "{release}: {java}"
            );
        });
    }
}

#[test]
fn legalise_casts_the_receiver_of_a_private_method_called_through_a_subclass() {
    // `((Overloads) s).who()` calls the private Overloads.who(); `s.who()` would bind the
    // public Sub.who(). Directly, and through d8's -$$Nest$mwho accessor the accessors pass
    // inlines in the nested class Other.
    for release in [false, true] {
        with_review(release, "Ly/Overloads;", |unit, program, java| {
            assert!(
                method_text(java, "call").contains("return ((Overloads) s"),
                "{release}: {java}"
            );
            let other = program
                .symbols()
                .lookup_method_desc(
                    "Ly/Overloads$Other;->call(Ly/Overloads$Sub;)Ljava/lang/String;",
                )
                .unwrap();
            let outer = program.symbols().lookup_type("Ly/Overloads;").unwrap();
            let body = &unit.method(other).unwrap().1.body.stmts;
            let cast_recv = dexrs_idioms::walk::find_exprs(body, |e| {
                matches!(&e.kind, ExprKind::Call { recv: Some(r), .. }
                    if matches!(&r.kind, ExprKind::Cast { ty, .. } if ty.class_id() == Some(outer)))
            });
            assert_eq!(cast_recv.items.len(), 1, "{release}: {body:?}");
        });
    }
}

#[test]
fn try_with_resources_keeps_declarations_between_the_resource_and_the_try() {
    // `R r = new R(n); int x; try { x = r.read(); } catch ..`: the declaration of x stays
    // before the statement.
    for release in [false, true] {
        with_review(release, "Ly/Resources;", |_, _, java| {
            for name in ["twr", "twr4"] {
                let text = method_text(java, name);
                assert!(
                    text.contains("try (y.Resources$R r"),
                    "{release} {name}: {java}"
                );
                assert!(!text.contains("addSuppressed"), "{release} {name}: {java}");
            }
        });
    }
}

#[test]
fn legalise_casts_into_wildcard_captures_and_through_object() {
    use dexrs_ast::{JTypeParam, JTypeVarOwner, MemberAst};
    with("java-generics", "Lfx/java/generics/Generics;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let list = h.ty("Ljava/util/List;");
        let object = h.class("Ljava/lang/Object;");
        let number = h.class("Ljava/lang/Number;");
        let integer = h.class("Ljava/lang/Integer;");
        let objects = object.clone().array_of();
        let to_array = h.m(
            "Lfx/java/generics/Generics;->toArray(Ljava/util/List;[Ljava/lang/Object;)[Ljava/lang/Object;",
        );
        let add = h.m("Ljava/util/List;->add(Ljava/lang/Object;)Z");
        let t = JType::TypeVar {
            owner: JTypeVarOwner::Method(to_array),
            index: 0,
            name: "T".into(),
        };
        let with_t = |unit: &mut dexrs_ast::UnitAst| {
            if let MemberAst::Method(m) = &mut unit.classes[0].members[0] {
                m.type_params = vec![JTypeParam {
                    name: "T".into(),
                    bounds: vec![],
                }];
            }
        };
        // (a) hink v3.y0.c (AbstractMessageLite.addAll): an Object into `List<? super T>`
        // takes a cast to T, which converts to the capture of `? super T`.
        let super_t = JType::generic(list, vec![JTypeArg::Super(t.clone())]);
        let mut unit = h.unit(
            to_array,
            MethodKind::Static,
            objects.clone(),
            vec![super_t.clone(), objects.clone()],
            vec![object.clone()],
            vec![
                declare(2, index(local(1, objects.clone()), int(0), object.clone())),
                Stmt::Expr(call(
                    add,
                    InvokeKind::Interface,
                    Some(local(0, super_t.clone())),
                    vec![local(2, object.clone())],
                    JType::BOOLEAN,
                )),
                Stmt::Return(Some(local(1, objects.clone()))),
            ],
        );
        with_t(&mut unit);
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains(".add((T) obj);"), "{java}");
        assert!(!run(LEGALISE, &mut unit, &facts), "legalise is idempotent");
        // (b) hink v3.k3.e (protobuf's inlined getUnknownFieldsSerializedSize): a value
        // that converts only to the erasure of a parameter typed by the capture of a
        // wildcard of the receiver casts the receiver to its raw type.
        let extends_number = JType::generic(list, vec![JTypeArg::Extends(number)]);
        let mut unit = h.unit(
            to_array,
            MethodKind::Static,
            objects.clone(),
            vec![extends_number.clone(), objects.clone()],
            vec![integer.clone()],
            vec![
                declare(2, Expr::lit(Literal::Null, JType::Null)),
                Stmt::Expr(call(
                    add,
                    InvokeKind::Interface,
                    Some(local(0, extends_number.clone())),
                    vec![local(2, integer.clone())],
                    JType::BOOLEAN,
                )),
                Stmt::Return(Some(local(1, objects.clone()))),
            ],
        );
        with_t(&mut unit);
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("((List) list).add("), "{java}");
        assert!(!run(LEGALISE, &mut unit, &facts), "legalise is idempotent");
        // mobywatel androidx.compose.ui.node.g$f.c: a method declared to return Void (it
        // never returns) cast to Number: javac rejects the cast between two unrelated
        // classes, so it goes through Object, the same check-cast.
        let void = h.class("Ljava/lang/Void;");
        let number = h.class("Ljava/lang/Number;");
        let mut unit = h.unit(
            to_array,
            MethodKind::Static,
            objects.clone(),
            vec![extends_number.clone(), objects.clone()],
            vec![void.clone(), number.clone()],
            vec![
                declare(2, Expr::lit(Literal::Null, JType::Null)),
                declare(3, cast(number, local(2, void))),
                Stmt::Return(Some(local(1, objects.clone()))),
            ],
        );
        with_t(&mut unit);
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains(" = (Number) (Object) "), "{java}");
        assert!(!run(LEGALISE, &mut unit, &facts), "legalise is idempotent");
        // A value that converts to the capture already is left alone.
        let mut unit = h.unit(
            to_array,
            MethodKind::Static,
            objects.clone(),
            vec![super_t.clone(), objects.clone()],
            vec![t.clone()],
            vec![
                declare(2, Expr::lit(Literal::Null, JType::Null)),
                Stmt::Expr(call(
                    add,
                    InvokeKind::Interface,
                    Some(local(0, super_t)),
                    vec![local(2, t)],
                    JType::BOOLEAN,
                )),
                Stmt::Return(Some(local(1, objects))),
            ],
        );
        with_t(&mut unit);
        assert!(!run(LEGALISE, &mut unit, &facts), "{}", h.java(&unit));
    });
}

#[test]
fn legalise_makes_rejected_casts_and_comparisons_ones_javac_accepts() {
    use dexrs_ast::JBinOp;
    with("java-generics", "Lfx/java/generics/Generics;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let list = h.ty("Ljava/util/List;");
        let string = h.class("Ljava/lang/String;");
        let integer = h.class("Ljava/lang/Integer;");
        let objects = h.class("Ljava/lang/Object;").array_of();
        let to_array = h.m(
            "Lfx/java/generics/Generics;->toArray(Ljava/util/List;[Ljava/lang/Object;)[Ljava/lang/Object;",
        );
        let of = |t: &JType| JType::generic(list, vec![JTypeArg::Type(t.clone())]);
        // `List<String>` cast to `List<Integer>` (provably distinct arguments): through the raw
        // type. `String` compared with `Integer`: as an Object.
        let mut unit = h.unit(
            to_array,
            MethodKind::Static,
            objects.clone(),
            vec![of(&string), objects.clone()],
            vec![
                of(&integer),
                string.clone(),
                integer.clone(),
                JType::BOOLEAN,
            ],
            vec![
                declare(2, cast(of(&integer), local(0, of(&string)))),
                declare(3, Expr::lit(Literal::Null, JType::Null)),
                declare(4, Expr::lit(Literal::Null, JType::Null)),
                declare(
                    5,
                    Expr::synth(
                        ExprKind::Binary {
                            op: JBinOp::Eq,
                            l: Box::new(local(3, string.clone())),
                            r: Box::new(local(4, integer.clone())),
                        },
                        JType::BOOLEAN,
                    ),
                ),
                Stmt::Return(Some(local(1, objects.clone()))),
            ],
        );
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains(" = (List<Integer>) (List) list"), "{java}");
        assert!(java.contains(" = (Object) str == "), "{java}");
        assert!(!run(LEGALISE, &mut unit, &facts), "legalise is idempotent");
        // `<T> T[] toArray(List<T>, T[])` of a `List<String>` and an `Object[]`: no T is both,
        // so the list goes raw.
        let host = h.m("Lfx/java/generics/Generics;->max(Ljava/util/List;)Ljava/lang/Comparable;");
        let mut unit = h.unit(
            host,
            MethodKind::Static,
            objects.clone(),
            vec![of(&string), objects.clone()],
            vec![],
            vec![Stmt::Return(Some(call(
                to_array,
                InvokeKind::Static,
                None,
                vec![local(0, of(&string)), local(1, objects.clone())],
                objects.clone(),
            )))],
        );
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("toArray((List) list, "), "{java}");
        assert!(!run(LEGALISE, &mut unit, &facts), "legalise is idempotent");
    });
}

#[test]
fn legalise_casts_values_to_generic_slots_their_erasure_accepts() {
    use dexrs_ast::{JTypeParam, JTypeVarOwner, MemberAst};
    with("java-generics", "Lfx/java/generics/Generics;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let map = h.ty("Ljava/util/Map;");
        let list = h.ty("Ljava/util/List;");
        let integer = h.class("Ljava/lang/Integer;");
        let object = h.class("Ljava/lang/Object;");
        let string = h.string();
        let this = Expr::synth(ExprKind::This, h.class("Lfx/java/generics/Generics;"));
        // Kotlin's declaration-site variance: a parameter `Map<? super String, ? extends
        // List<Integer>>` stored into the field `Map<String, List<Integer>>`. The cast goes
        // through the raw type.
        let table_ty = JType::generic(
            map,
            vec![
                JTypeArg::Type(string.clone()),
                JTypeArg::Type(JType::generic(list, vec![JTypeArg::Type(integer.clone())])),
            ],
        );
        let wild = JType::generic(
            map,
            vec![
                JTypeArg::Super(string.clone()),
                JTypeArg::Extends(JType::generic(list, vec![JTypeArg::Type(integer.clone())])),
            ],
        );
        let table = Expr::synth(
            ExprKind::Field {
                obj: Some(Box::new(this.clone())),
                field: h.f("Lfx/java/generics/Generics;->table:Ljava/util/Map;"),
            },
            table_ty.clone(),
        );
        let ctor = h.m("Lfx/java/generics/Generics;-><init>()V");
        let mut unit = h.unit(
            ctor,
            MethodKind::Instance,
            JType::VOID,
            vec![wild.clone()],
            vec![],
            vec![assign(table.clone(), local(0, wild.clone()))],
        );
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(
            java.contains("this.table = (Map<String, List<Integer>>) (Map) map;"),
            "{java}"
        );
        assert!(!run(LEGALISE, &mut unit, &facts), "legalise is idempotent");

        // A value that already fits, and one whose erasure does not (a String into the
        // Map field), are left alone; so is a primitive.
        let mut unit = h.unit(
            ctor,
            MethodKind::Instance,
            JType::VOID,
            vec![table_ty.clone(), string.clone()],
            vec![],
            vec![
                assign(table.clone(), local(0, table_ty.clone())),
                assign(table, local(1, string.clone())),
            ],
        );
        assert!(!run(LEGALISE, &mut unit, &facts), "{}", h.java(&unit));

        // `<T> T[] toArray(List<T>, T[])` returning an Object[]: `(T[]) arr`, directly.
        let to_array = h.m(
            "Lfx/java/generics/Generics;->toArray(Ljava/util/List;[Ljava/lang/Object;)[Ljava/lang/Object;",
        );
        let t = JType::TypeVar {
            owner: JTypeVarOwner::Method(to_array),
            index: 0,
            name: "T".into(),
        };
        let objects = object.clone().array_of();
        let mut unit = h.unit(
            to_array,
            MethodKind::Static,
            t.clone().array_of(),
            vec![
                JType::generic(list, vec![JTypeArg::Type(t.clone())]),
                objects.clone(),
            ],
            vec![],
            vec![Stmt::Return(Some(local(1, objects.clone())))],
        );
        if let MemberAst::Method(m) = &mut unit.classes[0].members[0] {
            m.type_params = vec![JTypeParam {
                name: "T".into(),
                bounds: vec![],
            }];
        }
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("return (T[]) arr;"), "{java}");

        // Another method's type variable is not in scope: the same return in `max` (whose T
        // is its own) is left alone when the declared type names toArray's T.
        let max = h.m("Lfx/java/generics/Generics;->max(Ljava/util/List;)Ljava/lang/Comparable;");
        let mut unit = h.unit(
            max,
            MethodKind::Static,
            t.array_of(),
            vec![objects.clone()],
            vec![],
            vec![Stmt::Return(Some(local(0, objects)))],
        );
        assert!(!run(LEGALISE, &mut unit, &facts), "{}", h.java(&unit));
    });
    // A raw `Comparable` passed where a type variable bounded by `Comparable<A>` goes (`(A)
    // comparable`), and stored into a field of that type variable.
    with("java-generics", "Lfx/java/generics/Generics$Pair;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let pair = h.ty("Lfx/java/generics/Generics$Pair;");
        let comparable = h.ty("Ljava/lang/Comparable;");
        let a = JType::TypeVar {
            owner: JTypeVarOwner::Class(pair),
            index: 0,
            name: "A".into(),
        };
        let raw = JType::class(comparable);
        let set = h.m("Lfx/java/generics/Generics$Box;->set(Ljava/lang/Object;)V");
        let compare_to =
            h.m("Lfx/java/generics/Generics$Pair;->compareTo(Lfx/java/generics/Generics$Pair;)I");
        let this = Expr::synth(ExprKind::This, h.class("Lfx/java/generics/Generics$Pair;"));
        let mut unit = h.unit(
            compare_to,
            MethodKind::Instance,
            JType::INT,
            vec![raw.clone()],
            vec![],
            vec![
                Stmt::Expr(call(
                    set,
                    InvokeKind::Virtual,
                    Some(this),
                    vec![local(0, raw.clone())],
                    JType::VOID,
                )),
                Stmt::Return(Some(int(0))),
            ],
        );
        unit.classes[0].type_params = vec![
            JTypeParam {
                name: "A".into(),
                bounds: vec![JType::generic(comparable, vec![JTypeArg::Type(a)])],
            },
            JTypeParam {
                name: "B".into(),
                bounds: vec![],
            },
        ];
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("set((A) comparable);"), "{java}");
        assert!(!run(LEGALISE, &mut unit, &facts), "legalise is idempotent");

        // In static code the class's type variable is not in scope.
        let mut unit = h.unit(
            compare_to,
            MethodKind::Static,
            JType::INT,
            vec![h.class("Lfx/java/generics/Generics$Pair;"), raw.clone()],
            vec![],
            vec![
                Stmt::Expr(call(
                    set,
                    InvokeKind::Virtual,
                    Some(local(0, h.class("Lfx/java/generics/Generics$Pair;"))),
                    vec![local(1, raw)],
                    JType::VOID,
                )),
                Stmt::Return(Some(int(0))),
            ],
        );
        run(LEGALISE, &mut unit, &facts);
        let java = h.java(&unit);
        assert!(!java.contains("(A)"), "{java}");
    });
}

#[test]
fn legalise_wraps_a_static_initialiser_raising_a_checked_exception() {
    // A static initialiser may declare nothing: the plan makes everything it raises
    // undeclarable, and its block is wrapped as a method's body is.
    expr_common::with_fixture("java-trycatch", "expr_passes", |program| {
        let m = program
            .symbols()
            .lookup_method_desc("Lfx/java/trycatch/TryCatch;->simple(Ljava/lang/String;)I")
            .unwrap();
        let ioe = program
            .symbols()
            .lookup_type("Ljava/io/IOException;")
            .unwrap();
        let mut throws = BTreeMap::new();
        throws.insert(
            m,
            MethodThrows {
                undeclarable: vec![ioe].into_boxed_slice(),
                raised: vec![ioe].into_boxed_slice(),
                ..MethodThrows::default()
            },
        );
        let h = Hand::new(program, "Lfx/java/trycatch/TryCatch;", throws);
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let res = h.class("Lfx/java/trycatch/TryCatch$Res;");
        let ctor = h.m("Lfx/java/trycatch/TryCatch$Res;-><init>(IZ)V");
        let close = h.m("Lfx/java/trycatch/TryCatch$Res;->close()V");
        let stmts = vec![Stmt::Expr(call(
            close,
            InvokeKind::Virtual,
            Some(new_obj(
                res,
                ctor,
                vec![int(1), Expr::lit(Literal::Bool(true), JType::BOOLEAN)],
            )),
            vec![],
            JType::VOID,
        ))];
        let mut unit = h.unit(
            m,
            MethodKind::StaticInit,
            JType::VOID,
            vec![],
            vec![],
            stmts,
        );
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("static {\n        try {"), "{java}");
        assert!(java.contains("} catch (IOException "), "{java}");
        assert!(java.contains("throw dexrs$sneaky("), "{java}");
        assert!(
            java.contains("RuntimeException dexrs$sneaky(Throwable"),
            "{java}"
        );
        assert!(!run(LEGALISE, &mut unit, &facts), "wrapped once");
    });
}

#[test]
fn legalise_casts_a_null_receiver() {
    // `Map table = null; return table.size();` with the constant inlined: javac rejects
    // `null.size()` (cant.deref), so the null is cast to the variable's erased type; an
    // array access through null gets the array's type.
    with("java-debuginfo", "Lfx/java/debuginfo/DebugInfo;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let map = h.class("Ljava/util/Map;");
        let size = h.m("Ljava/util/Map;->size()I");
        let m = h.m("Lfx/java/debuginfo/DebugInfo;->genericLocal(Ljava/util/List;)I");
        let null_map = Expr::lit(Literal::Null, map.clone());
        let null_ints = Expr::lit(Literal::Null, JType::INT.array_of());
        let stmts = vec![
            declare(
                2,
                call(
                    size,
                    InvokeKind::Interface,
                    Some(null_map),
                    vec![],
                    JType::INT,
                ),
            ),
            Stmt::Return(Some(bin(
                JBinOp::Add,
                local(2, JType::INT),
                index(null_ints, int(0), JType::INT),
                JType::INT,
            ))),
        ];
        let mut unit = h.unit(
            m,
            MethodKind::Static,
            JType::INT,
            vec![h.class("Ljava/util/List;"), JType::INT],
            vec![JType::INT],
            stmts,
        );
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("((Map) null).size()"), "{java}");
        assert!(java.contains("((int[]) null)[0]"), "{java}");
        assert!(!run(LEGALISE, &mut unit, &facts), "legalise is idempotent");
    });
}

#[test]
fn legalise_casts_to_a_type_variable_of_an_enclosing_class() {
    use dexrs_ast::JTypeVarOwner;
    // mobywatel f3.s$b.J: an inner class's code passes an Object where its enclosing
    // class's T goes (`obj2 = p3.B(obj10, this)` with p3 a captured `p<? super T, ..>`):
    // the enclosing class's type variables are in scope in an inner class, so the
    // unchecked cast to T applies as for the class's own.
    with(
        "java-generics",
        "Lfx/java/generics/Generics$Box$Ref;",
        |h| {
            let lift = lift(h.program);
            let facts = h.facts(&lift);
            let object = h.class("Ljava/lang/Object;");
            let t = JType::TypeVar {
                owner: JTypeVarOwner::Class(h.ty("Lfx/java/generics/Generics$Box;")),
                index: 0,
                name: "T".into(),
            };
            let deref = h.m("Lfx/java/generics/Generics$Box$Ref;->deref()Ljava/lang/Object;");
            let body = vec![Stmt::Return(Some(local(0, object.clone())))];
            let mut unit = h.unit(
                deref,
                MethodKind::Instance,
                t.clone(),
                vec![object.clone()],
                vec![],
                body.clone(),
            );
            assert!(run(LEGALISE, &mut unit, &facts));
            let java = h.java(&unit);
            assert!(java.contains("return (T) obj;"), "{java}");
            assert!(!run(LEGALISE, &mut unit, &facts), "legalise is idempotent");
            // Static code of the inner class has no enclosing instance: T is out of scope
            // and the value is left alone (no cast javac would reject).
            let mut unit = h.unit(deref, MethodKind::Static, t, vec![object], vec![], body);
            assert!(!run(LEGALISE, &mut unit, &facts));
        },
    );
}

#[test]
fn legalise_restores_a_check_cast_the_bytecode_performs() {
    // mobywatel i.m.<init> and PRN.c.j: `Map$Entry entry = it.next();` with `it` declared
    // raw, where type inference let the bytecode's check-cast go as redundant (it typed the
    // iterator generically). The value stands for the `next()` invoke whose result the
    // bytecode check-casts to the slot's class: that cast comes back. Loops.total's
    // `for (Integer x : list)` has the same invoke and check-cast.
    with("java-loops", "Lfx/java/loops/Loops;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let total = h.m("Lfx/java/loops/Loops;->total(Ljava/util/List;)I");
        let next = h.m("Ljava/util/Iterator;->next()Ljava/lang/Object;");
        let iterator = h.class("Ljava/util/Iterator;");
        let integer = h.class("Ljava/lang/Integer;");
        let object = h.class("Ljava/lang/Object;");
        let ir = expr_common::lift_one(h.program, total).expect("lifts");
        let at_of = |callee: MethodId| {
            ir.insts
                .iter()
                .find(|i| {
                    matches!(i.op, dexrs_ir::Op::Invoke { target: dexrs_ir::InvokeTarget::Method(m), .. } if m == callee)
                })
                .map(|i| i.at)
                .expect("the invoke")
        };
        let body = |at| {
            let mut value = call(
                next,
                InvokeKind::Interface,
                Some(local(0, iterator.clone())),
                vec![],
                object.clone(),
            );
            value.prov = Some(dexrs_ast::Provenance { method: total, at });
            vec![declare(1, value), Stmt::Return(Some(int(0)))]
        };
        let mut unit = h.unit(
            total,
            MethodKind::Static,
            JType::INT,
            vec![iterator.clone()],
            vec![integer.clone()],
            body(at_of(next)),
        );
        assert!(run(LEGALISE, &mut unit, &facts));
        let java = h.java(&unit);
        assert!(
            java.contains("Integer num = (Integer) it.next();"),
            "{java}"
        );
        assert!(!run(LEGALISE, &mut unit, &facts), "legalise is idempotent");
        // The same value standing for an instruction whose result nothing casts (the
        // `iterator()` invoke): no cast is invented.
        let iterator_m = h.m("Ljava/util/List;->iterator()Ljava/util/Iterator;");
        let mut unit = h.unit(
            total,
            MethodKind::Static,
            JType::INT,
            vec![iterator.clone()],
            vec![integer],
            body(at_of(iterator_m)),
        );
        assert!(!run(LEGALISE, &mut unit, &facts));
    });
}

#[test]
fn a_captured_variable_takes_the_type_of_the_variable_it_names() {
    // `<T> m(List<T> l, Object o)` with `l.add((T) o)` in an anonymous and a local class:
    // javac's `val$l` field is a raw List, but the printed name binds to the parameter,
    // typed List<T>, so the argument needs the unchecked cast javac asks for.
    // (Wherever the parameter prints generic: d8's release build keeps no local variable
    // table, and the parameter may print raw there, the captured variable with it.)
    for release in [false, true] {
        with_review(release, "Ly/Captures;", |_, _, java| {
            for name in ["anonymous", "local"] {
                let text = method_text(java, name);
                let generic = text.contains("(List<T> ");
                assert!(release || generic, "{name}: {java}");
                assert_eq!(
                    text.contains(".add((T) "),
                    generic,
                    "{release} {name}: {java}"
                );
                assert!(!text.contains("val$"), "{release} {name}: {java}");
            }
        });
    }
}

#[test]
fn legalise_restores_no_check_cast_another_path_skips() {
    // Captures.mixed: `Object o = it.next();` is check-cast to String on one path and used
    // uncast (`o.hashCode()`) on the other. A value standing for that `next()` in a String
    // slot gets no cast: the bytecode does not cast it on every path to the slot.
    expr_common::with_data("review_shapes", "expr_passes", |program| {
        let h = Hand::new(program, "Ly/Captures;", BTreeMap::new());
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let mixed = h.m("Ly/Captures;->mixed(Ljava/util/Iterator;Z)I");
        let next = h.m("Ljava/util/Iterator;->next()Ljava/lang/Object;");
        let iterator = h.class("Ljava/util/Iterator;");
        let object = h.class("Ljava/lang/Object;");
        let ir = expr_common::lift_one(h.program, mixed).expect("lifts");
        let at = ir
            .insts
            .iter()
            .find(|i| {
                matches!(i.op, dexrs_ir::Op::Invoke { target: dexrs_ir::InvokeTarget::Method(m), .. } if m == next)
            })
            .map(|i| i.at)
            .expect("the invoke");
        // The bytecode does check-cast that result, on one path.
        let dst = ir
            .insts
            .iter()
            .find(|i| i.at == at && !i.op.is_phi() && i.op.dst().is_some())
            .and_then(|i| i.op.dst())
            .expect("the invoke's result");
        assert!(
            ir.insts
                .iter()
                .any(|i| matches!(i.op, dexrs_ir::Op::CheckCast { obj, .. } if obj == dst))
        );
        let mut value = call(
            next,
            InvokeKind::Interface,
            Some(local(0, iterator.clone())),
            vec![],
            object,
        );
        value.prov = Some(dexrs_ast::Provenance { method: mixed, at });
        let mut unit = h.unit(
            mixed,
            MethodKind::Static,
            JType::INT,
            vec![iterator, JType::BOOLEAN],
            vec![h.string()],
            vec![declare(2, value), Stmt::Return(Some(int(0)))],
        );
        run(LEGALISE, &mut unit, &facts);
        let java = h.java(&unit);
        assert!(!java.contains("(String)"), "{java}");
    });
}

#[test]
fn assert_keeps_nans_answer_for_boxed_floating_operands() {
    // `assert !(a > b);` over two Double values: the boxing pass took Java's implicit
    // `doubleValue()` away, so the comparison reaches the negation with Double operands.
    // Its complement `a <= b` is false for NaN where `!(a > b)` is true: it stays wrapped.
    with("java-java17", "Lfx/java/java17/Asserts;", |h| {
        let lift = lift(h.program);
        let facts = h.facts(&lift);
        let m = h.m("Lfx/java/java17/Asserts;->positive(I)I");
        let disabled = h.f("Lfx/java/java17/Asserts;->$assertionsDisabled:Z");
        let error = h.class("Ljava/lang/AssertionError;");
        let ctor = h.m("Ljava/lang/AssertionError;-><init>()V");
        let flag = Expr::synth(
            ExprKind::Field {
                obj: None,
                field: disabled,
            },
            JType::BOOLEAN,
        );
        let not_disabled = Expr::synth(
            ExprKind::Unary {
                op: dexrs_ast::JUnOp::Not,
                e: Box::new(flag),
            },
            JType::BOOLEAN,
        );
        let guard = |ty: JType| {
            let fails = bin(
                JBinOp::Gt,
                local(0, ty.clone()),
                local(1, ty),
                JType::BOOLEAN,
            );
            Stmt::If {
                cond: bin(JBinOp::CondAnd, not_disabled.clone(), fails, JType::BOOLEAN),
                then: vec![Stmt::Throw(new_obj(error.clone(), ctor, vec![]))],
                else_: vec![],
            }
        };
        // The class's assertion field, its `<clinit>` store folded into its initialiser:
        // `$assertionsDisabled = !Asserts.class.desiredAssertionStatus()`.
        let status = h.m("Ljava/lang/Class;->desiredAssertionStatus()Z");
        let top = h.class("Lfx/java/java17/Asserts;");
        let init = Expr::synth(
            ExprKind::Unary {
                op: dexrs_ast::JUnOp::Not,
                e: Box::new(call(
                    status,
                    InvokeKind::Virtual,
                    Some(Expr::synth(
                        ExprKind::ClassLit(top),
                        h.class("Ljava/lang/Class;"),
                    )),
                    vec![],
                    JType::BOOLEAN,
                )),
            },
            JType::BOOLEAN,
        );
        let unit_of = |ty: JType| {
            let mut unit = h.unit(
                m,
                MethodKind::Static,
                JType::INT,
                vec![ty.clone(), ty.clone()],
                vec![],
                vec![guard(ty), Stmt::Return(Some(int(0)))],
            );
            let mut f = dexrs_ast::FieldAst::new(
                disabled,
                dexrs_model::AccessFlags(
                    dexrs_model::AccessFlags::STATIC.0
                        | dexrs_model::AccessFlags::FINAL.0
                        | dexrs_model::AccessFlags::SYNTHETIC.0,
                ),
                JType::BOOLEAN,
            );
            f.init = Some(init.clone());
            unit.classes[0].members.push(dexrs_ast::MemberAst::Field(f));
            unit
        };
        let mut unit = unit_of(h.class("Ljava/lang/Double;"));
        assert!(run("assert", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains("assert !("), "{java}");
        assert!(!java.contains("<="), "{java}");
        // Integer operands have no NaN: the comparison flips.
        let mut unit = unit_of(h.class("Ljava/lang/Integer;"));
        assert!(run("assert", &mut unit, &facts));
        let java = h.java(&unit);
        assert!(java.contains(" <= "), "{java}");
    });
}
