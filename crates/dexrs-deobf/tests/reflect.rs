//! Reflective resolution (`docs/DEOBF.md` §8.1) and the facts that use it: one test per
//! §8.1 rule, framework members included (`tests/data/reflect/res`), and one per narrowing
//! of §4.3 and §4.4 and per rule of §4.1's fifth assumption (`trust-statics`), each over a
//! smali program of `tests/data/reflect/<case>` assembled with the jadx distribution's
//! `smali` jar (the tests skip, saying why, without it or `java`), under the strict rules
//! (`trust-statics=false`) and the default ones.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    missing_docs
)]

use std::path::Path;

use dexrs_deobf::reflect::{
    self, LookupScope, ReflectClassKind, ReflectOrigin, ReflectRefusal, accessible, class_for_name,
    class_of_desc, class_public, find_constructor, find_field, find_method, primitive_type_field,
};
use dexrs_deobf::{EvalFacts, TrustRule, WriteKind};
use dexrs_ir::Fuel;
use dexrs_model::{AccessFlags, Program};
use dexrs_plugin::{WireArray, WireValue};

#[path = "data/facts/harness.rs"]
mod harness;
use harness::*;

const STRICT: &[&str] = &["string-decrypt.trust-statics=false"];

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn data(case: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/reflect")
        .join(case)
}

