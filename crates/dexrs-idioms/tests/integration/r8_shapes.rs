//! The shapes R8 and kotlinc emit that the class passes handle by use rather than by name
//! (`docs/DECOMPILE.md` §8, amended 2026-11-08): inner, local and anonymous classes whose
//! synthetic fields R8 renamed or kotlinc named `$x`, Kotlin lambda classes (including one
//! that creates itself, as a coroutine lambda's `create` does), the constructor-prologue row
//! with its soundness negatives (condition (iii), the chain that keeps `this` to itself, and
//! its finalizer negatives included), R8 lambda groups, and R8-shaped enums. The program is
//! `tests/data/r8_shapes.dex`, written in smali (`tests/data/r8_shapes/README`), since the
//! fixtures keep javac's names (`-dontobfuscate`) and compile Kotlin lambdas through
//! `invokedynamic`.
//!
//! Each test builds the units as the skeleton lays them out (every method lifted, inferred
//! and structured), runs the class passes (or the whole idiom list with legalise), and
//! checks the verdicts, the printed Java and that the rewritten bodies pass the structural
//! check and the type check.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::indexing_slicing,
    reason = "tests assert on inputs they built themselves"
)]

use super::class_common;

use std::collections::{BTreeMap, BTreeSet};

use dexrs_idioms::class::{ClassVerdict, run_class_passes};
use dexrs_ir::Fuel;
use dexrs_model::Program;

/// The test program's path.
fn data() -> String {
    format!("{}/tests/data/r8_shapes.dex", env!("CARGO_MANIFEST_DIR"))
}

/// What one run over the units of the test program gives.
struct Run {
    /// The Java of every unit after the passes, by top-level class descriptor.
    java: BTreeMap<String, String>,
    /// Every verdict, with its subject's name.
    verdicts: Vec<(ClassVerdict, String)>,
    /// Per member name: whether it passes verify and the type check after the passes.
    health: BTreeMap<String, Result<(), String>>,
    /// Members that passed before and fail after.
    regressions: Vec<String>,
}

/// Builds every unit of the test program and runs the class passes (`full` false) or the
/// whole idiom list with legalise (`full` true) over each.
fn run(program: &Program<'_>, full: bool) -> Run {
    run_built(program, class_common::build(program, None), full)
}

/// [`run`] under the pipeline's own plan (`dexrs_decompile::plan`: its alias table names
/// R8-renamed enum constants after their `<clinit>` strings, and it holds the inner-class
/// table), over the units whose top-level descriptor contains `only`.
fn run_planned(program: &Program<'_>, full: bool, only: Option<&str>) -> Run {
    let mut plan = dexrs_decompile::plan(
        program,
        &dexrs_decompile::DecompileOptions::default(),
        &dexrs_decompile::Hooks::none(),
    );
    if plan.inner_table().is_none() {
        // The table `plan()` attaches (docs/DECOMPILE.md §8, inner row), built the same way.
        let lift = |m| class_common::lift_one(program, m);
        let table = dexrs_idioms::inner_table(program, &plan, &lift);
        plan = plan.with_inner(table);
    }
    run_built(
        program,
        class_common::build_with_plan(program, plan, only),
        full,
    )
}

/// [`run`] over units already built.
fn run_built(program: &Program<'_>, mut built: class_common::Built, full: bool) -> Run {
    let lift = |m| class_common::lift_one(program, m);
    let mut out = Run {
        java: BTreeMap::new(),
        verdicts: Vec::new(),
        health: BTreeMap::new(),
        regressions: Vec::new(),
    };
    let units = std::mem::take(&mut built.units);
    for u in &units {
        let facts = class_common::facts(program, &built, u, &lift);
        let before = class_common::health(&u.unit, &facts);
        let mut unit = u.unit.clone();
        let mut fuel = Fuel::new(200_000_000);
        if full {
            let report = dexrs_idioms::run_idioms(
                &mut unit,
                &facts,
                dexrs_idioms::IdiomTarget::Java,
                &mut fuel,
            );
            assert!(!report.budget_exhausted, "budget");
        } else {
            for v in run_class_passes(&mut unit, &facts, &mut fuel) {
                let n = class_common::member_name(program, v.subject);
                out.verdicts.push((v, n));
            }
        }
        let after = class_common::health(&unit, &facts);
        for (m, e) in class_common::regressions(&before, &after) {
            out.regressions
                .push(format!("{}: {e}", class_common::member_name(program, m)));
        }
        for (m, r) in after {
            out.health.insert(class_common::member_name(program, m), r);
        }
        let top = program
            .symbols()
            .type_desc(program.class_by_id(unit.top).ty)
            .to_owned();
        out.java
            .insert(top, class_common::java(program, &built.plan, &unit));
    }
    out
}

impl Run {
    /// The reasons the verdicts of `pass` about the member or class named `subject` give,
    /// with whether it fired, deduplicated in order.
    fn verdicts_of(&self, pass: &str, subject: &str) -> Vec<(bool, &'static str)> {
        let mut v: Vec<(bool, &'static str)> = Vec::new();
        for (x, n) in &self.verdicts {
            if x.pass == pass && n == subject && !v.contains(&(x.fired, x.reason)) {
                v.push((x.fired, x.reason));
            }
        }
        v
    }

    /// Whether `pass` fired on `subject` with `reason`.
    fn fired(&self, pass: &str, subject: &str, reason: &str) -> bool {
        self.verdicts_of(pass, subject)
            .iter()
            .any(|(f, r)| *f && *r == reason)
    }

    /// Whether `pass` left `subject` alone, for `reason`.
    fn left(&self, pass: &str, subject: &str, reason: &str) -> bool {
        self.verdicts_of(pass, subject)
            .iter()
            .any(|(f, r)| !*f && *r == reason)
    }

    /// The Java of the unit whose top-level class is `desc`.
    fn java(&self, desc: &str) -> &str {
        self.java
            .get(desc)
            .unwrap_or_else(|| panic!("no unit {desc}"))
    }

    /// Whether member `name` passes verify and the type check.
    fn healthy(&self, name: &str) -> bool {
        self.health.get(name).is_some_and(Result::is_ok)
    }

    /// The failure of member `name`.
    fn failure(&self, name: &str) -> String {
        match self.health.get(name) {
            Some(Err(e)) => e.clone(),
            Some(Ok(())) => "ok".into(),
            None => "not checked".into(),
        }
    }
}

/// Runs `f` over the test program with the class passes alone.
fn with_class_passes(test: &str, f: impl FnOnce(&Run)) {
    class_common::with_fixture(&data(), test, |program| {
        let r = run(program, false);
        assert!(r.regressions.is_empty(), "regressions: {:?}", r.regressions);
        f(&r);
    });
}

const PROLOGUE: &str = "constructor prologue";
const INNER: &str = "inner and local classes";
const FIELD_INIT: &str = "field initialisers";
const ANONYMOUS: &str = "anonymous classes";
const ENUMS: &str = "enums";
const LAMBDAS: &str = "lambdas";

#[test]
fn inner_classes_are_recognised_by_their_synthetic_field_and_its_use() {
    with_class_passes("inner_classes_by_use", |r| {
        // R8 renamed this$0 to `b`: the synthetic field typed as the enclosing class that
        // the constructor stores from its parameter is the outer instance.
        assert!(r.fired(INNER, "Lr8/Outer$In;", "inner class"));
        let java = r.java("Lr8/Outer;");
        assert!(java.contains("return Outer.this.v;"), "{java}");
        assert!(java.contains("return new r8.Outer$In();"), "{java}");
        assert!(r.healthy("Lr8/Outer$In;->get()I"));
        // The same field read by another unit stays: the class keeps it, and its store moves
        // after super() because the class overrides nothing and its superclass chain keeps
        // this to itself (condition (ii)): Base's constructor calls init() on this, which
        // nothing between redeclares and whose body does not use this.
        assert!(r.left(
            INNER,
            "Lr8/Outer$Leak;",
            "synthetic field used by another unit"
        ));
        assert!(r.fired(
            PROLOGUE,
            "Lr8/Outer$Leak;-><init>(Lr8/Outer;)V",
            "stores moved after the call (no override)"
        ));
        assert!(
            java.contains(
                "public Outer$Leak(Outer outer) {\n            this.b = outer;\n        }"
            ),
            "{java}"
        );
        assert!(r.healthy("Lr8/Outer$Leak;-><init>(Lr8/Outer;)V"));
    });
}

#[test]
fn the_plan_decides_once_which_member_classes_are_inner() {
    use dexrs_model::ClassId;
    let class_of = |program: &Program<'_>, desc: &str| -> ClassId {
        let ty = program.symbols().lookup_type(desc).unwrap();
        program.class_id(ty).unwrap()
    };
    class_common::with_fixture(&data(), "inner_table", |program| {
        let mut built = class_common::build(program, None);
        let lift = |m| class_common::lift_one(program, m);
        let table = dexrs_idioms::inner_table(program, &built.plan, &lift);
        // R8's renamed outer field `b`, stored from the parameter before Object(): inner.
        let in_ = class_of(program, "Lr8/Outer$In;");
        let d = table.get(in_).expect("Outer$In is inner");
        let b = program
            .symbols()
            .lookup_field_desc("Lr8/Outer$In;->b:Lr8/Outer;")
            .unwrap();
        assert_eq!(d.outer_field, Some(b));
        assert!(d.captures.is_empty());
        let ctor = program
            .symbols()
            .lookup_method_desc("Lr8/Outer$In;-><init>(Lr8/Outer;)V")
            .unwrap();
        assert_eq!(d.dropped.get(&ctor), Some(&vec![(0, b)]));
        // Reader reads Outer$Leak's field through another object: not inner, whatever unit
        // decides. Local and anonymous classes are left to their unit.
        assert!(table.get(class_of(program, "Lr8/Outer$Leak;")).is_none());
        assert!(table.get(class_of(program, "Lr8/K$f$1;")).is_none());
        // The passes with the table decide as without it here, except for PO$In, Ok$P,
        // Jg$D and Gk$A, which other units create or extend: without the table their units
        // decide alone, with the table every unit applies the decision (the tests below).
        let without = run(program, false);
        built.plan = built.plan.clone().with_inner(table);
        let units = std::mem::take(&mut built.units);
        for u in &units {
            let facts = class_common::facts(program, &built, u, &lift);
            let mut unit = u.unit.clone();
            let verdicts = run_class_passes(&mut unit, &facts, &mut Fuel::new(200_000_000));
            let top = program
                .symbols()
                .type_desc(program.class_by_id(unit.top).ty)
                .to_owned();
            if [
                "Lr8/PO;",
                "Lr8/PMaker;",
                "Lr8/PSub;",
                "Lr8/Ok;",
                "Lr8/OkMaker;",
                "Lr8/Jg;",
                "Lr8/JgUser;",
                "Lr8/Gk;",
                "Lr8/GkUser;",
            ]
            .contains(&top.as_str())
            {
                continue;
            }
            assert_eq!(
                class_common::java(program, &built.plan, &unit),
                without.java[&top],
                "{top}"
            );
            // Only a class the table leaves out is refused for it (Outer$Leak, which the
            // unit refused anyway for the read in Reader).
            let leak = dexrs_ast::MemberKey::Class(class_of(program, "Lr8/Outer$Leak;"));
            assert!(
                verdicts.iter().all(|v| v.reason
                    != "the plan decides otherwise whether the class is inner"
                    || v.subject == leak),
                "{top}: {verdicts:?}"
            );
        }
    });
    // javac's member classes: Inner$In is inner (its this$0 typed Inner), Inner$Nested is
    // static and not.
    for v in ["", ".release", ".r8"] {
        class_common::with_fixture(&format!("java-inner{v}"), "inner_table", |program| {
            let built = class_common::build(program, None);
            let lift = |m| class_common::lift_one(program, m);
            let table = dexrs_idioms::inner_table(program, &built.plan, &lift);
            let in_ = class_of(program, "Lfx/java/inner/Inner$In;");
            assert!(
                table.get(in_).is_some_and(|d| d.outer_field.is_some()),
                "{v}"
            );
            let nested = class_of(program, "Lfx/java/inner/Inner$Nested;");
            assert!(table.get(nested).is_none(), "{v}");
        });
    }
}

