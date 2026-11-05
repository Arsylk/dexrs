//! The framework join and every query through framework classes, over a
//! hand-made platform set.

use super::*;
use crate::classset::{
    ClassRecord, ClassSetBuilder, FieldRecord, InnerRecord, MethodRecord, ParamRecord,
};
use crate::decl::{Enclosing, ProgramAnnotation, ProgramValue};
use crate::hierarchy::{ChainEnd, Lub, Subtype};
use crate::ids::{FieldId, MethodId};
use crate::program::Role;
use crate::resolve::{ExternalKind, InvokeKind, Overridden, Resolution};
use crate::testing::{Class, PUBLIC, class, field_ref, interface, method_ref, program, ty};

const OBJ: &str = "Ljava/lang/Object;";
const IFACE: u32 = 0x601;

fn m(name: &str, descriptor: &str, access: u32) -> MethodRecord {
    MethodRecord {
        name: name.into(),
        descriptor: descriptor.into(),
        access,
        ..MethodRecord::default()
    }
}

fn f(name: &str, descriptor: &str, constant: Option<SetValue>) -> FieldRecord {
    FieldRecord {
        name: name.into(),
        descriptor: descriptor.into(),
        access: 0x19,
        signature: None,
        constant,
    }
}

fn c(desc: &str, access: u32, sup: Option<&str>, ifaces: &[&str]) -> ClassRecord {
    ClassRecord {
        descriptor: desc.into(),
        access,
        superclass: sup.map(Into::into),
        interfaces: ifaces.iter().map(|&s| s.into()).collect(),
        ..ClassRecord::default()
    }
}

use crate::classset::SetValue;

