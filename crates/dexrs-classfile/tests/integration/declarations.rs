//! What the reader reads from the committed class files under `tests/data`
//! (built by `tests/data/build.sh` from `tests/data/src` with javac
//! `--release 17 -g -parameters`), checked value by value. These run
//! without a JDK.

// Tests assert on files they read themselves; unwrap and panic are the intended failure mode.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use dexrs_classfile::{
    CfAnnotation, CfConstTag, CfElementValue, CfField, CfMethod, ClassFile, CpEntry, CpTag, CpUtf8,
    CpValue, Error, JvmAccess, Mutf8Defect, same_annotations,
};

fn read(name: &str) -> Vec<u8> {
    common::data_classes()
        .into_iter()
        .find(|e| e.name.ends_with(name))
        .unwrap_or_else(|| panic!("no committed class {name}"))
        .bytes
}

fn s(u: CpUtf8<'_>) -> String {
    u.to_str().unwrap().into_owned()
}

fn method<'c, 'a>(cf: &'c ClassFile<'a>, name: &str) -> &'c CfMethod<'a> {
    cf.methods()
        .iter()
        .find(|m| m.name.as_bytes() == name.as_bytes())
        .unwrap_or_else(|| panic!("no method {name}"))
}

/// An annotation as `Type(name=value, ...)` text, for compact assertions.
fn show(a: &CfAnnotation<'_>) -> String {
    let pairs: Vec<String> = a
        .elements
        .iter()
        .map(|p| format!("{}={}", s(p.name), show_value(&p.value)))
        .collect();
    format!("{}({})", s(a.type_descriptor), pairs.join(", "))
}

fn show_value(v: &CfElementValue<'_>) -> String {
    match v {
        CfElementValue::Const { tag, value, .. } => match value {
            CpValue::Integer(i) => format!("{tag}{i}"),
            CpValue::Long(l) => format!("{tag}{l}"),
            CpValue::Float(f) => format!("{tag}{f}"),
            CpValue::Double(d) => format!("{tag}{d}"),
            CpValue::String(u) => format!("{tag}{:?}", s(*u)),
            _ => "?".into(),
        },
        CfElementValue::Enum {
            type_descriptor,
            const_name,
        } => format!("{}.{}", s(*type_descriptor), s(*const_name)),
        CfElementValue::Class { return_descriptor } => format!("{}.class", s(*return_descriptor)),
        CfElementValue::Annotation(a) => format!("@{}", show(a)),
        CfElementValue::Array(vs) => {
            let inner: Vec<String> = vs.iter().map(show_value).collect();
            format!("[{}]", inner.join(", "))
        }
        _ => "?".into(),
    }
}

#[test]
fn every_committed_class_parses() {
    let classes = common::data_classes();
    assert_eq!(classes.len(), 21);
    for c in &classes {
        let cf = ClassFile::parse(&c.bytes).unwrap_or_else(|e| panic!("{}: {e}", c.name));
        assert_eq!(cf.major_version(), 61, "{}", c.name);
        for (_, e) in cf.pool().entries() {
            if let CpEntry::Utf8(u) = e {
                u.validate().unwrap();
            }
        }
    }
}

