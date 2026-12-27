//! The class hierarchy over fixtures: the shapes of `external-multidex.apk`
//! (an abstract base, an interface, subclasses two deep) and the interfaces
//! of `java-interfaces` (a diamond, interfaces extending interfaces, an
//! external superinterface). `java.lang.Object` is external in both.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "tests fail by panicking on the inputs they chose"
)]

use super::common;

use dexrs_model::{ChainEnd, ClassId, Lub, Program, Subtype, TypeId};
use dexrs_testkit::require_fixtures;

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

fn ty(p: &Program<'_>, desc: &str) -> TypeId {
    p.symbols()
        .lookup_type(desc)
        .unwrap_or_else(|| panic!("{desc} is not interned"))
}

fn names(p: &Program<'_>, ids: &[ClassId]) -> Vec<String> {
    let mut v: Vec<String> = ids
        .iter()
        .map(|&c| p.symbols().type_desc(p.class_by_id(c).ty).to_owned())
        .collect();
    v.sort();
    v
}

const SHAPES: &str = "Lfixtures/shapes/";

fn shape(p: &Program<'_>, name: &str) -> TypeId {
    ty(p, &format!("{SHAPES}{name};"))
}

#[test]
fn java_lang_object_is_external_but_the_root() {
    with_fixture("external-multidex", |p| {
        let object = p.object_type();
        assert_eq!(p.symbols().type_desc(object), "Ljava/lang/Object;");
        assert!(!p.is_defined(object));
        assert!(p.class(object).is_none());
        let mut external = 0;
        for def in p.classes() {
            let name = p.symbols().type_desc(def.ty);
            assert_eq!(p.is_subtype(def.ty, object), Subtype::Yes, "{name}");
            let mut chain = p.superclass_chain(def.ty);
            let last = chain.by_ref().last().unwrap();
            match chain.end().unwrap() {
                // The chain reached java.lang.Object, the last item.
                ChainEnd::Root => assert_eq!(last, object, "{name}"),
                // An enum extends java.lang.Enum, which no entry defines.
                ChainEnd::External => {
                    assert!(!p.is_defined(last) && last != object, "{name}");
                    external += 1;
                }
                ChainEnd::Cycle => panic!("{name}: cyclic"),
            }
        }
        assert!(
            external > 0,
            "the enums of the fixture end at java.lang.Enum"
        );
        assert!(p.subclasses(object).len() > 40);
    });
}

#[test]
fn shapes_have_their_subclasses_and_implementers() {
    with_fixture("external-multidex", |p| {
        let t = |n| shape(p, n);
        assert_eq!(
            names(p, p.subclasses(t("BaseShape"))),
            [format!("{SHAPES}Circle;"), format!("{SHAPES}Square;")]
        );
        assert_eq!(
            names(p, p.subclasses(t("Square"))),
            [format!("{SHAPES}Rect;")]
        );
        assert_eq!(
            names(p, p.implementers(t("Shape"))),
            [format!("{SHAPES}BaseShape;")]
        );
        assert!(p.subclasses(t("Rect")).is_empty());
        assert_eq!(
            p.superclass_chain(t("Rect")).collect::<Vec<_>>(),
            [t("Square"), t("BaseShape"), p.object_type()]
        );
        let is = |a, b| p.is_subtype(t(a), t(b));
        assert_eq!(is("Rect", "Shape"), Subtype::Yes);
        assert_eq!(is("Rect", "BaseShape"), Subtype::Yes);
        assert_eq!(is("Circle", "Shape"), Subtype::Yes);
        assert_eq!(is("Circle", "Square"), Subtype::No);
        assert_eq!(is("Shape", "BaseShape"), Subtype::No);
        assert_eq!(is("Unique", "Shape"), Subtype::No);
        assert_eq!(p.join(t("Circle"), t("Rect")), t("BaseShape"));
        assert_eq!(p.join(t("Rect"), t("Square")), t("Square"));
        assert_eq!(p.join(t("Circle"), t("Shape")), t("Shape"));
        assert_eq!(
            p.lub(t("Circle"), t("Unique")),
            Lub {
                ty: p.object_type(),
                widened: false
            }
        );
        let array = ty(p, &format!("[{SHAPES}Shape;"));
        assert_eq!(p.is_subtype(array, p.object_type()), Subtype::Yes);
    });
}

