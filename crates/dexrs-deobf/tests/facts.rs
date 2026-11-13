//! The whole-program facts (`docs/DEOBF.md` §4.1 to §4.7, §10.4, §10.5, §10.7): one test per
//! rule over a smali program (`tests/data/facts`, assembled with the jadx distribution's
//! `smali` jar; those tests skip, saying why, without it or `java`), the deobf fixtures
//! (`fixtures/dex/deobf-*`, every variant), the thread-count and scan-order independence of
//! the facts, hostile fuel budgets, hostile lifts and scan lists, and the real applications
//! (`apk_`). The probes of the review findings and the generated hostile shapes are in
//! `tests/facts_probes.rs`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    missing_docs
)]

use std::path::PathBuf;

use dexrs_deobf::{EnlargeCause, UnscannedReason, merge_scans, scan_class};
use dexrs_ir::Fuel;
use dexrs_model::{ClassId, MethodId};
use dexrs_plugin::{ClassScan, StageCx, WireArray, WireValue};

#[path = "data/facts/harness.rs"]
mod harness;
use harness::*;

#[test]
fn tables_scalars_pools_and_dex_values_come_from_the_prefix() {
    with_smali(|p| {
        let f = facts(p);
        let pool = "Lf/Pool;";
        assert_eq!(
            value(&f, p, pool, "T", "[I"),
            Some(&WireValue::Array(WireArray::Int(vec![1, 2, 3])))
        );
        assert_eq!(
            value(&f, p, pool, "N", "[Ljava/lang/String;"),
            Some(&WireValue::Array(WireArray::Ref {
                ty: "[Ljava/lang/String;".into(),
                items: vec![string("a"), string("b")],
            }))
        );
        assert_eq!(
            value(&f, p, pool, "S", "Ljava/lang/String;"),
            Some(&string("hello"))
        );
        assert_eq!(
            value(&f, p, pool, "L", "J"),
            Some(&WireValue::Long(0x1_2345_6789))
        );
        // §10.5: never stored, its static value.
        assert_eq!(value(&f, p, pool, "K", "I"), Some(&WireValue::Int(7)));
        assert!(matches!(
            value(&f, p, pool, "BIG", "[I"),
            Some(WireValue::Array(_))
        ));
        // Rule 2: outside the initialisation the read folds; in <clinit> it does not.
        let t = field(p, pool, "T", "[I");
        assert!(f.static_value(t, method(p, pool, "read", "()I")).is_some());
        assert!(
            f.static_value(t, method(p, pool, "<clinit>", "()V"))
                .is_none()
        );
        assert!(f.init_pure(ty(p, pool)));
        // §4.5: arrays longer than max-table-size are not recorded.
        let small = facts_with(p, &["string-decrypt.max-table-size=50"], 1);
        assert_eq!(value(&small, p, pool, "BIG", "[I"), None);
        assert!(value(&small, p, pool, "T", "[I").is_some());
        // §4.8 is stage 4b's: no static is classified.
        assert_eq!(f.static_kind(t), None);
    });
}

#[test]
fn arrays_and_scalars_with_other_uses_or_writers_are_not_recorded() {
    with_smali(|p| {
        let f = facts(p);
        let mut_ = "Lf/Mut;";
        // C reaches only Arrays.toString (the read-only list).
        assert_eq!(
            value(&f, p, mut_, "C", "[I"),
            Some(&WireValue::Array(WireArray::Int(vec![4, 5])))
        );
        // A is written after <clinit>, B is passed to a program method.
        assert_eq!(value(&f, p, mut_, "A", "[I"), None);
        assert_eq!(value(&f, p, mut_, "B", "[I"), None);
        // D and E hold one array and E's value is returned: both are mutable.
        assert_eq!(value(&f, p, mut_, "D", "[I"), None);
        assert_eq!(value(&f, p, mut_, "E", "Ljava/lang/Object;"), None);
        // W and R are written outside the trusted writers (R does not fall back to its
        // static value); Z is stored beyond the prefix.
        assert_eq!(value(&f, p, mut_, "W", "I"), None);
        assert_eq!(value(&f, p, mut_, "R", "I"), None);
        assert_eq!(value(&f, p, mut_, "Z", "I"), None);
    });
}