/// Runs `f` over the smali program of `tests/data/reflect/<case>` assembled for `api`.
fn with_case<R>(case: &str, api: u32, f: impl FnOnce(&Program<'_>) -> R) -> Option<R> {
    let dex = assemble_dir(&data(case), api)?;
    Some(with_dex(&dex, f))
}

fn fuel() -> Fuel {
    Fuel::new(1_000_000)
}

// ---- §8.1 resolution ----

#[test]
fn class_names_literals_and_primitive_types_resolve() {
    with_case("res", 26, |p| {
        // Class.forName with a constant binary name: program, framework, nested, arrays.
        let c = class_for_name(p, &units("r.Base")).unwrap();
        assert_eq!((&*c.desc, c.kind), ("Lr/Base;", ReflectClassKind::Program));
        assert_eq!(c.ty, Some(ty(p, "Lr/Base;")));
        let c = class_for_name(p, &units("java.lang.String")).unwrap();
        assert_eq!(c.kind, ReflectClassKind::Framework);
        assert_eq!(
            class_for_name(p, &units("r.Outer$In")).unwrap().kind,
            ReflectClassKind::Program
        );
        let a = class_for_name(p, &units("[Ljava.lang.String;")).unwrap();
        assert_eq!(
            (&*a.desc, a.kind),
            ("[Ljava/lang/String;", ReflectClassKind::Array)
        );
        assert_eq!(
            class_for_name(p, &units("[[I")).unwrap().kind,
            ReflectClassKind::Array
        );
        // Names forName rejects, and classes nothing defines, are refused.
        for bad in [
            "int",
            "java/lang/String",
            "",
            "[Lr.Missing;",
            "[V",
            "La.b;",
            ".x",
            "x.",
        ] {
            assert!(class_for_name(p, &units(bad)).is_err(), "{bad}");
        }
        assert_eq!(
            class_for_name(p, &units("r.Missing")),
            Err(ReflectRefusal::UnknownClass)
        );
        assert_eq!(
            class_for_name(p, &units("java/lang/String")),
            Err(ReflectRefusal::BadName)
        );
        // Lone surrogates are no name.
        assert_eq!(class_for_name(p, &[0xd800]), Err(ReflectRefusal::BadName));
        // Class literals.
        assert_eq!(
            class_of_desc(p, "I").unwrap().kind,
            ReflectClassKind::Primitive
        );
        assert_eq!(
            class_of_desc(p, "V").unwrap().kind,
            ReflectClassKind::Primitive
        );
        assert_eq!(
            class_of_desc(p, "[J").unwrap().kind,
            ReflectClassKind::Array
        );
        assert_eq!(class_of_desc(p, "Q"), Err(ReflectRefusal::BadName));
        // Integer.TYPE and Void.TYPE.
        let s = p.symbols();
        let class = ty(p, "Ljava/lang/Class;");
        for (owner, want) in [("Ljava/lang/Integer;", "I"), ("Ljava/lang/Void;", "V")] {
            if let Some(f) = s.lookup_field(ty(p, owner), "TYPE", class) {
                assert_eq!(&*primitive_type_field(p, f).unwrap().desc, want);
            }
        }
    });
}

#[test]
fn get_method_finds_public_members_up_the_chain_then_interfaces() {
    with_case("res", 26, |p| {
        let pub_ = LookupScope::Public;
        let decl = LookupScope::Declared;
        // Inherited from the superclass, public only.
        let m = find_method(p, "Lr/Kid;", &units("m"), &[], pub_, &mut fuel()).unwrap();
        assert_eq!(
            (m.declaring, m.home, &*m.descriptor),
            (ty(p, "Lr/Base;"), ty(p, "Lr/Base;"), "()V")
        );
        assert_eq!(m.origin, ReflectOrigin::Program);
        assert!(m.id.is_some());
        assert_eq!(
            find_method(p, "Lr/Kid;", &units("hidden"), &[], pub_, &mut fuel()),
            Err(ReflectRefusal::NotFound)
        );
        assert_eq!(
            find_method(p, "Lr/Kid;", &units("pro"), &["J"], pub_, &mut fuel()),
            Err(ReflectRefusal::NotFound)
        );
        // getDeclared*: the class itself, any access, nothing inherited.
        assert!(find_method(p, "Lr/Base;", &units("hidden"), &[], decl, &mut fuel()).is_ok());
        assert_eq!(
            find_method(p, "Lr/Kid;", &units("m"), &[], decl, &mut fuel()),
            Err(ReflectRefusal::NotFound)
        );
        // Exact parameter lists; no parameters is an empty list.
        assert!(find_method(p, "Lr/Base;", &units("pro"), &["J"], decl, &mut fuel()).is_ok());
        assert_eq!(
            find_method(p, "Lr/Base;", &units("pro"), &["I"], decl, &mut fuel()),
            Err(ReflectRefusal::NotFound)
        );
        // Then the superinterfaces: an abstract interface method through the class.
        let im = find_method(p, "Lr/Two;", &units("im"), &[], pub_, &mut fuel());
        assert_eq!(im, Err(ReflectRefusal::Ambiguous), "Iface.im and Iface2.im");
        let im = find_method(p, "Lr/Kid;", &units("im"), &[], pub_, &mut fuel()).unwrap();
        assert_eq!(im.declaring, ty(p, "Lr/Kid;"));
        // A static interface method is found on its interface, never through a class.
        assert!(find_method(p, "Lr/Iface;", &units("sm"), &[], pub_, &mut fuel()).is_ok());
        assert_eq!(
            find_method(p, "Lr/Kid;", &units("sm"), &[], pub_, &mut fuel()),
            Err(ReflectRefusal::Ambiguous)
        );
        // Constructors and class initialisers are no methods.
        assert_eq!(
            find_method(p, "Lr/Base;", &units("<init>"), &[], decl, &mut fuel()),
            Err(ReflectRefusal::NotFound)
        );
        // A primitive or array class has no members.
        assert_eq!(
            find_method(p, "I", &units("m"), &[], pub_, &mut fuel()),
            Err(ReflectRefusal::NoMembers)
        );
    });
}

#[test]
fn candidates_differing_only_in_return_type_are_refused() {
    with_case("res", 26, |p| {
        // q()I and q()J, neither synthetic: the runtimes may pick differently.
        for scope in [LookupScope::Public, LookupScope::Declared] {
            assert_eq!(
                find_method(p, "Lr/Amb;", &units("q"), &[], scope, &mut fuel()),
                Err(ReflectRefusal::Ambiguous)
            );
            // Two fields named x.
            assert_eq!(
                find_field(p, "Lr/Amb;", &units("x"), scope, &mut fuel()),
                Err(ReflectRefusal::Ambiguous)
            );
        }
        // Kid.n(I)String and its synthetic bridge n(I)Object: ART takes the first, Dalvik
        // the last in declaration order, so the lookup is refused too.
        assert_eq!(
            find_method(
                p,
                "Lr/Kid;",
                &units("n"),
                &["I"],
                LookupScope::Public,
                &mut fuel()
            ),
            Err(ReflectRefusal::Ambiguous)
        );
        // Base.n(I)Object alone resolves.
        let n = find_method(
            p,
            "Lr/Base;",
            &units("n"),
            &["I"],
            LookupScope::Public,
            &mut fuel(),
        )
        .unwrap();
        assert_eq!(n.ret(), "Ljava/lang/Object;");
        assert_eq!(n.params(), ["I"]);
    });
}

#[test]
fn a_public_method_of_a_package_private_class_resolves_on_its_public_subclass() {
    with_case("res", 26, |p| {
        let m = find_method(
            p,
            "Lr/Pub;",
            &units("pm"),
            &[],
            LookupScope::Public,
            &mut fuel(),
        )
        .unwrap();
        assert_eq!(m.declaring, ty(p, "Lr/Hidden;"));
        assert_eq!(m.home, ty(p, "Lr/Pub;"), "re-homed");
        // The framework's: StringBuilder.setLength, declared on AbstractStringBuilder when
        // the class set lists it there.
        let sb = find_method(
            p,
            "Ljava/lang/StringBuilder;",
            &units("setLength"),
            &["I"],
            LookupScope::Public,
            &mut fuel(),
        )
        .unwrap();
        assert_eq!(sb.origin, ReflectOrigin::Framework);
        assert_eq!(sb.home, ty(p, "Ljava/lang/StringBuilder;"));
        assert!(sb.access.is_public());
        assert!(sb.accessible_from(p, ty(p, "Lr/Base;"), None));
    });
}

#[test]
fn framework_members_resolve_only_as_the_class_set_lists_them() {
    with_case("res", 26, |p| {
        let pub_ = LookupScope::Public;
        let decl = LookupScope::Declared;
        let len = find_method(
            p,
            "Ljava/lang/String;",
            &units("length"),
            &[],
            pub_,
            &mut fuel(),
        )
        .unwrap();
        assert_eq!(
            (&*len.descriptor, len.origin),
            ("()I", ReflectOrigin::Framework)
        );
        // Inherited from Object.
        let hc = find_method(p, "Lr/Base;", &units("hashCode"), &[], pub_, &mut fuel()).unwrap();
        assert_eq!(hc.declaring, ty(p, "Ljava/lang/Object;"));
        assert_eq!(hc.origin, ReflectOrigin::Framework);
        // Hidden and private framework members are not listed.
        assert_eq!(
            find_field(p, "Ljava/lang/String;", &units("value"), decl, &mut fuel()),
            Err(ReflectRefusal::NotFound)
        );
        assert_eq!(
            find_method(
                p,
                "Ljava/lang/String;",
                &units("noSuchThing"),
                &[],
                pub_,
                &mut fuel()
            ),
            Err(ReflectRefusal::NotFound)
        );
        // getDeclared* on a framework class: a member the JDK table names there, or refused.
        assert!(
            find_method(
                p,
                "Ljava/lang/String;",
                &units("length"),
                &[],
                decl,
                &mut fuel()
            )
            .is_ok()
        );
        assert_eq!(
            find_method(
                p,
                "Ljava/lang/Thread;",
                &units("getName"),
                &[],
                decl,
                &mut fuel()
            ),
            Err(ReflectRefusal::FrameworkDeclared)
        );
        // Constructors: String(char[]) is public (the crackme's
        // String.class.getConstructor(char[].class)).
        let c = find_constructor(p, "Ljava/lang/String;", &["[C"], pub_, &mut fuel()).unwrap();
        assert!(c.is_constructor());
        assert_eq!(&*c.descriptor, "([C)V");
        // Primitive TYPE fields of the class set.
        let t = find_field(p, "Ljava/lang/Integer;", &units("TYPE"), pub_, &mut fuel()).unwrap();
        assert!(t.is_static());
        assert_eq!(t.origin, ReflectOrigin::Framework);
    });
}

#[test]
fn constructors_are_the_class_own_and_never_of_an_interface() {
    with_case("res", 26, |p| {
        let pub_ = LookupScope::Public;
        let decl = LookupScope::Declared;
        assert!(find_constructor(p, "Lr/Base;", &[], pub_, &mut fuel()).is_ok());
        assert_eq!(
            find_constructor(p, "Lr/Base;", &["I"], pub_, &mut fuel()),
            Err(ReflectRefusal::NotFound),
            "private"
        );
        assert!(find_constructor(p, "Lr/Base;", &["I"], decl, &mut fuel()).is_ok());
        assert_eq!(
            find_constructor(p, "Lr/Kid;", &["I"], decl, &mut fuel()),
            Err(ReflectRefusal::NotFound),
            "not inherited"
        );
        assert_eq!(
            find_constructor(p, "Lr/Iface;", &[], decl, &mut fuel()),
            Err(ReflectRefusal::NoMembers)
        );
        assert_eq!(
            find_constructor(p, "[I", &[], decl, &mut fuel()),
            Err(ReflectRefusal::NoMembers)
        );
    });
}

#[test]
fn get_field_searches_superclasses_then_interfaces_and_refuses_where_runtimes_differ() {
    with_case("res", 26, |p| {
        let pub_ = LookupScope::Public;
        let f = find_field(p, "Lr/Kid;", &units("pubInst"), pub_, &mut fuel()).unwrap();
        assert_eq!(f.declaring, ty(p, "Lr/Base;"));
        assert_eq!(&*f.ty, "I");
        assert!(f.id.is_some());
        let f = find_field(p, "Lr/Kid;", &units("IF"), pub_, &mut fuel()).unwrap();
        assert_eq!(f.declaring, ty(p, "Lr/Iface;"));
        assert!(f.is_static());
        assert_eq!(
            find_field(p, "Lr/Kid;", &units("priv"), pub_, &mut fuel()),
            Err(ReflectRefusal::NotFound)
        );
        assert!(
            find_field(
                p,
                "Lr/Base;",
                &units("priv"),
                LookupScope::Declared,
                &mut fuel()
            )
            .is_ok()
        );
        // FBase.z and FIface.z: which one a runtime finds depends on where the interface is
        // listed (a class, its direct superinterfaces, then its superclass); refused.
        assert_eq!(
            find_field(p, "Lr/Both;", &units("z"), pub_, &mut fuel()),
            Err(ReflectRefusal::Ambiguous)
        );
    });
}

#[test]
fn the_access_rule_of_8_2_2() {
    with_case("res", 26, |p| {
        let base = ty(p, "Lr/Base;");
        let kid = ty(p, "Lr/Kid;");
        let other = ty(p, "Ls/Other;");
        let hidden = ty(p, "Lr/Hidden;");
        let public = AccessFlags::PUBLIC;
        // Private: only the declaring class.
        let private = AccessFlags::PRIVATE;
        assert!(accessible(p, base, base, private, base, None));
        assert!(!accessible(p, base, base, private, kid, None));
        // Package-private: the same package.
        let package = AccessFlags(0);
        assert!(accessible(p, base, base, package, kid, None));
        assert!(!accessible(p, base, base, package, other, None));
        // Protected: the same package, or a subclass with a receiver of its type or below.
        let protected = AccessFlags::PROTECTED;
        assert!(accessible(p, base, base, protected, kid, None));
        assert!(accessible(p, base, base, protected, other, Some(other)));
        assert!(!accessible(p, base, base, protected, other, Some(base)));
        assert!(!accessible(p, base, base, protected, other, None));
        let static_protected = AccessFlags(AccessFlags::PROTECTED.0 | AccessFlags::STATIC.0);
        assert!(accessible(p, base, base, static_protected, other, None));
        // Public: through a public class, or one of the same package.
        assert!(accessible(p, hidden, hidden, public, base, None));
        assert!(!accessible(p, hidden, hidden, public, other, None));
        assert!(accessible(p, hidden, ty(p, "Lr/Pub;"), public, other, None));
        // A public member class nested in a package-private class is not public.
        assert!(!class_public(p, ty(p, "Lr/Outer$In;")));
        assert!(class_public(p, base));
        // Reflected members apply it too.
        let m = find_method(
            p,
            "Lr/Base;",
            &units("hidden"),
            &[],
            LookupScope::Declared,
            &mut fuel(),
        )
        .unwrap();
        assert!(m.accessible_from(p, base, Some(base)));
        assert!(!m.accessible_from(p, kid, Some(kid)));
    });
    // A protected static member of a class that is not public, from a subclass in another
    // package: ART allows the reflective call, but `PP.m()` does not compile there.
    with_case("access", 26, |p| {
        let (pp, pq, pr, ps) = (
            ty(p, "Lpa/PP;"),
            ty(p, "Lpa/PQ;"),
            ty(p, "Lpb/PR;"),
            ty(p, "Lpa/PS;"),
        );
        let static_protected = AccessFlags(AccessFlags::PROTECTED.0 | AccessFlags::STATIC.0);
        let m = find_method(
            p,
            "Lpa/PP;",
            &units("m"),
            &[],
            LookupScope::Declared,
            &mut fuel(),
        )
        .unwrap();
        assert_eq!((m.declaring, m.home), (pp, pp));
        assert!(
            !m.accessible_from(p, pr, None),
            "PP is not accessible from pb"
        );
        assert!(!accessible(p, pp, pp, static_protected, pr, None));
        // Through the public subclass it names, or from PP's package, it is.
        assert!(accessible(p, pp, pq, static_protected, pr, None));
        assert!(m.accessible_from(p, ps, None));
        assert!(m.accessible_from(p, pq, None));
        // A protected static member of the public class: as before.
        let n = find_method(
            p,
            "Lpa/PQ;",
            &units("n"),
            &[],
            LookupScope::Declared,
            &mut fuel(),
        )
        .unwrap();
        assert!(n.accessible_from(p, pr, None));
        // A protected instance member still needs the receiver, whatever the class.
        let protected = AccessFlags::PROTECTED;
        assert!(accessible(p, pp, pp, protected, pr, Some(pr)));
        assert!(!accessible(p, pp, pp, protected, pr, None));
    });
}

#[test]
fn a_class_the_apk_defines_over_a_framework_class_is_no_supertype_a_lookup_walks() {
    with_case("shadow", 26, |p| {
        let json = "Lorg/json/JSONObject;";
        assert!(
            harness::framework().find(json).is_some(),
            "the class set lists {json}"
        );
        assert_eq!(
            class_for_name(p, &units("org.json.JSONObject")),
            Err(ReflectRefusal::UnknownClass)
        );
        // On a device C's superclass is the framework's JSONObject: bundledOnly is not
        // there, and toString is the framework's. The walk refuses to choose.
        for name in ["bundledOnly", "toString"] {
            assert_eq!(
                find_method(
                    p,
                    "Lc/C;",
                    &units(name),
                    &[],
                    LookupScope::Public,
                    &mut fuel()
                ),
                Err(ReflectRefusal::Hierarchy),
                "{name}"
            );
        }
        assert_eq!(
            find_field(
                p,
                "Lc/C;",
                &units("bundledField"),
                LookupScope::Public,
                &mut fuel()
            ),
            Err(ReflectRefusal::Hierarchy)
        );
        assert_eq!(
            reflect::find_lookup_field(p, "Lc/C;", &units("bundledField"), &mut fuel()),
            Err(ReflectRefusal::Hierarchy)
        );
        // C's own members: getDeclared* searches C alone, getMethod and Lookup's field
        // search find them before JSONObject. getField is refused: a public field is
        // checked against every superinterface, and JSONObject's differ between devices.
        let c = ty(p, "Lc/C;");
        for scope in [LookupScope::Declared, LookupScope::Public] {
            let m = find_method(p, "Lc/C;", &units("own"), &[], scope, &mut fuel()).unwrap();
            assert_eq!(
                (m.declaring, m.origin),
                (c, ReflectOrigin::Program),
                "{scope:?}"
            );
        }
        let f = find_field(
            p,
            "Lc/C;",
            &units("own"),
            LookupScope::Declared,
            &mut fuel(),
        )
        .unwrap();
        assert_eq!(f.declaring, c);
        assert_eq!(
            find_field(p, "Lc/C;", &units("own"), LookupScope::Public, &mut fuel()),
            Err(ReflectRefusal::Hierarchy)
        );
        let f = reflect::find_lookup_field(p, "Lc/C;", &units("own"), &mut fuel()).unwrap();
        assert_eq!(f.declaring, c);
        // getDeclaredField of a name C lacks is not found (it would not be on a device).
        assert_eq!(
            find_field(
                p,
                "Lc/C;",
                &units("bundledField"),
                LookupScope::Declared,
                &mut fuel()
            ),
            Err(ReflectRefusal::NotFound)
        );
        // Nor is the shadowed class in a package of either loader.
        let (j, d) = (ty(p, json), ty(p, "Lorg/json/D;"));
        assert!(!reflect::same_package(p, j, d));
        assert!(!reflect::same_package(p, d, j));
        assert!(reflect::same_package(p, d, d));
    });
}

#[test]
fn lookups_charge_fuel_and_refuse_when_it_runs_out() {
    with_case("res", 26, |p| {
        let mut f = Fuel::new(0);
        assert_eq!(
            find_method(p, "Lr/Kid;", &units("m"), &[], LookupScope::Public, &mut f),
            Err(ReflectRefusal::Budget)
        );
        let mut f = Fuel::new(1_000_000);
        let _ = find_field(p, "Lr/Kid;", &units("IF"), LookupScope::Public, &mut f);
        assert!(f.remaining() < 1_000_000);
    });
}

#[test]
fn a_deep_or_cyclic_hierarchy_is_refused_without_panicking() {
    // 4,200 classes in one chain: past the walk bound.
    let mut src = Vec::new();
    for k in 0..4200 {
        let sup = if k == 0 {
            "Ljava/lang/Object;".to_owned()
        } else {
            format!("Ld/C{};", k - 1)
        };
        src.push((
            format!("C{k}.smali"),
            format!(".class public Ld/C{k};\n.super {sup}\n"),
        ));
    }
    with_sources(&src, 26, |p| {
        assert_eq!(
            find_method(
                p,
                "Ld/C4199;",
                &units("nope"),
                &[],
                LookupScope::Public,
                &mut Fuel::new(u64::MAX)
            ),
            Err(ReflectRefusal::Hierarchy)
        );
        assert_eq!(
            find_field(
                p,
                "Ld/C10;",
                &units("nope"),
                LookupScope::Public,
                &mut Fuel::new(u64::MAX)
            ),
            Err(ReflectRefusal::NotFound)
        );
    });
    // A superclass nothing defines.
    let src = vec![(
        "X.smali".to_owned(),
        ".class public Ld/X;\n.super Ld/Missing;\n".to_owned(),
    )];
    with_sources(&src, 26, |p| {
        assert_eq!(
            find_method(
                p,
                "Ld/X;",
                &units("m"),
                &[],
                LookupScope::Public,
                &mut fuel()
            ),
            Err(ReflectRefusal::Hierarchy)
        );
        assert_eq!(
            reflect::class_of_desc(p, "Ld/Missing;"),
            Err(ReflectRefusal::UnknownClass)
        );
    });
}

// ---- the facts: §4.3 and §4.4 narrowings, §4.1's fifth assumption ----

fn int_array(v: &[i32]) -> WireValue {
    WireValue::Array(WireArray::Int(v.to_vec()))
}

#[test]
fn a_gson_style_field_set_on_a_computed_class_blocks_tables_only_under_the_strict_rules() {
    with_case("gson", 26, |p| {
        let strict = facts_with(p, STRICT, 2);
        assert_eq!(value(&strict, p, "Lg/Keys;", "KEY", "[I"), None);
        assert_eq!(value(&strict, p, "Lg/Keys;", "N", "I"), None);
        let w = strict.unresolved_writes();
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].kind, WriteKind::FieldSet);
        assert!(w[0].fields >= 2);
        // trust-statics: rule (a) sets the write aside for statics, rule (b) the lookup.
        let f = facts(p);
        assert_eq!(
            value(&f, p, "Lg/Keys;", "KEY", "[I"),
            Some(&int_array(&[1, 2, 3]))
        );
        assert_eq!(value(&f, p, "Lg/Keys;", "N", "I"), Some(&WireValue::Int(7)));
        let key = field(p, "Lg/Keys;", "KEY", "[I");
        assert_eq!(f.static_trust(key), Some(TrustRule::Writes));
        let dec = method(p, "Lg/Keys;", "dec", "(I)I");
        assert_eq!(f.read_trust(key, dec), Some(TrustRule::Writes));
        assert!(f.trust_counts().values[TrustRule::Writes.index()] >= 2);
        assert_eq!(f.unresolved_writes().len(), 1);
        assert_eq!(
            f.unresolved_writes()[0].fields,
            0,
            "no instance field of the program"
        );
        assert_eq!(strict.trust_counts(), dexrs_deobf::TrustCounts::default());
    });
}

