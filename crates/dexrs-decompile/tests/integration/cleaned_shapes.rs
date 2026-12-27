//! The shapes an IR stage leaves of code a Phase 3 pass hides (plugin run P4's backlog,
//! `.orchestration` item "From P3": methods hidden without the plugin print with it). With
//! `string-decrypt`, the stage folds the value a call computes and removes the call when
//! it has no effect, or keeps it for its effect (`docs/DEOBF.md` §6.2, §7.1); the hiding
//! passes declined the cleaned bodies. Here a test-only stage cleans a method by replacing
//! its IR with the lifted IR of a template method of class `cs/Tpl` with the same
//! parameters (a template that writes `Tpl`'s own field `dummy` writes the field the mapping
//! names instead, so that the template class refers to no member of the class it stands
//! in for), which is how the real stage's outcomes look, and each unit is decompiled with and
//! without it:
//!
//! - an accessor whose forwarded call folded (`return true;`) and whose caller no longer
//!   calls it is hidden as an accessor;
//! - a d8 lambda class whose method's call of the implementation method was removed (the
//!   implementation does nothing) becomes `() -> {}`, and one whose call folded to `false`
//!   becomes `i -> false`, each with its class and its implementation method hidden;
//! - an enum whose `<clinit>` stores the array `$values()` returned, the call folded,
//!   hides `$values()`.
//!
//! And the cleaned shapes that must not be hidden:
//!
//! - a javac `lambda$` implementation that an `invoke-custom` call site names through a
//!   method handle (`fixtures/dex/java-invokedynamic.dex`), cleaned to `return 7;`, is no
//!   accessor: it stays the call site's lambda, `(a, b) -> 7`;
//! - a cleaned d8 lambda class whose creation computes a captured value with an effect
//!   (`new L(tick())`, or a field read that may throw) is no lambda: the value would no
//!   longer be computed. A captured literal is dropped, and that class becomes `() -> {}`.
//!
//! Without the stage each unit prints as Phase 3 printed it.