#[test]
fn an_interface_initialiser_reads_the_fields_its_locals_hold() {
    // BouncyCastle's OID interfaces: d8 keeps each value in a register for the next store
    // (`v1 = v0.branch(..)`) instead of reading the field back. Each local read becomes a
    // read of the field it was stored into, so every store is an initialiser.
    with_class_passes("interface_initialisers", |r| {
        let java = r.java("Lr8/Oids;");
        for line in [
            "Oid root = new Oid(\"0.4.0\");",
            "Oid ecc = Oids.root.branch(\"1.1\");",
            "Oid sig = Oids.ecc.branch(\"4.1\");",
            "Oid sha1 = Oids.sig.branch(\"1\");",
            "Oid sha2 = Oids.sig.branch(\"2\");",
        ] {
            assert!(java.contains(line), "{line}: {java}");
        }
        assert!(!java.contains("static {"), "{java}");
        assert!(
            r.fired(
                FIELD_INIT,
                "Lr8/Oids;-><clinit>()V",
                "static stores became initialisers"
            ),
            "{:?}",
            r.verdicts_of(FIELD_INIT, "Lr8/Oids;-><clinit>()V")
        );
    });
}

#[test]
fn a_static_initialiser_raising_a_checked_exception_is_wrapped() {
    use dexrs_idioms::{MethodThrows, Plan, PlanParts, UnitParts};
    class_common::with_fixture(&data(), "clinit_throws", |program| {
        let mut built = class_common::build(program, None);
        let lift = |m| class_common::lift_one(program, m);
        let symbols = program.symbols();
        let clinit = symbols.lookup_method_desc("Lr8/Io;-><clinit>()V").unwrap();
        let load = symbols
            .lookup_method_desc("Lr8/Io;->load()Ljava/lang/Object;")
            .unwrap();
        let io = symbols.lookup_type("Ljava/io/IOException;").unwrap();
        // The plan's throws: everything a <clinit> raises is undeclarable; load() declares
        // IOException.
        let mut throws = std::collections::BTreeMap::new();
        throws.insert(
            clinit,
            MethodThrows {
                printed: Box::default(),
                from_annotation: false,
                raised: vec![io].into_boxed_slice(),
                undeclarable: vec![io].into_boxed_slice(),
            },
        );
        throws.insert(
            load,
            MethodThrows {
                printed: vec![io].into_boxed_slice(),
                from_annotation: true,
                raised: vec![io].into_boxed_slice(),
                undeclarable: Box::default(),
            },
        );
        let parts = PlanParts {
            units: built
                .plan
                .units()
                .iter()
                .map(|u| UnitParts {
                    top: u.top(),
                    classes: u.classes().to_vec(),
                })
                .collect(),
            aliases: built.plan.aliases().clone(),
            env: built.plan.env().clone(),
            throws,
            framework: None,
            decl_refs: built.plan.decl_refs().clone(),
        };
        built.plan = Plan::new(program, parts).unwrap();
        let io_class = program
            .class_id(symbols.lookup_type("Lr8/Io;").unwrap())
            .unwrap();
        let units = std::mem::take(&mut built.units);
        let u = units
            .iter()
            .find(|u| u.unit.classes.iter().any(|c| c.id == io_class))
            .unwrap();
        let facts = class_common::facts(program, &built, u, &lift);
        let mut unit = u.unit.clone();
        // The skeleton prints the plan's throws (built before the plan above had them).
        if let Some(m) = unit.method_mut(load) {
            m.throws = vec![dexrs_ast::JType::class(io)];
        }
        let report = dexrs_idioms::run_idioms(
            &mut unit,
            &facts,
            dexrs_idioms::IdiomTarget::Java,
            &mut Fuel::new(200_000_000),
        );
        assert!(!report.budget_exhausted);
        let java = class_common::java(program, &built.plan, &unit);
        // `a` takes its initialiser; `b = load()` calls a method declaring IOException, which
        // a field initialiser could not catch: it stays in the static block with what
        // follows, and the block rethrows through the helper.
        assert!(java.contains("Object a = new Object();"), "{java}");
        assert!(!java.contains("Object b = "), "{java}");
        assert!(
            java.contains("static {\n        try {\n            b = load();"),
            "{java}"
        );
        assert!(java.contains("} catch (IOException "), "{java}");
        assert!(java.contains("throw dexrs$sneaky("), "{java}");
        assert!(
            java.contains("RuntimeException dexrs$sneaky(Throwable t) throws X"),
            "{java}"
        );
        let health = class_common::health(&unit, &facts);
        let key = dexrs_ast::MemberKey::Method(clinit);
        assert!(health.get(&key).is_none_or(Result::is_ok), "{health:?}");
    });
}

#[test]
fn kotlin_lambda_classes_fold_or_become_local_classes_with_their_captures() {
    with_class_passes("kotlin_lambdas", |r| {
        let java = r.java("Lr8/K;");
        // InnerClass static plus EnclosingMethod, capture `$s`, `super(1)` with the arity:
        // an anonymous class at its one creation site.
        assert!(r.fired(INNER, "Lr8/K$g$1;", "anonymous class captures"));
        assert!(r.fired(ANONYMOUS, "Lr8/K$g$1;", "anonymous class placed"));
        assert!(
            java.contains(
                "return new Lam(1) {\n            public final Object call() {\n                return str;"
            ),
            "{java}"
        );
        // A superclass and an interface, as kotlinc's lambdas have: no anonymous form, so a
        // local class declared where its capture is in scope.
        assert!(r.left(ANONYMOUS, "Lr8/K$f$1;", "superclass and interfaces"));
        assert!(
            java.contains("final class K$f$1 extends Lam implements Fn1 {"),
            "{java}"
        );
        assert!(
            java.contains("K$f$1() {\n                super(1);\n            }"),
            "{java}"
        );
        // A class that creates itself passing its own field for the capture (a coroutine
        // lambda's create): a local class, and the creation inside it drops the argument.
        assert!(r.fired(INNER, "Lr8/K$h$1;", "anonymous class captures"));
        assert!(r.left(ANONYMOUS, "Lr8/K$h$1;", "its own code names it"));
        assert!(
            java.contains("return new r8.K$h$1();\n            }"),
            "{java}"
        );
        assert_eq!(
            java.matches("anonymous class placed as a local class by dex-rs")
                .count(),
            2,
            "{java}"
        );
        for m in [
            "Lr8/K$f$1;-><init>(Ljava/lang/String;)V",
            "Lr8/K$h$1;-><init>(Ljava/lang/String;)V",
            "Lr8/K$h$1;->copy()Lr8/Lam;",
            "Lr8/K;->g(Ljava/lang/String;)Lr8/Lam;",
        ] {
            assert!(r.healthy(m), "{m}: {}", r.failure(m));
        }
    });
}