/// A small platform: `Object`, `String` and its interfaces, `Runnable` and
/// `Thread`, the collections from `Iterable` to `ArrayList` and
/// `LinkedList`, `Map` and `Map.Entry`, exceptions, an annotation type with
/// a default and a class of constants.
fn platform() -> ClassSet {
    let o = Some(OBJ);
    let classes = vec![
        ClassRecord {
            methods: vec![
                m("<init>", "()V", 0x1),
                m("toString", "()Ljava/lang/String;", 0x1),
                m("hashCode", "()I", 0x101),
                m("equals", "(Ljava/lang/Object;)Z", 0x1),
                m("getClass", "()Ljava/lang/Class;", 0x111),
                m("clone", "()Ljava/lang/Object;", 0x104),
            ],
            ..c(OBJ, 0x21, None, &[])
        },
        c("Ljava/io/Serializable;", IFACE, o, &[]),
        c("Ljava/lang/Cloneable;", IFACE, o, &[]),
        ClassRecord {
            signature: Some("<T:Ljava/lang/Object;>Ljava/lang/Object;".into()),
            methods: vec![m("compareTo", "(Ljava/lang/Object;)I", 0x401)],
            ..c("Ljava/lang/Comparable;", IFACE, o, &[])
        },
        ClassRecord {
            methods: vec![
                m("length", "()I", 0x401),
                m("charAt", "(I)C", 0x401),
                m("toString", "()Ljava/lang/String;", 0x401),
            ],
            ..c("Ljava/lang/CharSequence;", IFACE, o, &[])
        },
        ClassRecord {
            methods: vec![
                m("length", "()I", 0x1),
                m("charAt", "(I)C", 0x1),
                m("toString", "()Ljava/lang/String;", 0x1),
                m("valueOf", "(I)Ljava/lang/String;", 0x9),
                m("valueOf", "(Ljava/lang/Object;)Ljava/lang/String;", 0x9),
                m("valueOf", "(Z)Ljava/lang/String;", 0x9),
            ],
            fields: vec![FieldRecord {
                signature: Some("Ljava/util/Comparator<Ljava/lang/String;>;".into()),
                ..f("CASE_INSENSITIVE_ORDER", "Ljava/util/Comparator;", None)
            }],
            ..c(
                "Ljava/lang/String;",
                0x31,
                o,
                &[
                    "Ljava/io/Serializable;",
                    "Ljava/lang/Comparable;",
                    "Ljava/lang/CharSequence;",
                ],
            )
        },
        ClassRecord {
            methods: vec![m("run", "()V", 0x401)],
            ..c("Ljava/lang/Runnable;", IFACE, o, &[])
        },
        ClassRecord {
            methods: vec![
                m("<init>", "()V", 0x1),
                m("run", "()V", 0x1),
                MethodRecord {
                    exceptions: vec!["Ljava/lang/InterruptedException;".into()],
                    parameters: Some(vec![ParamRecord {
                        name: Some("millis".into()),
                        access: 0x10,
                    }]),
                    ..m("sleep", "(J)V", 0x109)
                },
            ],
            fields: vec![f("MAX_PRIORITY", "I", Some(SetValue::Int(10)))],
            ..c("Ljava/lang/Thread;", 0x21, o, &["Ljava/lang/Runnable;"])
        },
        c(
            "Ljava/lang/Throwable;",
            0x21,
            o,
            &["Ljava/io/Serializable;"],
        ),
        c(
            "Ljava/lang/Exception;",
            0x21,
            Some("Ljava/lang/Throwable;"),
            &[],
        ),
        c(
            "Ljava/lang/InterruptedException;",
            0x21,
            Some("Ljava/lang/Exception;"),
            &[],
        ),
        c("Ljava/lang/Iterable;", IFACE, o, &[]),
        ClassRecord {
            methods: vec![m("size", "()I", 0x401)],
            ..c(
                "Ljava/util/Collection;",
                IFACE,
                o,
                &["Ljava/lang/Iterable;"],
            )
        },
        ClassRecord {
            signature: Some(
                "<E:Ljava/lang/Object;>Ljava/lang/Object;Ljava/util/Collection<TE;>;".into(),
            ),
            methods: vec![
                MethodRecord {
                    signature: Some("(I)TE;".into()),
                    ..m("get", "(I)Ljava/lang/Object;", 0x401)
                },
                m("size", "()I", 0x401),
            ],
            ..c("Ljava/util/List;", IFACE, o, &["Ljava/util/Collection;"])
        },
        c("Ljava/util/RandomAccess;", IFACE, o, &[]),
        ClassRecord {
            methods: vec![m("size", "()I", 0x401)],
            ..c(
                "Ljava/util/AbstractCollection;",
                0x421,
                o,
                &["Ljava/util/Collection;"],
            )
        },
        ClassRecord {
            methods: vec![m("get", "(I)Ljava/lang/Object;", 0x401)],
            ..c(
                "Ljava/util/AbstractList;",
                0x421,
                Some("Ljava/util/AbstractCollection;"),
                &["Ljava/util/List;"],
            )
        },
        c(
            "Ljava/util/AbstractSequentialList;",
            0x421,
            Some("Ljava/util/AbstractList;"),
            &[],
        ),
        ClassRecord {
            methods: vec![
                m("<init>", "()V", 0x1),
                m("get", "(I)Ljava/lang/Object;", 0x1),
                m("size", "()I", 0x1),
            ],
            ..c(
                "Ljava/util/ArrayList;",
                0x21,
                Some("Ljava/util/AbstractList;"),
                &[
                    "Ljava/util/List;",
                    "Ljava/util/RandomAccess;",
                    "Ljava/lang/Cloneable;",
                    "Ljava/io/Serializable;",
                ],
            )
        },
        ClassRecord {
            methods: vec![m("size", "()I", 0x1)],
            ..c(
                "Ljava/util/LinkedList;",
                0x21,
                Some("Ljava/util/AbstractSequentialList;"),
                &[
                    "Ljava/util/List;",
                    "Ljava/lang/Cloneable;",
                    "Ljava/io/Serializable;",
                ],
            )
        },
        ClassRecord {
            member_classes: vec!["Ljava/util/Map$Entry;".into()],
            ..c("Ljava/util/Map;", IFACE, o, &[])
        },
        ClassRecord {
            inner: Some(InnerRecord {
                outer: Some("Ljava/util/Map;".into()),
                name: Some("Entry".into()),
                access: 0x609,
            }),
            methods: vec![m("getKey", "()Ljava/lang/Object;", 0x401)],
            ..c("Ljava/util/Map$Entry;", IFACE, o, &[])
        },
        c("Ljava/lang/annotation/Annotation;", IFACE, o, &[]),
        c("Ljava/lang/Enum;", 0x421, o, &[]),
        ClassRecord {
            fields: vec![f("CLASS", "Ljava/lang/annotation/RetentionPolicy;", None)],
            ..c(
                "Ljava/lang/annotation/RetentionPolicy;",
                0x4031,
                Some("Ljava/lang/Enum;"),
                &[],
            )
        },
        ClassRecord {
            methods: vec![MethodRecord {
                annotation_default: Some(SetValue::Enum {
                    ty: "Ljava/lang/annotation/RetentionPolicy;".into(),
                    name: "CLASS".into(),
                }),
                ..m("value", "()Ljava/lang/annotation/RetentionPolicy;", 0x401)
            }],
            ..c(
                "Ljava/lang/annotation/Retention;",
                0x2601,
                o,
                &["Ljava/lang/annotation/Annotation;"],
            )
        },
        ClassRecord {
            fields: vec![
                f("Z", "Z", Some(SetValue::Int(1))),
                f("B", "B", Some(SetValue::Int(-1))),
                f("C", "C", Some(SetValue::Int(65))),
                f("S", "S", Some(SetValue::Int(-2))),
                f("J", "J", Some(SetValue::Long(1 << 40))),
                f(
                    "STR",
                    "Ljava/lang/String;",
                    Some(SetValue::String("platform text".into())),
                ),
                f("TAG", "Ljava/lang/annotation/Retention;", None),
            ],
            ..c("Lp/Consts;", 0x31, o, &[])
        },
    ];
    let mut b = ClassSetBuilder::new();
    b.set_label("test platform");
    for record in classes {
        assert!(b.add(record).unwrap());
    }
    ClassSet::from_bytes(b.build().unwrap()).unwrap()
}