#[test]
fn features_class_header_and_constants() {
    let bytes = read("plain/demo/Features.class");
    let cf = ClassFile::parse(&bytes).unwrap();
    assert_eq!(cf.access(), JvmAccess::PUBLIC | JvmAccess::SUPER);
    assert_eq!(s(cf.name()), "demo/Features");
    assert_eq!(s(cf.super_class().unwrap().name), "java/lang/Object");
    let interfaces: Vec<_> = cf.interfaces().iter().map(|c| s(c.name)).collect();
    assert_eq!(interfaces, ["java/lang/Comparable", "java/io/Serializable"]);
    assert_eq!(
        s(cf.signature().unwrap()),
        "<T::Ljava/lang/Comparable<-TT;>;>Ljava/lang/Object;Ljava/lang/Comparable<Ldemo/Features<TT;>;>;Ljava/io/Serializable;"
    );
    let constant = |name: &str| {
        cf.fields()
            .iter()
            .find(|f| f.name.as_bytes() == name.as_bytes())
            .and_then(|f| f.constant_value)
            .map_or_else(|| panic!("no constant {name}"), |c| c.value)
    };
    assert_eq!(constant("INT"), CpValue::Integer(42));
    assert_eq!(constant("LONG"), CpValue::Long(i64::MIN));
    assert_eq!(constant("FLOAT"), CpValue::Float(f32::from_bits(1)));
    assert_eq!(constant("NAN"), CpValue::Float(f32::NAN));
    assert_eq!(constant("DOUBLE"), CpValue::Double(-0.0));
    assert_ne!(constant("DOUBLE"), CpValue::Double(0.0));
    assert_eq!(constant("INF"), CpValue::Double(f64::NEG_INFINITY));
    assert_eq!(constant("SMALL"), CpValue::Double(f64::from_bits(1)));
    assert_eq!(constant("CHAR"), CpValue::Integer(i32::from(b'c')));
    assert_eq!(constant("BOOL"), CpValue::Integer(1));
    assert_eq!(constant("BYTE"), CpValue::Integer(-3));
    assert_eq!(constant("SHORT"), CpValue::Integer(300));
    let CpValue::String(text) = constant("STRING") else {
        panic!("STRING is not a string constant");
    };
    // A lone surrogate: a legal UTF-16 unit, but not a Rust string.
    let units: Vec<u16> = text.utf16().collect::<Result<_, _>>().unwrap();
    assert!(units.contains(&0xD800));
    assert!(units.windows(2).any(|w| w == [0xD83D, 0xDE00]));
    assert!(matches!(
        text.to_str(),
        Err(Error::BadMutf8 {
            defect: Mutf8Defect::LoneSurrogate,
            ..
        })
    ));
    let lossy = text.to_string_lossy();
    assert!(lossy.starts_with("tab\tquote\"apos'back\\nul\u{0}e\u{e9} emoji\u{1F600} lone"));
    assert!(lossy.contains("lone\u{FFFD} del\u{7f}"));
    assert!(cf.fields().iter().all(|f| f.name.to_str().is_ok()));
}

#[test]
fn features_members() {
    let bytes = read("plain/demo/Features.class");
    let cf = ClassFile::parse(&bytes).unwrap();
    let list = cf
        .fields()
        .iter()
        .find(|f| f.name.as_bytes() == b"list")
        .unwrap();
    assert_eq!(s(list.descriptor), "Ljava/util/List;");
    assert_eq!(s(list.signature.unwrap()), "Ljava/util/List<+TT;>;");
    assert_eq!(
        show(&list.visible_annotations.as_ref().unwrap()[0]),
        "Ldemo/Visible;()"
    );
    let tv = cf
        .fields()
        .iter()
        .find(|f| f.name.as_bytes() == b"tv")
        .unwrap();
    assert_eq!(
        tv.access,
        JvmAccess::PRIVATE | JvmAccess::VOLATILE | JvmAccess::TRANSIENT
    );

    let generic = method(&cf, "generic");
    assert_eq!(generic.access, JvmAccess::PUBLIC | JvmAccess::VARARGS);
    assert_eq!(s(generic.descriptor), "(I[Ljava/lang/String;)V");
    assert_eq!(
        s(generic.signature.unwrap()),
        "<E:Ljava/lang/Exception;>(I[Ljava/lang/String;)V^TE;^Ljava/io/IOException;"
    );
    let exceptions: Vec<_> = generic
        .exceptions
        .as_ref()
        .unwrap()
        .iter()
        .map(|c| s(c.name))
        .collect();
    assert_eq!(exceptions, ["java/lang/Exception", "java/io/IOException"]);
    let params = generic.parameters.as_ref().unwrap();
    assert_eq!(params.len(), 2);
    assert_eq!(
        (s(params[0].name.unwrap()), params[0].access),
        ("a".into(), JvmAccess::FINAL)
    );
    assert_eq!(
        (s(params[1].name.unwrap()), params[1].access),
        ("rest".into(), JvmAccess(0))
    );
    let visible = generic.visible_parameter_annotations.as_ref().unwrap();
    assert_eq!(visible.len(), 2);
    assert_eq!(show(&visible[0][0]), "Ldemo/Visible;()");
    assert!(visible[1].is_empty());
    let invisible = generic.invisible_parameter_annotations.as_ref().unwrap();
    assert_eq!(show(&invisible[0][0]), "Ldemo/Hidden;(value=s\"p\")");
    assert!(generic.attribute("Code").is_some());

    let nat = method(&cf, "nat");
    assert_eq!(nat.access, JvmAccess::SYNCHRONIZED | JvmAccess::NATIVE);
    assert!(nat.attribute("Code").is_none());
    assert_eq!(
        show(&nat.visible_annotations.as_ref().unwrap()[0]),
        "Ljava/lang/Deprecated;()"
    );
    assert!(nat.attribute("Deprecated").is_some());

    let strict = method(&cf, "strict");
    // javac --release 17 no longer writes ACC_STRICT.
    assert!(!strict.access.contains(JvmAccess::STRICT));
    let bridge = cf
        .methods()
        .iter()
        .find(|m| m.name.as_bytes() == b"compareTo" && m.access.contains(JvmAccess::BRIDGE))
        .unwrap();
    assert!(bridge.access.contains(JvmAccess::SYNTHETIC));
    assert_eq!(
        bridge.parameters.as_ref().unwrap()[0].access,
        JvmAccess::SYNTHETIC
    );
    assert!(
        cf.methods()
            .iter()
            .any(|m| m.name.as_bytes() == b"<clinit>")
    );
}