#[test]
fn a_write_poisons_each_field_once_however_many_of_its_sets_reach_it() {
    // Gap (c) of plugin run P4c (§12.3, §4.3): `Writer.set`'s `Field` is one of `Pa`'s or of
    // the class of an object of static type `Pa`: its sets overlap on `Pa.x` and `Pa.y`,
    // which it poisons once each, with `Pb.z`: three fields, not five.
    with_case("poison", 26, |p| {
        let strict = facts_with(p, STRICT, 2);
        let w = strict.unresolved_writes();
        assert_eq!(w.len(), 1, "{w:?}");
        assert_eq!(w[0].kind, WriteKind::FieldSet);
        assert_eq!(w[0].fields, 3, "{w:?}");
    });
}

#[test]
fn a_protobuf_style_unsafe_write_with_an_offset_from_data_reaches_instance_fields_only() {
    with_case("unsafe", 26, |p| {
        let strict = facts_with(p, STRICT, 2);
        let w = strict.unresolved_writes();
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].kind, WriteKind::Unsafe);
        let tab = value(&strict, p, "Lu/Msg;", "TAB", "[I");
        if dexrs_deobf::platform::p18_holds(21) {
            // §4.3 (P18): no static offset on Android, the program names none.
            assert_eq!(tab, Some(&int_array(&[4, 5])));
            assert_eq!(
                value(&strict, p, "Lu/Msg;", "W", "J"),
                Some(&WireValue::Long(42))
            );
        } else {
            assert_eq!(tab, None, "P18's fallback: statics too");
        }
        let f = facts(p);
        assert_eq!(
            value(&f, p, "Lu/Msg;", "TAB", "[I"),
            Some(&int_array(&[4, 5]))
        );
    });
}