/// The application of the tests: a Runnable, a Thread subclass, two list
/// classes, and a class with the same name as a framework one.
fn app<'a>() -> Program<'a> {
    program(&[(
        Role::Primary,
        &[
            class("LTask;")
                .implements(&["Ljava/lang/Runnable;"])
                .methods(&[("run", "()V", PUBLIC)]),
            class("LMyThread;")
                .extends("Ljava/lang/Thread;")
                .methods(&[("run", "()V", PUBLIC)]),
            class("LMyList;").extends("Ljava/util/ArrayList;"),
            class("LOther;").extends("Ljava/util/LinkedList;"),
            interface("Ljava/util/RandomAccess;").methods(&[("app", "()V", PUBLIC | 0x400)]),
        ],
    )])
}

fn joined(set: &ClassSet) -> Program<'_> {
    let mut p = app();
    p.set_framework(set).unwrap();
    p
}

#[test]
fn framework_classes_join_the_hierarchy() {
    let set = platform();
    let mut p = joined(&set);
    p.finish().unwrap();
    let t = |d| ty(&p, d);
    // Every set class nothing defines is a framework class with a type.
    assert!(p.is_framework(t("Ljava/util/ArrayList;")));
    assert!(p.is_framework(t(OBJ)));
    assert!(!p.is_framework(t("LMyList;")));
    // RandomAccess is defined by the application, which wins.
    assert!(!p.is_framework(t("Ljava/util/RandomAccess;")));
    assert!(p.is_defined(t("Ljava/util/RandomAccess;")));
    assert_eq!(
        p.framework().map(ClassSet::label),
        Some(Some("test platform"))
    );
    assert_eq!(p.class_count(), 5, "framework classes are not definitions");
    let mut chain = p.superclass_chain(t("LMyList;"));
    assert_eq!(
        chain.by_ref().collect::<Vec<_>>(),
        [
            t("Ljava/util/ArrayList;"),
            t("Ljava/util/AbstractList;"),
            t("Ljava/util/AbstractCollection;"),
            t(OBJ)
        ]
    );
    assert_eq!(chain.end(), Some(ChainEnd::Root));
    assert_eq!(p.superclass(t("Ljava/lang/String;")), Some(t(OBJ)));
    let is = |a, b| p.is_subtype(t(a), t(b));
    assert_eq!(
        is("Ljava/lang/String;", "Ljava/lang/CharSequence;"),
        Subtype::Yes
    );
    assert_eq!(
        is("Ljava/lang/String;", "Ljava/lang/Runnable;"),
        Subtype::No
    );
    assert_eq!(is("LMyList;", "Ljava/util/Collection;"), Subtype::Yes);
    assert_eq!(is("LMyList;", "Ljava/lang/Iterable;"), Subtype::Yes);
    assert_eq!(is("LMyList;", "Ljava/util/LinkedList;"), Subtype::No);
    assert_eq!(is("LMyThread;", "Ljava/lang/Runnable;"), Subtype::Yes);
    assert_eq!(
        p.lub(t("Ljava/util/ArrayList;"), t("Ljava/util/LinkedList;")),
        Lub {
            ty: t("Ljava/util/AbstractList;"),
            widened: false
        }
    );
    assert_eq!(
        p.join(t("LMyList;"), t("LOther;")),
        t("Ljava/util/AbstractList;")
    );
    assert_eq!(
        p.lub(t("Ljava/lang/String;"), t("LTask;")),
        Lub {
            ty: t(OBJ),
            widened: false
        }
    );
    // The reverse edges still list defined classes only.
    assert_eq!(
        p.subclasses(t("Ljava/util/ArrayList;")),
        [crate::testing::id(&p, "LMyList;")]
    );
    assert!(p.subclasses(t("Ljava/util/AbstractList;")).is_empty());
    assert!(p.anomalies().is_empty(), "{:?}", p.anomalies());
}

#[test]
fn without_a_set_the_same_questions_stay_unknown() {
    let mut p = app();
    p.symbols.intern_type("Ljava/util/Collection;").unwrap();
    p.finish().unwrap();
    let t = |d| ty(&p, d);
    assert!(p.framework().is_none());
    assert!(!p.is_framework(t("Ljava/util/ArrayList;")));
    assert_eq!(
        p.is_subtype(t("LMyList;"), t("Ljava/util/Collection;")),
        Subtype::Unknown
    );
    assert_eq!(
        p.lub(t("LMyList;"), t("LOther;")),
        Lub {
            ty: t(OBJ),
            widened: true
        }
    );
    assert!(p.class_decl(t("Ljava/util/ArrayList;")).is_none());
    assert!(
        p.framework_methods(t("Ljava/util/ArrayList;"), "size")
            .is_empty()
    );
}