#[test]
fn features_class_attributes() {
    let bytes = read("plain/demo/Features.class");
    let cf = ClassFile::parse(&bytes).unwrap();
    let visible: Vec<_> = cf.visible_annotations().unwrap().iter().map(show).collect();
    assert_eq!(
        visible,
        [
            "Ldemo/Visible;(i=I7, s=[s\"q\"], nested=@Ldemo/Hidden;(value=s\"w\"), cls=[I.class, e=Ljava/lang/annotation/ElementType;.TYPE)"
        ]
    );
    let invisible: Vec<_> = cf
        .invisible_annotations()
        .unwrap()
        .iter()
        .map(show)
        .collect();
    assert_eq!(invisible, ["Ldemo/Hidden;(value=s\"class\")"]);

    assert!(cf.own_inner_class().is_none(), "a top-level class");
    let members: Vec<_> = cf
        .member_classes()
        .map(|e| (s(e.inner_name.unwrap()), e.access.bits()))
        .collect();
    assert_eq!(
        members,
        [
            // Not final: a constant with a body makes the enum sealed.
            ("Kind".to_owned(), 0x4008),
            ("Defaults".to_owned(), 0x0608),
            ("Nested".to_owned(), 0x0008),
            ("Inner".to_owned(), 0x0000),
        ]
    );
    let inner = cf.inner_classes().unwrap();
    assert_eq!(inner.len(), 9);
    let anon = inner
        .iter()
        .find(|e| e.inner_class.name.as_bytes() == b"demo/Features$1")
        .unwrap();
    assert!(anon.outer_class.is_none() && anon.inner_name.is_none());
    let nest: Vec<_> = cf
        .nest_members()
        .unwrap()
        .iter()
        .map(|c| s(c.name))
        .collect();
    assert_eq!(nest.len(), 8);
    assert!(nest.contains(&"demo/Features$Inner$Deeper".to_owned()));
    assert!(cf.nest_host().is_none() && cf.record().is_none() && cf.enclosing_method().is_none());
    assert!(cf.attribute("BootstrapMethods").is_some());
    let tags: std::collections::HashSet<CpTag> =
        cf.pool().entries().map(|(_, e)| e.tag()).collect();
    for tag in [
        CpTag::MethodHandle,
        CpTag::MethodType,
        CpTag::InvokeDynamic,
        CpTag::Long,
        CpTag::Double,
        CpTag::Float,
        CpTag::Integer,
        CpTag::String,
        CpTag::Fieldref,
        CpTag::Methodref,
    ] {
        assert!(tags.contains(&tag), "no {tag} entry");
    }
}