#[test]
fn the_prologue_moves_stores_and_statements_under_its_conditions() {
    with_class_passes("prologue_positive", |r| {
        // An R8 lambda group: parameter stores before Object's constructor (a pure chain).
        let m = "Lr8/Group;-><init>(Ljava/lang/Object;I)V";
        assert!(r.fired(
            PROLOGUE,
            m,
            "stores moved after the call (pure superclass chain)"
        ));
        // (It joins K's unit by rule (2) and prints where finish places it.)
        assert!(r.healthy(m), "{}", r.failure(m));
        // Redex's merged constructor: one super() per switch branch, before or after a
        // store, over a pure chain: one super() first.
        let m = "Lr8/Hoist;-><init>(Ljava/lang/Object;I)V";
        assert!(r.fired(
            PROLOGUE,
            m,
            "branched calls of a pure superclass chain hoisted first"
        ));
        assert!(r.healthy(m), "{}", r.failure(m));
        // A null check before a pure superclass constructor moves after it.
        let m = "Lr8/Free;-><init>(Ljava/lang/String;)V";
        assert!(r.fired(
            PROLOGUE,
            m,
            "statements moved after the call (pure superclass chain)"
        ));
        let java = r.java("Lr8/Free;");
        assert!(
            java.contains("super(3);\n        Objects.requireNonNull(str);\n        this.s = str;"),
            "{java}"
        );
        assert!(r.healthy(m), "{}", r.failure(m));
        // A plain field stored before this(..) to a pure delegate that does not store it.
        let m = "Lr8/DelegOk;-><init>(I)V";
        assert!(r.fired(
            PROLOGUE,
            m,
            "stores moved after this(..) (pure delegate chain)"
        ));
        let java = r.java("Lr8/DelegOk;");
        assert!(java.contains("this();\n        this.h = i;"), "{java}");
        assert!(r.healthy(m), "{}", r.failure(m));
        // Before a framework constructor (unknown), the check runs in exact order through
        // the synthesised helper.
        let m = "Lr8/Checked;-><init>(Ljava/lang/String;)V";
        assert!(r.fired(PROLOGUE, m, "parameter check wrapped in the call"));
        let java = r.java("Lr8/Checked;");
        assert!(java.contains("super(dexrs$pre(str));"), "{java}");
        assert!(
            java.contains("private static <T> T dexrs$pre(T t) {"),
            "{java}"
        );
        assert!(
            java.contains("Objects.requireNonNull(t);\n        return t;"),
            "{java}"
        );
        assert!(r.healthy(m), "{}", r.failure(m));
    });
}