#[test]
fn naming_static_field_offset_makes_unsafe_writes_reach_statics_again() {
    with_case("offsets", 26, |p| {
        let strict = facts_with(p, STRICT, 2);
        // putObject writes references: TAB (an array) is reached, W (a long) is not.
        assert_eq!(value(&strict, p, "Lu/Msg;", "TAB", "[I"), None);
        if dexrs_deobf::platform::p18_holds(21) {
            assert_eq!(
                value(&strict, p, "Lu/Msg;", "W", "J"),
                Some(&WireValue::Long(42))
            );
        }
        // trust-statics sets it aside (rule (a)).
        let f = facts(p);
        assert_eq!(
            value(&f, p, "Lu/Msg;", "TAB", "[I"),
            Some(&int_array(&[4, 5]))
        );
        let tab = field(p, "Lu/Msg;", "TAB", "[I");
        assert_eq!(f.static_trust(tab), Some(TrustRule::Writes));
    });
}

#[test]
fn an_updater_held_in_a_static_resolves_to_its_field() {
    with_case("updater", 26, |p| {
        for opts in [STRICT, &[][..]] {
            let f = facts_with(p, opts, 2);
            assert_eq!(
                value(&f, p, "Lp/Node;", "T", "[I"),
                Some(&int_array(&[4, 5])),
                "{opts:?}"
            );
            // Node.cas resolves through UPD; Loose.set (a parameter) does not.
            let w = f.unresolved_writes();
            assert_eq!(w.len(), 1, "{opts:?}: {w:?}");
            assert_eq!(
                w[0].method,
                method(
                    p,
                    "Lp/Loose;",
                    "set",
                    "(Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;Ljava/lang/Object;)V"
                )
            );
            assert_eq!(w[0].kind, WriteKind::Updater);
            let l = value(&f, p, "Lp/Loose;", "L", "I");
            if dexrs_deobf::platform::p18_holds(21) || opts.is_empty() {
                assert_eq!(l, Some(&WireValue::Int(6)), "{opts:?}");
            } else {
                assert_eq!(l, None, "{opts:?}: P18's fallback");
            }
        }
    });
}