#[test]
fn local_and_anonymous_classes() {
    let bytes = read("plain/demo/Features$1.class");
    let cf = ClassFile::parse(&bytes).unwrap();
    let em = cf.enclosing_method().unwrap();
    assert_eq!(s(em.class.name), "demo/Features");
    assert!(em.method.is_none(), "declared in a field initializer");
    assert_eq!(s(cf.nest_host().unwrap().name), "demo/Features");
    let own = cf.own_inner_class().unwrap();
    assert!(own.inner_name.is_none() && own.outer_class.is_none());

    let bytes = read("plain/demo/Features$1Local.class");
    let cf = ClassFile::parse(&bytes).unwrap();
    let em = cf.enclosing_method().unwrap();
    let m = em.method.unwrap();
    assert_eq!(
        (s(m.name), s(m.descriptor)),
        ("local".into(), "()Ljava/lang/Object;".into())
    );
    assert_eq!(
        s(cf.own_inner_class().unwrap().inner_name.unwrap()),
        "Local"
    );
    let init = method(&cf, "<init>");
    let p = &init.parameters.as_ref().unwrap()[0];
    assert_eq!(s(p.name.unwrap()), "this$0");
    assert_eq!(p.access, JvmAccess::FINAL | JvmAccess::MANDATED);
}