#[test]
fn members_of_framework_classes_resolve_as_framework() {
    use InvokeKind::{Interface, Static, Virtual};
    let set = platform();
    let mut p = joined(&set);
    let length = method_ref(&mut p, "Ljava/lang/String;", "length", "()I");
    let my_size = method_ref(&mut p, "LMyList;", "size", "()I");
    let get = method_ref(&mut p, "Ljava/util/List;", "get", "(I)Ljava/lang/Object;");
    let missing = method_ref(&mut p, "Ljava/lang/String;", "hidden", "()V");
    let my_missing = method_ref(&mut p, "LMyList;", "hidden", "()V");
    let iface_hash = method_ref(&mut p, "Ljava/util/List;", "hashCode", "()I");
    let static_virtual = method_ref(
        &mut p,
        "Ljava/lang/String;",
        "valueOf",
        "(I)Ljava/lang/String;",
    );
    let max = field_ref(&mut p, "LMyThread;", "MAX_PRIORITY", "I");
    let no_field = field_ref(&mut p, "Ljava/lang/Thread;", "hidden", "I");
    p.finish().unwrap();
    let framework = Resolution::External {
        kind: ExternalKind::Framework,
    };
    let unknown = Resolution::External {
        kind: ExternalKind::Unknown,
    };
    assert_eq!(p.resolve_method(length, Virtual), framework);
    assert_eq!(p.resolve_method(my_size, Virtual), framework);
    assert_eq!(p.resolve_method(get, Interface), framework);
    assert_eq!(p.resolve_method(iface_hash, Interface), framework);
    assert_eq!(p.resolve_method(static_virtual, Static), framework);
    // A framework class lists the public API: what it lacks is not missing.
    assert_eq!(p.resolve_method(missing, Virtual), unknown);
    assert_eq!(p.resolve_method(my_missing, Virtual), unknown);
    // The kind checks still hold.
    assert_eq!(
        p.resolve_method(static_virtual, Virtual),
        Resolution::Unresolved
    );
    assert_eq!(p.resolve_method(get, Virtual), Resolution::Unresolved);
    assert_eq!(p.resolve_method_def(my_size, Virtual), None);
    let (declaring, decl) = p.resolve_method_decl(my_size, Virtual).unwrap();
    assert_eq!(declaring, ty(&p, "Ljava/util/ArrayList;"));
    assert_eq!(decl.access, AccessFlags(0x1));
    assert_eq!(p.resolve_field(max), framework);
    assert_eq!(p.resolve_field(no_field), unknown);
    let (declaring, field) = p.resolve_field_decl(max).unwrap();
    assert_eq!(declaring, ty(&p, "Ljava/lang/Thread;"));
    assert_eq!(field.constant, Some(ProgramValue::Int(10)));
    assert!(p.resolve_method_decl(missing, Virtual).is_none());
}

#[test]
fn overridden_methods_reach_the_framework_with_and_without_ids() {
    let set = platform();
    let mut p = joined(&set);
    // Thread.run is referenced, Runnable.run is not.
    let thread_run = method_ref(&mut p, "Ljava/lang/Thread;", "run", "()V");
    p.finish().unwrap();
    let task_run = p.symbols.lookup_method_desc("LTask;->run()V").unwrap();
    let my_run = p.symbols.lookup_method_desc("LMyThread;->run()V").unwrap();
    let runnable = ty(&p, "Ljava/lang/Runnable;");
    let framework_run = Overridden::Framework {
        ty: runnable,
        name: "run".into(),
        descriptor: "()V".into(),
    };
    assert_eq!(
        p.overridden_by(task_run),
        std::slice::from_ref(&framework_run)
    );
    assert_eq!(framework_run.method(), None);
    assert_eq!(
        p.overridden_by(my_run),
        [Overridden::Method(thread_run), framework_run]
    );
    // Down the hierarchy, through Thread, to MyThread.
    assert_eq!(p.overrides_of(thread_run), [my_run]);
    let runnable_run = {
        let s = &p.symbols;
        s.lookup_string("run").and_then(|n| {
            s.lookup_proto_desc("()V")
                .and_then(|q| s.find_method(runnable, n, q))
        })
    };
    assert_eq!(runnable_run, None, "the program never names Runnable.run");
}

#[test]
fn dispatch_through_framework_classes_finds_application_overriders() {
    let set = platform();
    let mut p = joined(&set);
    let run = method_ref(&mut p, "Ljava/lang/Runnable;", "run", "()V");
    let thread_run = method_ref(&mut p, "Ljava/lang/Thread;", "run", "()V");
    let object_hash = method_ref(&mut p, OBJ, "hashCode", "()I");
    p.finish().unwrap();
    let task_run = p.symbols.lookup_method_desc("LTask;->run()V").unwrap();
    let my_run = p.symbols.lookup_method_desc("LMyThread;->run()V").unwrap();
    // Nearest first: Task and Thread implement Runnable, MyThread extends Thread.
    assert_eq!(p.overrides_of(run), [task_run, thread_run, my_run]);
    let mut want = vec![run, thread_run, task_run, my_run];
    want.sort_unstable();
    assert_eq!(p.possible_targets(run, InvokeKind::Interface), want);
    let mut want = vec![thread_run, my_run];
    want.sort_unstable();
    assert_eq!(p.possible_targets(thread_run, InvokeKind::Virtual), want);
    // Every concrete class inherits Object.hashCode, which has an id.
    assert_eq!(
        p.possible_targets(object_hash, InvokeKind::Virtual),
        [object_hash]
    );
}

