//! The Kotlin facts of inference (`docs/KOTLIN.md` §2.3) on the fixtures.
//!
//! - Every fixture method, Java and Kotlin: a method inferred as Kotlin code
//!   (`DeclaredTypes::kotlin` set, every slot unknown) gets exactly the types, casts,
//!   repairs, marks and counts it gets as Java code; nullability changes no type.
//! - The Kotlin fixtures, checked against their metadata (`fixtures/ref/<set>.kotlin-metadata.json`,
//!   the stand-in for `dexrs-kotlin`'s metadata index, with the null-check members resolved by
//!   their runtime names as the runtime map does for a build that does not shrink the stdlib):
//!   no argument passed for a parameter the callee declares non-null, and no value a function
//!   declared non-null returns, is `Nullable`; with the parameters' own facts withheld, the
//!   parameters kotlinc checks are `NotNull` past their check, never `Nullable`. The share of
//!   `NotNull` facts is printed per set.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::indexing_slicing,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    clippy::explicit_iter_loop,
    clippy::case_sensitive_file_extension_comparisons,
    reason = "tests fail by panicking on the inputs they chose and print what they measured"
)]

mod common;

use std::collections::BTreeMap;

use dexrs_ir::{Fuel, InvokeTarget, MethodIr, Op, Terminator, ValueId};
use dexrs_json::JsonValue;
use dexrs_model::{FieldId, MethodId, Program};
use dexrs_types::{
    DeclaredTypes, KotlinDecl, KotlinSlot, Nullability, TypeTable, UnitSignatures, UseAt, UseSite,
    infer,
};

const FUEL: u64 = 10_000_000;

/// The null-check roles of `docs/KOTLIN.md` §2.2 under their runtime names.
const NULL_CHECKS: &[&str] = &[
    "Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V",
    "Lkotlin/jvm/internal/Intrinsics;->checkParameterIsNotNull(Ljava/lang/Object;Ljava/lang/String;)V",
    "Lkotlin/jvm/internal/Intrinsics;->checkNotNullExpressionValue(Ljava/lang/Object;Ljava/lang/String;)V",
    "Lkotlin/jvm/internal/Intrinsics;->checkExpressionValueIsNotNull(Ljava/lang/Object;Ljava/lang/String;)V",
    "Lkotlin/jvm/internal/Intrinsics;->checkNotNull(Ljava/lang/Object;)V",
    "Lkotlin/jvm/internal/Intrinsics;->checkNotNull(Ljava/lang/Object;Ljava/lang/String;)V",
];

/// Everything of a table but its nullability.
fn types_of(t: &TypeTable) -> impl PartialEq + core::fmt::Debug + '_ {
    let marks: Vec<_> = (0..t.len())
        .map(|v| t.marks(ValueId(u32::try_from(v).unwrap())))
        .collect();
    (
        t.values(),
        t.const_uses(),
        t.repairs(),
        t.erasure_casts(),
        t.copies(),
        marks,
        t.budget_exhausted(),
        t.counts(),
    )
}

#[test]
fn kotlin_facts_change_no_type_on_any_fixture() {
    let set = common::android_set();
    let (mut methods, mut sets) = (0u64, 0u64);
    for f in dexrs_testkit::fixtures() {
        let artifact = common::open(&f.path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, set);
        sets += 1;
        for class in program.classes() {
            let mut failed = 0;
            let irs = common::lift_class(&program, class, &mut failed);
            let sigs = UnitSignatures::of_irs(&program, irs.iter());
            for ir in &irs {
                methods += 1;
                let java = DeclaredTypes::of_method(ir, &program, &sigs);
                assert!(java.kotlin.is_none());
                let kotlin = DeclaredTypes {
                    kotlin: Some(KotlinDecl::default()),
                    ..java.clone()
                };
                let a = infer(ir, &program, &java, &sigs, &mut Fuel::new(FUEL));
                let b = infer(ir, &program, &kotlin, &sigs, &mut Fuel::new(FUEL));
                let name = common::method_name(&program, ir);
                assert_eq!(types_of(&a), types_of(&b), "{}: {name}", f.name);
                assert!(a.nullability_sites().is_empty(), "{name}");
                assert!(!a.nullability_exhausted() && !b.nullability_exhausted());
            }
        }
    }
    println!("{methods} methods of {sets} fixtures: the same types as Kotlin code");
}