#[test]
fn records_sealed_types_and_enums() {
    let bytes = read("plain/demo/Circle.class");
    let cf = ClassFile::parse(&bytes).unwrap();
    assert_eq!(s(cf.super_class().unwrap().name), "java/lang/Record");
    let components = cf.record().unwrap();
    let names: Vec<_> = components
        .iter()
        .map(|c| (s(c.name), s(c.descriptor), c.signature.map(s)))
        .collect();
    assert_eq!(
        names,
        [
            ("r".to_owned(), "D".to_owned(), None),
            (
                "names".to_owned(),
                "Ljava/util/List;".to_owned(),
                Some("Ljava/util/List<Ljava/lang/String;>;".to_owned())
            ),
        ]
    );
    // The compact constructor's parameters are mandated.
    let init = method(&cf, "<init>");
    assert!(
        init.parameters
            .as_ref()
            .unwrap()
            .iter()
            .all(|p| p.access == JvmAccess::MANDATED)
    );

    let bytes = read("plain/demo/Shape.class");
    let cf = ClassFile::parse(&bytes).unwrap();
    assert!(
        cf.access()
            .contains(JvmAccess::INTERFACE | JvmAccess::ABSTRACT)
    );
    let permitted: Vec<_> = cf
        .permitted_subclasses()
        .unwrap()
        .iter()
        .map(|c| s(c.name))
        .collect();
    assert_eq!(permitted, ["demo/Circle", "demo/Square"]);

    let bytes = read("plain/demo/Features$Kind.class");
    let cf = ClassFile::parse(&bytes).unwrap();
    assert!(cf.access().contains(JvmAccess::ENUM));
    assert_eq!(cf.permitted_subclasses().unwrap().len(), 1);
    let ctors: Vec<_> = cf
        .methods()
        .iter()
        .filter(|m| m.name.as_bytes() == b"<init>")
        .map(|m| {
            m.parameters
                .as_ref()
                .unwrap()
                .iter()
                .map(|p| (s(p.name.unwrap()), p.access.bits()))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(ctors.contains(&vec![
        ("$enum$name".to_owned(), 0x1000),
        ("$enum$ordinal".to_owned(), 0x1000),
    ]));
}

#[test]
fn annotation_defaults_of_every_kind() {
    let bytes = read("plain/demo/Visible.class");
    let cf = ClassFile::parse(&bytes).unwrap();
    assert!(
        cf.access()
            .contains(JvmAccess::ANNOTATION | JvmAccess::INTERFACE)
    );
    let default = |name: &str| show_value(method(&cf, name).annotation_default.as_ref().unwrap());
    assert_eq!(default("i"), "I3");
    assert_eq!(default("s"), "[s\"a\", s\"b\"]");
    assert_eq!(default("e"), "Ljava/lang/annotation/ElementType;.FIELD");
    assert_eq!(default("cls"), "V.class");
    assert_eq!(default("arr"), "[]");
    assert_eq!(default("nested"), "@Ldemo/Hidden;(value=s\"d\")");
    assert_eq!(default("b"), "B1");
    assert_eq!(default("c"), "C10");
    assert_eq!(default("sh"), "S-2");
    assert_eq!(default("l"), "J5");
    assert_eq!(default("f"), "FNaN");
    assert_eq!(default("d"), "D1.5");
    assert_eq!(default("z"), "Z1");
    let tags: Vec<CfConstTag> = cf
        .methods()
        .iter()
        .filter_map(|m| match m.annotation_default.as_ref()? {
            CfElementValue::Const { tag, .. } => Some(*tag),
            _ => None,
        })
        .collect();
    assert_eq!(tags.len(), 8);
    let retention = &cf.visible_annotations().unwrap()[0];
    assert_eq!(
        show(retention),
        "Ljava/lang/annotation/Retention;(value=Ljava/lang/annotation/RetentionPolicy;.RUNTIME)"
    );
    // The NaN default compares equal to itself, by bits.
    let f = method(&cf, "f").annotation_default.clone().unwrap();
    assert_eq!(f, f.clone());
}

#[test]
fn module_and_package_descriptors() {
    let bytes = read("module/module-info.class");
    let cf = ClassFile::parse(&bytes).unwrap();
    assert_eq!(cf.access(), JvmAccess::MODULE);
    assert!(cf.super_class().is_none());
    assert_eq!(s(cf.name()), "module-info");
    let pool = cf.pool();
    let modules: Vec<_> = pool
        .entries()
        .filter_map(|(_, e)| match e {
            CpEntry::Module { name } => pool.utf8(name).map(s),
            _ => None,
        })
        .collect();
    assert_eq!(modules, ["demo.mod", "java.base"]);
    let packages: Vec<_> = pool
        .entries()
        .filter_map(|(_, e)| match e {
            CpEntry::Package { name } => pool.utf8(name).map(s),
            _ => None,
        })
        .collect();
    assert_eq!(packages, ["demo/api"]);
    assert!(cf.attribute("Module").is_some());

    let bytes = read("plain/demo/package-info.class");
    let cf = ClassFile::parse(&bytes).unwrap();
    assert_eq!(
        cf.access(),
        JvmAccess::INTERFACE | JvmAccess::ABSTRACT | JvmAccess::SYNTHETIC
    );
    assert_eq!(
        show(&cf.invisible_annotations().unwrap()[0]),
        "Ldemo/Hidden;(value=s\"package\")"
    );
}

#[test]
fn equal_declarations_compare_equal_across_files() {
    // Square and Shape are compiled into different pools but name the same
    // interface; the references compare by name.
    let square = read("plain/demo/Square.class");
    let circle = read("plain/demo/Circle.class");
    let (a, b) = (
        ClassFile::parse(&square).unwrap(),
        ClassFile::parse(&circle).unwrap(),
    );
    assert_eq!(a.interfaces()[0], b.interfaces()[0]);
    assert_ne!(a.interfaces()[0].index, b.interfaces()[0].index);
}

/// A copy of the field called `name`.
fn field<'a>(cf: &ClassFile<'a>, name: &str) -> CfField<'a> {
    cf.fields()
        .iter()
        .find(|f| f.name.as_bytes() == name.as_bytes())
        .cloned()
        .unwrap_or_else(|| panic!("no field {name}"))
}

/// The members of `a` and `b` that share a name and descriptor, with the
/// names of the members only one of them declares.
fn pair_up<'m, T>(
    a: &'m [T],
    b: &'m [T],
    key: impl Fn(&T) -> String,
) -> (Vec<(&'m T, &'m T)>, Vec<String>) {
    let mut pairs = Vec::new();
    let mut unmatched = Vec::new();
    for x in a {
        match b.iter().find(|y| key(y) == key(x)) {
            Some(y) => pairs.push((x, y)),
            None => unmatched.push(key(x)),
        }
    }
    unmatched.extend(
        b.iter()
            .filter(|y| !a.iter().any(|x| key(x) == key(y)))
            .map(&key),
    );
    unmatched.sort();
    (pairs, unmatched)
}