#[test]
fn the_prologue_leaves_what_it_cannot_prove() {
    with_class_passes("prologue_negative", |r| {
        // Redex's branched super() calls over a superclass constructor that calls a method
        // on this (not pure): the calls stay where they are.
        let m = "Lr8/HoistB;-><init>(Ljava/lang/Object;I)V";
        assert!(r.left(
            PROLOGUE,
            m,
            "a superclass constructor calls a method on this"
        ));
        // The superclass constructor calls a method on this that the class overrides, and
        // the override reads the stored field: moving the store would change what it reads.
        let m = "Lr8/Sub;-><init>(I)V";
        assert!(r.left(
            PROLOGUE,
            m,
            "superclass constructor calls a method on this, and the class overrides a \
             supertype's method"
        ));
        assert!(r.failure(m).contains("MissingCtorCall"), "{}", r.failure(m));
        // The call's argument reads the stored field.
        let m = "Lr8/ReadsField;-><init>(I)V";
        assert!(r.left(PROLOGUE, m, "constructor call arguments use this"));
        assert!(r.failure(m).contains("MissingCtorCall"));
        // A null check before an argument with effects cannot wrap the checked argument (it
        // would run late): the whole prologue computes the first argument in a helper.
        let m = "Lr8/Checked2;-><init>(Ljava/lang/String;)V";
        assert!(
            r.fired(PROLOGUE, m, "argument computed in a helper"),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        let java = r.java("Lr8/Checked2;");
        assert!(java.contains("super(dexrs$arg(str), str);"), "{java}");
        assert!(
            java.contains(
                "private static ThreadGroup dexrs$arg(String str) {\n        \
                 Objects.requireNonNull(str);\n        return group();"
            ),
            "{java}"
        );
        assert!(r.healthy(m), "{}", r.failure(m));
        // A final field stored before this(..) (R8's merged constructors store their
        // `$r8$classId` so): Java takes it as assigned by the delegate.
        let m = "Lr8/DelegOk;-><init>(II)V";
        assert!(r.left(PROLOGUE, m, "a final field stored before this(..)"));
        assert!(r.failure(m).contains("MissingCtorCall"));
        // this(..) to a constructor that stores the same field.
        let m = "Lr8/Deleg;-><init>(I)V";
        assert!(r.left(
            PROLOGUE,
            m,
            "the delegated constructor stores a moved field"
        ));
        assert!(r.failure(m).contains("MissingCtorCall"));
    });
}

#[test]
fn the_prologue_needs_a_superclass_chain_that_keeps_this_to_itself() {
    with_class_passes("prologue_contained", |r| {
        // C9 overrides nothing, but B9's constructor hands this to Reg.add, which reads the
        // field C9 would store only after super(): (ii) needs the chain to keep this.
        let m = "Lr8/C9;-><init>(Ljava/lang/String;)V";
        assert!(
            r.left(PROLOGUE, m, "a superclass constructor lets this escape"),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        assert!(r.failure(m).contains("MissingCtorCall"), "{}", r.failure(m));
        // Base's constructor calls init() on this, which Mid (between Leaf and Base)
        // overrides to read Leaf's field.
        let m = "Lr8/Leaf;-><init>(Ljava/lang/String;)V";
        assert!(
            r.left(
                PROLOGUE,
                m,
                "a superclass overrides a method the chain calls on this"
            ),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        assert!(r.failure(m).contains("MissingCtorCall"), "{}", r.failure(m));
        // S8 implements an interface nothing defines: what C8.foo() overrides is unknown,
        // and S8's constructor calls a method on this (its private init()), so neither (ii)
        // nor (iii) holds.
        let m = "Lr8/C8;-><init>(Ljava/lang/String;)V";
        assert!(
            r.left(PROLOGUE, m, "a supertype is not known"),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        assert!(r.failure(m).contains("MissingCtorCall"), "{}", r.failure(m));
        // S5 is the same with a static call instead: its constructor keeps this to itself
        // entirely, so (iii) holds whatever C5 overrides, the unknown interface included.
        let m = "Lr8/C5;-><init>(Ljava/lang/String;)V";
        assert!(
            r.fired(
                PROLOGUE,
                m,
                "stores moved after the call (chain keeps this to itself)"
            ),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        assert!(r.healthy(m), "{}", r.failure(m));
    });
}

#[test]
fn the_prologue_types_and_names_its_helpers() {
    with_class_passes("prologue_helpers", |r| {
        // A call of a String method on the parameter: the helper's T is bounded by the
        // parameter's type, so the check compiles there as it does in the constructor.
        let m = "Lr8/W1;-><init>(Ljava/lang/String;)V";
        assert!(r.fired(PROLOGUE, m, "parameter check wrapped in the call"));
        let java = r.java("Lr8/W1;");
        assert!(java.contains("super(dexrs$pre(str));"), "{java}");
        assert!(
            java.contains(
                "private static <T extends String> T dexrs$pre(T t) {\n        t.trim();\n        return t;"
            ),
            "{java}"
        );
        assert!(r.healthy(m), "{}", r.failure(m));
        // Two constructors with the same check share one helper.
        let java = r.java("Lr8/Shared;");
        assert_eq!(java.matches("super(dexrs$pre(str));").count(), 2, "{java}");
        assert_eq!(java.matches("T dexrs$pre(").count(), 1, "{java}");
        // 65 distinct checks: 64 helpers with 64 names, and the last constructor is left.
        let java = r.java("Lr8/Many;");
        assert_eq!(
            java.matches("private static <T> T dexrs$pre").count(),
            64,
            "{java}"
        );
        assert_eq!(java.matches("T dexrs$pre$64(T t)").count(), 1, "{java}");
        assert!(!java.contains("dexrs$pre$65"), "{java}");
        // (Each round of the class passes proves the constructors again.)
        let left: BTreeSet<&String> = r
            .verdicts
            .iter()
            .filter(|(v, _)| {
                v.pass == PROLOGUE
                    && !v.fired
                    && v.reason == "too many parameter-check helpers in the class"
            })
            .map(|(_, n)| n)
            .collect();
        assert_eq!(left.len(), 1, "{left:?}");
        let fired: BTreeSet<&String> = r
            .verdicts
            .iter()
            .filter(|(v, n)| v.pass == PROLOGUE && v.fired && n.starts_with("Lr8/Many;"))
            .map(|(_, n)| n)
            .collect();
        assert_eq!(fired.len(), 64);
        for (v, n) in &r.verdicts {
            if v.pass == PROLOGUE && v.fired && n.starts_with("Lr8/Many;") {
                assert!(r.healthy(n), "{n}: {}", r.failure(n));
            }
        }
    });
}

#[test]
fn the_prologue_computes_an_argument_in_a_helper() {
    with_class_passes("prologue_arg", |r| {
        // A Parcel-reading constructor: the value read, checked and passed to super(..)
        // moves with its check into a helper that takes the Parcel.
        let m = "Lr8/P1;-><init>(Landroid/os/Parcel;)V";
        assert!(
            r.fired(PROLOGUE, m, "argument computed in a helper"),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        let java = r.java("Lr8/P1;");
        assert!(java.contains("super(dexrs$arg(parcel));"), "{java}");
        assert!(
            java.contains("private static String dexrs$arg(Parcel parcel) {"),
            "{java}"
        );
        assert!(java.contains(".readString();"), "{java}");
        assert!(java.contains("Objects.requireNonNull("), "{java}");
        assert!(r.healthy(m), "{}", r.failure(m));
        // An argument computed through a branch with an effect (no conditional expression
        // can hold it), before a framework constructor.
        let m = "Lr8/Br;-><init>(Ljava/lang/String;)V";
        assert!(
            r.fired(PROLOGUE, m, "argument computed in a helper"),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        let java = r.java("Lr8/Br;");
        assert!(java.contains("super(dexrs$arg(str));"), "{java}");
        assert!(java.contains("log();"), "{java}");
        assert!(java.contains(".trim();"), "{java}");
        assert!(r.healthy(m), "{}", r.failure(m));
        // The computed value is also stored after the call: the variable cannot leave.
        let m = "Lr8/Used;-><init>(Ljava/lang/String;)V";
        assert!(
            r.left(
                PROLOGUE,
                m,
                "a value computed before the call is used after it"
            ),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        assert!(r.failure(m).contains("MissingCtorCall"), "{}", r.failure(m));
        // Two arguments computed by consecutive groups of statements, in argument order:
        // one helper per group, each running where its argument is evaluated.
        let m = "Lr8/Two;-><init>(Ljava/lang/String;)V";
        assert!(
            r.fired(PROLOGUE, m, "arguments computed in helpers"),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        let java = r.java("Lr8/Two;");
        assert!(
            java.contains("super(dexrs$arg(), dexrs$arg$2(str));"),
            "{java}"
        );
        assert!(r.healthy(m), "{}", r.failure(m));
        // The same statements interleaved: the groups do not follow each other.
        let m = "Lr8/Two2;-><init>(Ljava/lang/String;)V";
        assert!(
            r.left(
                PROLOGUE,
                m,
                "statements before the call compute more than one argument"
            ),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        assert!(r.failure(m).contains("MissingCtorCall"), "{}", r.failure(m));
        // Kotlin's `$default` constructor: each defaulted parameter in its own helper.
        let m = "Lr8/KD;-><init>(Ljava/lang/String;JJILr8/KDM;)V";
        assert!(
            r.fired(PROLOGUE, m, "arguments computed in helpers"),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        let java = r.java("Lr8/KD;");
        assert!(java.contains("this(str, dexrs$arg("), "{java}");
        assert!(java.contains("), dexrs$arg$2("), "{java}");
        assert!(r.healthy(m), "{}", r.failure(m));
    });
}

#[test]
fn the_type_check_rejects_a_receiver_its_type_variable_does_not_bound() {
    use dexrs_idioms::{Scope, TypeErrorKind, UnitIndex, check_synth};
    class_common::with_fixture(&data(), "receiver_check", |program| {
        let mut built = class_common::build(program, None);
        let lift = |m| class_common::lift_one(program, m);
        let units = std::mem::take(&mut built.units);
        let w1 = program.symbols().lookup_type("Lr8/W1;").unwrap();
        let u = units
            .iter()
            .find(|u| u.unit.classes.iter().any(|c| c.ty == w1))
            .expect("W1's unit");
        let facts = class_common::facts(program, &built, u, &lift);
        let mut unit = u.unit.clone();
        let mut fuel = Fuel::new(200_000_000);
        run_class_passes(&mut unit, &facts, &mut fuel);
        let check = |unit: &dexrs_ast::UnitAst| {
            let index = UnitIndex::new(unit);
            let c = unit.classes.iter().find(|c| c.ty == w1).unwrap();
            let s = c.synth_method("dexrs$pre").expect("the helper");
            check_synth(s, &Scope::for_synth(&facts, unit, c, s).with_index(&index))
        };
        assert_eq!(check(&unit), Ok(()));
        // Unbounded, `t.trim()` names a method T does not have: javac rejects it, and so
        // does the type check.
        let c = unit.classes.iter_mut().find(|c| c.ty == w1).unwrap();
        let s = c.synth_method_mut("dexrs$pre").unwrap();
        s.type_params[0].bounds.clear();
        let err = check(&unit).expect_err("an unbounded receiver");
        assert_eq!(err.kind, TypeErrorKind::Receiver);
    });
}

#[test]
fn the_prologue_keeps_effects_in_their_order() {
    with_class_passes("prologue_order", |r| {
        // `o.super()` checks o for null first: the println before it cannot follow it.
        let m = "Lr8/Q$Sub;-><init>(Lr8/Q;)V";
        assert!(
            r.left(PROLOGUE, m, "statements before a qualified superclass call"),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        assert!(r.failure(m).contains("MissingCtorCall"), "{}", r.failure(m));
        // javac's own null check of the qualifier, alone, may follow it.
        let m = "Lr8/Q$Sub2;-><init>(Lr8/Q;)V";
        assert!(
            r.fired(
                PROLOGUE,
                m,
                "statements moved after the call (pure superclass chain)"
            ),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        assert!(r.healthy(m), "{}", r.failure(m));
    });
    // A concatenation calls toString() and an implicit unboxing throws: arguments with them
    // are not free of effects, so a check before them stays before them. The whole prologue
    // computes the first argument with an effect in a helper, which keeps that order.
    class_common::with_fixture(&data(), "prologue_order_whole", |program| {
        let r = run(program, true);
        assert!(r.regressions.is_empty(), "regressions: {:?}", r.regressions);
        let java = r.java("Lr8/C2;");
        assert!(java.contains("super(dexrs$arg(str, obj));"), "{java}");
        assert!(
            java.contains("Objects.requireNonNull(str);\n        return \"v\" + obj;"),
            "{java}"
        );
        let java = r.java("Lr8/C6;");
        assert!(java.contains("super(dexrs$arg(str, num));"), "{java}");
        assert!(
            java.contains("Objects.requireNonNull(str);\n        return num.intValue() + 1;")
                || java.contains("Objects.requireNonNull(str);\n        return num + 1;"),
            "{java}"
        );
        let java = r.java("Lr8/C7;");
        assert!(java.contains("this(dexrs$arg(str, obj), str);"), "{java}");
        assert!(
            java.contains("str.getClass();\n        return \"v\" + obj;"),
            "{java}"
        );
        for m in [
            "Lr8/C2;-><init>(Ljava/lang/String;Ljava/lang/Object;)V",
            "Lr8/C6;-><init>(Ljava/lang/String;Ljava/lang/Integer;)V",
            "Lr8/C7;-><init>(Ljava/lang/String;Ljava/lang/Object;)V",
        ] {
            assert!(r.healthy(m), "{m}: {}", r.failure(m));
        }
    });
}

#[test]
fn the_prologue_moves_stores_past_a_chain_that_keeps_this_to_itself() {
    with_class_passes("prologue_sealed", |r| {
        // SB's constructor branches on its parameter and calls a method on it (no pure
        // chain), and SC overrides toString() (no (ii)); but the chain passes `this` nowhere
        // and makes no call on it, so nothing can read SC's field before super() returns.
        let m = "Lr8/SC;-><init>(Ljava/lang/String;Ljava/lang/Object;)V";
        assert!(
            r.fired(
                PROLOGUE,
                m,
                "stores moved after the call (chain keeps this to itself)"
            ),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        let java = r.java("Lr8/SC;");
        assert!(
            java.contains("super(obj);\n        this.f = str;"),
            "{java}"
        );
        assert!(r.healthy(m), "{}", r.failure(m));
        // A finalizer of the class (SD) or of a subclass (SE2 extends SE) could see the
        // object of a chain that throws, with the field stored or not.
        for m in [
            "Lr8/SD;-><init>(Ljava/lang/String;Ljava/lang/Object;)V",
            "Lr8/SE;-><init>(Ljava/lang/String;Ljava/lang/Object;)V",
        ] {
            assert!(
                r.left(
                    PROLOGUE,
                    m,
                    "the object's class or a superclass or subclass declares finalize()"
                ),
                "{m}: {:?}",
                r.verdicts_of(PROLOGUE, m)
            );
            assert!(r.failure(m).contains("MissingCtorCall"), "{}", r.failure(m));
        }
    });
}

#[test]
fn the_prologue_moves_stores_past_a_listed_framework_constructor() {
    with_class_passes("prologue_listed", |r| {
        // AnimF (hink androidx.recyclerview.widget.f) stores its captures before
        // AnimatorListenerAdapter(), which the table lists as keeping this to itself, and
        // overrides onAnimationEnd: (ii) fails, but the chain up to Object keeps this to
        // itself, so the stores follow super() (condition (iii) with the listed constructor
        // counting as program code).
        let m = "Lr8/AnimF;-><init>(Ljava/util/ArrayList;Ljava/lang/Object;Landroid/view/ViewPropertyAnimator;Landroid/view/View;)V";
        assert!(
            r.fired(
                PROLOGUE,
                m,
                "stores moved after the call (listed framework constructor keeps this to itself)"
            ),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        // The super() call comes first, implicit (the constructors pass marks it so).
        let java = r.java("Lr8/AnimF;");
        assert!(
            java.contains(
                "View view) {\n        this.d = arrayList;\n        this.a = obj;\n        this.b = viewPropertyAnimator;\n        this.c = view;\n    }"
            ),
            "{java}"
        );
        assert!(r.healthy(m), "{}", r.failure(m));
        // Two listed constructors in a row: AbstractSet() runs AbstractCollection().
        let m = "Lr8/SetOf;-><init>(Ljava/util/List;)V";
        assert!(
            r.fired(
                PROLOGUE,
                m,
                "stores moved after the call (listed framework constructor keeps this to itself)"
            ),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        assert!(
            r.java("Lr8/SetOf;")
                .contains("(List list) {\n        this.items = list;\n    }"),
            "{}",
            r.java("Lr8/SetOf;")
        );
        assert!(r.healthy(m), "{}", r.failure(m));
        // RuntimeException(String) is not listed (Throwable calls fillInStackTrace() on
        // this): the store stays and the constructor keeps its drop.
        let m = "Lr8/Fail;-><init>(Ljava/lang/String;I)V";
        assert!(
            r.left(
                PROLOGUE,
                m,
                "framework superclass constructor, and the class overrides a supertype's method"
            ),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        assert!(r.failure(m).contains("MissingCtorCall"), "{}", r.failure(m));
    });
}

#[test]
fn r8_lambda_groups_fold_case_by_case() {
    with_class_passes("lambda_groups", |r| {
        // LG merges three lambdas of Supplier: the class id each creation passes selects a
        // static method reference, an inlined synthetic lambda method, or (the default case)
        // a constructor reference.
        let java = r.java("Lr8/LGUser;");
        for want in [
            "return LGUser::name;",
            "return () -> \"inlined\";",
            "return LGUser::new;",
        ] {
            assert!(java.contains(want), "{want}: {java}");
        }
        assert!(r.fired(LAMBDAS, "Lr8/LG;", "lambda class hidden"));
        assert!(!java.contains("class LG "), "{java}");
        assert!(!java.contains("lambda$c$0"), "{java}");
        for m in [
            "Lr8/LGUser;->a()Ljava/util/function/Supplier;",
            "Lr8/LGUser;->b()Ljava/util/function/Supplier;",
            "Lr8/LGUser;->c()Ljava/util/function/Supplier;",
        ] {
            assert!(r.healthy(m), "{m}: {}", r.failure(m));
        }
        // A creation that passes a computed id leaves the group (LG2) as it is.
        assert!(r.left(
            LAMBDAS,
            "Lr8/LG2;",
            "a creation passes no class id the group handles"
        ));
        assert!(java.contains("LG2(i);"), "{java}");
    });
}

#[test]
fn a_bound_reference_prints_only_over_a_receiver_known_not_null() {
    // R8 inlines a lambda's body into its lambda class, which then calls a method on its
    // capture: `x::m` would throw at the creation when x is null (JLS §15.13.3), where the
    // lambda class only stores it, so it prints as the lambda making the call.
    with_class_passes("bound_references", |r| {
        let java = r.java("Lr8/Bnd;");
        assert!(java.contains("return () -> str.trim();"), "{java}");
        assert!(java.contains("return () -> str.getClass();"), "{java}");
        // With a parameter: the lambda takes the interface's (`Function.apply`).
        assert!(java.contains("return str2 -> str.concat(str2);"), "{java}");
        // A void method: the lambda's body is the call.
        assert!(java.contains("return () -> thread.start();"), "{java}");
        assert!(!java.contains("str::getClass"), "{java}");
        // javac's `s::trim` checks s first: the reference prints, and absorbs the check.
        assert!(java.contains("return str::trim;"), "{java}");
        assert!(!java.contains("requireNonNull"), "{java}");
        assert!(r.fired(
            LAMBDAS,
            "Lr8/Bnd;->make(Ljava/lang/String;)Ljava/util/function/Supplier;",
            "lambda (the bound receiver may be null)"
        ));
        assert!(r.fired(
            LAMBDAS,
            "Lr8/Bnd;->checked(Ljava/lang/String;)Ljava/util/function/Supplier;",
            "method reference"
        ));
        // A receiver read from a field at the creation stays where it is read: the class is
        // left alone.
        assert!(r.left(
            LAMBDAS,
            "Lr8/Bnd;->field()Ljava/util/function/Supplier;",
            "bound receiver may be null and is no final variable"
        ));
        assert!(java.contains("BndD(s);"), "{java}");
        for m in [
            "Lr8/Bnd;->make(Ljava/lang/String;)Ljava/util/function/Supplier;",
            "Lr8/Bnd;->checked(Ljava/lang/String;)Ljava/util/function/Supplier;",
            "Lr8/Bnd;->run(Ljava/lang/String;)Ljava/lang/Runnable;",
            "Lr8/Bnd;->concat(Ljava/lang/String;)Ljava/util/function/Function;",
            "Lr8/Bnd;->start(Ljava/lang/Thread;)Ljava/lang/Runnable;",
        ] {
            assert!(r.healthy(m), "{m}: {}", r.failure(m));
        }
        for c in [
            "Lr8/BndA;",
            "Lr8/BndB;",
            "Lr8/BndC;",
            "Lr8/BndE;",
            "Lr8/BndF;",
        ] {
            assert!(r.fired(LAMBDAS, c, "lambda class hidden"), "{c}");
        }
    });
}

#[test]
fn enums_are_recognised_by_their_static_initialiser() {
    with_class_passes("enums_by_shape", |r| {
        // R8 renamed the array field, inlined $values() into a local, renamed values() (which
        // another class calls) and valueOf() (which nothing calls).
        assert!(r.fired(ENUMS, "Lr8/E1;", "enum constants recovered"));
        let java = r.java("Lr8/E1;");
        let zed = java.find("ZED,").expect("ZED");
        let alpha = java.find("ALPHA;").expect("ALPHA");
        assert!(zed < alpha, "constants in ordinal order: {java}");
        assert!(
            java.contains("public static E1[] b() {\n        return values();\n    }"),
            "{java}"
        );
        assert!(java.contains("return values().length;"), "{java}");
        assert!(
            !java.contains(" c(String"),
            "the uncalled valueOf is hidden: {java}"
        );
        assert!(!java.contains("static {"), "<clinit> is gone: {java}");
        for m in ["Lr8/E1;->b()[Lr8/E1;", "Lr8/E1;->count()I"] {
            assert!(r.healthy(m), "{m}: {}", r.failure(m));
        }
        // An array another method writes into is not what values() returns.
        assert!(r.left(
            ENUMS,
            "Lr8/E2;",
            "the constants' array is written or passed on"
        ));
        // A constant whose field R8 renamed would print under another name.
        assert!(r.left(ENUMS, "Lr8/E3;", "constant name differs from its field"));
        // A constant whose field Redex removed prints under the name <clinit> passes...
        assert!(
            r.fired(ENUMS, "Lr8/E7;", "enum constants recovered"),
            "{:?}",
            r.verdicts_of(ENUMS, "Lr8/E7;")
        );
        assert!(
            r.java("Lr8/E7;").contains("    A,\n    B\n}"),
            "{}",
            r.java("Lr8/E7;")
        );
        // ...unless a field of the enum prints under it.
        assert!(r.left(
            ENUMS,
            "Lr8/E9;",
            "a constant without a field has a name Java cannot declare"
        ));
        // R8 inlined the constructor, and <clinit> reads B's local after the array.
        assert!(
            r.fired(ENUMS, "Lr8/E18;", "enum constants recovered"),
            "{:?}",
            r.verdicts_of(ENUMS, "Lr8/E18;")
        );
        let java = r.java("Lr8/E18;");
        assert!(java.contains("    A,\n    B;"), "{java}");
        assert!(java.contains(".add(E18.A);"), "{java}");
        assert!(java.contains(".add(valueOf(\"B\"));"), "{java}");
        // R8's ordinal literal in the constructor: right for the one constant passing it.
        assert!(
            r.fired(ENUMS, "Lr8/E8;", "enum constants recovered"),
            "{:?}",
            r.verdicts_of(ENUMS, "Lr8/E8;")
        );
        assert!(r.left(ENUMS, "Lr8/E10;", "constructor uses the name or ordinal"));
        // Redex: constants through a creating method, one without a field, the array
        // filled by System.arraycopy runs...
        assert!(
            r.fired(ENUMS, "Lr8/E13;", "enum constants recovered"),
            "{:?}",
            r.verdicts_of(ENUMS, "Lr8/E13;")
        );
        let java = r.java("Lr8/E13;");
        assert!(java.contains("    A01,\n    SECOND,\n    THIRD;"), "{java}");
        assert!(!java.contains("arraycopy"), "{java}");
        // ...unless another method calls the creating method.
        assert!(r.left(
            ENUMS,
            "Lr8/E14;",
            "an enum's creating method is called elsewhere"
        ));
        // A parameter null check before the implicit Enum(String, int) call moves after it
        // (the constructor-prologue row: that constructor ends a pure chain).
        assert!(
            r.fired(ENUMS, "Lr8/E15;", "enum constants recovered"),
            "{:?}",
            r.verdicts_of(ENUMS, "Lr8/E15;")
        );
        // Redex's constructor taking the ordinal first and the name last...
        assert!(
            r.fired(ENUMS, "Lr8/E16;", "enum constants recovered"),
            "{:?}",
            r.verdicts_of(ENUMS, "Lr8/E16;")
        );
        assert!(
            r.java("Lr8/E16;").contains("ONE(7)"),
            "{}",
            r.java("Lr8/E16;")
        );
        // ...unless it also stores the ordinal.
        assert!(r.left(ENUMS, "Lr8/E17;", "constructor uses the name or ordinal"));
        // kotlinc's array allocated first, each constant stored into it after its field.
        assert!(
            r.fired(ENUMS, "Lr8/E11;", "enum constants recovered"),
            "{:?}",
            r.verdicts_of(ENUMS, "Lr8/E11;")
        );
        assert!(r.left(
            ENUMS,
            "Lr8/E12;",
            "the constants' array is not the constants in order"
        ));
    });
}

#[test]
fn the_whole_list_keeps_the_rewritten_constructors_healthy() {
    class_common::with_fixture(&data(), "whole_list", |program| {
        let r = run(program, true);
        assert!(r.regressions.is_empty(), "regressions: {:?}", r.regressions);
        for m in [
            "Lr8/Group;-><init>(Ljava/lang/Object;I)V",
            "Lr8/Free;-><init>(Ljava/lang/String;)V",
            "Lr8/Checked;-><init>(Ljava/lang/String;)V",
            "Lr8/Outer$Leak;-><init>(Lr8/Outer;)V",
            "Lr8/K$f$1;-><init>(Ljava/lang/String;)V",
        ] {
            assert!(r.healthy(m), "{m}: {}", r.failure(m));
        }
        // Deterministic: a second run prints the same.
        let again = run(program, true);
        assert_eq!(again.java, r.java);
    });
}

#[test]
fn kotlin_enum_entries_keep_a_static_block_reading_values() {
    class_common::with_fixture(&data(), "enum_entries", |program| {
        let r = run_planned(program, false, Some("Lr8/N"));
        assert!(r.regressions.is_empty(), "regressions: {:?}", r.regressions);
        // kotlinc 1.9+ and R8 (mobywatel a2.n3): `d = b(); e = EE.a(d);` after the constants.
        let java = r.java("Lr8/N3;");
        assert!(
            r.fired(ENUMS, "Lr8/N3;", "enum constants recovered"),
            "{java}"
        );
        assert!(java.contains("Hidden,"), "{java}");
        assert!(java.contains("HalfExpanded;"), "{java}");
        assert!(java.contains("e = EE.a(values());"), "{java}");
        assert!(!java.contains("UnsupportedOperationException"), "{java}");
        assert!(!java.contains(" b()"), "$values() is hidden: {java}");
        assert!(
            r.healthy("Lr8/N3;-><clinit>()V"),
            "{}",
            r.failure("Lr8/N3;-><clinit>()V")
        );
        // d8 without R8: the array field read back and cast, enumEntries and the constructor
        // of its list each checking the array first (Intrinsics.checkNotNullParameter).
        let java = r.java("Lr8/N4;");
        assert!(
            r.fired(ENUMS, "Lr8/N4;", "enum constants recovered"),
            "{java}"
        );
        assert!(
            java.contains("$ENTRIES = EK.enumEntries((Enum[]) values());"),
            "{java}"
        );
        assert!(
            r.healthy("Lr8/N4;-><clinit>()V"),
            "{}",
            r.failure("Lr8/N4;-><clinit>()V")
        );
        // R8 removed the unread `$ENTRIES` field: the call's result is discarded.
        let java = r.java("Lr8/N6;");
        assert!(
            r.fired(ENUMS, "Lr8/N6;", "enum constants recovered"),
            "{java}"
        );
        assert!(java.contains("EE.a(values());"), "{java}");
        // A callee that does more with the array than keep it: values() is only a copy.
        assert!(r.left(
            ENUMS,
            "Lr8/N5;",
            "the constants' array is passed to code that may use it otherwise"
        ));
    });
}

#[test]
fn enums_r8_made_accessible_are_recovered() {
    class_common::with_fixture(&data(), "accessible_enums", |program| {
        let r = run_planned(program, false, Some("Lr8/N"));
        assert!(r.regressions.is_empty(), "regressions: {:?}", r.regressions);
        let java = r.java("Lr8/N7;");
        assert!(
            r.fired(ENUMS, "Lr8/N7;", "enum constants recovered"),
            "{:?}",
            r.verdicts_of(ENUMS, "Lr8/N7;")
        );
        // The call runs where it ran, the shared value is read by both constants.
        assert!(java.contains("First(NC.v(5), NC.K),"), "{java}");
        assert!(java.contains("Second(NC.v(6), NC.K);"), "{java}");
        assert!(java.contains("m = new EW(values());"), "{java}");
        // The array another class reads stays, holding a copy.
        let java = r.java("Lr8/N8;");
        assert!(java.contains("l = values();"), "{java}");
        assert!(java.contains("B;"), "{java}");
    });
}

#[test]
fn branched_calls_with_their_own_arguments_become_one() {
    with_class_passes("merged_call", |r| {
        let m = "Lr8/Mg;-><init>(I)V";
        assert!(
            r.fired(
                PROLOGUE,
                m,
                "branched calls became one with conditional arguments"
            ),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        assert!(r.healthy(m), "{}", r.failure(m));
        let java = r.java("Lr8/Mg;");
        assert!(
            java.contains("super(i == 1 ? \"one\" : NC.v(9), 6);\n        this.g = i;"),
            "{java}"
        );
    });
}

#[test]
fn units_creating_or_extending_an_inner_class_apply_the_plans_decision() {
    class_common::with_fixture(&data(), "inner_across_units", |program| {
        let r = run_planned(program, true, None);
        assert!(r.regressions.is_empty(), "regressions: {:?}", r.regressions);
        // PO$In is created by PMaker and extended by PSub, two other units: its own unit
        // drops the outer parameter, field and store as the table says.
        let java = r.java("Lr8/PO;");
        assert!(java.contains("public In(int i) {"), "{java}");
        assert!(java.contains("return PO.this.v + this.k;"), "{java}");
        assert!(java.contains("return new In(2);"), "{java}");
        assert!(r.healthy("Lr8/PO$In;-><init>(Lr8/PO;I)V"));
        // The creation absorbs d8's null check of the qualifier.
        let java = r.java("Lr8/PMaker;");
        assert!(java.contains("return po.new In(7);"), "{java}");
        assert!(!java.contains("requireNonNull"), "{java}");
        // The subclass's constructor calls `o.super(..)` (JLS §8.8.7.1).
        let java = r.java("Lr8/PSub;");
        assert!(java.contains("po.super(3);"), "{java}");
        assert!(!java.contains("requireNonNull"), "{java}");
        assert!(
            r.healthy("Lr8/PSub;-><init>(Lr8/PO;)V"),
            "{}",
            r.failure("Lr8/PSub;-><init>(Lr8/PO;)V")
        );
    });
}

#[test]
fn a_constructor_that_only_throws_gets_an_implicit_super_call() {
    with_class_passes("throw_null_ctor", |r| {
        // R8's `throw null` body of a constructor nothing calls (mobywatel
        // com.google.android.gms.dynamite.l): Object's constructor first is unobservable.
        for (m, class) in [
            ("Lr8/Thr;-><init>()V", "Lr8/Thr;"),
            ("Lr8/ThrOk;-><init>()V", "Lr8/ThrOk;"),
        ] {
            assert!(
                r.fired(
                    PROLOGUE,
                    m,
                    "implicit super() before a body that only throws"
                ),
                "{m}: {:?}",
                r.verdicts_of(PROLOGUE, m)
            );
            assert!(r.healthy(m), "{m}: {}", r.failure(m));
            let java = r.java(class);
            let name = class.trim_start_matches("Lr8/").trim_end_matches(';');
            assert!(
                java.contains(&format!("private {name}() {{\n        throw null;\n    }}")),
                "{java}"
            );
        }
        // A superclass chain that calls a method on this could see the object: left alone.
        let m = "Lr8/ThrSub;-><init>()V";
        assert!(
            r.verdicts_of(PROLOGUE, m).iter().all(|(f, _)| !f),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        assert!(!r.healthy(m));
    });
}

#[test]
fn kotlin_entry_classes_print_as_constant_bodies() {
    with_class_passes("enum_entry_classes", |r| {
        // kotlinc's named entry classes (no ACC_ENUM; mobywatel a60.a): each only created by
        // its constant, so it prints as that constant's body.
        let java = r.java("Lr8/KE;");
        assert!(
            r.fired(ENUMS, "Lr8/KE;", "enum constants recovered"),
            "{java}"
        );
        assert!(java.contains("ONE {"), "{java}");
        assert!(java.contains("TWO {"), "{java}");
        assert!(!java.contains("class KE$a"), "{java}");
        assert!(!java.contains("UnsupportedOperationException"), "{java}");
    });
}

#[test]
fn d8_hoisted_enum_arguments_print_in_the_constants() {
    class_common::with_fixture(&data(), "enum_hoisted", |program| {
        // mobywatel androidx.datastore.preferences.protobuf.b0 (JavaType): d8 hoists the
        // boxed defaults and the primitive class literals into registers before the
        // constants that use them (`Integer num = Integer.valueOf(0); Class<Integer> cls =
        // Integer.TYPE;`) and reuses `cls` for ENUM; the values go back into the arguments.
        let r = run_planned(program, true, Some("Lr8/JT"));
        assert!(r.regressions.is_empty(), "regressions: {:?}", r.regressions);
        let java = r.java("Lr8/JT;");
        for want in [
            "VOID(Void.class, Void.class, null),",
            "INT(int.class, Integer.class, 0),",
            "LONG(long.class, Long.class, 0L),",
            "BOOLEAN(boolean.class, Boolean.class, Boolean.FALSE),",
            "BYTE_STRING(BS.class, BS.class, BS.b),",
            "ENUM(int.class, Integer.class, null),",
            "MESSAGE(Object.class, Object.class, null);",
        ] {
            assert!(java.contains(want), "{want}: {java}");
        }
        assert!(!java.contains("static {"), "{java}");
        assert!(!java.contains("UnsupportedOperationException"), "{java}");
        assert!(
            r.healthy("Lr8/JT;-><init>(Ljava/lang/String;ILjava/lang/Class;Ljava/lang/Class;Ljava/lang/Object;)V"),
            "{java}"
        );
        // The class passes alone: the enum is recovered, the hoisted values in place.
        let r = run_planned(program, false, Some("Lr8/"));
        assert!(r.fired(ENUMS, "Lr8/JT;", "enum constants recovered"));
        // FT (protobuf FieldType) reads JT's constant INT into a register before its first
        // constant and reuses it: every constant reads it, C too, created in the array itself.
        let java = r.java("Lr8/FT;");
        assert!(
            r.fired(ENUMS, "Lr8/FT;", "enum constants recovered"),
            "{java}"
        );
        assert!(java.contains("A(JT.INT),"), "{java}");
        assert!(java.contains("B(JT.INT),"), "{java}");
        assert!(java.contains("C(JT.INT);"), "{java}");
        // FT2 first reads it in its second constant: JT's initialiser would run later.
        assert!(
            r.left(
                ENUMS,
                "Lr8/FT2;",
                "a constant's argument would be evaluated in another order than in the static initialiser"
            ),
            "{:?}",
            r.verdicts_of(ENUMS, "Lr8/FT2;")
        );
        // JT2 stores its hoisted Integer.TYPE again after the constants: read there too.
        assert!(
            r.fired(ENUMS, "Lr8/JT2;", "enum constants recovered"),
            "{:?}",
            r.verdicts_of(ENUMS, "Lr8/JT2;")
        );
    });
}

#[test]
fn enum_constants_through_kotlin_default_constructors_and_literal_names() {
    class_common::with_fixture(&data(), "enum_defaults", |program| {
        let r = run_planned(program, false, Some("Lr8/"));
        assert!(r.regressions.is_empty(), "regressions: {:?}", r.regressions);
        // mobywatel ct.a: two constants go through Kotlin's `$default` constructor, whose
        // arguments `(mask & 1) == 0 ? z : false` are a constant choice for the literal mask
        // each constant passes; the synthetic constructor, called by nothing else, is hidden.
        let java = r.java("Lr8/KDE;");
        assert!(
            r.fired(ENUMS, "Lr8/KDE;", "enum constants recovered"),
            "{java}"
        );
        for want in [
            "NO_ARGUMENTS(false, false),",
            "UNLESS_EMPTY(true, false),",
            "ALWAYS_PARENTHESIZED(true, true);",
        ] {
            assert!(java.contains(want), "{want}: {java}");
        }
        assert!(!java.contains("KDM"), "{java}");
        assert!(!java.contains("static {"), "{java}");
        assert!(r.healthy("Lr8/KDE;-><init>(Ljava/lang/String;IZZ)V"));
        // mobywatel oss_licenses.n3: R8 put the one constant's name and ordinal into its
        // constructor as literals; they are the constant's, so the constant prints as usual.
        let java = r.java("Lr8/One;");
        assert!(
            r.fired(ENUMS, "Lr8/One;", "enum constants recovered"),
            "{java}"
        );
        assert!(java.contains("    INSTANCE;"), "{java}");
        assert!(!java.contains("super("), "{java}");
        // A literal name other than the constant's would change name(): refused.
        assert!(
            r.left(ENUMS, "Lr8/One2;", "constructor uses the name or ordinal"),
            "{:?}",
            r.verdicts_of(ENUMS, "Lr8/One2;")
        );
    });
}

#[test]
fn a_table_held_inner_class_drops_its_outer_parameter_in_its_own_unit() {
    class_common::with_fixture(&data(), "inner_forced", |program| {
        let r = run_planned(program, true, Some("Lr8/"));
        assert!(r.regressions.is_empty(), "regressions: {:?}", r.regressions);
        // hink r7.g$d (OkHttp's PingRunnable): another unit creates it as `ok.new P(..)`;
        // its constructor reads the outer instance inside the arguments of super(..),
        // which d8 computed in statements before the call: `Ok.this` there, as Java allows.
        let java = r.java("Lr8/Ok;");
        assert!(
            java.contains(
                "public P(boolean z, int i, int i2) {\n            super(\"OkHttp %s ping %08x%08x\", new Object[]{Ok.this.f, i, i2});"
            ),
            "{java}"
        );
        assert!(!java.contains("Ok g;"), "{java}");
        assert!(
            r.java("Lr8/OkMaker;")
                .contains("return ok.new P(true, i, i2);"),
            "{}",
            r.java("Lr8/OkMaker;")
        );
        let m = "Lr8/Ok$P;-><init>(Lr8/Ok;ZII)V";
        assert!(r.healthy(m), "{}", r.failure(m));
        // mobywatel jg.c$d: `Objects.requireNonNull(outer)` before the store goes with it
        // (`jg.new D()` checks jg at the creation).
        let java = r.java("Lr8/Jg;");
        assert!(java.contains("public D() {\n        }"), "{java}");
        assert!(!java.contains("requireNonNull"), "{java}");
        assert!(
            r.java("Lr8/JgUser;").contains("return jg.new D();"),
            "{}",
            r.java("Lr8/JgUser;")
        );
        let m = "Lr8/Jg$D;-><init>(Lr8/Jg;)V";
        assert!(r.healthy(m), "{}", r.failure(m));
        // mobywatel u0.k2$a: a generic inner class of a generic class, created elsewhere,
        // whose own inner class (u0.k2$a$a) reads its outer field through its own: the
        // store stays before Object() for this pass (the prologue pass leaves a store the
        // table drops), which drops it once B reads `A.this.d`.
        let java = r.java("Lr8/Gk;");
        assert!(java.contains("public A(String str) {"), "{java}");
        assert!(java.contains("return Gk.this.s;"), "{java}");
        assert!(java.contains("public final class B {"), "{java}");
        assert!(!java.contains("A.this.d"), "{java}");
        assert!(!java.contains("Gk<S> d;"), "{java}");
        assert!(
            r.java("Lr8/GkUser;").contains("return gk.new A(str);"),
            "{}",
            r.java("Lr8/GkUser;")
        );
        for m in [
            "Lr8/Gk$A;-><init>(Lr8/Gk;Ljava/lang/String;)V",
            "Lr8/Gk$A;->s()Ljava/lang/Object;",
            "Lr8/Gk$A$B;->t()Ljava/lang/Object;",
        ] {
            assert!(r.healthy(m), "{m}: {}", r.failure(m));
        }
    });
}

#[test]
fn the_prologue_reads_a_shared_static_final_value_where_it_is_used() {
    with_class_passes("prologue_shared", |r| {
        // mobywatel androidx.lifecycle.w0.<init>(y0): d8 reads the Kotlin object J7.a once
        // into a register two argument computations use. The read goes into each argument
        // (a static final field: the second read gives the same value, its class already
        // initialised by the first, which runs where the original did), and the one
        // statement left computes the first argument in a helper.
        let m = "Lr8/W0;-><init>(Ljava/util/List;)V";
        assert!(
            r.fired(PROLOGUE, m, "argument computed in a helper"),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        let java = r.java("Lr8/W0;");
        assert!(
            java.contains("this(dexrs$arg(list), J7.a.d(list), J7.a.c(list));"),
            "{java}"
        );
        assert!(r.healthy(m), "{}", r.failure(m));
        // A copy constructor reading its parameter's fields between `new` copies (mobywatel
        // cc.i0): the structurer keeps every value in its argument, so no prologue is left.
        let java = r.java("Lr8/CP;");
        assert!(
            java.contains("this(cp.a, new ArrayList(cp.b), new ArrayList(cp.c));"),
            "{java}"
        );
        assert!(r.healthy("Lr8/CP;-><init>(Lr8/CP;)V"));
        // A shared value the code after the call reads again stays a variable (mobywatel
        // MaterialToolbar): moving it into the argument alone would leave that read without
        // its declaration.
        let m = "Lr8/MT;-><init>()V";
        assert!(
            r.left(
                PROLOGUE,
                m,
                "a value computed before the call is used after it"
            ),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        assert!(r.failure(m).contains("MissingCtorCall"), "{}", r.failure(m));
    });
}

#[test]
fn an_enclosing_instance_another_class_would_shadow_stays_qualified() {
    // JLS §15.9.2: an unqualified `new C()` binds the innermost lexically enclosing class of
    // which C is a member, inheritance counted. Sub extends Ou, so inherits C: its creation
    // over `Ou.this` (Kotlin's `this@Ou.C()`, which has no null check) stays qualified, where
    // `new C()` would attach the C to the Sub.
    class_common::with_fixture(&data(), "implicit_outer", |program| {
        let r = run_planned(program, false, Some("Lr8/Ou"));
        assert!(r.regressions.is_empty(), "regressions: {:?}", r.regressions);
        let java = r.java("Lr8/Ou;");
        assert!(java.contains("return Ou.this.new C();"), "{java}");
        // Mid inherits nothing from Ou: the creation binds Ou.this unqualified.
        assert!(java.contains("return new C();"), "{java}");
        for m in [
            "Lr8/Ou$Sub;->make()Lr8/Ou$C;",
            "Lr8/Ou$Mid;->make()Lr8/Ou$C;",
        ] {
            assert!(r.healthy(m), "{m}: {}", r.failure(m));
        }
    });
}

/// `tests/data/long_prologue.dex`, written by `tests/data/long_prologue/gen.py`.
fn long_prologue() -> String {
    format!(
        "{}/tests/data/long_prologue.dex",
        env!("CARGO_MANIFEST_DIR")
    )
}

#[test]
fn a_long_prologue_is_walked_once() {
    // 6000 reads of a Kotlin object's INSTANCE, each passed twice, before super(..) (H: one
    // argument computed; H2: two, each group reading INSTANCE values the others share). The
    // pass used to compare statements pairwise (the review measured 20 s at 16000 in a
    // release build); each statement's reads and writes now come from one walk, and every
    // later step is a lookup. This test runs in about a second.
    class_common::with_fixture(&long_prologue(), "long_prologue", |program| {
        let r = run(program, false);
        assert!(r.regressions.is_empty(), "regressions: {:?}", r.regressions);
        assert!(r.fired(
            PROLOGUE,
            "Lq/H;-><init>(I)V",
            "argument computed in a helper"
        ));
        assert!(r.fired(
            PROLOGUE,
            "Lq/H2;-><init>(I)V",
            "arguments computed in helpers"
        ));
        let java = r.java("Lq/H;");
        assert!(java.contains("super(dexrs$arg(i), Kt.mk(i));"), "{java}");
        for m in ["Lq/H;-><init>(I)V", "Lq/H2;-><init>(I)V"] {
            assert!(r.healthy(m), "{m}: {}", r.failure(m));
        }
    });
}

#[test]
fn a_long_prologue_runs_out_of_fuel_rather_than_time() {
    // The pass charges every statement it walks: with the fuel for the constructor's first
    // look and not for the walk of its statements it stops at the budget, changing nothing.
    class_common::with_fixture(&long_prologue(), "long_prologue_budget", |program| {
        let built = class_common::build(program, Some("Lq/H;"));
        let u = built
            .units
            .iter()
            .find(|u| {
                program
                    .symbols()
                    .type_desc(program.class_by_id(u.unit.top).ty)
                    == "Lq/H;"
            })
            .expect("the unit of H");
        let lift = |m| class_common::lift_one(program, m);
        let facts = class_common::facts(program, &built, u, &lift);
        let nodes: u64 = u.unit.classes[0]
            .methods()
            .map(|m| dexrs_idioms::walk::node_count(&m.body.stmts) as u64)
            .sum();
        let prologue = dexrs_idioms::class::passes()
            .into_iter()
            .find(|p| p.name() == PROLOGUE)
            .expect("the pass");
        let before = class_common::java(program, &built.plan, &u.unit);
        let mut unit = u.unit.clone();
        let mut fuel = Fuel::new(nodes + nodes / 2);
        assert!(!prologue.run(&mut unit, &facts, &mut fuel));
        assert!(fuel.is_exhausted());
        assert_eq!(class_common::java(program, &built.plan, &unit), before);
        // With the fuel it needs, it fires.
        let mut unit = u.unit.clone();
        assert!(prologue.run(&mut unit, &facts, &mut Fuel::new(nodes * 64)));
    });
}

#[test]
fn a_helper_takes_no_name_a_declared_method_prints_under() {
    // Rn declares its own `dexrs$arg(String)` (dex-rs output compiled and decompiled
    // again): the helper its constructor earns is named dexrs$arg$2, not a second
    // dexrs$arg(String) javac would reject.
    with_class_passes("helper_names", |r| {
        let m = "Lr8/Rn;-><init>(Ljava/lang/String;)V";
        assert!(r.fired(PROLOGUE, m, "argument computed in a helper"));
        let java = r.java("Lr8/Rn;");
        assert!(java.contains("super(dexrs$arg$2(str));"), "{java}");
        assert_eq!(
            java.matches("static String dexrs$arg(").count(),
            1,
            "{java}"
        );
        assert!(r.healthy(m), "{}", r.failure(m));
    });
}

#[test]
fn a_check_crosses_a_superclass_constructor_that_only_creates_quiet_objects() {
    with_class_passes("prologue_quiet", |r| {
        let m = "Lr8/VmC;-><init>(Ljava/lang/String;)V";
        assert!(r.healthy(m), "{}", r.failure(m));
        let java = r.java("Lr8/VmC;");
        assert!(
            java.contains("(String str) {\n        VmChk.i(str);\n        this.f = str;\n    }"),
            "{java}"
        );
        // Creating VmLoud runs its static initialiser, which the check may prevent.
        let m = "Lr8/VmD;-><init>(Ljava/lang/String;)V";
        assert!(
            r.left(
                PROLOGUE,
                m,
                "a superclass constructor creates an object with an effect"
            ),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
    });
}

#[test]
fn stores_cross_the_constructor_of_an_aidl_stub() {
    with_class_passes("prologue_binder", |r| {
        let m = "Lr8/BImpl;-><init>(Ljava/lang/Object;)V";
        assert!(
            r.fired(
                PROLOGUE,
                m,
                "stores moved after the call (listed framework constructor keeps this to itself)"
            ),
            "{:?}",
            r.verdicts_of(PROLOGUE, m)
        );
        assert!(r.healthy(m), "{}", r.failure(m));
        // BOver's own attachInterface() reads the field.
        let m = "Lr8/BOver;-><init>(Ljava/lang/Object;)V";
        assert!(!r.healthy(m), "{}", r.java("Lr8/BOver;"));
    });
}