#[test]
fn class_init_helpers_are_trusted_only_when_only_clinit_calls_them() {
    with_smali(|p| {
        let f = facts(p);
        let h = "Lf/Helper;";
        assert_eq!(
            value(&f, p, h, "P", "Ljava/lang/String;"),
            Some(&string("p"))
        );
        assert_eq!(value(&f, p, h, "Q", "Ljava/lang/String;"), None);
        let pf = field(p, h, "P", "Ljava/lang/String;");
        assert!(f.static_value(pf, method(p, h, "other", "()V")).is_some());
        assert!(
            f.static_value(pf, method(p, h, "init$0", "()V")).is_none(),
            "in during(D)"
        );
    });
}

#[test]
fn a_store_after_a_call_whose_handler_completes_is_beyond_the_prefix() {
    with_smali(|p| {
        let f = facts(p);
        assert_eq!(value(&f, p, "Lf/Guard;", "Y", "Ljava/lang/String;"), None);
    });
}

#[test]
fn circular_initialisation_bounds_the_reads_and_refuses_init_purity() {
    with_smali(|p| {
        let f = facts(p);
        let cyc = "Lf/Cyc;";
        let x = field(p, cyc, "X", "Ljava/lang/String;");
        assert_eq!(f.static_fact(x).map(|s| &s.value), Some(&string("x")));
        // readX runs during Cyc's initialisation (through Cyc2.<clinit>), plain does not.
        assert!(
            f.static_value(x, method(p, cyc, "readX", "()Ljava/lang/String;"))
                .is_none()
        );
        assert!(
            f.static_value(x, method(p, cyc, "plain", "()Ljava/lang/String;"))
                .is_some()
        );
        assert!(f.may_run_during_init(ty(p, cyc), method(p, "Lf/Cyc2;", "<clinit>", "()V")));
        // Rule 3: X2 is stored after a call (Cyc2's initialisation) that reads it.
        assert_eq!(value(&f, p, cyc, "X2", "Ljava/lang/String;"), None);
        let x2 = field(p, cyc, "X2", "Ljava/lang/String;");
        assert!(
            f.clinit_order_refusals()
                .iter()
                .any(|r| r.class == ty(p, cyc) && r.field == Some(x2))
        );
        assert!(!f.init_pure(ty(p, cyc)));
        assert!(!f.init_pure(ty(p, "Lf/Cyc2;")));
        assert!(
            f.clinit_order_refusals()
                .iter()
                .any(|r| r.field.is_none() && r.detail == "circular initialisation")
        );
    });
}

#[test]
fn init_purity_follows_the_runs_effects_and_api_levels() {
    with_smali(|p| {
        let f = facts(p);
        assert!(f.init_pure(ty(p, "Lf/Pure;")), "builds an init-pure Box");
        assert!(f.init_pure(ty(p, "Lf/Box;")));
        assert!(!f.init_pure(ty(p, "Lf/Impure;")), "reads the clock");
        assert!(!f.init_pure(ty(p, "Lf/UsesImpure;")), "instantiates Impure");
        // StandardCharsets is API 19: init-pure at min-sdk 21, not at 1.
        assert!(f.init_pure(ty(p, "Lf/Api19;")));
        assert!(f.framework_init_decisions() >= 1);
        let old = facts_with(p, &["string-decrypt.min-sdk=1"], 1);
        assert!(!old.init_pure(ty(p, "Lf/Api19;")));
        assert!(old.init_pure(ty(p, "Lf/Pure;")));
    });
}

#[test]
fn unresolved_reflection_enlarges_during() {
    with_smali(|p| {
        let f = facts(p);
        let refl = ty(p, "Lf/Refl;");
        let run = method(p, "Lf/Refl;", "run", "()V");
        let e = f
            .enlargements()
            .iter()
            .find(|e| e.class == refl)
            .expect("an enlargement of during(Refl)");
        assert_eq!(
            (e.method, e.cause, e.added),
            (run, EnlargeCause::Reflection, 2)
        );
        let c = f.class(refl).expect("Refl's facts");
        assert!(!c.during_everything);
        assert!(c.during.contains(&method(p, "Lf/Target;", "m", "()V")));
        let v = field(p, "Lf/Refl;", "V", "I");
        assert!(
            f.static_value(v, method(p, "Lf/Refl;", "use", "()I"))
                .is_some()
        );
        assert!(
            f.static_value(v, method(p, "Lf/Target;", "n", "()V"))
                .is_none()
        );
    });
}