/// What a metadata type string says about a value: `Some(NotNull)` for a non-null class
/// type, `Some(Nullable)` for a nullable type, `None` for a type parameter (its
/// nullability is its bound's).
fn nullability_of(ty: &str) -> Option<Nullability> {
    let mut t = ty.trim();
    // `@kotlin/ExtensionFunctionType() kotlin/Function1<..>`, `suspend kotlin/Function1<..>`.
    while let Some(rest) = t.strip_prefix('@') {
        let end = rest.find(") ")?;
        t = rest.get(end + 2..)?.trim_start();
    }
    t = t.strip_prefix("suspend ").unwrap_or(t);
    // ` /* = typealias^ */`
    if let Some(i) = t.find(" /*") {
        t = t.get(..i)?.trim_end();
    }
    if t.ends_with('?') {
        return Some(Nullability::Nullable);
    }
    let base = t.split('<').next()?;
    base.contains('/').then_some(Nullability::NotNull)
}

fn slot_of(ty: Option<&str>) -> KotlinSlot {
    ty.and_then(nullability_of)
        .map_or_else(KotlinSlot::default, KotlinSlot::new)
}

fn string(v: &JsonValue, key: &str) -> Option<String> {
    v.get(key).filter(|x| !x.is_null())?.as_string()
}

/// The metadata index of one fixture: Kotlin facts per method and field, and the Kotlin
/// classes.
#[derive(Default)]
struct Index {
    methods: BTreeMap<MethodId, KotlinDecl>,
    fields: BTreeMap<FieldId, KotlinSlot>,
    classes: std::collections::BTreeSet<String>,
    /// Methods whose JVM parameters the metadata accounts for exactly.
    exact: std::collections::BTreeSet<MethodId>,
    /// The suspend functions.
    suspend: std::collections::BTreeSet<MethodId>,
}