#[test]
fn the_declarations_view_answers_for_framework_classes() {
    let set = platform();
    let mut p = joined(&set);
    let get = method_ref(&mut p, "Ljava/util/List;", "get", "(I)Ljava/lang/Object;");
    let sleep = method_ref(&mut p, "Ljava/lang/Thread;", "sleep", "(J)V");
    let value = method_ref(
        &mut p,
        "Ljava/lang/annotation/Retention;",
        "value",
        "()Ljava/lang/annotation/RetentionPolicy;",
    );
    let fields: Vec<FieldId> = [
        ("Z", "Z"),
        ("B", "B"),
        ("C", "C"),
        ("S", "S"),
        ("J", "J"),
        ("STR", "Ljava/lang/String;"),
        ("TAG", "Ljava/lang/annotation/Retention;"),
    ]
    .iter()
    .map(|&(n, d)| field_ref(&mut p, "Lp/Consts;", n, d))
    .collect();
    let order = field_ref(
        &mut p,
        "Ljava/lang/String;",
        "CASE_INSENSITIVE_ORDER",
        "Ljava/util/Comparator;",
    );
    p.finish().unwrap();
    let t = |d| ty(&p, d);
    let entry = p.class_decl(t("Ljava/util/Map$Entry;")).unwrap();
    assert!(entry.nested);
    assert_eq!(entry.access, AccessFlags(0x609));
    assert_eq!(entry.class_access, AccessFlags(IFACE));
    assert_eq!(entry.enclosing, Enclosing::Class(t("Ljava/util/Map;")));
    assert_eq!(entry.simple_name.as_deref(), Some("Entry"));
    let map = p.class_decl(t("Ljava/util/Map;")).unwrap();
    assert_eq!(&*map.member_classes, [t("Ljava/util/Map$Entry;")]);
    assert_eq!(map.enclosing, Enclosing::None);
    assert_eq!(map.simple_name.as_deref(), Some("Map"));
    let string = p.class_decl(t("Ljava/lang/String;")).unwrap();
    assert!(!string.nested);
    assert_eq!(string.superclass, Some(t(OBJ)));
    assert_eq!(
        &*string.interfaces,
        [
            t("Ljava/io/Serializable;"),
            t("Ljava/lang/Comparable;"),
            t("Ljava/lang/CharSequence;")
        ]
    );
    assert_eq!(
        p.class_decl(t("Ljava/util/List;"))
            .unwrap()
            .signature
            .as_deref(),
        Some("<E:Ljava/lang/Object;>Ljava/lang/Object;Ljava/util/Collection<TE;>;")
    );
    let get = p.method_decl(get).unwrap();
    assert_eq!(get.signature.as_deref(), Some("(I)TE;"));
    assert_eq!(get.access, AccessFlags(0x401));
    let sleep = p.method_decl(sleep).unwrap();
    assert_eq!(&*sleep.throws, [t("Ljava/lang/InterruptedException;")]);
    let params = sleep.parameters.unwrap();
    assert_eq!(params.len(), 1);
    assert_eq!(params[0].name.as_deref(), Some("millis"));
    assert_eq!(params[0].access, AccessFlags(0x10));
    let policy = t("Ljava/lang/annotation/RetentionPolicy;");
    let class_constant = p
        .symbols
        .find_field(policy, p.symbols.lookup_string("CLASS").unwrap(), policy)
        .unwrap();
    assert_eq!(
        p.method_decl(value).unwrap().annotation_default,
        Some(ProgramValue::Enum(class_constant))
    );
    let constants: Vec<Option<ProgramValue>> = fields
        .iter()
        .map(|&f| p.field_decl(f).unwrap().constant)
        .collect();
    let text = p.symbols.lookup_string("platform text").unwrap();
    assert_eq!(
        constants,
        [
            Some(ProgramValue::Boolean(true)),
            Some(ProgramValue::Byte(-1)),
            Some(ProgramValue::Char(65)),
            Some(ProgramValue::Short(-2)),
            Some(ProgramValue::Long(1 << 40)),
            Some(ProgramValue::String(text)),
            None
        ]
    );
    assert_eq!(
        p.field_decl(order).unwrap().signature.as_deref(),
        Some("Ljava/util/Comparator<Ljava/lang/String;>;")
    );
    // Constructors carry ACC_CONSTRUCTOR as in a DEX file.
    let ctor = p.framework_methods(t("Ljava/util/ArrayList;"), "<init>");
    assert_eq!(ctor.len(), 1);
    assert_eq!(ctor[0].decl.access, AccessFlags(0x1_0001));
    let _ = ProgramAnnotation {
        ty: policy,
        elements: Box::default(),
    };
}

#[test]
fn framework_methods_are_overload_sets_that_intern_nothing() {
    let set = platform();
    let mut p = joined(&set);
    let by_object = method_ref(
        &mut p,
        "Ljava/lang/String;",
        "valueOf",
        "(Ljava/lang/Object;)Ljava/lang/String;",
    );
    p.finish().unwrap();
    let string = ty(&p, "Ljava/lang/String;");
    let counts = (
        p.symbols.string_count(),
        p.symbols.proto_count(),
        p.symbols.method_count(),
    );
    let overloads = p.framework_methods(string, "valueOf");
    let descriptors: Vec<&str> = overloads.iter().map(|m| &*m.descriptor).collect();
    assert_eq!(
        descriptors,
        [
            "(I)Ljava/lang/String;",
            "(Ljava/lang/Object;)Ljava/lang/String;",
            "(Z)Ljava/lang/String;"
        ]
    );
    let ids: Vec<Option<MethodId>> = overloads.iter().map(|m| m.id).collect();
    assert_eq!(ids, [None, Some(by_object), None]);
    assert!(overloads.iter().all(|m| m.decl.access == AccessFlags(0x9)));
    assert!(p.framework_methods(string, "nothing").is_empty());
    assert!(p.framework_methods(ty(&p, "LTask;"), "run").is_empty());
    assert_eq!(
        counts,
        (
            p.symbols.string_count(),
            p.symbols.proto_count(),
            p.symbols.method_count()
        )
    );
}