#[test]
fn find_var_handle_and_find_static_var_handle_resolve_to_their_fields() {
    with_case("varhandle", 28, |p| {
        for opts in [STRICT, &[][..]] {
            let f = facts_with(p, opts, 2);
            // Box.S is written through findStaticVarHandle, resolved: untrusted in both.
            assert_eq!(value(&f, p, "Lv/Box;", "S", "I"), None, "{opts:?}");
            assert_eq!(
                value(&f, p, "Lv/Box;", "R", "I"),
                Some(&WireValue::Int(4)),
                "{opts:?}"
            );
            assert_eq!(
                value(&f, p, "Lv/Box;", "T", "[I"),
                Some(&int_array(&[1, 2])),
                "{opts:?}"
            );
            assert!(f.unresolved_writes().is_empty(), "{opts:?}");
        }
    });
}

#[test]
fn lookup_field_handles_find_a_field_a_superclass_declares() {
    with_case("lookupsuper", 28, |p| {
        // The search itself: Sub, then Base; any access; not the interfaces.
        let s = reflect::find_lookup_field(p, "Lq/Sub;", &units("S"), &mut fuel()).unwrap();
        assert_eq!(
            (s.declaring, s.home, s.origin),
            (ty(p, "Lq/Base;"), ty(p, "Lq/Base;"), ReflectOrigin::Program)
        );
        assert_eq!(s.id, Some(field(p, "Lq/Base;", "S", "I")));
        assert_eq!(&*s.ty, "I");
        // getDeclaredField on Sub finds nothing, which the facts used to take.
        assert_eq!(
            find_field(
                p,
                "Lq/Sub;",
                &units("S"),
                LookupScope::Declared,
                &mut fuel()
            ),
            Err(ReflectRefusal::NotFound)
        );
        // A name no program class of the chain declares reaches Object, whose fields the
        // class set does not list in full.
        assert_eq!(
            reflect::find_lookup_field(p, "Lq/Sub;", &units("nope"), &mut fuel()),
            Err(ReflectRefusal::FrameworkDeclared)
        );
        assert_eq!(
            reflect::find_lookup_field(p, "Lq/Sub;", &units("S"), &mut Fuel::new(0)),
            Err(ReflectRefusal::Budget)
        );
        for opts in [STRICT, &[][..]] {
            let f = facts_with(p, opts, 2);
            // Written through findStaticVarHandle and findStaticSetter on Sub.class.
            assert_eq!(value(&f, p, "Lq/Base;", "S", "I"), None, "{opts:?}");
            assert_eq!(value(&f, p, "Lq/Base;", "G", "I"), None, "{opts:?}");
            // The control, through Base.class.
            assert_eq!(value(&f, p, "Lq/Base;", "K", "I"), None, "{opts:?}");
            // Obtained through findStaticGetter on Sub.class and written into: no table.
            assert_eq!(value(&f, p, "Lq/Base;", "T", "[I"), None, "{opts:?}");
            // Only read through a getter: a scalar keeps its value.
            assert_eq!(
                value(&f, p, "Lq/Base;", "U", "I"),
                Some(&WireValue::Int(4)),
                "{opts:?}"
            );
            // Every handle resolved: no write is left unresolved.
            assert!(
                f.unresolved_writes().is_empty(),
                "{opts:?}: {:?}",
                f.unresolved_writes()
            );
        }
    });
}

