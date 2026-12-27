//! Reference resolution over fixtures: inherited methods, interface
//! default, static and private methods, dispatch sets, and the invariant
//! that every invoke and field instruction of every fixture resolves the
//! way its kind allows.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    reason = "tests fail by panicking on the inputs they chose"
)]

use super::common;

use dexrs_model::{ExternalKind, InvokeKind, MethodId, Program, Resolution, Subtype, TypeId};
use dexrs_testkit::require_fixtures;

use InvokeKind::{Direct, Interface, Static, Super, Virtual};

fn with_fixture(name: &str, test: impl FnOnce(&Program<'_>)) {
    let fixture = require_fixtures()
        .into_iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no fixture {name}"));
    let artifact = common::open(&fixture.path);
    let entries = common::entries(&artifact);
    let program = common::build(&entries);
    test(&program);
}

fn method(p: &Program<'_>, desc: &str) -> MethodId {
    p.symbols()
        .lookup_method_desc(desc)
        .unwrap_or_else(|| panic!("{desc} is not interned"))
}

fn ty(p: &Program<'_>, desc: &str) -> TypeId {
    p.symbols().lookup_type(desc).unwrap()
}

/// The class and method a resolution names, as descriptors.
fn found(p: &Program<'_>, r: Resolution) -> Option<String> {
    let (class, def) = match r {
        Resolution::Defined { class, def } => (class, def),
        Resolution::DefinedInSuper { found, def, .. } => (found, def),
        _ => return None,
    };
    Some(
        p.symbols()
            .method_descriptor(p.class_by_id(class).methods[def].id),
    )
}

const UNKNOWN: Resolution = Resolution::External {
    kind: ExternalKind::Unknown,
};

#[test]
fn inherited_methods_resolve_to_the_nearest_superclass() {
    with_fixture("external-multidex", |p| {
        let m = |d: &str| method(p, &format!("Lfixtures/shapes/{d}"));
        let corners = p.resolve_method(m("Rect;->corners()I"), Virtual);
        assert!(
            matches!(corners, Resolution::DefinedInSuper { declared, .. }
            if declared == ty(p, "Lfixtures/shapes/Rect;"))
        );
        assert_eq!(
            found(p, corners).unwrap(),
            "Lfixtures/shapes/Square;->corners()I"
        );
        let describe = p.resolve_method(m("Rect;->describe()Ljava/lang/String;"), Virtual);
        assert_eq!(
            found(p, describe).unwrap(),
            "Lfixtures/shapes/Square;->describe()Ljava/lang/String;"
        );
        assert!(matches!(
            p.resolve_method(m("BaseShape;->area()D"), Virtual),
            Resolution::Defined { .. }
        ));
        assert_eq!(
            found(p, p.resolve_method(m("Shape;->area()D"), Interface)).unwrap(),
            "Lfixtures/shapes/Shape;->area()D"
        );
        // Methods of java.lang.Object, which no entry defines.
        let to_string = method(p, "Ljava/lang/Object;-><init>()V");
        assert_eq!(p.resolve_method(to_string, Direct), UNKNOWN);
    });
}

#[test]
fn dispatch_sets_follow_the_overrides() {
    with_fixture("external-multidex", |p| {
        let m = |d: &str| method(p, &format!("Lfixtures/shapes/{d}"));
        let areas = |kind, d| {
            let mut v: Vec<String> = p
                .possible_targets(m(d), kind)
                .into_iter()
                .map(|t| p.symbols().method_descriptor(t))
                .collect();
            v.sort();
            v
        };
        let all = [
            "Lfixtures/shapes/Circle;->area()D",
            "Lfixtures/shapes/Rect;->area()D",
            "Lfixtures/shapes/Square;->area()D",
        ];
        assert_eq!(areas(Virtual, "BaseShape;->area()D"), all);
        // Through the interface, a class made at run time may be the receiver.
        let mut through = all.to_vec();
        through.push("Lfixtures/shapes/Shape;->area()D");
        through.sort_unstable();
        assert_eq!(areas(Interface, "Shape;->area()D"), through);
        assert_eq!(
            areas(Virtual, "Square;->area()D"),
            [
                "Lfixtures/shapes/Rect;->area()D",
                "Lfixtures/shapes/Square;->area()D"
            ]
        );
        assert_eq!(
            areas(Virtual, "Rect;->area()D"),
            ["Lfixtures/shapes/Rect;->area()D"]
        );
        let unique = m("Unique;->notOverridden()I");
        assert_eq!(p.possible_targets(unique, Virtual), [unique]);
        let base_area = m("BaseShape;->area()D");
        let overriders: Vec<String> = p
            .overrides_of(base_area)
            .into_iter()
            .map(|t| p.symbols().method_descriptor(t))
            .collect();
        assert_eq!(
            overriders,
            [
                "Lfixtures/shapes/Circle;->area()D",
                "Lfixtures/shapes/Square;->area()D",
                "Lfixtures/shapes/Rect;->area()D"
            ]
        );
        let rect_area = m("Rect;->area()D");
        let overridden: Vec<String> = p
            .overridden_by(rect_area)
            .into_iter()
            .map(|t| p.symbols().method_descriptor(t.method().unwrap()))
            .collect();
        assert_eq!(
            overridden,
            [
                "Lfixtures/shapes/Square;->area()D",
                "Lfixtures/shapes/BaseShape;->area()D",
                "Lfixtures/shapes/Shape;->area()D"
            ]
        );
        let describe = m("Shape;->describe()Ljava/lang/String;");
        let overriders: Vec<String> = p
            .overrides_of(describe)
            .into_iter()
            .map(|t| p.symbols().method_descriptor(t))
            .collect();
        assert_eq!(
            overriders,
            [
                "Lfixtures/shapes/BaseShape;->describe()Ljava/lang/String;",
                "Lfixtures/shapes/Square;->describe()Ljava/lang/String;"
            ]
        );
    });
}

#[test]
fn interface_static_private_and_default_methods() {
    with_fixture("java-interfaces", |p| {
        let i = |d: &str| method(p, &format!("Lfx/java/interfaces/Interfaces${d}"));
        let fmt = i("Shape;->fmt(D)Ljava/lang/String;");
        assert!(matches!(
            p.resolve_method(fmt, Static),
            Resolution::Defined { .. }
        ));
        // A static method is not invoked virtually or through the interface.
        assert_eq!(p.resolve_method(fmt, Virtual), Resolution::Unresolved);
        assert_eq!(p.resolve_method(fmt, Interface), Resolution::Unresolved);
        let secret = i("Shape;->secretTag()Ljava/lang/String;");
        assert!(matches!(
            p.resolve_method(secret, Direct),
            Resolution::Defined { .. }
        ));
        assert_eq!(p.resolve_method(secret, Interface), Resolution::Unresolved);
        let describe = i("Shape;->describe()Ljava/lang/String;");
        assert!(matches!(
            p.resolve_method(describe, Interface),
            Resolution::Defined { .. }
        ));
        assert_eq!(p.resolve_method(describe, Static), Resolution::Unresolved);
        // The diamond: Square calls both defaults through invoke-super.
        for d in [
            "Shape;->name()Ljava/lang/String;",
            "Named;->name()Ljava/lang/String;",
        ] {
            assert!(
                matches!(p.resolve_method(i(d), Super), Resolution::Defined { .. }),
                "{d}"
            );
        }
        let square_name = i("Square;->name()Ljava/lang/String;");
        let mut overridden: Vec<String> = p
            .overridden_by(square_name)
            .into_iter()
            .map(|t| p.symbols().method_descriptor(t.method().unwrap()))
            .collect();
        overridden.sort();
        assert_eq!(
            overridden,
            [
                "Lfx/java/interfaces/Interfaces$Named;->name()Ljava/lang/String;",
                "Lfx/java/interfaces/Interfaces$Shape;->name()Ljava/lang/String;"
            ]
        );
        let sides = i("Poly;->sides()I");
        assert_eq!(
            p.possible_targets(sides, Virtual)
                .into_iter()
                .map(|t| p.symbols().method_descriptor(t))
                .collect::<Vec<_>>(),
            ["Lfx/java/interfaces/Interfaces$Tri;->sides()I"]
        );
        let apply = i("IntOp;->apply(II)I");
        let mut targets: Vec<String> = p
            .possible_targets(apply, Interface)
            .into_iter()
            .map(|t| p.symbols().method_descriptor(t))
            .collect();
        targets.sort();
        assert_eq!(
            targets,
            [
                "Lfx/java/interfaces/Interfaces$IntOp$1;->apply(II)I",
                "Lfx/java/interfaces/Interfaces$IntOp;->apply(II)I",
                "Lfx/java/interfaces/Interfaces$Plus;->apply(II)I"
            ]
        );
        // hashCode() of java.lang.Object, which no entry defines.
        let hash = method(p, "Ljava/lang/Object;->hashCode()I");
        assert_eq!(p.resolve_method(hash, Virtual), UNKNOWN);
        assert_eq!(p.possible_targets(hash, Virtual), [hash]);
    });
}

#[test]
fn every_instruction_resolves_as_its_kind_allows() {
    let mut counts = [0u64; 4];
    for fixture in require_fixtures() {
        let artifact = common::open(&fixture.path);
        let entries = common::entries(&artifact);
        let p = common::build(&entries);
        let s = p.symbols();
        for m in s.method_ids() {
            let sym = s.method(m);
            let mut kinds: Vec<InvokeKind> = p
                .xrefs_to_method(m)
                .iter()
                .filter_map(dexrs_model::Site::invoke_kind)
                .collect();
            kinds.sort_unstable_by_key(|k| k.name());
            kinds.dedup();
            for kind in kinds {
                let name = format!("{}: {} {kind}", fixture.name, s.method_descriptor(m));
                let r = p.resolve_method(m, kind);
                match r {
                    Resolution::Defined { class, def }
                    | Resolution::DefinedInSuper {
                        found: class, def, ..
                    } => {
                        let def = &p.class_by_id(class).methods[def];
                        let declared = s.method(def.id);
                        assert_eq!(
                            (declared.name, declared.proto),
                            (sym.name, sym.proto),
                            "{name}"
                        );
                        let found_ty = p.class_by_id(class).ty;
                        if !s.is_array(sym.class) {
                            assert_eq!(p.is_subtype(sym.class, found_ty), Subtype::Yes, "{name}");
                        }
                        if let Resolution::Defined { class, .. } = r {
                            assert_eq!(Some(class), p.class_id(sym.class), "{name}");
                        }
                        counts[0] += 1;
                    }
                    Resolution::External {
                        kind: ExternalKind::Unknown,
                    } => counts[1] += 1,
                    Resolution::External { .. } => panic!("{name}: no framework is loaded"),
                    Resolution::Unresolved => {
                        // Hand-written smali may break the rules on purpose; d8 output never does.
                        assert!(fixture.name.starts_with("smali-"), "{name} is unresolved");
                        counts[2] += 1;
                    }
                }
                assert!(
                    !p.possible_targets(m, kind).is_empty() || r == Resolution::Unresolved,
                    "{name}"
                );
            }
        }
        for f in s.field_ids() {
            if p.xrefs_to_field(f).is_empty() {
                continue;
            }
            match p.resolve_field(f) {
                Resolution::Defined { class, def }
                | Resolution::DefinedInSuper {
                    found: class, def, ..
                } => {
                    let declared = s.field(p.class_by_id(class).fields[def].id);
                    let sym = s.field(f);
                    assert_eq!(
                        (declared.name, declared.ty),
                        (sym.name, sym.ty),
                        "{}",
                        fixture.name
                    );
                    counts[3] += 1;
                }
                Resolution::External {
                    kind: ExternalKind::Unknown,
                } => counts[1] += 1,
                other => panic!(
                    "{}: {} resolves to {other:?}",
                    fixture.name,
                    s.field_descriptor(f)
                ),
            }
        }
    }
    println!(
        "{} methods defined, {} external, {} unresolved; {} fields defined",
        counts[0], counts[1], counts[2], counts[3]
    );
    assert!(counts[0] > 1000 && counts[3] > 300, "{counts:?}");
}