#[test]
fn framework_callbacks_enlarge_during() {
    with_smali(|p| {
        // The strict rules (trust-statics=false): the callback edge is followed.
        let f = facts_with(p, &["string-decrypt.trust-statics=false"], 2);
        let cb = ty(p, "Lf/Cb;");
        let go = method(p, "Lf/Cb;", "go", "()V");
        assert!(f.enlargements().iter().any(|e| e.class == cb
            && e.method == go
            && e.cause == EnlargeCause::FrameworkCallback
            && e.added > 0));
        // A callback may reach Cmp.compareTo and the native Guard.ext behind Guard's
        // <clinit>: every method may run during Cb's initialisation.
        assert!(f.class(cb).is_some_and(|c| c.during_everything));
        let v = field(p, "Lf/Cb;", "V", "I");
        let read = method(p, "Lf/Pool;", "read", "()I");
        assert!(f.static_value(v, read).is_none());
        // With trust-statics (rule (c), the default), during(Cb) does not follow the
        // callback: no enlargement, Pool.read is outside during(Cb), and the read rests on
        // rule (c); Cb.go itself still runs during the initialisation.
        let t = facts(p);
        assert!(
            !t.enlargements()
                .iter()
                .any(|e| e.class == cb && e.cause == EnlargeCause::FrameworkCallback)
        );
        assert!(t.class(cb).is_some_and(|c| !c.during_everything));
        assert_eq!(t.static_value(v, read), Some(&WireValue::Int(2)));
        assert_eq!(
            t.read_trust(v, read),
            Some(dexrs_deobf::TrustRule::Callbacks)
        );
        assert!(
            t.static_value(v, method(p, "Lf/Cb;", "go", "()V"))
                .is_none()
        );
    });
}

#[test]
fn a_resolved_field_set_poisons_only_its_field() {
    // Run P4 (§4.3, §8.1): Poke's Field.setInt on the field looked up as
    // Victim.class.getDeclaredField("F") resolves to Victim.F, an untrusted write of that
    // field alone, with the strict rules and with trust-statics alike. (Stage 3 counted it
    // as an unresolvable write of both of Victim's fields; the unresolvable shapes are in
    // tests/reflect.rs.)
    with_smali(|p| {
        for opts in [&[][..], &["string-decrypt.trust-statics=false"][..]] {
            let f = facts_with(p, opts, 2);
            assert_eq!(value(&f, p, "Lf/Victim;", "F", "I"), None, "{opts:?}");
            assert!(
                value(&f, p, "Lf/Victim;", "G", "Ljava/lang/String;").is_some(),
                "{opts:?}"
            );
            assert!(f.unresolved_writes().is_empty(), "{opts:?}");
            // Other classes keep their facts.
            assert!(value(&f, p, "Lf/Pool;", "T", "[I").is_some());
        }
    });
}

#[test]
fn instance_strings_need_every_construction_to_store_one_constant() {
    with_smali(|p| {
        let f = facts(p);
        let s = |class: &str, name: &str| {
            f.instance_string(field(p, class, name, "Ljava/lang/String;"))
                .map(String::from_utf16_lossy)
        };
        // Stored "S" by two constructors, the third delegating through this(..).
        assert_eq!(s("Lf/Str;", "s").as_deref(), Some("S"));
        // Two constructors store different constants; one reads u before its store.
        assert_eq!(s("Lf/Str;", "t"), None);
        assert_eq!(s("Lf/Str;", "u"), None);
        // A superclass constructor that touches only its own field lets nothing escape.
        assert_eq!(s("Lf/StrOk2;", "k").as_deref(), Some("K"));
        // this escapes, a superclass constructor calls an overridable method, Serializable,
        // a finaliser, a store outside the constructors, a field that is not final.
        assert_eq!(s("Lf/StrEsc;", "e"), None);
        assert_eq!(s("Lf/StrBad;", "k"), None);
        assert_eq!(s("Lf/StrSer;", "z"), None);
        assert_eq!(s("Lf/StrFin;", "z"), None);
        assert_eq!(s("Lf/StrW;", "w"), None);
        assert_eq!(s("Lf/StrPlain;", "n"), None);
        assert_eq!(f.instance_strings().len(), 2);
    });
}