#[test]
fn two_builds_of_one_declaration_compare_equal() {
    // equality/one and equality/two declare the same members, but two puts
    // an extra field and method first and writes every annotation list and
    // every element list in another order, as d8 reorders them, so every
    // pool index and every position differs.
    for class in ["demo/Eq.class", "demo/EqRecord.class"] {
        let one = read(&format!("equality/one/{class}"));
        let two = read(&format!("equality/two/{class}"));
        let (a, b) = (
            ClassFile::parse(&one).unwrap(),
            ClassFile::parse(&two).unwrap(),
        );
        assert_eq!(a.this_class(), b.this_class());
        assert_eq!(a.signature(), b.signature());
        assert!(same_annotations(
            a.visible_annotations().unwrap_or_default(),
            b.visible_annotations().unwrap_or_default()
        ));

        let field_key =
            |f: &dexrs_classfile::CfField<'_>| format!("{}:{}", s(f.name), s(f.descriptor));
        let (fields, only) = pair_up(a.fields(), b.fields(), field_key);
        assert_eq!(only, ["PAD:Ljava/lang/String;"], "{class}");
        for (x, y) in fields {
            assert_eq!(x, y, "{class} field {}", s(x.name));
            assert_ne!(x.offset, y.offset);
        }
        let method_key = |m: &CfMethod<'_>| format!("{}{}", s(m.name), s(m.descriptor));
        let (methods, only) = pair_up(a.methods(), b.methods(), method_key);
        assert_eq!(only, ["pad()I"], "{class}");
        for (x, y) in methods {
            assert_eq!(x, y, "{class} method {}", s(x.name));
        }
        let (components, only) = pair_up(
            a.record().unwrap_or_default(),
            b.record().unwrap_or_default(),
            |c| s(c.name),
        );
        assert!(only.is_empty());
        for (x, y) in components {
            assert_eq!(x, y, "{class} component {}", s(x.name));
        }
    }

    // What the two builds differ in, which equality looks through.
    let one = read("equality/one/demo/Eq.class");
    let two = read("equality/two/demo/Eq.class");
    let (a, b) = (
        ClassFile::parse(&one).unwrap(),
        ClassFile::parse(&two).unwrap(),
    );
    let (fa, fb) = (field(&a, "F"), field(&b, "F"));
    assert_ne!(fa.name.index(), fb.name.index());
    assert_ne!(
        fa.attributes, fb.attributes,
        "ConstantValue names another entry"
    );
    assert_eq!(fa.constant_value.unwrap().value, CpValue::Long(42));
    let (xa, xb) = (field(&a, "x"), field(&b, "x"));
    let (la, lb) = (
        xa.visible_annotations.as_deref().unwrap(),
        xb.visible_annotations.as_deref().unwrap(),
    );
    assert_eq!(
        la.iter().map(show).collect::<Vec<_>>(),
        [
            "Ljava/lang/Deprecated;()",
            "Ldemo/Visible;(cls=Ljava/lang/String;.class, i=I2)"
        ]
    );
    assert_eq!(
        lb.iter().map(show).collect::<Vec<_>>(),
        [
            "Ldemo/Visible;(i=I2, cls=Ljava/lang/String;.class)",
            "Ljava/lang/Deprecated;()"
        ]
    );
    // The lists differ position by position; the annotations match by type
    // and their elements by name.
    assert_ne!(la, lb);
    assert_eq!(la[1], lb[0]);
    assert!(same_annotations(la, lb));
    assert_ne!(a.visible_annotations(), b.visible_annotations());
    let (ma, mb) = (method(&a, "m"), method(&b, "m"));
    assert_ne!(ma.offset, mb.offset);
    assert_ne!(ma.attributes, mb.attributes);
    assert_eq!(ma.exceptions.as_ref().unwrap().len(), 2);
    assert_eq!(ma.signature.map(s), mb.signature.map(s));

    // A difference in what is declared is still a difference.
    let mut other = xa.clone();
    other.access = JvmAccess::PRIVATE;
    assert_ne!(other, xb);
    let mut other = ma.clone();
    other.exceptions.as_mut().unwrap().reverse();
    assert_ne!(&other, mb, "exceptions compare in declaration order");
    let mut other = xa.clone();
    other.visible_annotations.as_mut().unwrap().pop();
    assert_ne!(other, xb);
    let mut other = xa;
    other.invisible_annotations = Some(Vec::new());
    assert_ne!(other, xb, "an empty table differs from none");
}