use super::common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::any::Any;

    use dexrs_ast::{HideKind, Tier};
    use dexrs_decompile::{DecompileOptions, Hooks, UnitOutput, decompile_unit};
    use dexrs_ir::{Fuel, MethodIr, Op};
    use dexrs_model::{ClassId, MethodId, Program};
    use dexrs_plugin::{
        ClassScan, IrStage, MethodDeobf, PluginOptions, StageCx, StageFacts, StageMethod,
        StageOutcome, StageReport,
    };

    use super::common;

    /// The methods the stage cleans, each with the template whose lifted IR it becomes.
    const CLEAN: &[(&str, &str)] = &[
        // The accessor's forwarded call `check(s)` folded to `true` and removed.
        (
            "Lcs/Acc;->access$000(Ljava/lang/String;)Z",
            "Lcs/Tpl;->yes(Ljava/lang/String;)Z",
        ),
        // Its caller: `return access$000(s);` folded to `return true;`.
        (
            "Lcs/Acc;->use(Ljava/lang/String;)Z",
            "Lcs/Tpl;->use(Ljava/lang/String;)Z",
        ),
        // The lambda class's `run()`: the call of the empty implementation removed.
        (
            "Lcs/Lam$$ExternalSyntheticLambda0;->run()V",
            "Lcs/Tpl;->run()V",
        ),
        // A lambda class with a parameter and a result: the implementation's value folded
        // to `false` and its call removed.
        (
            "Lcs/Lam$$ExternalSyntheticLambda1;->test(I)Z",
            "Lcs/Tpl;->test(I)Z",
        ),
        // The enum's `<clinit>`: `$VALUES = $values();` folded to `$VALUES = new En[0];`.
        ("Lcs/En;-><clinit>()V", "Lcs/Tpl;->values()V"),
        // A javac lambda implementation an `invoke-custom` site names: `a * b + twice(a)`
        // folded to `7`.
        (
            "Lfx/java/invokedynamic/InvokeDynamic;->lambda$nonCapturing$0(II)I",
            "Lcs/Tpl;->seven(II)I",
        ),
        // Lambda classes with one capture, whose `run()` calls the empty implementation
        // with it: the call removed. The creations compute the capture with a call, a
        // field read and a literal.
        (
            "Lcs/Cap$$ExternalSyntheticLambda0;->run()V",
            "Lcs/Tpl;->run()V",
        ),
        (
            "Lcs/Cap$$ExternalSyntheticLambda1;->run()V",
            "Lcs/Tpl;->run()V",
        ),
        (
            "Lcs/Cap$$ExternalSyntheticLambda2;->run()V",
            "Lcs/Tpl;->run()V",
        ),
    ];

    /// The field a template writes in place of `Lcs/Tpl;->dummy`, by cleaned method.
    const FIELDS: &[(&str, &str)] = &[("Lcs/En;-><clinit>()V", "Lcs/En;->$VALUES:[Lcs/En;")];

    struct NoFacts;

    impl StageFacts for NoFacts {
        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    /// The test-only stage: cleans each method of [`CLEAN`] to its template's lifted IR.
    struct TemplateStage;

    impl IrStage for TemplateStage {
        fn scan(&self, _: &Program<'_>, _: ClassId, _: &StageCx<'_>, _: &mut Fuel) -> ClassScan {
            ClassScan(Box::new(()))
        }

        fn merge(
            &self,
            _: &Program<'_>,
            _: Vec<ClassScan>,
            _: &StageCx<'_>,
            _: &mut Fuel,
        ) -> Box<dyn StageFacts> {
            Box::new(NoFacts)
        }

        fn clean(
            &self,
            program: &Program<'_>,
            _: &dyn StageFacts,
            ir: &MethodIr,
            cx: &StageCx<'_>,
            fuel: &mut Fuel,
        ) -> StageOutcome {
            let s = program.symbols();
            let desc = s.method_descriptor(ir.method);
            let Some((_, tpl)) = CLEAN.iter().find(|(m, _)| *m == desc) else {
                return StageOutcome::Unchanged {
                    record: MethodDeobf::default(),
                };
            };
            let tpl = s.lookup_method_desc(tpl).expect("the template");
            let mut out = (cx.lift)(tpl, fuel).expect("the template lifts");
            out.method = ir.method;
            if let Some((_, f)) = FIELDS.iter().find(|(m, _)| *m == desc) {
                let dummy = s.lookup_field_desc("Lcs/Tpl;->dummy:[Lcs/En;").unwrap();
                let to = s.lookup_field_desc(f).expect("the field");
                for inst in &mut out.insts {
                    if let Op::StaticPut { field, .. } = &mut inst.op {
                        if *field == dummy {
                            *field = to;
                        }
                    }
                }
            }
            StageOutcome::Cleaned {
                ir: out,
                record: MethodDeobf::default(),
            }
        }

        fn notes(&self, _: &MethodDeobf, _: &PluginOptions) -> Vec<Box<str>> {
            Vec::new()
        }

        fn report(
            &self,
            _: &Program<'_>,
            _: &dyn StageFacts,
            _: &[(MethodId, StageMethod<'_>)],
            _: &StageCx<'_>,
        ) -> StageReport {
            StageReport::new()
        }
    }

    static TEMPLATE_STAGE: TemplateStage = TemplateStage;

    fn class(name: &str, body: &str) -> (String, String) {
        (
            format!("{}.smali", name.replace(['/', '$'], "_")),
            body.to_owned(),
        )
    }

    const OBJECT_CTOR: &str = ".method public constructor <init>()V\n    .registers 1\n    \
        invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    return-void\n.end method\n";

    fn classes() -> Vec<(String, String)> {
        vec![
            class(
                "cs/Acc",
                &format!(
                    ".class public Lcs/Acc;\n.super Ljava/lang/Object;\n\n{OBJECT_CTOR}\n\
                     .method private static check(Ljava/lang/String;)Z\n    .registers 1\n    \
                     const/4 p0, 0x1\n    return p0\n.end method\n\n\
                     .method static synthetic access$000(Ljava/lang/String;)Z\n    .registers 1\n    \
                     invoke-static {{p0}}, Lcs/Acc;->check(Ljava/lang/String;)Z\n    \
                     move-result p0\n    return p0\n.end method\n\n\
                     .method public use(Ljava/lang/String;)Z\n    .registers 2\n    \
                     invoke-static {{p1}}, Lcs/Acc;->access$000(Ljava/lang/String;)Z\n    \
                     move-result p1\n    return p1\n.end method\n"
                ),
            ),
            class(
                "cs/Lam",
                &format!(
                    ".class public Lcs/Lam;\n.super Ljava/lang/Object;\n\n{OBJECT_CTOR}\n\
                     .method public static make()Ljava/lang/Runnable;\n    .registers 1\n    \
                     new-instance v0, Lcs/Lam$$ExternalSyntheticLambda0;\n    \
                     invoke-direct {{v0}}, Lcs/Lam$$ExternalSyntheticLambda0;-><init>()V\n    \
                     return-object v0\n.end method\n\n\
                     .method static synthetic lambda$make$0()V\n    .registers 0\n    \
                     return-void\n.end method\n\n\
                     .method public static pred()Lcs/Pred;\n    .registers 1\n    \
                     new-instance v0, Lcs/Lam$$ExternalSyntheticLambda1;\n    \
                     invoke-direct {{v0}}, Lcs/Lam$$ExternalSyntheticLambda1;-><init>()V\n    \
                     return-object v0\n.end method\n\n\
                     .method static synthetic lambda$pred$1(I)Z\n    .registers 2\n    \
                     const/16 v0, 0x2a\n    if-ne p0, v0, :no\n    const/4 p0, 0x1\n    \
                     return p0\n    :no\n    const/4 p0, 0x0\n    return p0\n.end method\n"
                ),
            ),
            class(
                "cs/Pred",
                ".class public interface abstract Lcs/Pred;\n.super Ljava/lang/Object;\n\n\
                 .method public abstract test(I)Z\n.end method\n",
            ),
            class(
                "cs/Lam$$ExternalSyntheticLambda1",
                ".class public final synthetic Lcs/Lam$$ExternalSyntheticLambda1;\n\
                 .super Ljava/lang/Object;\n.implements Lcs/Pred;\n\n\
                 .method public synthetic constructor <init>()V\n    .registers 1\n    \
                 invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    return-void\n.end method\n\n\
                 .method public final test(I)Z\n    .registers 2\n    \
                 invoke-static {p1}, Lcs/Lam;->lambda$pred$1(I)Z\n    move-result p1\n    \
                 return p1\n.end method\n",
            ),
            class(
                "cs/Lam$$ExternalSyntheticLambda0",
                ".class public final synthetic Lcs/Lam$$ExternalSyntheticLambda0;\n\
                 .super Ljava/lang/Object;\n.implements Ljava/lang/Runnable;\n\n\
                 .method public synthetic constructor <init>()V\n    .registers 1\n    \
                 invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    return-void\n.end method\n\n\
                 .method public final run()V\n    .registers 1\n    \
                 invoke-static {}, Lcs/Lam;->lambda$make$0()V\n    return-void\n.end method\n",
            ),
            class(
                "cs/En",
                ".class public final enum Lcs/En;\n.super Ljava/lang/Enum;\n\n\
                 .annotation system Ldalvik/annotation/Signature;\n    value = {\n        \
                 \"Ljava/lang/Enum<\",\n        \"Lcs/En;\",\n        \">;\"\n    }\n\
                 .end annotation\n\n\
                 .field private static final synthetic $VALUES:[Lcs/En;\n\n\
                 .method static constructor <clinit>()V\n    .registers 1\n    \
                 invoke-static {}, Lcs/En;->$values()[Lcs/En;\n    move-result-object v0\n    \
                 sput-object v0, Lcs/En;->$VALUES:[Lcs/En;\n    return-void\n.end method\n\n\
                 .method private static synthetic $values()[Lcs/En;\n    .registers 1\n    \
                 const/4 v0, 0x0\n    new-array v0, v0, [Lcs/En;\n    return-object v0\n\
                 .end method\n\n\
                 .method private constructor <init>(Ljava/lang/String;I)V\n    .registers 3\n    \
                 invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V\n    \
                 return-void\n.end method\n\n\
                 .method public static values()[Lcs/En;\n    .registers 1\n    \
                 sget-object v0, Lcs/En;->$VALUES:[Lcs/En;\n    \
                 invoke-virtual {v0}, [Lcs/En;->clone()Ljava/lang/Object;\n    \
                 move-result-object v0\n    check-cast v0, [Lcs/En;\n    return-object v0\n\
                 .end method\n\n\
                 .method public static valueOf(Ljava/lang/String;)Lcs/En;\n    .registers 2\n    \
                 const-class v0, Lcs/En;\n    \
                 invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;\n    \
                 move-result-object p0\n    check-cast p0, Lcs/En;\n    return-object p0\n\
                 .end method\n",
            ),
            class(
                "cs/Tpl",
                &format!(
                    ".class public Lcs/Tpl;\n.super Ljava/lang/Object;\n\n\
                     .field static dummy:[Lcs/En;\n\n{OBJECT_CTOR}\n\
                     .method public static yes(Ljava/lang/String;)Z\n    .registers 1\n    \
                     const/4 p0, 0x1\n    return p0\n.end method\n\n\
                     .method public use(Ljava/lang/String;)Z\n    .registers 3\n    \
                     const/4 v0, 0x1\n    return v0\n.end method\n\n\
                     .method public run()V\n    .registers 1\n    return-void\n.end method\n\n\
                     .method public test(I)Z\n    .registers 2\n    \
                     const/4 p1, 0x0\n    return p1\n.end method\n\n\
                     .method public static values()V\n    .registers 1\n    \
                     const/4 v0, 0x0\n    new-array v0, v0, [Lcs/En;\n    \
                     sput-object v0, Lcs/Tpl;->dummy:[Lcs/En;\n    return-void\n.end method\n\n\
                     .method public static seven(II)I\n    .registers 2\n    \
                     const/4 p0, 0x7\n    return p0\n.end method\n"
                ),
            ),
            class(
                "cs/Cap",
                &format!(
                    ".class public Lcs/Cap;\n.super Ljava/lang/Object;\n\n\
                     .field static count:I\n\n.field n:I\n\n{OBJECT_CTOR}\n\
                     .method public static tick()I\n    .registers 1\n    \
                     sget v0, Lcs/Cap;->count:I\n    add-int/lit8 v0, v0, 0x1\n    \
                     sput v0, Lcs/Cap;->count:I\n    return v0\n.end method\n\n\
                     .method public static make()Ljava/lang/Runnable;\n    .registers 2\n    \
                     new-instance v0, Lcs/Cap$$ExternalSyntheticLambda0;\n    \
                     invoke-static {{}}, Lcs/Cap;->tick()I\n    move-result v1\n    \
                     invoke-direct {{v0, v1}}, Lcs/Cap$$ExternalSyntheticLambda0;-><init>(I)V\n    \
                     return-object v0\n.end method\n\n\
                     .method public static read(Lcs/Cap;)Ljava/lang/Runnable;\n    .registers 3\n    \
                     new-instance v0, Lcs/Cap$$ExternalSyntheticLambda1;\n    \
                     iget v1, p0, Lcs/Cap;->n:I\n    \
                     invoke-direct {{v0, v1}}, Lcs/Cap$$ExternalSyntheticLambda1;-><init>(I)V\n    \
                     return-object v0\n.end method\n\n\
                     .method public static five()Ljava/lang/Runnable;\n    .registers 2\n    \
                     new-instance v0, Lcs/Cap$$ExternalSyntheticLambda2;\n    \
                     const/4 v1, 0x5\n    \
                     invoke-direct {{v0, v1}}, Lcs/Cap$$ExternalSyntheticLambda2;-><init>(I)V\n    \
                     return-object v0\n.end method\n\n\
                     .method static synthetic lambda$make$0(I)V\n    .registers 1\n    \
                     return-void\n.end method\n\n\
                     .method static synthetic lambda$read$1(I)V\n    .registers 1\n    \
                     return-void\n.end method\n\n\
                     .method static synthetic lambda$five$2(I)V\n    .registers 1\n    \
                     return-void\n.end method\n"
                ),
            ),
            capture_class(0, "make$0"),
            capture_class(1, "read$1"),
            capture_class(2, "five$2"),
        ]
    }

    /// The d8 lambda class `cs/Cap$$ExternalSyntheticLambda<k>`: one captured `int`, and
    /// `run()` calling `Cap.lambda$<imp>(int)` with it.
    fn capture_class(k: usize, imp: &str) -> (String, String) {
        let name = format!("cs/Cap$$ExternalSyntheticLambda{k}");
        let body = format!(
            ".class public final synthetic L{name};\n.super Ljava/lang/Object;\n\
             .implements Ljava/lang/Runnable;\n\n\
             .field public final synthetic f$0:I\n\n\
             .method public synthetic constructor <init>(I)V\n    .registers 2\n    \
             invoke-direct {{p0}}, Ljava/lang/Object;-><init>()V\n    \
             iput p1, p0, L{name};->f$0:I\n    return-void\n.end method\n\n\
             .method public final run()V\n    .registers 2\n    \
             iget v0, p0, L{name};->f$0:I\n    \
             invoke-static {{v0}}, Lcs/Cap;->lambda${imp}(I)V\n    return-void\n.end method\n"
        );
        class(&name, &body)
    }

    /// The unit of class `name` (a binary name) decompiled with the stage when `stage`.
    fn unit(program: &Program<'_>, name: &str, stage: bool) -> UnitOutput {
        let opts = DecompileOptions {
            tidy: false,
            ..DecompileOptions::default()
        };
        let hooks = if stage {
            Hooks {
                stage: Some(&TEMPLATE_STAGE),
                ..Hooks::none()
            }
        } else {
            Hooks::none()
        };
        let plan = dexrs_decompile::plan(program, &opts, &hooks);
        let c = common::class_named(program, name);
        decompile_unit(program, &plan, plan.unit_of(c).unwrap(), &opts, &hooks).unwrap()
    }

    /// The tier method `desc` of `out` prints at.
    fn tier(program: &Program<'_>, out: &UnitOutput, desc: &str) -> Tier {
        let m = program.symbols().lookup_method_desc(desc).unwrap();
        out.methods
            .iter()
            .find(|x| x.method == m)
            .unwrap_or_else(|| panic!("{desc} not reported"))
            .tier
    }

    /// Why method `desc` of `out` is hidden, `None` when it prints.
    fn hidden(program: &Program<'_>, out: &UnitOutput, desc: &str) -> Option<String> {
        let m = program.symbols().lookup_method_desc(desc).unwrap();
        let r = out
            .methods
            .iter()
            .find(|x| x.method == m)
            .unwrap_or_else(|| panic!("{desc} not reported"));
        assert!(r.tier <= Tier::Statement, "{r:?}");
        r.hidden.clone()
    }

    fn with_program(f: impl FnOnce(&Program<'_>)) {
        let Some((_scratch, dex)) = common::smali::assemble("cleaned-shapes", &classes()) else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        f(&program);
    }

    /// [`with_program`] over `fixtures/dex/java-invokedynamic.dex` (d8 `--no-desugaring`:
    /// its lambdas are `invoke-custom` sites) and the generated classes, which hold the
    /// templates.
    fn with_invokedynamic(f: impl FnOnce(&Program<'_>)) {
        let Some((_scratch, dex)) = common::smali::assemble("cleaned-shapes-indy", &classes())
        else {
            return;
        };
        let fixture = common::open(&dexrs_testkit::fixtures_dir().join("java-invokedynamic.dex"));
        let templates = common::open(&dex);
        let mut entries = common::entries(&fixture);
        entries.extend(common::entries(&templates));
        let program = common::program(&entries, Some(common::embedded()));
        f(&program);
    }

    #[test]
    fn a_cleaned_lambda_implementation_a_call_site_names_stays_its_lambda() {
        // The accessors pass runs before the lambdas pass, and printed code does not name
        // a method through a call site's handle: the cleaned implementation, `return 7;`,
        // once looked like a cleaned accessor nothing calls and was hidden as one, and
        // the lambdas pass, finding its implementation hidden, left the site raw, so
        // `nonCapturing()` printed a throwing stub at the listing tier.
        with_invokedynamic(|program| {
            let class = "fx/java/invokedynamic/InvokeDynamic";
            let imp = "Lfx/java/invokedynamic/InvokeDynamic;->lambda$nonCapturing$0(II)I";
            let site = "Lfx/java/invokedynamic/InvokeDynamic;->nonCapturing()Ljava/util/function/IntBinaryOperator;";
            let lambda = HideKind::Lambda.to_string();
            let plain = unit(program, class, false);
            assert!(plain.text.contains("* b + twice("), "{}", plain.text);
            assert_eq!(tier(program, &plain, site), Tier::Expression);
            assert_eq!(
                hidden(program, &plain, imp).as_deref(),
                Some(lambda.as_str())
            );
            let with = unit(program, class, true);
            assert_eq!(
                hidden(program, &with, imp).as_deref(),
                Some(lambda.as_str()),
                "{}",
                with.text
            );
            assert_eq!(
                tier(program, &with, site),
                Tier::Expression,
                "{}",
                with.text
            );
            assert!(with.text.contains(") -> 7;"), "{}", with.text);
            assert!(
                !with.text.contains("UnsupportedOperationException"),
                "{}",
                with.text
            );
        });
    }

    #[test]
    fn a_cleaned_lambda_class_keeps_a_capture_computed_with_an_effect() {
        // The cleaned `run()` reads no capture, so the lambda would drop the creation's
        // arguments: `new L(tick())` must still call `tick()`, and `new L(cap.n)` must
        // still read the field (it throws when `cap` is null). A literal capture is
        // dropped, and its class becomes the lambda (as Phase 3 already inlines the
        // implementation over it).
        with_program(|program| {
            let plain = unit(program, "cs/Cap", false);
            for k in 0..2 {
                assert!(
                    plain
                        .text
                        .contains(&format!("new Cap$$ExternalSyntheticLambda{k}(")),
                    "{}",
                    plain.text
                );
            }
            assert!(
                !plain.text.contains("ExternalSyntheticLambda2"),
                "{}",
                plain.text
            );
            let with = unit(program, "cs/Cap", true);
            assert!(
                with.text
                    .contains("new Cap$$ExternalSyntheticLambda0(tick())"),
                "{}",
                with.text
            );
            assert!(
                with.text
                    .contains("new Cap$$ExternalSyntheticLambda1(cap.n)"),
                "{}",
                with.text
            );
            assert!(
                !with.text.contains("ExternalSyntheticLambda2"),
                "{}",
                with.text
            );
            assert!(with.text.contains("return () -> {"), "{}", with.text);
            assert_eq!(
                hidden(program, &with, "Lcs/Cap;->lambda$five$2(I)V").as_deref(),
                Some(HideKind::Lambda.to_string().as_str()),
                "{}",
                with.text
            );
            for imp in ["Lcs/Cap;->lambda$make$0(I)V", "Lcs/Cap;->lambda$read$1(I)V"] {
                assert_eq!(hidden(program, &with, imp), None, "{imp}\n{}", with.text);
            }
        });
    }

    #[test]
    fn a_cleaned_accessor_nothing_calls_is_hidden() {
        with_program(|program| {
            let acc = "Lcs/Acc;->access$000(Ljava/lang/String;)Z";
            let plain = unit(program, "cs/Acc", false);
            assert!(plain.text.contains("return check(str);"), "{}", plain.text);
            assert_eq!(
                hidden(program, &plain, acc).as_deref(),
                Some(HideKind::Accessor.to_string().as_str())
            );
            let with = unit(program, "cs/Acc", true);
            assert!(!with.text.contains("access$000"), "{}", with.text);
            assert_eq!(
                hidden(program, &with, acc).as_deref(),
                Some(HideKind::Accessor.to_string().as_str()),
                "{}",
                with.text
            );
        });
    }

    #[test]
    fn a_cleaned_lambda_class_becomes_a_lambda_and_hides_its_implementation() {
        with_program(|program| {
            let imp = "Lcs/Lam;->lambda$make$0()V";
            let plain = unit(program, "cs/Lam", false);
            assert!(plain.text.contains("return () -> {"), "{}", plain.text);
            assert!(hidden(program, &plain, imp).is_some());
            let with = unit(program, "cs/Lam", true);
            assert!(with.text.contains("return () -> {"), "{}", with.text);
            assert!(
                !with.text.contains("ExternalSyntheticLambda0"),
                "{}",
                with.text
            );
            assert_eq!(
                hidden(program, &with, imp).as_deref(),
                Some(HideKind::Lambda.to_string().as_str()),
                "{}",
                with.text
            );
        });
    }

    #[test]
    fn a_cleaned_lambda_class_with_a_parameter_and_a_result_becomes_a_lambda() {
        with_program(|program| {
            let imp = "Lcs/Lam;->lambda$pred$1(I)Z";
            let plain = unit(program, "cs/Lam", false);
            assert!(plain.text.contains("return i -> "), "{}", plain.text);
            assert!(hidden(program, &plain, imp).is_some());
            let with = unit(program, "cs/Lam", true);
            assert!(with.text.contains("return i -> false;"), "{}", with.text);
            assert!(
                !with.text.contains("ExternalSyntheticLambda1"),
                "{}",
                with.text
            );
            assert!(!with.text.contains("42"), "{}", with.text);
            assert_eq!(
                hidden(program, &with, imp).as_deref(),
                Some(HideKind::Lambda.to_string().as_str()),
                "{}",
                with.text
            );
        });
    }

    #[test]
    fn a_cleaned_enum_initialiser_hides_its_values_method() {
        with_program(|program| {
            let values = "Lcs/En;->$values()[Lcs/En;";
            let plain = unit(program, "cs/En", false);
            assert!(plain.text.contains("public enum En {"), "{}", plain.text);
            assert_eq!(
                hidden(program, &plain, values).as_deref(),
                Some(HideKind::EnumSupport.to_string().as_str())
            );
            let with = unit(program, "cs/En", true);
            assert!(with.text.contains("public enum En {"), "{}", with.text);
            assert!(!with.text.contains("$values"), "{}", with.text);
            assert_eq!(
                hidden(program, &with, values).as_deref(),
                Some(HideKind::EnumSupport.to_string().as_str()),
                "{}",
                with.text
            );
        });
    }
}