#[test]
fn the_set_must_be_given_before_finish() {
    let set = platform();
    let mut p = app();
    p.finish().unwrap();
    assert_eq!(
        p.set_framework(&set),
        Err(crate::Error::FrameworkAfterFinish)
    );
    assert!(p.framework().is_none());
}

#[test]
fn a_framework_dex_entry_and_a_set_work_together() {
    // Runnable comes from a framework DEX entry, which wins over the set.
    let set = platform();
    let mut p = program(&[
        (
            Role::Framework,
            &[interface("Ljava/lang/Runnable;").methods(&[("run", "()V", PUBLIC | 0x400)])],
        ),
        (
            Role::Primary,
            &[class("LTask;")
                .implements(&["Ljava/lang/Runnable;"])
                .methods(&[("run", "()V", PUBLIC)])],
        ),
    ]);
    p.set_framework(&set).unwrap();
    p.finish().unwrap();
    let runnable = ty(&p, "Ljava/lang/Runnable;");
    assert!(!p.is_framework(runnable) && p.is_defined(runnable));
    let task_run = p.symbols.lookup_method_desc("LTask;->run()V").unwrap();
    let run = p
        .symbols
        .lookup_method_desc("Ljava/lang/Runnable;->run()V")
        .unwrap();
    assert_eq!(p.overridden_by(task_run), [Overridden::Method(run)]);
    assert_eq!(
        p.resolve_method_def(run, InvokeKind::Interface)
            .map(|(c, _)| c),
        p.class_id(runnable)
    );
    // Its superclass, Object, comes from the set.
    assert!(p.is_framework(p.object_type()));
    assert_eq!(p.is_subtype(ty(&p, "LTask;"), runnable), Subtype::Yes);
}

#[test]
fn a_cyclic_or_incomplete_set_keeps_every_walk_finite() {
    // X extends Y extends X; Z extends an absent class; I and J extend each
    // other. A set reader accepts all of it: classes are only descriptors.
    let mut b = ClassSetBuilder::new();
    for record in [
        ClassRecord {
            methods: vec![m("m", "()V", 0x1)],
            ..c("Lc/X;", 0x21, Some("Lc/Y;"), &[])
        },
        c("Lc/Y;", 0x21, Some("Lc/X;"), &["Lc/I;"]),
        c("Lc/Z;", 0x21, Some("Lc/Absent;"), &[]),
        c("Lc/I;", IFACE, Some(OBJ), &["Lc/J;"]),
        c("Lc/J;", IFACE, Some(OBJ), &["Lc/I;"]),
    ] {
        b.add(record).unwrap();
    }
    let set = ClassSet::from_bytes(b.build().unwrap()).unwrap();
    let mut p = program(&[(
        Role::Primary,
        &[
            class("LApp;")
                .extends("Lc/X;")
                .methods(&[("m", "()V", PUBLIC)]),
            class("LApp2;").extends("Lc/Z;"),
        ],
    )]);
    p.set_framework(&set).unwrap();
    let call = method_ref(&mut p, "LApp;", "n", "()V");
    let via_z = method_ref(&mut p, "LApp2;", "n", "()V");
    let field = field_ref(&mut p, "LApp;", "f", "I");
    p.finish().unwrap();
    let t = |d| ty(&p, d);
    let mut chain = p.superclass_chain(t("LApp;"));
    assert_eq!(chain.by_ref().count(), 2);
    assert_eq!(chain.end(), Some(ChainEnd::Cycle));
    assert_eq!(p.is_subtype(t("LApp;"), t("Lc/I;")), Subtype::Yes);
    // Beyond the cycle lies what is unknown.
    assert_eq!(p.is_subtype(t("LApp;"), t("LApp2;")), Subtype::Unknown);
    assert_eq!(p.is_subtype(t("LApp2;"), t("Lc/I;")), Subtype::Unknown);
    assert!(p.lub(t("LApp;"), t("LApp2;")).widened);
    let unknown = Resolution::External {
        kind: ExternalKind::Unknown,
    };
    assert_eq!(p.resolve_method(call, InvokeKind::Virtual), unknown);
    assert_eq!(p.resolve_method(via_z, InvokeKind::Virtual), unknown);
    assert_eq!(p.resolve_field(field), unknown);
    let app_m = p.symbols.lookup_method_desc("LApp;->m()V").unwrap();
    let overridden = p.overridden_by(app_m);
    assert_eq!(overridden.len(), 1);
    assert!(matches!(&overridden[0], Overridden::Framework { name, .. } if &**name == "m"));
    let _ = p.possible_targets(call, InvokeKind::Virtual);
    // Cycles among framework classes are no anomaly of the program's classes.
    assert!(p.anomalies().iter().all(|a| !matches!(
        a,
        crate::Anomaly::CyclicHierarchy { class, .. } if !p.is_defined(p.class_by_id(*class).ty)
    )));
}