#[test]
fn an_unscanned_method_disqualifies_every_field() {
    // An unscanned method may write any field by reflection (`setAccessible(true)` lifts
    // Java access) and call any class-init helper, so the facts record no value and no
    // instance string anywhere (stricter than DEOBF 4.1's accessible fields, for soundness).
    with_smali(|p| {
        let bad = method(p, "Lf/Un;", "bad", "()V");
        let opts = options(&[]);
        let l = |m: MethodId, fuel: &mut Fuel| if m == bad { None } else { lift(p, m, fuel) };
        let cx = StageCx {
            opts: &opts,
            jdk: None,
            pipelines: None,
            lift: &l,
        };
        let s = scans(p, &cx, 2, PLAN_FUEL);
        let f = merge_scans(p, s, &cx, &mut Fuel::new(PLAN_FUEL));
        assert_eq!(
            f.unscanned().collect::<Vec<_>>(),
            [(bad, UnscannedReason::Lift)]
        );
        let full = facts(p);
        let far = "Lg/Far;";
        // Private fields of another nest and package-private fields of another package,
        // which Java access would keep from bad(), and every other field.
        assert_eq!(value(&full, p, far, "P", "I"), Some(&WireValue::Int(3)));
        for (class, name, desc) in [
            (far, "P", "I"),
            (far, "Q", "Ljava/lang/String;"),
            (far, "PKG", "I"),
            (far, "PUB", "I"),
            ("Lf/Pool;", "T", "[I"),
            ("Lf/Pool;", "K", "I"),
            ("Lf/Un;", "Z", "I"),
        ] {
            assert_eq!(value(&f, p, class, name, desc), None, "{class}.{name}");
        }
        assert_eq!(f.statics().len(), 0);
        assert_eq!(f.instance_strings().len(), 0);
        assert!(full.instance_strings().len() > 0);
        // The report counts what the unscanned method disabled: the class, and every field
        // that would otherwise have been recorded.
        assert_eq!(f.disabled_classes(), 1);
        let recorded = (full.statics().len() + full.instance_strings().len()) as u64;
        assert!(
            f.disabled_fields() >= recorded,
            "{} < {recorded}",
            f.disabled_fields()
        );
        assert!(!f.exhausted());
    });
}

/// The fixture sets and their variants.
const SETS: [&str; 6] = [
    "opaque",
    "seedpool",
    "overhaul",
    "scratch",
    "stringfog",
    "crypto",
];
const VARIANTS: [&str; 3] = ["", ".release", ".r8"];

#[test]
fn the_deobf_fixtures_have_the_facts_their_rows_need() {
    for v in VARIANTS {
        with_program(&fixture(&format!("deobf-seedpool{v}.dex")), |p| {
            let f = facts(p);
            let fog = "Lpool/Fog;";
            let Some(WireValue::Array(WireArray::Ref { ty: t, items })) =
                value(&f, p, fog, "POOL", "[Ljava/lang/String;")
            else {
                panic!("Fog.POOL is a pool ({v})");
            };
            assert_eq!((&**t, items.len()), ("[Ljava/lang/String;", 1));
            assert!(f.init_pure(ty(p, fog)), "pool.Fog is init-pure ({v})");
            let pool = field(p, fog, "POOL", "[Ljava/lang/String;");
            assert!(
                f.static_value(pool, method(p, fog, "s", "(J)Ljava/lang/String;"))
                    .is_some()
            );
        });
        with_program(&fixture(&format!("deobf-opaque{v}.dex")), |p| {
            let f = facts(p);
            let g = "Lop/Guarded;";
            // The char pool and key a class-init helper unpacks (§10.4, §10.7).
            let Some(WireValue::Array(WireArray::Char(pool))) = value(&f, p, g, "POOL", "[C")
            else {
                panic!("Guarded.POOL ({v})");
            };
            assert_eq!(pool.len(), 29);
            assert_eq!(
                value(&f, p, g, "KEY", "J"),
                Some(&WireValue::Long(0x5_DEEC_E66D))
            );
            // loopPool: filled in a loop, beyond the prefix.
            assert_eq!(value(&f, p, g, "LOOP", "[C"), None);
            // The counters the decoders write.
            for c in ["$10", "$11", "$12", "$20", "$21"] {
                assert_eq!(value(&f, p, g, c, "I"), None, "{c} ({v})");
            }
            let a = method(p, g, "a", "(CII[Ljava/lang/Object;)V");
            assert!(f.static_value(field(p, g, "POOL", "[C"), a).is_some());
            for c in ["Lop/Guarded;", "Lop/Sbox;", "Lop/Leaky;"] {
                assert!(f.init_pure(ty(p, c)), "{c} is init-pure ({v})");
            }
        });
        with_program(&fixture(&format!("deobf-overhaul{v}.dex")), |p| {
            let f = facts(p);
            // fill(KEY) can write the table from <clinit> itself (§4.4).
            assert_eq!(value(&f, p, "Lov/Tables;", "KEY", "[I"), None);
        });
        with_program(&fixture(&format!("deobf-stringfog{v}.dex")), |p| {
            let f = facts(p);
            for c in [
                "Lcom/yausername/youtubedl_android/StringFog;",
                "Lcom/github/megatronking/stringfog/xor/StringFogImpl;",
            ] {
                assert!(f.init_pure(ty(p, c)), "{c} ({v})");
            }
        });
        with_program(&fixture(&format!("deobf-scratch{v}.dex")), |p| {
            let f = facts(p);
            for c in ["Lobf/Api;", "Lobf/Unfog;"] {
                assert!(f.init_pure(ty(p, c)), "{c} ({v})");
            }
        });
    }
}