#[test]
fn a_field_held_in_a_static_resolves_through_its_clinit_store() {
    with_case("holder", 26, |p| {
        for opts in [STRICT, &[][..]] {
            let f = facts_with(p, opts, 2);
            assert_eq!(value(&f, p, "Lh/Cfg;", "A", "I"), None, "{opts:?}");
            assert_eq!(
                value(&f, p, "Lh/Cfg;", "B", "I"),
                Some(&WireValue::Int(2)),
                "{opts:?}"
            );
            assert!(f.unresolved_writes().is_empty(), "{opts:?}");
        }
    });
    // Cfg2.F is also stored by reset(): no holder, the write through it is unresolved.
    with_case("nonholder", 26, |p| {
        let strict = facts_with(p, STRICT, 2);
        assert_eq!(value(&strict, p, "Lh/Cfg2;", "C", "I"), None);
        let w = strict.unresolved_writes();
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].method, method(p, "Lh/Cfg2;", "poke", "()V"));
        let f = facts(p);
        assert_eq!(value(&f, p, "Lh/Cfg2;", "C", "I"), Some(&WireValue::Int(5)));
        let c = field(p, "Lh/Cfg2;", "C", "I");
        assert_eq!(f.static_trust(c), Some(TrustRule::Writes));
    });
}

/// The in-`<clinit>` reads of `ty`'s `<clinit>`, as their values.
fn clinit_values(f: &EvalFacts, p: &Program<'_>, class: &str) -> Vec<WireValue> {
    let clinit = method(p, class, "<clinit>", "()V");
    f.clinit_reads()
        .filter(|((m, _), _)| *m == clinit)
        .map(|(_, v)| v.clone())
        .collect()
}

#[test]
fn a_decryptor_calling_cipher_init_from_every_clinit_is_set_aside_by_rule_c() {
    with_case("cipher", 26, |p| {
        let strict = facts_with(p, STRICT, 2);
        let f = facts(p);
        let a = field(p, "Lc/K1;", "a", "[J");
        let show = method(p, "Lc/Show;", "toString", "()Ljava/lang/String;");
        let k1 = ty(p, "Lc/K1;");
        // The strict rules: Cipher.init may call Show.toString back, which reads K1.a.
        assert!(strict.static_fact(a).is_some());
        assert!(strict.may_run_during_init(k1, show));
        assert_eq!(strict.static_value(a, show), None);
        // trust-statics: rule (c), the read is admitted and rests on it.
        assert!(!f.may_run_during_init(k1, show));
        assert!(f.static_value(a, show).is_some());
        assert_eq!(f.read_trust(a, show), Some(TrustRule::Callbacks));
        // §4.6: K1's <clinit> reads its own table after storing it, before and after the
        // decryptor calls the simulation cannot evaluate, the same under both rules.
        for facts in [&strict, &f] {
            let reads = clinit_values(facts, p, "Lc/K1;");
            assert!(reads.contains(&WireValue::Long(0x11)), "{reads:?}");
            assert!(reads.contains(&WireValue::Long(0x22)), "{reads:?}");
            assert!(reads.contains(&WireValue::Long(0x33)), "{reads:?}");
        }
        let clinit = method(p, "Lc/K1;", "<clinit>", "()V");
        for ((m, at), _) in f.clinit_reads().filter(|((m, _), _)| *m == clinit) {
            assert_eq!(f.clinit_read_trust(m, at), None);
        }
        // The stored decryption results are unknown (the facts never call the helper).
        assert_eq!(value(&f, p, "Lc/K1;", "b", "Ljava/lang/String;"), None);
    });
}