/// A set of `Object`, an abstract class `LAbs;` declaring `m()V` whose
/// implementations the set does not list (as `PackageManager`'s are
/// hidden), a final class `LFin;` and an interface `LHidden;` declaring
/// `h()V`, none with a listed implementation.
fn stubs() -> ClassSet {
    let o = Some(OBJ);
    let mut b = ClassSetBuilder::new();
    for record in [
        ClassRecord {
            methods: vec![m("<init>", "()V", 0x1), m("hashCode", "()I", 0x101)],
            ..c(OBJ, 0x21, None, &[])
        },
        ClassRecord {
            methods: vec![m("<init>", "()V", 0x1), m("m", "()V", 0x401)],
            ..c("LAbs;", 0x421, o, &[])
        },
        ClassRecord {
            methods: vec![m("<init>", "()V", 0x1), m("f", "()V", 0x1)],
            ..c("LFin;", 0x31, o, &[])
        },
        ClassRecord {
            methods: vec![m("h", "()V", 0x401)],
            ..c("LHidden;", IFACE, o, &[])
        },
    ] {
        assert!(b.add(record).unwrap());
    }
    ClassSet::from_bytes(b.build().unwrap()).unwrap()
}

#[test]
fn dispatch_on_framework_classes_includes_the_subtypes_the_set_does_not_list() {
    let set = stubs();
    // Without an application class below LAbs: its implementations are
    // hidden, so the reference stands for them.
    let mut p = Program::new();
    p.set_framework(&set).unwrap();
    let abs_m = method_ref(&mut p, "LAbs;", "m", "()V");
    let fin_f = method_ref(&mut p, "LFin;", "f", "()V");
    let hash = method_ref(&mut p, OBJ, "hashCode", "()I");
    p.finish().unwrap();
    assert_eq!(
        p.resolve_method(abs_m, InvokeKind::Virtual),
        Resolution::External {
            kind: ExternalKind::Framework
        }
    );
    assert_eq!(p.possible_targets(abs_m, InvokeKind::Virtual), [abs_m]);
    assert_eq!(p.possible_targets(fin_f, InvokeKind::Virtual), [fin_f]);
    assert_eq!(p.possible_targets(hash, InvokeKind::Virtual), [hash]);
    // With an application class below LAbs, its override and the hidden
    // ones.
    let mut p = program(&[(
        Role::Primary,
        &[class("LImpl;")
            .extends("LAbs;")
            .methods(&[("m", "()V", PUBLIC)])],
    )]);
    p.set_framework(&set).unwrap();
    let abs_m = method_ref(&mut p, "LAbs;", "m", "()V");
    p.finish().unwrap();
    let impl_m = p.symbols.lookup_method_desc("LImpl;->m()V").unwrap();
    let mut want = vec![abs_m, impl_m];
    want.sort_unstable();
    assert_eq!(p.possible_targets(abs_m, InvokeKind::Virtual), want);
    // From the application class down, nothing hidden can receive the call.
    assert_eq!(p.possible_targets(impl_m, InvokeKind::Virtual), [impl_m]);
}

#[test]
fn framework_access_flags_read_as_d8_writes_them() {
    let mut b = ClassSetBuilder::new();
    for record in [
        c(OBJ, 0x21, None, &[]),
        ClassRecord {
            methods: vec![
                m("<init>", "()V", 0x1),
                m("locked", "()V", 0x21),
                m("lockedNative", "()V", 0x121),
                m("plain", "()V", 0x1),
            ],
            ..c("Lp/Sync;", 0x21, Some(OBJ), &[])
        },
        // An interface without ACC_ABSTRACT, as javac writes some
        // package-info classes.
        c("Lp/I;", 0x200, Some(OBJ), &[]),
    ] {
        assert!(b.add(record).unwrap());
    }
    let set = ClassSet::from_bytes(b.build().unwrap()).unwrap();
    let mut p = Program::new();
    p.set_framework(&set).unwrap();
    let locked = method_ref(&mut p, "Lp/Sync;", "locked", "()V");
    let native = method_ref(&mut p, "Lp/Sync;", "lockedNative", "()V");
    let plain = method_ref(&mut p, "Lp/Sync;", "plain", "()V");
    p.finish().unwrap();
    let t = |d| ty(&p, d);
    // The class file's ACC_SUPER is not a DEX flag.
    let sync = p.class_decl(t("Lp/Sync;")).unwrap();
    assert_eq!(
        (sync.access, sync.class_access),
        (AccessFlags(1), AccessFlags(1))
    );
    assert_eq!(p.class_decl(t(OBJ)).unwrap().class_access, AccessFlags(1));
    let iface = p.class_decl(t("Lp/I;")).unwrap();
    assert_eq!(iface.class_access, AccessFlags(0x600));
    // A synchronized method is declared synchronized, as d8 writes it,
    // unless it is native.
    let access = |m| p.method_decl(m).unwrap().access;
    assert_eq!(access(locked), AccessFlags(0x2_0001));
    assert!(access(locked).is_declared_synchronized() && !access(locked).is_synchronized());
    assert_eq!(access(native), AccessFlags(0x121));
    assert_eq!(access(plain), AccessFlags(0x1));
    let overloads = p.framework_methods(t("Lp/Sync;"), "locked");
    assert_eq!(overloads[0].decl.access, AccessFlags(0x2_0001));
    assert_eq!(
        p.resolve_method_decl(locked, InvokeKind::Virtual)
            .unwrap()
            .1
            .access,
        AccessFlags(0x2_0001)
    );
}

