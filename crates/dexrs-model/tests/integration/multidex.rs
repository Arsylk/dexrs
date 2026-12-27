//! A program of two DEX entries: `external-multidex.apk`, whose
//! `classes.dex` calls into `classes2.dex` and whose class
//! `fixtures.multidex.Dup` is defined by both.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "tests fail by panicking on the inputs they chose"
)]

use super::common;

use dexrs_model::{
    Anomaly, CodeUnit, DexId, ExternalKind, InvokeKind, MethodId, Opcode, Program, Resolution, Role,
};
use dexrs_testkit::require_fixtures;

fn with_multidex(test: impl FnOnce(&Program<'_>)) {
    let fixture = require_fixtures()
        .into_iter()
        .find(|f| f.name == "external-multidex")
        .expect("the external-multidex fixture");
    let artifact = common::open(&fixture.path);
    let entries = common::entries(&artifact);
    assert_eq!(entries.len(), 2);
    let program = common::build(&entries);
    test(&program);
}

fn method(p: &Program<'_>, desc: &str) -> MethodId {
    p.symbols()
        .lookup_method_desc(desc)
        .unwrap_or_else(|| panic!("{desc} is not interned"))
}

#[test]
fn entries_are_recorded_in_load_order() {
    with_multidex(|p| {
        assert_eq!(p.dex_count(), 2);
        let first = p.dex_info(DexId(0)).unwrap();
        let second = p.dex_info(DexId(1)).unwrap();
        assert_eq!(
            (&*first.name, &*second.name),
            ("classes.dex", "classes2.dex")
        );
        assert!(first.art_loadable && second.art_loadable);
        assert_eq!((first.role, second.role), (Role::Primary, Role::Primary));
        assert_eq!((first.class_defs, second.class_defs), (48, 2));
        assert_eq!(p.class_count(), 49);
        assert_eq!(p.definitions().len(), 50);
        assert!(p.dex_info(DexId(2)).is_none());
    });
}

#[test]
fn calls_across_entries_resolve_and_are_indexed() {
    with_multidex(|p| {
        let s = p.symbols();
        let compute = method(p, "Lfixtures/multidex/Callee;->compute(I)I");
        let instance = method(p, "Lfixtures/multidex/Callee;->instanceCompute(I)I");
        let call = method(p, "Lfixtures/multidex/Caller;->call()I");
        let callee = p
            .class(s.lookup_type("Lfixtures/multidex/Callee;").unwrap())
            .unwrap();
        assert_eq!(callee.dex, DexId(1));
        let Resolution::Defined { class, def } = p.resolve_method(compute, InvokeKind::Static)
        else {
            panic!("compute resolves in its own class");
        };
        assert_eq!(class, callee.id);
        assert_eq!(callee.methods[def].id, compute);
        assert!(matches!(
            p.resolve_method(instance, InvokeKind::Virtual),
            Resolution::Defined { class, .. } if class == callee.id
        ));
        let sites = p.xrefs_to_method(compute);
        assert_eq!(sites.len(), 1);
        assert_eq!(sites[0].method, call);
        assert_eq!(sites[0].dex, DexId(0));
        assert_eq!(sites[0].op, Opcode::InvokeStatic);
        assert_eq!(sites[0].at, CodeUnit(2));
        assert_eq!(sites[0].invoke_kind(), Some(InvokeKind::Static));
        assert_eq!(
            p.callees(call).collect::<Vec<_>>(),
            [(CodeUnit(2), compute, InvokeKind::Static)]
        );
        let make = method(
            p,
            "Lfixtures/multidex/Caller;->make()Lfixtures/multidex/Callee;",
        );
        let types = p.xrefs_to_type(callee.ty);
        assert_eq!(types.len(), 1);
        assert_eq!((types[0].method, types[0].op), (make, Opcode::NewInstance));
    });
}

#[test]
fn the_first_definition_of_a_duplicate_class_wins() {
    with_multidex(|p| {
        let s = p.symbols();
        let dup_ty = s.lookup_type("Lfixtures/multidex/Dup;").unwrap();
        let dup = p.class(dup_ty).unwrap();
        assert_eq!(dup.dex, DexId(0));
        assert_eq!(&*dup.duplicates, [DexId(1)]);
        assert!(p.wins(dup));
        let shadowed: Vec<_> = p.shadowed(dup.id).collect();
        assert_eq!(shadowed.len(), 1);
        let other = shadowed[0];
        assert_eq!((other.dex, other.id), (DexId(1), dup.id));
        assert!(!p.wins(other));
        assert_eq!((dup.methods.len(), other.methods.len()), (3, 4));
        let duplicates: Vec<_> = p
            .anomalies()
            .iter()
            .filter(|a| matches!(a, Anomaly::DuplicateClass { .. }))
            .collect();
        assert_eq!(duplicates.len(), 1);
        assert!(matches!(
            duplicates[0],
            Anomaly::DuplicateClass { class, dex: DexId(1), .. } if *class == dup.id
        ));
        // Only the shadowed definition declares extra(): it is not a member of the class.
        let extra = method(p, "Lfixtures/multidex/Dup;->extra()J");
        assert!(p.method_def(extra).is_none());
        assert_eq!(
            p.resolve_method(extra, InvokeKind::Static),
            Resolution::External {
                kind: ExternalKind::Unknown
            }
        );
        let which = method(p, "Lfixtures/multidex/Dup;->which()Ljava/lang/String;");
        assert!(matches!(
            p.resolve_method(which, InvokeKind::Static),
            Resolution::Defined { class, .. } if class == dup.id
        ));
        let (def, _) = p.method_def(which).unwrap();
        assert_eq!(def.dex, DexId(0));
    });
}

#[test]
fn shadowed_code_is_indexed_under_its_own_entry() {
    with_multidex(|p| {
        let init = method(p, "Lfixtures/multidex/Dup;-><init>()V");
        let object_init = method(p, "Ljava/lang/Object;-><init>()V");
        let from_dup: Vec<_> = p
            .xrefs_to_method(object_init)
            .iter()
            .filter(|site| site.method == init)
            .map(|site| site.dex)
            .collect();
        assert_eq!(from_dup, [DexId(0), DexId(1)]);
        // callees() reads the winner's code only.
        assert_eq!(p.callees(init).count(), 1);
        let stats = p.xref_stats().unwrap();
        assert_eq!(stats.definitions, 50);
        assert!(p.has_xrefs());
    });
}

#[test]
fn rebuilding_after_more_entries_starts_over() {
    let fixture = require_fixtures()
        .into_iter()
        .find(|f| f.name == "external-multidex")
        .unwrap();
    let artifact = common::open(&fixture.path);
    let entries = common::entries(&artifact);
    let mut p = Program::new();
    p.add_dex("classes.dex", entries[0].open().unwrap(), Role::Primary)
        .unwrap();
    p.build_xrefs();
    let before = p.xref_stats().unwrap().sites;
    p.build_xrefs();
    assert_eq!(p.xref_stats().unwrap().sites, before, "idempotent");
    p.add_dex("classes2.dex", entries[1].open().unwrap(), Role::Primary)
        .unwrap();
    assert!(!p.has_xrefs(), "a new entry drops the index");
    p.finish().unwrap();
    p.build_xrefs();
    assert!(p.xref_stats().unwrap().sites > before);
    let anomalies = p.anomalies().len();
    p.finish().unwrap();
    p.build_xrefs();
    assert_eq!(p.anomalies().len(), anomalies);
    assert!(matches!(
        p.add_dex("again", entries[0].open().unwrap(), Role::Primary),
        Err(dexrs_model::Error::Finished)
    ));
}