#[test]
fn facts_are_the_same_whatever_the_threads_and_the_scan_order() {
    let names: Vec<String> = SETS
        .iter()
        .flat_map(|s| VARIANTS.iter().map(move |v| format!("deobf-{s}{v}.dex")))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    for path in inputs(&names) {
        with_input(&path, |p| {
            let one = facts_with(p, &[], 1);
            let many = facts_with(p, &[], 5);
            assert_eq!(one, many, "{path}");
            // Scans made in reverse order, merged in ClassId order.
            let opts = options(&[]);
            let l = |m: MethodId, fuel: &mut Fuel| lift(p, m, fuel);
            let cx = StageCx {
                opts: &opts,
                jdk: None,
                pipelines: None,
                lift: &l,
            };
            let ids: Vec<ClassId> = p.classes().map(|c| c.id).collect();
            let mut rev: Vec<(ClassId, ClassScan)> = ids
                .iter()
                .rev()
                .map(|&c| (c, scan_class(p, c, &cx, &mut Fuel::new(PLAN_FUEL))))
                .collect();
            rev.reverse();
            let merged = merge_scans(
                p,
                rev.into_iter().map(|(_, s)| s).collect(),
                &cx,
                &mut Fuel::new(PLAN_FUEL),
            );
            assert_eq!(one, merged, "{path}");
        });
    }
}

#[test]
fn hostile_fuel_budgets_leave_sound_facts() {
    for path in inputs(&["deobf-opaque.dex", "deobf-seedpool.r8.dex"]) {
        with_input(&path, |p| {
            let opts = options(&[]);
            let l = |m: MethodId, fuel: &mut Fuel| lift(p, m, fuel);
            let cx = StageCx {
                opts: &opts,
                jdk: None,
                pipelines: None,
                lift: &l,
            };
            let full = facts_with(p, &[], 1);
            let mut budgets = vec![0u64, 1, 2, 3, 5, 8, 13, 50, 100, 200, 500];
            budgets.extend((1..=12).map(|k| k * 250));
            budgets.extend([10_000, 100_000]);
            for &b in &budgets {
                // A small scan budget, a full merge.
                let s = scans(p, &cx, 2, b);
                let low = merge_scans(p, s, &cx, &mut Fuel::new(PLAN_FUEL));
                assert_subset(&low, &full, &format!("scan {b} {path}"));
                if b == 0 {
                    // Every method with code is unscanned, for lack of fuel.
                    assert!(low.unscanned().all(|(_, r)| r == UnscannedReason::Budget));
                    assert!(low.unscanned().len() > 0);
                }
                // A full scan, a small merge: what survives is sound, and an exhausted
                // merge records no fact.
                let s = scans(p, &cx, 1, PLAN_FUEL);
                let low = merge_scans(p, s, &cx, &mut Fuel::new(b));
                assert_subset(&low, &full, &format!("merge {b} {path}"));
                if low.exhausted() {
                    assert!(low.is_empty(), "merge {b}");
                }
            }
            assert!(!full.exhausted());
        });
    }
}