#[test]
fn a_clinit_reading_its_own_table_after_storing_it_records_the_reads() {
    with_case("cipher", 26, |p| {
        let f = facts(p);
        let reads = clinit_values(&f, p, "Lc/T2;");
        // T2: `T = {7, 8, 9}; X = T[1] + 5;`: the sget of T (settled), its element, and X.
        assert!(reads.contains(&int_array(&[7, 8, 9])), "{reads:?}");
        assert!(reads.contains(&WireValue::Int(8)), "{reads:?}");
        assert_eq!(value(&f, p, "Lc/T2;", "X", "I"), Some(&WireValue::Int(13)));
        // T3 also hands its table to a program method: no read of it is recorded.
        assert!(clinit_values(&f, p, "Lc/T3;").is_empty());
    });
}

#[test]
fn with_trust_statics_off_the_counts_are_zero_and_the_facts_strict() {
    for case in ["gson", "cipher", "holder", "nonholder", "offsets"] {
        with_case(case, 26, |p| {
            let strict = facts_with(p, STRICT, 2);
            assert_eq!(
                strict.trust_counts(),
                dexrs_deobf::TrustCounts::default(),
                "{case}"
            );
            for (fid, _) in strict.statics() {
                assert_eq!(strict.static_trust(fid), None, "{case}");
            }
            // Everything the strict facts record, the trusting ones record too.
            let f = facts(p);
            for (fid, s) in strict.statics() {
                assert_eq!(f.static_fact(fid), Some(s), "{case}");
            }
        });
    }
}

#[test]
fn the_facts_are_the_same_whatever_the_threads() {
    for case in [
        "gson",
        "unsafe",
        "updater",
        "holder",
        "nonholder",
        "cipher",
        "res",
    ] {
        with_case(case, 28, |p| {
            for opts in [STRICT, &[][..]] {
                let one = facts_with(p, opts, 1);
                let five = facts_with(p, opts, 5);
                assert_eq!(one, five, "{case} {opts:?}");
            }
        });
    }
}

#[test]
fn hostile_sizes_stay_within_fuel() {
    // Many classes, each with a Field.set on a name of its own and a holder chain, merged on
    // small budgets: no panic, and what survives is what the full run records.
    let mut src = Vec::new();
    for k in 0..300 {
        src.push((
            format!("H{k}.smali"),
            format!(
                ".class public final Lz/H{k};\n.super Ljava/lang/Object;\n\
                 .field static final F:Ljava/lang/reflect/Field;\n.field static V:I\n\
                 .method static constructor <clinit>()V\n    .registers 2\n\
                 const-class v0, Lz/H{k};\n    const-string v1, \"V\"\n\
                 invoke-virtual {{v0, v1}}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;\n\
                 move-result-object v0\n    sput-object v0, Lz/H{k};->F:Ljava/lang/reflect/Field;\n\
                 const/4 v1, 0x1\n    sput v1, Lz/H{k};->V:I\n    return-void\n.end method\n\
                 .method public static w(Ljava/lang/Class;)V\n    .registers 4\n\
                 const-string v0, \"N{k}\"\n\
                 invoke-virtual {{p0, v0}}, Ljava/lang/Class;->getField(Ljava/lang/String;)Ljava/lang/reflect/Field;\n\
                 move-result-object v0\n    const/4 v1, 0x0\n    const/4 v2, 0x2\n\
                 invoke-virtual {{v0, v1, v2}}, Ljava/lang/reflect/Field;->setInt(Ljava/lang/Object;I)V\n\
                 sget-object v0, Lz/H{k};->F:Ljava/lang/reflect/Field;\n\
                 invoke-virtual {{v0, v1, v2}}, Ljava/lang/reflect/Field;->setInt(Ljava/lang/Object;I)V\n\
                 return-void\n.end method\n"
            ),
        ));
    }
    with_sources(&src, 26, |p| {
        for opts in [STRICT, &[][..]] {
            let full = facts_with(p, opts, 2);
            for budget in [0u64, 10, 1_000, 30_000, 300_000] {
                let small = with_cx(p, opts, |cx| {
                    let s = scans(p, cx, 2, PLAN_FUEL);
                    dexrs_deobf::merge_scans(p, s, cx, &mut Fuel::new(budget))
                });
                assert_subset(&small, &full, &format!("{opts:?} merge {budget}"));
            }
            for budget in [0u64, 100, 10_000] {
                let small = with_cx(p, opts, |cx| {
                    let s = scans(p, cx, 2, budget);
                    dexrs_deobf::merge_scans(p, s, cx, &mut Fuel::new(PLAN_FUEL))
                });
                assert_subset(&small, &full, &format!("{opts:?} scan {budget}"));
            }
            // H{k}.V is written through its holder only: never recorded; the named writes
            // reach no static named V.
            assert_eq!(value(&full, p, "Lz/H7;", "V", "I"), None);
        }
    });
}