#[test]
fn values_shared_by_many_members_are_walked_once_at_the_join() {
    // 2,000 constants and an annotation default that all point at one
    // array of 2,000 strings, which from_bytes accepts because it checks
    // each offset once: four million strings to walk at the join when each
    // member walks it again.
    const N: usize = 2000;
    let items: Vec<SetValue> = (0..N)
        .map(|i| SetValue::String(format!("v{i:04}")))
        .collect();
    let mut b = ClassSetBuilder::new();
    b.add(c(OBJ, 0x21, None, &[])).unwrap();
    b.add(ClassRecord {
        fields: (0..N)
            .map(|i| f(&format!("F{i:04}"), "I", Some(SetValue::Int(0))))
            .collect(),
        methods: vec![MethodRecord {
            annotation_default: Some(SetValue::Array(items)),
            ..m("value", "()[Ljava/lang/String;", 0x401)
        }],
        ..c("Lp/A;", 0x2601, Some(OBJ), &[])
    })
    .unwrap();
    let mut bytes = b.build().unwrap();
    let set = ClassSet::from_bytes(bytes.clone()).unwrap();
    let a = set.find("Lp/A;").unwrap();
    let shared = a.methods().next().unwrap().default_offset();
    // The field records follow the header, the string table and the class
    // records; a field's constant is its fifth word.
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let fields_at = 48 + 4 * (word(12) + 1) + word(16) + 52 * word(20);
    for fld in a.fields() {
        let at = fields_at + 20 * fld.index() + 16;
        bytes[at..at + 4].copy_from_slice(&shared.to_le_bytes());
    }
    let set = ClassSet::from_bytes(bytes).unwrap();
    let mut p = Program::new();
    p.set_framework(&set).unwrap();
    p.finish().unwrap();
    assert_eq!(p.fw.values, 1);
    // Every string of the array is interned, and every constant reads it.
    assert!(p.symbols.lookup_string("v1999").is_some());
    let constant = set
        .find("Lp/A;")
        .unwrap()
        .fields()
        .next()
        .unwrap()
        .constant();
    assert!(matches!(constant, Some(SetValue::Array(v)) if v.len() == N));
}

#[test]
fn interface_methods_do_not_override_object_methods() {
    // The application interface Z redeclares Object's equals and hashCode
    // (as Comparator does), and C implements Z: Object.equals is overridden
    // by C only, and Z.equals by C, whatever declares Object.
    let set = platform();
    let app: &[Class] = &[
        interface("LZ;").methods(&[
            ("equals", "(Ljava/lang/Object;)Z", PUBLIC | 0x400),
            ("hashCode", "()I", PUBLIC | 0x400),
        ]),
        class("LC;").implements(&["LZ;"]).methods(&[
            ("equals", "(Ljava/lang/Object;)Z", PUBLIC),
            ("hashCode", "()I", PUBLIC),
        ]),
    ];
    let object = class(OBJ).root().methods(&[
        ("equals", "(Ljava/lang/Object;)Z", PUBLIC),
        ("hashCode", "()I", PUBLIC),
    ]);
    // Object from the set, then Object defined in the application.
    let mut joined = program(&[(Role::Primary, app)]);
    joined.set_framework(&set).unwrap();
    let mut defined = program(&[(Role::Primary, app), (Role::Framework, &[object])]);
    for p in [&mut joined, &mut defined] {
        let object_equals = method_ref(p, OBJ, "equals", "(Ljava/lang/Object;)Z");
        let object_hash = method_ref(p, OBJ, "hashCode", "()I");
        p.finish().unwrap();
        let get = |d: &str| p.symbols.lookup_method_desc(d).unwrap();
        let (z_equals, c_equals) = (
            get("LZ;->equals(Ljava/lang/Object;)Z"),
            get("LC;->equals(Ljava/lang/Object;)Z"),
        );
        assert_eq!(p.overrides_of(object_equals), [c_equals]);
        assert_eq!(p.overrides_of(z_equals), [c_equals]);
        assert_eq!(
            p.overridden_by(c_equals),
            [
                Overridden::Method(object_equals),
                Overridden::Method(z_equals)
            ]
        );
        assert!(p.overridden_by(z_equals).is_empty());
        // The two relations are inverse on every declared method.
        let declared: Vec<MethodId> = p
            .classes()
            .flat_map(|d| d.methods.iter().map(|m| m.id))
            .chain([object_equals, object_hash])
            .collect();
        for &a in &declared {
            for &b in &declared {
                let down = p.overrides_of(a).contains(&b);
                let up = p.overridden_by(b).contains(&Overridden::Method(a));
                assert_eq!(down, up, "{a:?} {b:?}");
            }
        }
    }
}