#[test]
fn scan_lists_that_do_not_fit_the_program_leave_sound_facts() {
    // A list shorter or longer than the program's classes, shifted by one, or holding a
    // value scan_class did not make: the classes without their own scan count as having
    // every method unscanned.
    with_smali(|p| {
        let full = facts(p);
        with_cx(p, &[], |cx| {
            let all = || scans(p, cx, 1, PLAN_FUEL);
            let first = p.classes().next().map(|c| c.id).expect("a class");
            let mut cases: Vec<(&str, Vec<ClassScan>)> = Vec::new();
            let mut s = all();
            s.truncate(s.len() / 2);
            cases.push(("truncated", s));
            let mut s = all();
            s.push(scan_class(p, first, cx, &mut Fuel::new(PLAN_FUEL)));
            cases.push(("longer", s));
            let mut s = all();
            s.remove(0);
            cases.push(("shifted", s));
            let mut s = all();
            s[0] = ClassScan(Box::new(42u32));
            cases.push(("foreign", s));
            cases.push(("empty", Vec::new()));
            for (what, s) in cases {
                let low = merge_scans(p, s, cx, &mut Fuel::new(PLAN_FUEL));
                assert_subset(&low, &full, what);
                if what == "longer" {
                    assert_eq!(low, full, "{what}: the extra scan is ignored");
                } else {
                    assert!(low.unscanned().len() > 0, "{what}");
                    assert!(
                        low.unscanned().all(|(_, r)| r == UnscannedReason::Budget),
                        "{what}"
                    );
                }
            }
        });
    });
}

#[test]
fn hostile_lifts_do_not_panic_and_stay_deterministic() {
    // A lifter that answers with the IR of another method, or with nothing: IRs whose
    // parameters, values and calls do not fit the method's declaration.
    for path in inputs(&["deobf-opaque.r8.dex", "deobf-overhaul.dex"]) {
        with_input(&path, |p| {
            let methods: Vec<MethodId> = p
                .classes()
                .flat_map(|c| c.methods.iter().filter(|m| m.code.is_some()).map(|m| m.id))
                .collect();
            let opts = options(&[]);
            for seed in 1..6usize {
                let l = |m: MethodId, fuel: &mut Fuel| {
                    let k = methods.iter().position(|&x| x == m)?;
                    if (k + seed) % 7 == 0 {
                        return None;
                    }
                    let other = methods[(k * 31 + seed) % methods.len()];
                    lift(p, other, fuel)
                };
                let cx = StageCx {
                    opts: &opts,
                    jdk: None,
                    pipelines: None,
                    lift: &l,
                };
                let a = merge_scans(
                    p,
                    scans(p, &cx, 1, PLAN_FUEL),
                    &cx,
                    &mut Fuel::new(PLAN_FUEL),
                );
                let b = merge_scans(
                    p,
                    scans(p, &cx, 3, PLAN_FUEL),
                    &cx,
                    &mut Fuel::new(PLAN_FUEL),
                );
                assert_eq!(a, b, "seed {seed} {path}");
            }
        });
    }
}

#[test]
#[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
fn apk_facts() {
    let apks: Vec<PathBuf> = std::env::var("DEXRS_APKS")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();
    assert!(!apks.is_empty(), "DEXRS_APKS names no application");
    for apk in apks {
        with_program(&apk, |p| {
            let opts = options(&[]);
            let l = |m: MethodId, fuel: &mut Fuel| lift(p, m, fuel);
            let cx = StageCx {
                opts: &opts,
                jdk: None,
                pipelines: None,
                lift: &l,
            };
            let threads = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
            let t0 = std::time::Instant::now();
            let s = scans(p, &cx, threads, PLAN_FUEL);
            let t1 = t0.elapsed();
            let mut fuel = Fuel::new(PLAN_FUEL);
            let f = merge_scans(p, s, &cx, &mut fuel);
            let t2 = t0.elapsed().saturating_sub(t1);
            eprintln!(
                "{}: scan {t1:?} ({threads} threads), merge {t2:?} (fuel {}), {} statics, {} \
                 instance strings, {} of {} classes init-pure ({} on the framework assumption), \
                 {} during(D) enlargements, {} clinit-order refusals, {} unresolved writes, {} \
                 unscanned, {} loader methods, exhausted {}",
                apk.display(),
                PLAN_FUEL - fuel.remaining(),
                f.statics().len(),
                f.instance_strings().len(),
                f.classes().filter(|(_, c)| c.init_pure).count(),
                f.classes().len(),
                f.framework_init_decisions(),
                f.enlargements().len(),
                f.clinit_order_refusals().len(),
                f.unresolved_writes().len(),
                f.unscanned().len(),
                f.loader_methods().len(),
                f.exhausted(),
            );
            assert!(!f.exhausted(), "the merge fits the plan's budget");
        });
    }
}