impl Index {
    fn build(program: &Program<'_>, json: &JsonValue) -> Self {
        let symbols = program.symbols();
        let mut ix = Self::default();
        for (class, meta) in json.members() {
            ix.classes.insert(class.clone());
            // A MultiFileClassPart (k = 5) holds the declarations whose forwarding methods
            // live on `facadeClassName` (k = 4). Register them on both classes when present.
            let facade = string(meta, "facadeClassName").map(|s| format!("L{s};"));
            let lookup_methods = |sig: &str| {
                let mut ms = Vec::new();
                if let Some(m) = symbols.lookup_method_desc(&format!("{class}->{sig}")) {
                    ms.push(m);
                }
                if let Some(f) = facade.as_deref() {
                    if let Some(m) = symbols.lookup_method_desc(&format!("{f}->{sig}")) {
                        ms.push(m);
                    }
                }
                ms
            };
            let add = |ix: &mut Self,
                       m: MethodId,
                       receiver: Option<&str>,
                       values: &[Option<String>],
                       ret: KotlinSlot,
                       suspend: bool| {
                let Some(proto) = symbols
                    .get_method(m)
                    .and_then(|s| symbols.get_proto(s.proto))
                else {
                    return;
                };
                let instance = program
                    .method_def(m)
                    .and_then(|(c, i)| c.methods.get(i))
                    .is_some_and(|d| !d.access.is_static());
                let mut params = Vec::new();
                if instance {
                    params.push(KotlinSlot::default());
                }
                if let Some(r) = receiver {
                    params.push(slot_of(Some(r)));
                }
                params.extend(values.iter().map(|v| slot_of(v.as_deref())));
                if suspend {
                    params.push(KotlinSlot::default());
                }
                let declared = proto.params.len() + usize::from(instance);
                let exact = params.len() == declared;
                if exact {
                    ix.exact.insert(m);
                } else {
                    // Synthetic parameters the metadata does not list (an inner or enum
                    // constructor's): keep only the result.
                    params.clear();
                }
                ix.methods.insert(
                    m,
                    KotlinDecl {
                        params,
                        ret,
                        receiver: receiver.map(|r| slot_of(Some(r))),
                        fields: Vec::new(),
                    },
                );
            };
            let values_of = |v: &JsonValue| -> Vec<Option<String>> {
                v.get("valueParameters")
                    .map(|p| p.items().iter().map(|x| string(x, "type")).collect())
                    .unwrap_or_default()
            };
            for f in meta
                .get("functions")
                .map(JsonValue::items)
                .unwrap_or_default()
            {
                let Some(sig) = string(f, "signature") else {
                    continue;
                };
                let suspend = f.get("flags").is_some_and(|x| {
                    x.items()
                        .iter()
                        .any(|y| y.as_string().as_deref() == Some("isSuspend"))
                });
                let receiver = string(f, "receiverParameterType");
                let values = values_of(f);
                let ret = if suspend {
                    KotlinSlot::default()
                } else {
                    slot_of(string(f, "returnType").as_deref())
                };
                for m in lookup_methods(&sig) {
                    if suspend {
                        ix.suspend.insert(m);
                    }
                    add(
                        &mut ix,
                        m,
                        receiver.as_deref(),
                        &values,
                        ret.clone(),
                        suspend,
                    );
                }
            }
            for c in meta
                .get("constructors")
                .map(JsonValue::items)
                .unwrap_or_default()
            {
                let Some(sig) = string(c, "signature") else {
                    continue;
                };
                let values = values_of(c);
                for m in lookup_methods(&sig) {
                    add(&mut ix, m, None, &values, KotlinSlot::default(), false);
                }
            }
            for p in meta
                .get("properties")
                .map(JsonValue::items)
                .unwrap_or_default()
            {
                let ty = string(p, "returnType");
                let receiver = string(p, "receiverParameterType");
                if let Some(fsig) = string(p, "fieldSignature") {
                    if let Some(fid) = symbols.lookup_field_desc(&format!("{class}->{fsig}")) {
                        ix.fields.insert(fid, slot_of(ty.as_deref()));
                    }
                    if let Some(f) = facade.as_deref() {
                        if let Some(fid) = symbols.lookup_field_desc(&format!("{f}->{fsig}")) {
                            ix.fields.insert(fid, slot_of(ty.as_deref()));
                        }
                    }
                }
                if let Some(sig) = string(p, "getterSignature") {
                    for m in lookup_methods(&sig) {
                        add(
                            &mut ix,
                            m,
                            receiver.as_deref(),
                            &[],
                            slot_of(ty.as_deref()),
                            false,
                        );
                    }
                }
                if let Some(sig) = string(p, "setterSignature") {
                    let value = p.get("setterParameter").and_then(|s| string(s, "type"));
                    let param_ty = value.or(ty);
                    for m in lookup_methods(&sig) {
                        add(
                            &mut ix,
                            m,
                            receiver.as_deref(),
                            std::slice::from_ref(&param_ty),
                            KotlinSlot::default(),
                            false,
                        );
                    }
                }
            }
        }
        ix
    }
}

/// Facts counted per set.
#[derive(Default, Debug)]
struct Tally {
    methods: u64,
    /// Arguments for a parameter the Kotlin callee declares non-null: `NotNull`, `Unknown`,
    /// `Nullable`.
    args: [u64; 3],
    /// Values returned by a function declared to return a non-null reference.
    rets: [u64; 3],
    /// Uses of a parameter declared non-null, its own fact withheld, past its check.
    checked: [u64; 3],
    /// Values whose fact the dataflow computed beyond the definitions' (sites).
    sites: u64,
    violations: Vec<String>,
}