#[test]
fn string_statics_are_seeded_into_simulations_and_init_purity_runs() {
    // `static final String S = "ab"` (a dex value) read back by <clinit>: T = S.length() + 1.
    let src = vec![(
        "S.smali".to_owned(),
        ".class public final Lq/S;\n.super Ljava/lang/Object;\n\
         .field static final S:Ljava/lang/String; = \"ab\"\n.field static T:I\n\
         .method static constructor <clinit>()V\n    .registers 1\n\
         sget-object v0, Lq/S;->S:Ljava/lang/String;\n\
         invoke-virtual {v0}, Ljava/lang/String;->length()I\n    move-result v0\n\
         add-int/lit8 v0, v0, 0x1\n    sput v0, Lq/S;->T:I\n    return-void\n.end method\n"
            .to_owned(),
    )];
    with_sources(&src, 26, |p| {
        let f = facts(p);
        assert_eq!(value(&f, p, "Lq/S;", "T", "I"), Some(&WireValue::Int(3)));
        assert!(f.init_pure(ty(p, "Lq/S;")));
        let reads = clinit_values(&f, p, "Lq/S;");
        assert!(
            reads.contains(&WireValue::String(units("ab").into_boxed_slice())),
            "{reads:?}"
        );
    });
}

/// Applications and samples to measure: `DEXRS_APKS` (colon-separated) and every DEX file and
/// APK of `DEXRS_DEOBF_SAMPLES` (a directory; never run, only read).
fn measured_inputs() -> Vec<std::path::PathBuf> {
    let mut out: Vec<std::path::PathBuf> = std::env::var("DEXRS_APKS")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .collect();
    if let Some(dir) = std::env::var_os("DEXRS_DEOBF_SAMPLES") {
        let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
            .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect())
            .unwrap_or_default();
        files.retain(|f| f.extension().is_some_and(|e| e == "dex" || e == "apk"));
        files.sort();
        out.extend(files);
    }
    out
}

/// Measures the facts with the strict rules and with `trust-statics`: statics and arrays
/// recorded (final and not), unresolved writes by kind and the fields they poison, the
/// values and in-`<clinit>` reads resting on each rule, and scan and merge times (as
/// measured, on whatever load the machine has).
#[test]
#[ignore = "needs DEXRS_APKS or DEXRS_DEOBF_SAMPLES; run by scripts/check.sh --apk"]
fn apk_reflect_facts() {
    let inputs = measured_inputs();
    assert!(
        !inputs.is_empty(),
        "DEXRS_APKS and DEXRS_DEOBF_SAMPLES name nothing"
    );
    for path in inputs {
        with_program(&path, |p| {
            for (label, opts) in [("strict", STRICT), ("trust", &[][..])] {
                with_cx(p, opts, |cx| {
                    let threads =
                        std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
                    let t0 = std::time::Instant::now();
                    let s = scans(p, cx, threads, PLAN_FUEL);
                    let scan = t0.elapsed();
                    let mut fuel = Fuel::new(PLAN_FUEL);
                    let t1 = std::time::Instant::now();
                    let f = dexrs_deobf::merge_scans(p, s, cx, &mut fuel);
                    let merge = t1.elapsed();
                    let mut finals = [0u64; 2];
                    let mut arrays = [0u64; 2];
                    for (fid, st) in f.statics() {
                        let fin = p
                            .field_def(fid)
                            .and_then(|(cd, k)| cd.fields.get(k))
                            .is_some_and(|fd| fd.access.is_final());
                        let k = usize::from(!fin);
                        finals[k] += 1;
                        if matches!(st.value, WireValue::Array(_)) {
                            arrays[k] += 1;
                        }
                    }
                    let mut kinds: std::collections::BTreeMap<&str, (u64, u64)> =
                        std::collections::BTreeMap::new();
                    for w in f.unresolved_writes() {
                        let e = kinds.entry(w.kind.name()).or_default();
                        e.0 += 1;
                        e.1 = e.1.saturating_add(w.fields);
                    }
                    let t = f.trust_counts();
                    eprintln!(
                        "{} [{label}]: scan {scan:?} ({threads} threads), merge {merge:?} (fuel {}), \
                         statics {} final + {} non-final, arrays {} final + {} non-final, \
                         instance strings {}, clinit reads {}, unresolved writes by kind \
                         (count, fields) {kinds:?}, values on rules a/b/c {:?}, clinit reads \
                         on a/b/c {:?}, during enlargements {}, clinit-order refusals {}, \
                         unscanned {}, exhausted {}",
                        path.display(),
                        PLAN_FUEL - fuel.remaining(),
                        finals[0],
                        finals[1],
                        arrays[0],
                        arrays[1],
                        f.instance_strings().len(),
                        f.clinit_reads().len(),
                        t.values,
                        t.clinit_reads,
                        f.enlargements().len(),
                        f.clinit_order_refusals().len(),
                        f.unscanned().len(),
                        f.exhausted(),
                    );
                    assert!(!f.exhausted(), "the merge fits the plan's budget");
                });
            }
        });
    }
}

#[test]
fn the_trust_fixture_records_upload_s_in_clinit_reads_under_both_rules() {
    // fixtures/src/deobf/trust/mj/Upload.java: `a = new long[8]; a[0] = ..; ..;
    // TITLE = Dec.a(new byte[]{(byte) ((int) a[0] ^ ..), ..})`, the d8 debug variant reading
    // the table again for every element (manifest rows trust-13 and trust-14).
    let path = fixture("deobf-trust.dex");
    if !path.is_file() {
        eprintln!("skipped: no {}", path.display());
        return;
    }
    with_program(&path, |p| {
        for opts in [STRICT, &[][..]] {
            let f = facts_with(p, opts, 2);
            let reads = clinit_values(&f, p, "Lmj/Upload;");
            for v in [1_956_200_237i64, 2_020_835_144, 1_162_655_241, 703_747_703] {
                assert!(
                    reads.contains(&WireValue::Long(v)),
                    "{opts:?}: {v} in {reads:?}"
                );
            }
            // The sget of the table itself: nothing after the reads writes it (the decryptor
            // takes another array), so the table is recorded at each read.
            let table = WireValue::Array(WireArray::Long(vec![
                1_956_200_237,
                2_020_835_144,
                1_162_655_241,
                36_390_231,
                235_529_214,
                1_338_110_348,
                2_111_901_654,
                703_747_703,
            ]));
            assert!(reads.contains(&table), "{opts:?}");
        }
    });
}