#[test]
fn interfaces_form_a_diamond_and_extend_each_other() {
    with_fixture("java-interfaces", |p| {
        let i = |n: &str| ty(p, &format!("Lfx/java/interfaces/Interfaces${n};"));
        let is = |a, b| p.is_subtype(i(a), i(b));
        assert_eq!(is("Square", "Shape"), Subtype::Yes);
        assert_eq!(is("Square", "Named"), Subtype::Yes);
        assert_eq!(is("Tri", "Shape"), Subtype::Yes);
        assert_eq!(is("Tri", "Poly"), Subtype::Yes);
        assert_eq!(is("Tri", "Named"), Subtype::No);
        assert_eq!(is("Outer$Inner", "Outer"), Subtype::Yes);
        assert_eq!(is("Plus", "Marker"), Subtype::Yes);
        assert_eq!(is("Plus", "Shape"), Subtype::No);
        assert_eq!(
            names(p, p.implementers(i("Shape"))),
            [
                "Lfx/java/interfaces/Interfaces$Poly;",
                "Lfx/java/interfaces/Interfaces$Shape$1;",
                "Lfx/java/interfaces/Interfaces$Square;"
            ]
        );
        assert_eq!(
            names(p, p.implementers(i("Named"))),
            ["Lfx/java/interfaces/Interfaces$Square;"]
        );
        assert_eq!(
            names(p, p.implementers(i("Outer"))),
            [
                "Lfx/java/interfaces/Interfaces$Outer$Impl;",
                "Lfx/java/interfaces/Interfaces$Outer$Inner;"
            ]
        );
        assert_eq!(p.join(i("Square"), i("Tri")), p.object_type());
        assert_eq!(p.join(i("Square"), i("Shape")), i("Shape"));
        // Source extends java.lang.Comparable, which no entry defines.
        let comparable = ty(p, "Ljava/lang/Comparable;");
        assert_eq!(p.is_subtype(i("Source"), comparable), Subtype::Yes);
        assert_eq!(p.is_subtype(i("Source"), i("Shape")), Subtype::Unknown);
        assert_eq!(
            names(p, p.implementers(comparable)),
            ["Lfx/java/interfaces/Interfaces$Source;"]
        );
    });
}

#[test]
fn every_fixture_hierarchy_is_consistent() {
    for fixture in require_fixtures() {
        let artifact = common::open(&fixture.path);
        let entries = common::entries(&artifact);
        let p = common::build(&entries);
        let s = p.symbols();
        for def in p.classes() {
            let name = format!("{}: {}", fixture.name, s.type_desc(def.ty));
            if let Some(sup) = def.superclass {
                assert!(p.subclasses(sup).contains(&def.id), "{name}");
                assert_eq!(p.is_subtype(def.ty, sup), Subtype::Yes, "{name}");
                assert_eq!(p.superclass_chain(def.ty).next(), Some(sup), "{name}");
            }
            for &i in def.interfaces.iter() {
                assert!(p.implementers(i).contains(&def.id), "{name}");
                assert_eq!(p.is_subtype(def.ty, i), Subtype::Yes, "{name}");
                assert_eq!(p.lub(def.ty, i).ty, i, "{name}");
            }
            // The chain of a class ends at Object or an external type, never in a cycle.
            let mut chain = p.superclass_chain(def.ty);
            let n = chain.by_ref().count();
            assert!(n <= p.class_count() + 1, "{name}");
            assert_ne!(chain.end(), Some(ChainEnd::Cycle), "{name}");
            for sup in p.superclass_chain(def.ty) {
                assert_eq!(p.is_subtype(def.ty, sup), Subtype::Yes, "{name}");
                assert_eq!(p.join(def.ty, sup), sup, "{name}");
                assert_eq!(p.join(sup, def.ty), sup, "{name}");
            }
        }
    }
}