const fn idx(n: Nullability) -> usize {
    match n {
        Nullability::NotNull => 0,
        Nullability::Unknown => 1,
        Nullability::Nullable => 2,
    }
}

fn pct(c: &[u64; 3]) -> String {
    let total: u64 = c.iter().sum();
    if total == 0 {
        return "none".to_owned();
    }
    format!(
        "{total}: {:.1}% NotNull, {} Unknown, {} Nullable",
        c[0] as f64 * 100.0 / total as f64,
        c[1],
        c[2]
    )
}

/// The uses of `v` in `ir` with their sites, in block order (phi operands included).
fn uses_of(ir: &MethodIr, v: ValueId) -> Vec<UseSite> {
    common::uses_of(ir, v).0
}

#[test]
fn kotlin_fixture_nullability_agrees_with_the_metadata() {
    let mut any = false;
    for f in dexrs_testkit::fixtures() {
        if !f.name.starts_with("kotlin-") {
            continue;
        }
        let meta_path = dexrs_testkit::refs_dir().join(format!("{}.kotlin-metadata.json", f.name));
        if !meta_path.is_file() {
            eprintln!("{}: no metadata reference, skipped", f.name);
            continue;
        }
        any = true;
        let text = String::from_utf8(dexrs_testkit::read_ref(&meta_path)).unwrap();
        let json = JsonValue::parse(&text).unwrap();
        let artifact = common::open(&f.path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, None);
        let ix = Index::build(&program, &json);
        let symbols = program.symbols();
        let checks: Vec<MethodId> = NULL_CHECKS
            .iter()
            .filter_map(|d| symbols.lookup_method_desc(d))
            .collect();
        let mut tally = Tally::default();
        for class in program.classes() {
            if !ix.classes.contains(&common::desc(&program, class.ty)) {
                continue;
            }
            let mut failed = 0;
            let irs = common::lift_class(&program, class, &mut failed);
            let mut b = UnitSignatures::builder(&program);
            for ir in &irs {
                b.add_ir(ir);
            }
            b.kotlin_methods(&|m| ix.methods.get(&m).cloned());
            b.kotlin_fields(&|fid| ix.fields.get(&fid).cloned());
            b.null_checks(checks.clone());
            let sigs = b.finish();
            assert!(!sigs.kotlin_exhausted());
            for ir in &irs {
                tally.methods += 1;
                check_method(&program, &ix, &sigs, ir, &mut tally);
            }
        }
        println!(
            "{}: {} methods, {} null-check members; arguments for non-null parameters {}; \
             non-null returns {}; checked parameters (own facts withheld) {}; {} use-site facts",
            f.name,
            tally.methods,
            checks.len(),
            pct(&tally.args),
            pct(&tally.rets),
            pct(&tally.checked),
            tally.sites
        );
        assert!(
            tally.violations.is_empty(),
            "{}: {} Nullable facts where the metadata declares non-null:\n{}",
            f.name,
            tally.violations.len(),
            tally.violations.join("\n")
        );
        if !f.name.contains('.') {
            // kotlinc checks the parameters of every public function and the d8 build
            // keeps the checks: the dataflow must find them. The R8 builds (`.r8`, and
            // `.r8o`/`.r8s` with the stdlib as program input, `docs/KOTLIN.md` §10.1)
            // drop, rename or inline them, so there they are only held to no violation.
            assert!(tally.checked[0] > 0, "{}: no checked parameter", f.name);
            assert!(tally.args[0] > 0 && tally.rets[0] > 0, "{}", f.name);
        }
    }
    assert!(any, "no Kotlin fixture with a metadata reference");
}

fn check_method(
    program: &Program<'_>,
    ix: &Index,
    sigs: &UnitSignatures,
    ir: &MethodIr,
    tally: &mut Tally,
) {
    let name = common::method_name(program, ir);
    let base = DeclaredTypes::of_method(ir, program, sigs);
    let own = ix.methods.get(&ir.method).cloned().unwrap_or_default();
    let decl = DeclaredTypes {
        kotlin: Some(own.clone()),
        ..base.clone()
    };
    let t = infer(ir, program, &decl, sigs, &mut Fuel::new(FUEL));
    let again = infer(ir, program, &decl, sigs, &mut Fuel::new(FUEL));
    assert_eq!(t, again, "{name}: not deterministic");
    let java = infer(ir, program, &base, sigs, &mut Fuel::new(FUEL));
    assert_eq!(types_of(&java), types_of(&t), "{name}: a type changed");
    assert!(!t.nullability_exhausted(), "{name}");
    tally.sites += t.nullability_sites().len() as u64;
    // Parameters take their slots (`this` is NotNull on instance methods; static methods
    // start their declared parameters at slot 0).
    if ix.exact.contains(&ir.method) {
        let has_this = program
            .method_def(ir.method)
            .and_then(|(c, i)| c.methods.get(i))
            .is_some_and(|d| !d.access.is_static());
        for (k, &v) in ir.params.iter().enumerate() {
            if k == 0 && has_this {
                assert_eq!(t.nullability(v), Nullability::NotNull, "{name}: this");
                continue;
            }
            let want = own
                .params
                .get(k)
                .map_or(Nullability::Unknown, KotlinSlot::flow_nullability);
            let got = t.nullability(v);
            let prim = matches!(t.value(v), dexrs_types::Type::Prim(_));
            if !prim && want != Nullability::Unknown {
                assert_eq!(got, want, "{name}: parameter {k}");
            }
        }
    }
    let note = |tally: &mut Tally, what: &str, site: UseSite, n: Nullability| {
        if n == Nullability::Nullable {
            tally.violations.push(format!("{name}: {what} at {site}"));
        }
    };
    // Arguments for the non-null parameters of Kotlin callees.
    for (i, inst) in ir.insts.iter().enumerate() {
        let Op::Invoke {
            target: InvokeTarget::Method(m),
            args,
            ..
        } = inst.op
        else {
            continue;
        };
        if !ix.exact.contains(&m) {
            continue;
        }
        // A state machine's `invokeSuspend` re-enters its suspend function with `null` for
        // every parameter but the continuation, which the function then ignores
        // (`docs/KOTLIN.md` §4.2): the one call where kotlinc passes `null` for a
        // parameter declared non-null.
        if ix.suspend.contains(&m) && name.contains("->invokeSuspend(") {
            continue;
        }
        let Some(callee) = ix.methods.get(&m) else {
            continue;
        };
        let at = dexrs_ir::InstId(u32::try_from(i).unwrap());
        if ir.inst(at).is_none() || !reachable_inst(ir, at) {
            continue;
        }
        for (k, &a) in ir.operands_of(args).iter().enumerate() {
            let Some(s) = callee.params.get(k) else {
                continue;
            };
            if s.flow_nullability() != Nullability::NotNull
                || matches!(t.value(a), dexrs_types::Type::Prim(_))
            {
                continue;
            }
            let site = UseSite {
                at: UseAt::Inst(at),
                slot: u32::try_from(k).unwrap(),
            };
            let n = t.nullability_at(site, a);
            tally.args[idx(n)] += 1;
            note(tally, "argument", site, n);
        }
    }
    // Values returned where the function declares a non-null reference.
    if own.ret.flow_nullability() == Nullability::NotNull {
        for (b, block) in ir.blocks.iter().enumerate() {
            let Terminator::Return(Some(v)) = block.term else {
                continue;
            };
            if matches!(t.value(v), dexrs_types::Type::Prim(_))
                || !reachable(ir, b)
                || after_lateinit_throw(ir, program, b)
            {
                continue;
            }
            let site = UseSite {
                at: UseAt::Term(dexrs_ir::BlockId::from_index(b).unwrap()),
                slot: 0,
            };
            let n = t.nullability_at(site, v);
            tally.rets[idx(n)] += 1;
            note(tally, "return", site, n);
        }
    }
    // With the parameters' own facts withheld, the parameters declared non-null are
    // NotNull past their check (and never Nullable).
    if ix.exact.contains(&ir.method) {
        let withheld = DeclaredTypes {
            kotlin: Some(KotlinDecl {
                params: Vec::new(),
                ..own.clone()
            }),
            ..base
        };
        let w = infer(ir, program, &withheld, sigs, &mut Fuel::new(FUEL));
        for (k, &v) in ir.params.iter().enumerate() {
            let declared = own.params.get(k).map(KotlinSlot::flow_nullability);
            if declared != Some(Nullability::NotNull)
                || matches!(w.value(v), dexrs_types::Type::Prim(_))
            {
                continue;
            }
            for site in uses_of(ir, v) {
                if is_null_check_call(ir, sigs, site) {
                    continue;
                }
                if let UseAt::Inst(i) = site.at {
                    if !reachable_inst(ir, i) {
                        continue;
                    }
                }
                let n = w.nullability_at(site, v);
                tally.checked[idx(n)] += 1;
                note(tally, "checked parameter", site, n);
            }
        }
    }
}

/// Whether block `b`, or the chain of single predecessors leading to it, calls
/// `Intrinsics.throwUninitializedPropertyAccessException`: kotlinc's lateinit getter
/// returns the `null` constant after that call, which never returns (`docs/KOTLIN.md`
/// §4.9, the lateinit row). The dataflow knows no member that never returns, so that dead
/// `return null` is `Nullable` by the rules, not a disagreement with the metadata.
fn after_lateinit_throw(ir: &MethodIr, program: &Program<'_>, b: usize) -> bool {
    let Some(thrower) = program.symbols().lookup_method_desc(
        "Lkotlin/jvm/internal/Intrinsics;->throwUninitializedPropertyAccessException(Ljava/lang/String;)V",
    ) else {
        return false;
    };
    let mut at = b;
    for _ in 0..ir.blocks.len() {
        let block = &ir.blocks[at];
        let calls = block.insts.iter().any(|&i| {
            matches!(
                ir.inst(i).map(|x| x.op),
                Some(Op::Invoke { target: InvokeTarget::Method(m), .. }) if m == thrower
            )
        });
        if calls {
            return true;
        }
        match block.preds.as_slice() {
            [p] => at = p.block.index(),
            _ => return false,
        }
    }
    false
}

/// Whether `site` is the first argument of a null-check call.
fn is_null_check_call(ir: &MethodIr, sigs: &UnitSignatures, site: UseSite) -> bool {
    let UseAt::Inst(i) = site.at else {
        return false;
    };
    matches!(
        ir.inst(i).map(|x| x.op),
        Some(Op::Invoke { target: InvokeTarget::Method(m), .. }) if sigs.is_null_check(m)
    ) && site.slot == 0
}

/// Whether block `b` is reachable from the entry.
fn reachable(ir: &MethodIr, b: usize) -> bool {
    let mut seen = vec![false; ir.blocks.len()];
    let mut stack = vec![ir.entry.index()];
    while let Some(x) = stack.pop() {
        if x >= seen.len() || seen[x] {
            continue;
        }
        seen[x] = true;
        stack.extend(ir.blocks[x].succs.iter().map(|s| s.block.index()));
    }
    seen.get(b).copied().unwrap_or(false)
}

fn reachable_inst(ir: &MethodIr, i: dexrs_ir::InstId) -> bool {
    ir.blocks
        .iter()
        .position(|b| b.insts.contains(&i))
        .is_some_and(|b| reachable(ir, b))
}
