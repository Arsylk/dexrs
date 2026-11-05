//! Hand-built class files for every structure the crate reads, every
//! truncation of them, and hostile sizes.

// Byte-level builders read best with short names for the pool indices they
// thread through.
#![allow(clippy::many_single_char_names)]

use crate::testutil::{
    ClassBuilder, Pool, annotation, annotations, attr, ev, ev_annotation, ev_array, ev_enum,
    member, named_attr, u16s,
};
use crate::{
    CfAnnotation, CfConstTag, CfElementPair, CfElementValue, ClassFile, ClassOffset, CpEntry,
    CpHandleKind, CpIndex, CpTag, CpUtf8, CpValue, Error, JvmAccess, MAX_ELEMENT_DEPTH,
    same_annotations,
};

/// The indices of the interesting entries of [`full_class`].
#[derive(Debug, Default)]
struct Full {
    int: u16,
    float: u16,
    long: u16,
    double: u16,
    string: u16,
    field_ref: u16,
    method_ref: u16,
    iface_method_ref: u16,
    handles: Vec<u16>,
    method_type: u16,
    dynamic: u16,
    indy: u16,
    module: u16,
    package: u16,
    runnable: u16,
}

/// A class that uses every constant pool tag and every attribute this
/// crate decodes, at every location.
fn full_class() -> (Vec<u8>, Full) {
    let mut b = ClassBuilder::new("p/Full");
    let mut x = Full::default();
    let p = &mut b.pool;
    x.int = p.int(-7);
    x.float = p.float(f32::NAN);
    x.long = p.long(i64::MIN);
    x.double = p.double(-0.0);
    x.string = p.string("h\u{0}i\u{1F600}");
    x.field_ref = p.member_ref(9, "p/Full", "f", "I");
    x.method_ref = p.member_ref(10, "p/Full", "m", "()V");
    x.iface_method_ref = p.member_ref(11, "java/lang/Runnable", "run", "()V");
    for kind in 1..=9u8 {
        let target = match kind {
            1..=4 => x.field_ref,
            9 => x.iface_method_ref,
            _ => x.method_ref,
        };
        x.handles.push(p.method_handle(kind, target));
    }
    // REF_invokeStatic of an interface method is allowed too.
    x.handles.push(p.method_handle(6, x.iface_method_ref));
    x.method_type = p.method_type("(I)J");
    x.dynamic = p.dynamic(17, 0, "CONST", "I");
    x.indy = p.dynamic(18, 1, "run", "()Ljava/lang/Runnable;");
    x.module = p.module("java.base");
    x.package = p.package("java/lang");
    x.runnable = p.class("java/lang/Runnable");
    b.interfaces.push(x.runnable);

    // Annotation pieces.
    let ann_ty = p.utf8("Lp/A;");
    let inv_ty = p.utf8("Lp/I;");
    let n_value = p.utf8("value");
    let n_arr = p.utf8("arr");
    let n_e = p.utf8("e");
    let n_c = p.utf8("c");
    let n_nested = p.utf8("nested");
    let s_lit = p.utf8("lit");
    let enum_ty = p.utf8("Ljava/lang/annotation/ElementType;");
    let enum_c = p.utf8("FIELD");
    let class_lit = p.utf8("Ljava/util/List;");
    let void_lit = p.utf8("V");
    let ints = [p.int(1), p.int(65), p.int(2), p.int(-3), p.int(1)];
    let all_consts = ev_array(&[
        ev(b'B', ints[0]),
        ev(b'C', ints[1]),
        ev(b'D', x.double),
        ev(b'F', x.float),
        ev(b'I', ints[2]),
        ev(b'J', x.long),
        ev(b'S', ints[3]),
        ev(b'Z', ints[4]),
        ev(b's', s_lit),
    ]);
    let nested = annotation(inv_ty, &[(n_value, ev(b's', s_lit))]);
    let visible = annotation(
        ann_ty,
        &[
            (n_value, all_consts),
            (n_e, ev_enum(enum_ty, enum_c)),
            (n_c, ev_array(&[ev(b'c', class_lit), ev(b'c', void_lit)])),
            (n_nested, ev_annotation(&nested)),
            (n_arr, ev_array(&[])),
        ],
    );
    let invisible = annotation(inv_ty, &[]);

    // Fields: one per ConstantValue kind; the first also has a signature
    // and both annotation kinds.
    let rva = p.utf8("RuntimeVisibleAnnotations");
    let ria = p.utf8("RuntimeInvisibleAnnotations");
    let cv = p.utf8("ConstantValue");
    let sig = p.utf8("Signature");
    let field_sig = p.utf8("Ljava/util/List<TT;>;");
    let synthetic = p.utf8("Synthetic");
    for (i, (desc, value)) in [
        ("I", x.int),
        ("F", x.float),
        ("J", x.long),
        ("D", x.double),
        ("Ljava/lang/String;", x.string),
    ]
    .into_iter()
    .enumerate()
    {
        let name = p.utf8(&format!("f{i}"));
        let desc = p.utf8(desc);
        let mut attrs = vec![attr(cv, &u16s(&[value]))];
        if i == 0 {
            attrs.push(attr(sig, &u16s(&[field_sig])));
            attrs.push(attr(rva, &annotations(std::slice::from_ref(&visible))));
            attrs.push(attr(ria, &annotations(std::slice::from_ref(&invisible))));
            attrs.push(attr(synthetic, &[]));
        }
        b.fields.push(member(0x0019, name, desc, &attrs));
    }

    // Methods: one with everything, one abstract annotation element with a
    // default, one with a Code attribute that is skipped.
    let m_name = p.utf8("m");
    let m_desc = p.utf8("(ILjava/lang/String;)V");
    let m_sig = p.utf8("<E:Ljava/lang/Exception;>(ILjava/lang/String;)V^TE;");
    let exceptions = p.utf8("Exceptions");
    let io = p.class("java/io/IOException");
    let params = p.utf8("MethodParameters");
    let pa = p.utf8("a");
    let rvpa = p.utf8("RuntimeVisibleParameterAnnotations");
    let ripa = p.utf8("RuntimeInvisibleParameterAnnotations");
    let mut mp = vec![2u8];
    mp.extend_from_slice(&u16s(&[pa, 0x0010, 0, 0x1000]));
    let mut pv = vec![2u8];
    pv.extend_from_slice(&annotations(std::slice::from_ref(&visible)));
    pv.extend_from_slice(&annotations(&[]));
    let mut pi = vec![1u8];
    pi.extend_from_slice(&annotations(&[invisible.clone(), invisible.clone()]));
    b.methods.push(member(
        0x0081,
        m_name,
        m_desc,
        &[
            attr(sig, &u16s(&[m_sig])),
            attr(exceptions, &u16s(&[2, io, x.runnable])),
            attr(params, &mp),
            attr(rva, &annotations(std::slice::from_ref(&visible))),
            attr(ria, &annotations(std::slice::from_ref(&invisible))),
            attr(rvpa, &pv),
            attr(ripa, &pi),
        ],
    ));
    let d_name = p.utf8("d");
    let d_desc = p.utf8("()[I");
    let ad = p.utf8("AnnotationDefault");
    b.methods.push(member(
        0x0401,
        d_name,
        d_desc,
        &[attr(ad, &ev_array(&[ev(b'I', x.int), ev(b'I', x.int)]))],
    ));
    let init = p.utf8("<init>");
    let v_desc = p.utf8("()V");
    let code = p.utf8("Code");
    b.methods.push(member(
        0x0001,
        init,
        v_desc,
        &[attr(code, &[0, 1, 0, 1, 0, 0, 0, 1, 0xB1, 0, 0, 0, 0])],
    ));

    // Class attributes.
    let class_sig = p.utf8("<T:Ljava/lang/Object;>Ljava/lang/Object;Ljava/lang/Runnable;");
    let inner = p.class("p/Full$In");
    let outer = p.class("p/Full");
    let in_name = p.utf8("In");
    let anon = p.class("p/Full$1");
    let ic = p.utf8("InnerClasses");
    let em = p.utf8("EnclosingMethod");
    let em_nt = p.name_and_type("m", "()V");
    let nh = p.utf8("NestHost");
    let host = p.class("p/Host");
    let nm = p.utf8("NestMembers");
    let ps = p.utf8("PermittedSubclasses");
    let rec = p.utf8("Record");
    let rc_name = p.utf8("x");
    let rc_desc = p.utf8("Ljava/util/List;");
    let rc_sig = p.utf8("Ljava/util/List<Ljava/lang/String;>;");
    let source = p.utf8("SourceFile");
    let source_name = p.utf8("Full.java");
    b.attributes.push(attr(sig, &u16s(&[class_sig])));
    b.attributes.push(attr(
        ic,
        &u16s(&[2, inner, outer, in_name, 0x0019, anon, 0, 0, 0x0000]),
    ));
    b.attributes.push(attr(em, &u16s(&[outer, em_nt])));
    b.attributes.push(attr(nh, &u16s(&[host])));
    b.attributes.push(attr(nm, &u16s(&[2, inner, anon])));
    b.attributes.push(attr(ps, &u16s(&[1, inner])));
    let mut component = u16s(&[1, rc_name, rc_desc, 2]);
    component.extend_from_slice(&attr(sig, &u16s(&[rc_sig])));
    component.extend_from_slice(&attr(rva, &annotations(std::slice::from_ref(&invisible))));
    b.attributes.push(attr(rec, &component));
    b.attributes.push(attr(rva, &annotations(&[visible])));
    b.attributes.push(attr(ria, &annotations(&[invisible])));
    b.attributes.push(attr(source, &u16s(&[source_name])));
    (b.build(), x)
}

fn s(v: crate::CpUtf8<'_>) -> String {
    v.to_str().unwrap().into_owned()
}

#[test]
fn full_class_reads_every_structure() {
    let (bytes, x) = full_class();
    let cf = ClassFile::parse(&bytes).unwrap();
    assert_eq!(cf.bytes().len(), bytes.len());
    assert_eq!((cf.major_version(), cf.minor_version()), (61, 0));
    assert_eq!(cf.access(), JvmAccess(0x0021));
    assert_eq!(s(cf.name()), "p/Full");
    assert_eq!(cf.this_class().index, CpIndex(2));
    assert_eq!(s(cf.super_class().unwrap().name), "java/lang/Object");
    assert_eq!(cf.interfaces().len(), 1);
    assert_eq!(s(cf.interfaces()[0].name), "java/lang/Runnable");

    // The pool, every tag.
    let pool = cf.pool();
    assert!(matches!(
        pool.get(CpIndex(x.int)),
        Some(CpEntry::Integer(-7))
    ));
    assert!(matches!(pool.get(CpIndex(x.float)), Some(CpEntry::Float(f)) if f.is_nan()));
    assert!(matches!(
        pool.get(CpIndex(x.long)),
        Some(CpEntry::Long(i64::MIN))
    ));
    assert!(pool.get(CpIndex(x.long + 1)).is_none(), "slot after a Long");
    assert!(pool.offset(CpIndex(x.long + 1)).is_none());
    assert!(
        matches!(pool.get(CpIndex(x.double)), Some(CpEntry::Double(d)) if d.to_bits() == (-0.0f64).to_bits())
    );
    assert_eq!(
        pool.value(CpIndex(x.string)).map(|v| match v {
            CpValue::String(u) => s(u),
            _ => String::new(),
        }),
        Some("h\u{0}i\u{1F600}".to_owned())
    );
    let Some(CpEntry::Fieldref {
        class,
        name_and_type,
    }) = pool.get(CpIndex(x.field_ref))
    else {
        panic!("Fieldref");
    };
    assert_eq!(s(pool.class(class).unwrap().name), "p/Full");
    let nt = pool.name_and_type(name_and_type).unwrap();
    assert_eq!((s(nt.name), s(nt.descriptor)), ("f".into(), "I".into()));
    assert_eq!(pool.tag(CpIndex(x.method_ref)), Some(CpTag::Methodref));
    assert_eq!(
        pool.tag(CpIndex(x.iface_method_ref)),
        Some(CpTag::InterfaceMethodref)
    );
    for (i, &h) in x.handles.iter().enumerate() {
        let Some(CpEntry::MethodHandle { kind, reference }) = pool.get(CpIndex(h)) else {
            panic!("MethodHandle {h}");
        };
        let want = if i == 9 { 6 } else { i as u8 + 1 };
        assert_eq!(kind.as_u8(), want);
        assert_eq!(CpHandleKind::from_u8(want), Some(kind));
        assert!(pool.get(reference).is_some());
    }
    assert!(matches!(
        pool.get(CpIndex(x.method_type)),
        Some(CpEntry::MethodType { .. })
    ));
    assert!(matches!(
        pool.get(CpIndex(x.dynamic)),
        Some(CpEntry::Dynamic {
            bootstrap_method: 0,
            ..
        })
    ));
    assert!(matches!(
        pool.get(CpIndex(x.indy)),
        Some(CpEntry::InvokeDynamic {
            bootstrap_method: 1,
            ..
        })
    ));
    let Some(CpEntry::Module { name }) = pool.get(CpIndex(x.module)) else {
        panic!("Module");
    };
    assert_eq!(s(pool.utf8(name).unwrap()), "java.base");
    assert_eq!(pool.tag(CpIndex(x.package)), Some(CpTag::Package));
    assert!(pool.get(CpIndex(0)).is_none());
    assert!(pool.get(CpIndex(pool.count())).is_none());
    let listed: Vec<_> = pool.entries().map(|(i, _)| i.0).collect();
    // Every slot but #0 and the second halves of the one Long and the one Double.
    assert_eq!(listed.len(), usize::from(pool.count()) - 3);
    assert!(!listed.contains(&(x.long + 1)) && !listed.contains(&(x.double + 1)));
    for (i, e) in pool.entries() {
        assert_eq!(pool.tag(i), Some(e.tag()));
    }

    // Fields.
    let fields = cf.fields();
    assert_eq!(fields.len(), 5);
    let values: Vec<_> = fields
        .iter()
        .map(|f| f.constant_value.unwrap().value)
        .collect();
    assert_eq!(values[0], CpValue::Integer(-7));
    assert_eq!(
        values[1],
        CpValue::Float(f32::NAN),
        "NaN equals itself by bits"
    );
    assert_eq!(values[2], CpValue::Long(i64::MIN));
    assert_eq!(values[3], CpValue::Double(-0.0));
    assert_ne!(values[3], CpValue::Double(0.0));
    assert!(matches!(values[4], CpValue::String(u) if s(u) == "h\u{0}i\u{1F600}"));
    assert_eq!(fields[4].constant_value.unwrap().index, CpIndex(x.string));
    let f0 = &fields[0];
    assert_eq!((s(f0.name), s(f0.descriptor)), ("f0".into(), "I".into()));
    assert_eq!(f0.access, JvmAccess(0x0019));
    assert_eq!(s(f0.signature.unwrap()), "Ljava/util/List<TT;>;");
    assert_eq!(f0.visible_annotations.as_ref().unwrap().len(), 1);
    assert_eq!(f0.invisible_annotations.as_ref().unwrap().len(), 1);
    assert_eq!(f0.attributes.len(), 5);
    assert!(f0.attribute("Synthetic").unwrap().data.is_empty());
    assert!(fields[1].signature.is_none() && fields[1].visible_annotations.is_none());

    // The visible annotation, every element value kind.
    let a = &f0.visible_annotations.as_ref().unwrap()[0];
    assert_eq!(s(a.type_descriptor), "Lp/A;");
    let names: Vec<_> = a.elements.iter().map(|e| s(e.name)).collect();
    assert_eq!(names, ["value", "e", "c", "nested", "arr"]);
    let CfElementValue::Array(consts) = &a.elements[0].value else {
        panic!("array");
    };
    let tags: Vec<_> = consts.iter().map(CfElementValue::tag).collect();
    assert_eq!(tags, b"BCDFIJSZs");
    let kinds: Vec<_> = consts
        .iter()
        .map(|v| match v {
            CfElementValue::Const { tag, .. } => *tag,
            _ => panic!("const"),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            CfConstTag::Byte,
            CfConstTag::Char,
            CfConstTag::Double,
            CfConstTag::Float,
            CfConstTag::Int,
            CfConstTag::Long,
            CfConstTag::Short,
            CfConstTag::Boolean,
            CfConstTag::String
        ]
    );
    assert!(matches!(
        consts[1],
        CfElementValue::Const {
            value: CpValue::Integer(65),
            ..
        }
    ));
    assert!(
        matches!(&consts[8], CfElementValue::Const { value: CpValue::String(u), .. } if s(*u) == "lit")
    );
    assert!(
        matches!(&a.elements[1].value, CfElementValue::Enum { type_descriptor, const_name }
        if s(*type_descriptor) == "Ljava/lang/annotation/ElementType;" && s(*const_name) == "FIELD")
    );
    assert!(matches!(&a.elements[2].value, CfElementValue::Array(v)
        if matches!(&v[1], CfElementValue::Class { return_descriptor } if s(*return_descriptor) == "V")));
    assert!(matches!(&a.elements[3].value, CfElementValue::Annotation(n)
        if s(n.type_descriptor) == "Lp/I;" && n.elements.len() == 1));
    assert!(matches!(&a.elements[4].value, CfElementValue::Array(v) if v.is_empty()));

    // Methods.
    let methods = cf.methods();
    assert_eq!(methods.len(), 3);
    let m = &methods[0];
    assert_eq!(m.access, JvmAccess::PUBLIC | JvmAccess::VARARGS);
    assert_eq!(
        s(m.signature.unwrap()),
        "<E:Ljava/lang/Exception;>(ILjava/lang/String;)V^TE;"
    );
    let exc: Vec<_> = m
        .exceptions
        .as_ref()
        .unwrap()
        .iter()
        .map(|c| s(c.name))
        .collect();
    assert_eq!(exc, ["java/io/IOException", "java/lang/Runnable"]);
    let params = m.parameters.as_ref().unwrap();
    assert_eq!(params.len(), 2);
    assert_eq!(s(params[0].name.unwrap()), "a");
    assert_eq!(params[0].access, JvmAccess::FINAL);
    assert!(params[1].name.is_none());
    assert_eq!(params[1].access, JvmAccess::SYNTHETIC);
    let pv = m.visible_parameter_annotations.as_ref().unwrap();
    assert_eq!(pv.iter().map(Vec::len).collect::<Vec<_>>(), [1, 0]);
    let pi = m.invisible_parameter_annotations.as_ref().unwrap();
    assert_eq!(pi.iter().map(Vec::len).collect::<Vec<_>>(), [2]);
    assert!(m.annotation_default.is_none());
    let d = &methods[1];
    assert!(matches!(&d.annotation_default, Some(CfElementValue::Array(v)) if v.len() == 2));
    let init = &methods[2];
    let code = init.attribute("Code").unwrap();
    assert_eq!(code.data.len(), 13);
    assert_eq!(init.attributes.len(), 1);

    // Class attributes.
    assert_eq!(
        s(cf.signature().unwrap()),
        "<T:Ljava/lang/Object;>Ljava/lang/Object;Ljava/lang/Runnable;"
    );
    let ic = cf.inner_classes().unwrap();
    assert_eq!(ic.len(), 2);
    assert_eq!(s(ic[0].inner_class.name), "p/Full$In");
    assert_eq!(s(ic[0].outer_class.unwrap().name), "p/Full");
    assert_eq!(s(ic[0].inner_name.unwrap()), "In");
    assert_eq!(ic[0].access, JvmAccess(0x0019));
    assert!(ic[1].outer_class.is_none() && ic[1].inner_name.is_none());
    assert_eq!(cf.member_classes().count(), 1);
    assert!(cf.own_inner_class().is_none());
    let em = cf.enclosing_method().unwrap();
    assert_eq!(s(em.class.name), "p/Full");
    let em_m = em.method.unwrap();
    assert_eq!(
        (s(em_m.name), s(em_m.descriptor)),
        ("m".into(), "()V".into())
    );
    assert_eq!(s(cf.nest_host().unwrap().name), "p/Host");
    assert_eq!(cf.nest_members().unwrap().len(), 2);
    assert_eq!(s(cf.permitted_subclasses().unwrap()[0].name), "p/Full$In");
    let rec = cf.record().unwrap();
    assert_eq!(rec.len(), 1);
    assert_eq!(
        (s(rec[0].name), s(rec[0].descriptor)),
        ("x".into(), "Ljava/util/List;".into())
    );
    assert_eq!(
        s(rec[0].signature.unwrap()),
        "Ljava/util/List<Ljava/lang/String;>;"
    );
    assert_eq!(rec[0].visible_annotations.as_ref().unwrap().len(), 1);
    assert!(rec[0].attribute("Signature").is_some());
    assert_eq!(cf.visible_annotations().unwrap().len(), 1);
    assert_eq!(cf.invisible_annotations().unwrap().len(), 1);
    let source = cf.attribute("SourceFile").unwrap();
    assert_eq!(source.data.len(), 2);
    assert_eq!(cf.attributes().len(), 10);
}

#[test]
fn every_truncation_is_a_truncated_error() {
    let (bytes, _) = full_class();
    for cut in 0..bytes.len() {
        match ClassFile::parse(&bytes[..cut]) {
            Err(Error::Truncated { at, need }) => {
                assert!(
                    at.get().saturating_add(need) > cut,
                    "cut {cut}: Truncated at {at} need {need} fits"
                );
            }
            other => panic!("cut {cut}: {other:?}"),
        }
    }
}

#[test]
fn every_bit_flip_returns() {
    let (bytes, _) = full_class();
    let mut ok = 0;
    for i in 0..bytes.len() {
        for bit in 0..8 {
            let mut m = bytes.clone();
            m[i] ^= 1 << bit;
            if let Ok(cf) = ClassFile::parse(&m) {
                ok += 1;
                for (_, e) in cf.pool().entries() {
                    if let CpEntry::Utf8(u) = e {
                        let _ = u.to_str();
                        let _ = u.to_string_lossy();
                        let _ = u.validate();
                    }
                }
            }
        }
    }
    assert!(ok > 0, "some flips (in values) still parse");
}

#[test]
fn trailing_bytes_and_bad_magic_are_errors() {
    let (mut bytes, _) = full_class();
    let len = bytes.len();
    bytes.push(0);
    assert_eq!(
        ClassFile::parse(&bytes).unwrap_err(),
        Error::TrailingBytes {
            at: ClassOffset(len as u32),
            count: 1
        }
    );
    bytes[0] = 0xCB;
    assert_eq!(
        ClassFile::parse(&bytes).unwrap_err(),
        Error::BadMagic { found: 0xCBFE_BABE }
    );
}

/// The bytes of a class whose pool is `pool`, with `this_class` and
/// `super_class` as given and nothing else.
fn bare(pool: &Pool, this_class: u16, super_class: u16) -> Vec<u8> {
    let mut out = 0xCAFE_BABE_u32.to_be_bytes().to_vec();
    out.extend_from_slice(&u16s(&[0, 61, pool.next]));
    out.extend_from_slice(&pool.bytes);
    out.extend_from_slice(&u16s(&[0x0021, this_class, super_class, 0, 0, 0, 0]));
    out
}

#[test]
fn module_info_has_no_superclass() {
    let mut p = Pool::default();
    let this = p.class("module-info");
    let module = p.module("m");
    let package = p.package("p");
    let bytes = bare(&p, this, 0);
    let cf = ClassFile::parse(&bytes).unwrap();
    assert!(cf.super_class().is_none());
    assert_eq!(cf.pool().tag(CpIndex(module)), Some(CpTag::Module));
    assert_eq!(cf.pool().tag(CpIndex(package)), Some(CpTag::Package));
}

#[test]
fn pool_reference_errors_name_the_index_and_position() {
    // this_class names an Integer.
    let mut p = Pool::default();
    let int = p.int(1);
    let bytes = bare(&p, int, 0);
    let this_at = 10 + p.bytes.len() + 2;
    assert_eq!(
        ClassFile::parse(&bytes).unwrap_err(),
        Error::CpWrongKind {
            at: ClassOffset(this_at as u32),
            index: CpIndex(int),
            expected: "Class",
            found: Some(CpTag::Integer),
        }
    );
    // this_class is zero, or beyond the pool.
    let mut p = Pool::default();
    let c = p.class("C");
    for bad in [0, p.next, u16::MAX] {
        assert_eq!(
            ClassFile::parse(&bare(&p, bad, 0)).unwrap_err(),
            Error::CpIndexOutOfRange {
                at: ClassOffset((10 + p.bytes.len() + 2) as u32),
                index: CpIndex(bad),
                count: p.next,
            }
        );
    }
    // super_class names the slot after a Long.
    let long = p.long(5);
    assert!(matches!(
        ClassFile::parse(&bare(&p, c, long + 1)).unwrap_err(),
        Error::CpWrongKind {
            found: None,
            expected: "Class",
            ..
        }
    ));
    // A Class entry whose name is not a Utf8.
    let mut p = Pool::default();
    let int = p.int(3);
    let c = p.class_index(int);
    assert_eq!(
        ClassFile::parse(&bare(&p, c, 0)).unwrap_err(),
        Error::CpWrongKind {
            at: ClassOffset(10 + 5 + 1),
            index: CpIndex(int),
            expected: "Utf8",
            found: Some(CpTag::Integer),
        }
    );
    // A forward reference is fine.
    let mut p = Pool::default();
    let c = p.class_index(2);
    p.utf8("Fwd");
    assert_eq!(s(ClassFile::parse(&bare(&p, c, 0)).unwrap().name()), "Fwd");
}

#[test]
fn bad_pool_entries_are_errors() {
    // An undefined tag.
    let mut p = Pool::default();
    let c = p.class("C");
    p.raw(&[2, 0, 0], 1);
    let bad_at = 10 + p.bytes.len() - 3;
    assert_eq!(
        ClassFile::parse(&bare(&p, c, 0)).unwrap_err(),
        Error::BadCpTag {
            at: ClassOffset(bad_at as u32),
            index: CpIndex(3),
            tag: 2
        }
    );
    // constant_pool_count zero.
    let mut bytes = 0xCAFE_BABE_u32.to_be_bytes().to_vec();
    bytes.extend_from_slice(&u16s(&[0, 61, 0]));
    assert_eq!(
        ClassFile::parse(&bytes).unwrap_err(),
        Error::Malformed {
            at: ClassOffset(8),
            what: "constant_pool_count is zero"
        }
    );
    // A Long in the last slot.
    let mut p = Pool::default();
    p.long(1);
    p.next -= 1;
    assert!(matches!(
        ClassFile::parse(&bare(&p, 1, 0)).unwrap_err(),
        Error::Malformed {
            at: ClassOffset(10),
            ..
        }
    ));
    // Method handle kinds out of range.
    for kind in [0u8, 10, 255] {
        let mut p = Pool::default();
        let c = p.class("C");
        let f = p.member_ref(9, "C", "f", "I");
        p.method_handle(kind, f);
        let at = 10 + p.bytes.len() - 3;
        assert_eq!(
            ClassFile::parse(&bare(&p, c, 0)).unwrap_err(),
            Error::BadMethodHandleKind {
                at: ClassOffset(at as u32),
                kind
            }
        );
    }
    // Method handle kinds that name the wrong family.
    for (kind, tag, ok) in [
        (1u8, 10u8, false),
        (4, 9, true),
        (5, 11, false),
        (6, 11, true),
        (7, 11, true),
        (8, 10, true),
        (8, 11, false),
        (9, 10, false),
        (9, 11, true),
    ] {
        let mut p = Pool::default();
        let c = p.class("C");
        let r = p.member_ref(tag, "C", "x", "I");
        p.method_handle(kind, r);
        let bytes = bare(&p, c, 0);
        let result = ClassFile::parse(&bytes);
        assert_eq!(result.is_ok(), ok, "kind {kind} -> tag {tag}: {result:?}");
        if !ok {
            assert!(
                matches!(result.unwrap_err(), Error::CpWrongKind { index, .. } if index == CpIndex(r))
            );
        }
    }
    // Every reference form checks its target.
    for tag in [7u8, 8, 16, 19, 20] {
        let mut p = Pool::default();
        let c = p.class("C");
        let i = p.int(0);
        p.raw(&[tag, 0, i as u8], 1);
        assert!(
            matches!(
                ClassFile::parse(&bare(&p, c, 0)).unwrap_err(),
                Error::CpWrongKind {
                    expected: "Utf8",
                    ..
                }
            ),
            "tag {tag}"
        );
    }
    for tag in [9u8, 10, 11, 12, 17, 18] {
        let mut p = Pool::default();
        let c = p.class("C");
        let i = p.int(0);
        p.raw(&[tag, 0, i as u8, 0, i as u8], 1);
        assert!(
            matches!(
                ClassFile::parse(&bare(&p, c, 0)).unwrap_err(),
                Error::CpWrongKind { .. }
            ),
            "tag {tag}"
        );
    }
}

#[test]
fn hostile_counts_fail_without_reserving_their_size() {
    // A pool count of 65535 with no entries.
    let mut bytes = 0xCAFE_BABE_u32.to_be_bytes().to_vec();
    bytes.extend_from_slice(&u16s(&[0, 61, 0xFFFF]));
    assert_eq!(
        ClassFile::parse(&bytes).unwrap_err(),
        Error::Truncated {
            at: ClassOffset(10),
            need: 1
        }
    );
    // 65535 fields, interfaces or methods with none present.
    let b = ClassBuilder::new("C");
    let mut bytes = b.build();
    let at = b.fields_count_offset();
    bytes[at..at + 2].copy_from_slice(&[0xFF, 0xFF]);
    bytes.truncate(at + 2);
    assert_eq!(
        ClassFile::parse(&bytes).unwrap_err(),
        Error::Truncated {
            at: ClassOffset(at as u32 + 2),
            need: 2
        }
    );
    let mut bytes = b.build();
    bytes[at - 2..at].copy_from_slice(&[0xFF, 0xFF]);
    assert!(matches!(
        ClassFile::parse(&bytes).unwrap_err(),
        Error::CpIndexOutOfRange { .. }
    ));
    // An attribute claiming 4 GiB.
    let mut b = ClassBuilder::new("C");
    let n = b.pool.utf8("Big");
    let mut a = n.to_be_bytes().to_vec();
    a.extend_from_slice(&u32::MAX.to_be_bytes());
    b.attributes.push(a);
    let bytes = b.build();
    assert_eq!(
        ClassFile::parse(&bytes).unwrap_err(),
        Error::Truncated {
            at: ClassOffset(bytes.len() as u32),
            need: u32::MAX as usize
        }
    );
}

/// A class whose only class attribute is `RuntimeVisibleAnnotations` with
/// content `data`, plus the pool it was built with.
fn with_class_annotations(build: impl FnOnce(&mut Pool) -> Vec<u8>) -> Vec<u8> {
    let mut b = ClassBuilder::new("C");
    let data = build(&mut b.pool);
    let a = named_attr(&mut b.pool, "RuntimeVisibleAnnotations", &data);
    b.attributes.push(a);
    b.build()
}

#[test]
fn hostile_annotation_counts_overrun_the_attribute() {
    let bytes = with_class_annotations(|_| u16s(&[0xFFFF]));
    assert!(matches!(
        ClassFile::parse(&bytes).unwrap_err(),
        Error::AttributeOverrun {
            name: "RuntimeVisibleAnnotations",
            need: 2,
            ..
        }
    ));
    let bytes = with_class_annotations(|p| {
        let t = p.utf8("LA;");
        annotations(&[u16s(&[t, 0xFFFF])])
    });
    assert!(matches!(
        ClassFile::parse(&bytes).unwrap_err(),
        Error::AttributeOverrun { .. }
    ));
    let bytes = with_class_annotations(|p| {
        let t = p.utf8("LA;");
        let n = p.utf8("v");
        let mut arr = vec![b'['];
        arr.extend_from_slice(&u16s(&[0xFFFF]));
        annotations(&[annotation(t, &[(n, arr)])])
    });
    assert!(matches!(
        ClassFile::parse(&bytes).unwrap_err(),
        Error::AttributeOverrun { .. }
    ));
}

/// Nests `depth` one-element arrays (or one-pair annotations) around an
/// int constant, built in linear time.
fn nested_value(p: &mut Pool, depth: usize, arrays: bool) -> Vec<u8> {
    let t = p.utf8("LA;");
    let n = p.utf8("v");
    let i = p.int(1);
    let level = if arrays {
        ev_array(&[])[..1]
            .iter()
            .copied()
            .chain(u16s(&[1]))
            .collect::<Vec<_>>()
    } else {
        let mut l = vec![b'@'];
        l.extend_from_slice(&u16s(&[t, 1, n]));
        l
    };
    let mut v = Vec::with_capacity(level.len() * depth + 3);
    for _ in 0..depth {
        v.extend_from_slice(&level);
    }
    v.extend_from_slice(&ev(b'I', i));
    // The nested form of one level, checked against the builders.
    if depth == 1 {
        let inner = ev(b'I', i);
        let want = if arrays {
            ev_array(&[inner])
        } else {
            ev_annotation(&annotation(t, &[(n, inner)]))
        };
        assert_eq!(v, want);
    }
    annotations(&[annotation(t, &[(n, v)])])
}

#[test]
fn nesting_is_bounded() {
    for arrays in [true, false] {
        ClassFile::parse(&with_class_annotations(|p| nested_value(p, 1, arrays))).unwrap();
        let ok = with_class_annotations(|p| nested_value(p, MAX_ELEMENT_DEPTH, arrays));
        ClassFile::parse(&ok).unwrap();
        let deep = with_class_annotations(|p| nested_value(p, MAX_ELEMENT_DEPTH + 1, arrays));
        assert!(matches!(
            ClassFile::parse(&deep).unwrap_err(),
            Error::TooDeep {
                limit: MAX_ELEMENT_DEPTH,
                ..
            }
        ));
        // Far deeper than the limit, on a small stack.
        let bomb = with_class_annotations(|p| nested_value(p, 20_000, arrays));
        let result = std::thread::Builder::new()
            .stack_size(64 << 10)
            .spawn(move || ClassFile::parse(&bomb).map(|_| ()))
            .unwrap()
            .join()
            .unwrap();
        assert!(matches!(result, Err(Error::TooDeep { .. })));
    }
}

#[test]
fn element_value_errors() {
    let bytes = with_class_annotations(|p| {
        let t = p.utf8("LA;");
        let n = p.utf8("v");
        annotations(&[annotation(t, &[(n, vec![b'x', 0, 1])])])
    });
    assert!(matches!(
        ClassFile::parse(&bytes).unwrap_err(),
        Error::BadElementTag { tag: b'x', .. }
    ));
    // A byte constant that names a Long, a string constant that names a
    // CONSTANT_String instead of a Utf8.
    for (tag, entry) in [(b'B', 0u8), (b's', 1)] {
        let bytes = with_class_annotations(|p| {
            let t = p.utf8("LA;");
            let n = p.utf8("v");
            let target = if entry == 0 { p.long(1) } else { p.string("x") };
            annotations(&[annotation(t, &[(n, ev(tag, target))])])
        });
        assert!(
            matches!(
                ClassFile::parse(&bytes).unwrap_err(),
                Error::CpWrongKind { .. }
            ),
            "{}",
            tag as char
        );
    }
}

/// A class with one field whose attributes are built by `build`.
fn with_field_attributes(build: impl FnOnce(&mut Pool) -> Vec<Vec<u8>>) -> Vec<u8> {
    let mut b = ClassBuilder::new("C");
    let attrs = build(&mut b.pool);
    let n = b.pool.utf8("f");
    let d = b.pool.utf8("I");
    b.fields.push(member(0, n, d, &attrs));
    b.build()
}

#[test]
fn attribute_length_must_match_content() {
    for (len, want_over) in [(1usize, true), (3, false)] {
        let bytes = with_field_attributes(|p| {
            let sig = p.utf8("I");
            let mut data = u16s(&[sig]);
            data.resize(len, 0);
            vec![named_attr(p, "Signature", &data)]
        });
        let err = ClassFile::parse(&bytes).unwrap_err();
        if want_over {
            assert!(
                matches!(
                    err,
                    Error::AttributeOverrun {
                        name: "Signature",
                        ..
                    }
                ),
                "{err}"
            );
        } else {
            assert!(
                matches!(
                    err,
                    Error::AttributeUnderrun {
                        name: "Signature",
                        ..
                    }
                ),
                "{err}"
            );
        }
    }
}

#[test]
fn duplicate_decoded_attributes_are_errors() {
    let bytes = with_field_attributes(|p| {
        let sig = p.utf8("I");
        let a = named_attr(p, "Signature", &u16s(&[sig]));
        vec![a.clone(), a]
    });
    assert!(matches!(
        ClassFile::parse(&bytes).unwrap_err(),
        Error::DuplicateAttribute {
            name: "Signature",
            ..
        }
    ));
    // Undecoded attributes may repeat.
    let bytes = with_field_attributes(|p| {
        let a = named_attr(p, "Custom", &[1, 2, 3]);
        vec![a.clone(), a]
    });
    assert_eq!(
        ClassFile::parse(&bytes).unwrap().fields()[0]
            .attributes
            .len(),
        2
    );
}

#[test]
fn attributes_in_the_wrong_place_are_kept_raw() {
    // Exceptions and InnerClasses on a field: never decoded, so their
    // content may be anything.
    let bytes = with_field_attributes(|p| {
        vec![
            named_attr(p, "Exceptions", &[9]),
            named_attr(p, "InnerClasses", &[]),
        ]
    });
    let cf = ClassFile::parse(&bytes).unwrap();
    assert_eq!(cf.fields()[0].attributes.len(), 2);
    assert!(cf.inner_classes().is_none());
    // ConstantValue on a method.
    let mut b = ClassBuilder::new("C");
    let cv = named_attr(&mut b.pool, "ConstantValue", &[0xFF]);
    let n = b.pool.utf8("m");
    let d = b.pool.utf8("()V");
    b.methods.push(member(0, n, d, &[cv]));
    let bytes = b.build();
    assert_eq!(
        ClassFile::parse(&bytes).unwrap().methods()[0]
            .attributes
            .len(),
        1
    );
}

#[test]
fn constant_value_must_be_loadable() {
    let bytes = with_field_attributes(|p| {
        let c = p.class("X");
        vec![named_attr(p, "ConstantValue", &u16s(&[c]))]
    });
    assert!(matches!(
        ClassFile::parse(&bytes).unwrap_err(),
        Error::CpWrongKind {
            found: Some(CpTag::Class),
            ..
        }
    ));
}

#[test]
fn enclosing_method_may_omit_the_method() {
    let mut b = ClassBuilder::new("C$1");
    let outer = b.pool.class("C");
    let a = named_attr(&mut b.pool, "EnclosingMethod", &u16s(&[outer, 0]));
    b.attributes.push(a);
    let bytes = b.build();
    let cf = ClassFile::parse(&bytes).unwrap();
    let em = cf.enclosing_method().unwrap();
    assert!(em.method.is_none());
    assert_eq!(s(em.class.name), "C");
    // A method index that is not a NameAndType.
    let mut b = ClassBuilder::new("C$1");
    let outer = b.pool.class("C");
    let a = named_attr(&mut b.pool, "EnclosingMethod", &u16s(&[outer, outer]));
    b.attributes.push(a);
    assert!(matches!(
        ClassFile::parse(&b.build()).unwrap_err(),
        Error::CpWrongKind {
            expected: "NameAndType",
            ..
        }
    ));
}

#[test]
fn own_inner_class_and_member_classes() {
    let mut b = ClassBuilder::new("p/O$I");
    let this = b.this_class;
    let outer = b.pool.class("p/O");
    let name = b.pool.utf8("I");
    let deeper = b.pool.class("p/O$I$J");
    let jn = b.pool.utf8("J");
    let a = named_attr(
        &mut b.pool,
        "InnerClasses",
        &u16s(&[2, this, outer, name, 0x0009, deeper, this, jn, 0x0002]),
    );
    b.attributes.push(a);
    let bytes = b.build();
    let cf = ClassFile::parse(&bytes).unwrap();
    let own = cf.own_inner_class().unwrap();
    assert_eq!(s(own.inner_name.unwrap()), "I");
    assert_eq!(own.access, JvmAccess::PUBLIC | JvmAccess::STATIC);
    let members: Vec<_> = cf.member_classes().map(|e| s(e.inner_class.name)).collect();
    assert_eq!(members, ["p/O$I$J"]);
}

#[test]
fn equality_ignores_pool_layout() {
    // The same field declared through two different pools.
    let build = |pad: usize| {
        let mut b = ClassBuilder::new("C");
        for i in 0..pad {
            b.pool.utf8(&format!("pad{i}"));
        }
        let n = b.pool.utf8("f");
        let d = b.pool.utf8("J");
        let v = b.pool.long(42);
        let cv = named_attr(&mut b.pool, "ConstantValue", &u16s(&[v]));
        let t = b.pool.utf8("LA;");
        let rva = named_attr(
            &mut b.pool,
            "RuntimeVisibleAnnotations",
            &annotations(&[annotation(t, &[])]),
        );
        b.fields.push(member(0x0018, n, d, &[cv, rva]));
        b.build()
    };
    let (a, b) = (build(0), build(5));
    let (ca, cb) = (ClassFile::parse(&a).unwrap(), ClassFile::parse(&b).unwrap());
    let (fa, fb) = (&ca.fields()[0], &cb.fields()[0]);
    assert_ne!(fa.name.index(), fb.name.index());
    assert_eq!(fa.constant_value, fb.constant_value);
    assert_eq!(fa.visible_annotations, fb.visible_annotations);
    assert_eq!(ca.this_class(), cb.this_class());
    // The whole field, although it sits elsewhere and its raw
    // ConstantValue names another entry.
    assert_ne!(fa.offset, fb.offset);
    assert_ne!(fa.attributes, fb.attributes);
    assert_eq!(fa, fb);
}

/// The annotation lists `[@A(a = 1, b = 2), @B]` through the indices of
/// `p`, every list in reverse when `reorder` is set, as d8 reorders them.
fn two_annotations(p: &mut Pool, reorder: bool) -> Vec<u8> {
    let ta = p.utf8("LA;");
    let tb = p.utf8("LB;");
    let na = p.utf8("a");
    let nb = p.utf8("b");
    let one = p.int(1);
    let two = p.int(2);
    let mut pairs = vec![(na, ev(b'I', one)), (nb, ev(b'I', two))];
    let mut list = Vec::new();
    if reorder {
        pairs.reverse();
        list.push(annotation(tb, &[]));
        list.push(annotation(ta, &pairs));
    } else {
        list.push(annotation(ta, &pairs));
        list.push(annotation(tb, &[]));
    }
    annotations(&list)
}

/// A class with one field, one method and one record component carrying
/// every attribute members decode, plus a raw attribute that holds a pool
/// index, through a pool padded with `pad` unused entries; `reorder`
/// writes the annotation lists and element lists in reverse.
fn declarations(pad: usize, reorder: bool) -> Vec<u8> {
    let mut b = ClassBuilder::new("C");
    for i in 0..pad {
        b.pool.utf8(&format!("pad{i}"));
    }
    let p = &mut b.pool;
    let raw = |p: &mut Pool, name: &str| {
        let i = p.utf8("held by index");
        named_attr(p, name, &u16s(&[i]))
    };

    let name = p.utf8("f");
    let desc = p.utf8("Ljava/util/List;");
    let value = p.long(42);
    let sig = p.utf8("Ljava/util/List<TT;>;");
    let field = vec![
        named_attr(p, "ConstantValue", &u16s(&[value])),
        named_attr(p, "Signature", &u16s(&[sig])),
        {
            let list = two_annotations(p, reorder);
            named_attr(p, "RuntimeVisibleAnnotations", &list)
        },
        named_attr(p, "RuntimeInvisibleAnnotations", &annotations(&[])),
        raw(p, "Custom"),
    ];
    b.fields.push(member(0x0019, name, desc, &field));

    let p = &mut b.pool;
    let name = p.utf8("m");
    let desc = p.utf8("(I)V");
    let sig = p.utf8("<T:Ljava/lang/Object;>(I)V");
    let io = p.class("java/io/IOException");
    let ex = p.class("java/lang/Exception");
    let pname = p.utf8("n");
    let default = p.int(5);
    let method = vec![
        named_attr(p, "Signature", &u16s(&[sig])),
        named_attr(p, "Exceptions", &u16s(&[2, io, ex])),
        {
            let mut data = vec![1];
            data.extend_from_slice(&u16s(&[pname, 0x0010]));
            named_attr(p, "MethodParameters", &data)
        },
        named_attr(p, "AnnotationDefault", &ev(b'I', default)),
        {
            let list = two_annotations(p, reorder);
            named_attr(p, "RuntimeVisibleAnnotations", &list)
        },
        {
            let mut data = vec![1];
            data.extend_from_slice(&two_annotations(p, reorder));
            named_attr(p, "RuntimeVisibleParameterAnnotations", &data)
        },
        raw(p, "Code"),
    ];
    b.methods.push(member(0x0001, name, desc, &method));

    let p = &mut b.pool;
    let name = p.utf8("r");
    let desc = p.utf8("Ljava/util/List;");
    let sig = p.utf8("Ljava/util/List<TT;>;");
    let component = [
        named_attr(p, "Signature", &u16s(&[sig])),
        {
            let list = two_annotations(p, reorder);
            named_attr(p, "RuntimeVisibleAnnotations", &list)
        },
        raw(p, "Custom"),
    ];
    let mut record = u16s(&[1, name, desc, component.len() as u16]);
    for a in &component {
        record.extend_from_slice(a);
    }
    let a = named_attr(p, "Record", &record);
    b.attributes.push(a);
    b.build()
}

#[test]
fn members_compare_their_declaration() {
    let (a, b) = (declarations(0, false), declarations(7, true));
    let (ca, cb) = (ClassFile::parse(&a).unwrap(), ClassFile::parse(&b).unwrap());

    let (fa, fb) = (&ca.fields()[0], &cb.fields()[0]);
    assert_ne!(fa.offset, fb.offset);
    assert_ne!(fa.attributes, fb.attributes);
    // The lists on their own compare position by position.
    assert_ne!(fa.visible_annotations, fb.visible_annotations);
    assert_eq!(fa, fb);
    assert_eq!(fb, fa);

    let (ma, mb) = (&ca.methods()[0], &cb.methods()[0]);
    assert_ne!(ma.offset, mb.offset);
    assert_ne!(ma.attribute("Code"), mb.attribute("Code"));
    assert_ne!(
        ma.visible_parameter_annotations,
        mb.visible_parameter_annotations
    );
    assert_eq!(ma, mb);
    assert_eq!(mb, ma);

    let (ra, rb) = (&ca.record().unwrap()[0], &cb.record().unwrap()[0]);
    assert_ne!(ra.attributes, rb.attributes);
    assert_eq!(ra, rb);
    assert_eq!(rb, ra);

    // Each declared part takes part.
    let field_changes: [fn(&mut crate::CfField<'_>); 7] = [
        |f| f.access = JvmAccess::PRIVATE,
        |f| f.descriptor = f.name,
        |f| f.signature = None,
        |f| f.constant_value = None,
        |f| f.visible_annotations = None,
        |f| _ = f.visible_annotations.as_mut().unwrap().pop(),
        |f| f.invisible_annotations = None,
    ];
    for (i, change) in field_changes.iter().enumerate() {
        let mut f = fa.clone();
        change(&mut f);
        assert_ne!(&f, fb, "field change {i}");
        assert_ne!(fb, &f, "field change {i}");
    }
    let method_changes: [fn(&mut crate::CfMethod<'_>); 9] = [
        |m| m.access = JvmAccess::STATIC,
        |m| m.name = m.descriptor,
        |m| m.signature = None,
        |m| m.exceptions.as_mut().unwrap().reverse(),
        |m| m.parameters = Some(Vec::new()),
        |m| m.annotation_default = None,
        |m| m.visible_annotations = Some(Vec::new()),
        |m| m.visible_parameter_annotations = Some(Vec::new()),
        |m| m.invisible_parameter_annotations = Some(vec![Vec::new()]),
    ];
    for (i, change) in method_changes.iter().enumerate() {
        let mut m = ma.clone();
        change(&mut m);
        assert_ne!(&m, mb, "method change {i}");
    }
    let component_changes: [fn(&mut crate::CfRecordComponent<'_>); 4] = [
        |c| c.name = c.descriptor,
        |c| c.signature = None,
        |c| c.visible_annotations = None,
        |c| c.invisible_annotations = Some(Vec::new()),
    ];
    for (i, change) in component_changes.iter().enumerate() {
        let mut c = ra.clone();
        change(&mut c);
        assert_ne!(&c, rb, "component change {i}");
    }

    // Byte-identical members of one class at two positions.
    let mut b = ClassBuilder::new("C");
    let n = b.pool.utf8("f");
    let d = b.pool.utf8("I");
    let sig = b.pool.utf8("I");
    let a = named_attr(&mut b.pool, "Signature", &u16s(&[sig]));
    b.fields.push(member(0, n, d, std::slice::from_ref(&a)));
    b.fields.push(member(0, n, d, &[a]));
    let bytes = b.build();
    let cf = ClassFile::parse(&bytes).unwrap();
    let [f0, f1] = cf.fields() else {
        panic!("two fields");
    };
    assert_ne!(f0.offset, f1.offset);
    assert_ne!(f0.attributes[0].offset, f1.attributes[0].offset);
    assert_eq!(f0.attributes[0], f1.attributes[0]);
    assert_eq!(f0, f1);
}

/// A string as if pool entry `index` held it.
fn utf8_at(text: &'static str, index: u16) -> CpUtf8<'static> {
    CpUtf8::new(
        text.as_bytes(),
        ClassOffset(u32::from(index)),
        CpIndex(index),
    )
}

fn int_value(v: i32) -> CfElementValue<'static> {
    CfElementValue::Const {
        tag: CfConstTag::Int,
        index: CpIndex(v as u16),
        value: CpValue::Integer(v),
    }
}

/// An annotation of type `ty` with `pairs`, each string at its own pool
/// index so that equality cannot lean on the indices.
fn ann(
    ty: &'static str,
    pairs: &[(&'static str, CfElementValue<'static>)],
) -> CfAnnotation<'static> {
    CfAnnotation {
        type_descriptor: utf8_at(ty, 1),
        elements: pairs
            .iter()
            .zip(2u16..)
            .map(|((name, value), i)| CfElementPair {
                name: utf8_at(name, i),
                value: value.clone(),
            })
            .collect(),
    }
}

#[test]
fn annotations_match_elements_by_name_in_any_order() {
    let a = ann("LA;", &[("b", int_value(1)), ("a", int_value(2))]);
    let b = ann("LA;", &[("a", int_value(2)), ("b", int_value(1))]);
    assert_eq!(a, b);
    assert_eq!(b, a);
    // Swapped values, another type, a missing, extra or renamed element.
    let swapped = ann("LA;", &[("a", int_value(1)), ("b", int_value(2))]);
    for other in [
        swapped.clone(),
        ann("LB;", &[("a", int_value(2)), ("b", int_value(1))]),
        ann("LA;", &[("b", int_value(1))]),
        ann(
            "LA;",
            &[
                ("a", int_value(2)),
                ("b", int_value(1)),
                ("c", int_value(0)),
            ],
        ),
        ann("LA;", &[("c", int_value(2)), ("b", int_value(1))]),
    ] {
        assert_ne!(a, other);
        assert_ne!(other, a);
    }
    // Nested annotations match by name too; array elements keep their
    // order.
    let outer = |inner: &CfAnnotation<'static>| {
        let array = CfElementValue::Array(vec![CfElementValue::Annotation(inner.clone())]);
        ann("LO;", &[("v", array), ("w", int_value(3))])
    };
    assert_eq!(outer(&a), outer(&b));
    assert_ne!(outer(&a), outer(&swapped));
    let array = |values: [i32; 2]| {
        ann(
            "LO;",
            &[("v", CfElementValue::Array(values.map(int_value).to_vec()))],
        )
    };
    assert_eq!(array([1, 2]), array([1, 2]));
    assert_ne!(array([1, 2]), array([2, 1]));
    // Repeated names, which no compiler writes, match in file order among
    // themselves.
    let d1 = ann(
        "LA;",
        &[
            ("a", int_value(1)),
            ("b", int_value(3)),
            ("a", int_value(2)),
        ],
    );
    let d2 = ann(
        "LA;",
        &[
            ("b", int_value(3)),
            ("a", int_value(1)),
            ("a", int_value(2)),
        ],
    );
    let d3 = ann(
        "LA;",
        &[
            ("a", int_value(2)),
            ("b", int_value(3)),
            ("a", int_value(1)),
        ],
    );
    assert_eq!(d1, d2);
    assert_eq!(d2, d1);
    assert_ne!(d1, d3);
    assert_ne!(d3, d1);
    assert_ne!(d2, d3);
}

#[test]
fn annotation_lists_compare_by_position_or_with_same_annotations() {
    let a = ann("LA;", &[("b", int_value(1)), ("a", int_value(2))]);
    let b = ann("LA;", &[("a", int_value(2)), ("b", int_value(1))]);
    let marker = ann("LB;", &[]);
    let one = vec![marker.clone(), a.clone()];
    let two = vec![b.clone(), marker.clone()];
    assert_ne!(one, two);
    assert!(same_annotations(&one, &two));
    assert!(same_annotations(&two, &one));
    assert!(same_annotations(&[], &[]));
    assert!(!same_annotations(&one, &one[..1]));
    assert!(!same_annotations(&one, &[marker.clone(), marker.clone()]));
    let swapped = ann("LA;", &[("a", int_value(1)), ("b", int_value(2))]);
    assert!(!same_annotations(&one, &[swapped, marker.clone()]));
    // Annotations of one type match in list order among themselves.
    let x = |v| ann("LA;", &[("x", int_value(v))]);
    let r1 = [marker.clone(), x(1), x(2)];
    let r2 = [x(1), x(2), marker.clone()];
    let r3 = [x(2), x(1), marker];
    assert!(same_annotations(&r1, &r2));
    assert!(same_annotations(&r2, &r1));
    assert!(!same_annotations(&r1, &r3));
    assert!(!same_annotations(&r3, &r2));
}

/// The class annotations of the class file in `bytes`.
fn class_annotations(bytes: &[u8]) -> crate::Result<Vec<CfAnnotation<'_>>> {
    ClassFile::parse(bytes).map(|cf| cf.visible_annotations().unwrap().to_vec())
}

#[test]
fn deep_annotations_compare_on_a_small_stack() {
    // MAX_ELEMENT_DEPTH nested annotations of two pairs, written in the
    // other order at every level of the second file, so that every level
    // sorts its pairs; the third differs only in the innermost constant.
    let build = |reorder: bool, leaf: i32| {
        with_class_annotations(|p| {
            let t = p.utf8("LA;");
            let v = p.utf8("v");
            let w = p.utf8("w");
            let leaf = p.int(leaf);
            let one = p.int(1);
            let mut value = ev(b'I', leaf);
            for _ in 0..MAX_ELEMENT_DEPTH {
                let mut pairs = vec![(v, value), (w, ev(b'I', one))];
                if reorder {
                    pairs.reverse();
                }
                value = ev_annotation(&annotation(t, &pairs));
            }
            annotations(&[annotation(t, &[(v, value)])])
        })
    };
    let (a, b, c) = (build(false, 7), build(true, 7), build(true, 8));
    // The stack the mutation tests give each parse.
    let (ab, ba, ac, cloned) = std::thread::Builder::new()
        .stack_size(256 << 10)
        .spawn(move || {
            let (la, lb, lc) = (
                class_annotations(&a)?,
                class_annotations(&b)?,
                class_annotations(&c)?,
            );
            let text = format!("{la:?}{lb:?}");
            assert!(!text.is_empty());
            Ok::<_, Error>((la == lb, lb == la, la == lc, la == la.clone()))
        })
        .unwrap()
        .join()
        .unwrap()
        .unwrap();
    assert!(ab && ba && cloned);
    assert!(!ac);
}

#[test]
fn nested_containers_open_only_when_their_elements_fit() {
    // The review's shape: MAX_ELEMENT_DEPTH arrays (or annotations) inside
    // each other, each declaring 65535 elements, then a bad tag and enough
    // filler for the first level's elements alone. Reserving 65535 elements
    // at every level costs over a thousand times the input; the second
    // level is refused because the first still needs 65534 elements after
    // it.
    for (arrays, min) in [(true, 3usize), (false, 5)] {
        // The bytes of one level: its header, plus the pair name for an
        // annotation.
        let (header, level) = if arrays { (3, 3) } else { (5, 7) };
        for levels in [1, MAX_ELEMENT_DEPTH] {
            let filler = 0xFFFF * min;
            let bytes = with_class_annotations(|p| {
                let t = p.utf8("LA;");
                let n = p.utf8("v");
                let mut v = Vec::new();
                for _ in 0..levels {
                    if arrays {
                        v.push(b'[');
                        v.extend_from_slice(&u16s(&[0xFFFF]));
                    } else {
                        v.push(b'@');
                        v.extend_from_slice(&u16s(&[t, 0xFFFF, n]));
                    }
                }
                v.push(b'x');
                v.resize(v.len() + filler, 0);
                annotations(&[annotation(t, &[(n, v)])])
            });
            // num_annotations, type_index, num_element_value_pairs and the
            // first name come before the first level.
            let start = bytes.len() - (8 + levels * level + 1 + filler);
            let err = ClassFile::parse(&bytes).unwrap_err();
            if levels == 1 {
                // One level fits, and its first element is the bad tag.
                assert_eq!(
                    err,
                    Error::BadElementTag {
                        at: ClassOffset((start + 8 + level) as u32),
                        tag: b'x'
                    }
                );
            } else {
                assert_eq!(
                    err,
                    Error::AttributeOverrun {
                        name: "RuntimeVisibleAnnotations",
                        at: ClassOffset((start + 8 + level + header) as u32),
                        need: 0xFFFF * min + 0xFFFE * min,
                        end: ClassOffset(bytes.len() as u32),
                    },
                    "arrays {arrays}"
                );
            }
        }
    }
}

#[test]
fn nested_containers_that_fit_exactly_are_read() {
    // Each value ends its attribute, so the innermost container is opened
    // with exactly the bytes its elements and the enclosing ones' remaining
    // elements need.
    let bytes = with_class_annotations(|p| {
        let t = p.utf8("LA;");
        let n = p.utf8("v");
        let i = p.int(1);
        let value = ev_array(&[
            ev_array(&[ev_array(&[ev(b'I', i)]), ev(b'I', i)]),
            ev(b'I', i),
            ev(b'I', i),
        ]);
        annotations(&[annotation(t, &[(n, value)])])
    });
    let cf = ClassFile::parse(&bytes).unwrap();
    let CfElementValue::Array(outer) = &cf.visible_annotations().unwrap()[0].elements[0].value
    else {
        panic!("an array");
    };
    assert_eq!(outer.len(), 3);
    let bytes = with_class_annotations(|p| {
        let t = p.utf8("LA;");
        let a = p.utf8("a");
        let b = p.utf8("b");
        let x = p.utf8("x");
        let i = p.int(1);
        let inner = ev_annotation(&annotation(t, &[(x, ev(b'I', i))]));
        let value = ev_annotation(&annotation(t, &[(a, inner), (b, ev(b'I', i))]));
        annotations(&[annotation(t, &[(a, value)])])
    });
    let cf = ClassFile::parse(&bytes).unwrap();
    let CfElementValue::Annotation(outer) = &cf.visible_annotations().unwrap()[0].elements[0].value
    else {
        panic!("an annotation");
    };
    assert_eq!(outer.elements.len(), 2);
}

#[test]
fn inner_class_names_match_copies_of_the_class_name() {
    // The pool holds the class name twice, and InnerClasses names the class
    // through the second copy. A class whose name has the same length but
    // other bytes matches nothing.
    let mut b = ClassBuilder::new("p/O$I");
    let copy = b.pool.utf8("p/O$I");
    let this_copy = b.pool.class_index(copy);
    let outer = b.pool.class("p/O");
    let sibling = b.pool.class("p/O$J");
    let member = b.pool.class("p/O$I$K");
    let (i, j, k) = (b.pool.utf8("I"), b.pool.utf8("J"), b.pool.utf8("K"));
    let a = named_attr(
        &mut b.pool,
        "InnerClasses",
        &u16s(&[
            4, sibling, outer, j, 0x0008, this_copy, outer, i, 0x0009, member, this_copy, k,
            0x0002, sibling, sibling, j, 0x0000,
        ]),
    );
    b.attributes.push(a);
    let bytes = b.build();
    let cf = ClassFile::parse(&bytes).unwrap();
    let own = cf.own_inner_class().unwrap();
    assert_eq!(own.inner_class.index, CpIndex(this_copy));
    assert_ne!(own.inner_class.name.index(), cf.name().index());
    assert_eq!(s(own.inner_name.unwrap()), "I");
    let members: Vec<_> = cf.member_classes().map(|e| s(e.inner_class.name)).collect();
    assert_eq!(members, ["p/O$I$K"]);
}

#[test]
fn inner_class_lookups_stay_linear() {
    // A 65535-byte class name and 65535 InnerClasses entries that name a
    // class whose name differs only in its last byte: comparing the bytes
    // per entry would compare 4 GiB per call (about 60 ms in a release
    // build). Each lookup is timed against a plain walk of the same entries,
    // the best of five runs each, with a margin wide enough for a loaded
    // machine.
    let name = "a".repeat(0xFFFF);
    let other = format!("{}b", &name[1..]);
    let mut b = ClassBuilder::new(&name);
    let c = b.pool.class(&other);
    let mut data = u16s(&[0xFFFF]);
    for _ in 0..0xFFFF {
        data.extend_from_slice(&u16s(&[c, c, 0, 0]));
    }
    let a = named_attr(&mut b.pool, "InnerClasses", &data);
    b.attributes.push(a);
    let bytes = b.build();
    let cf = ClassFile::parse(&bytes).unwrap();
    assert_eq!(cf.own_inner_class(), None);
    assert_eq!(cf.member_classes().count(), 0);
    let entries = cf.inner_classes().unwrap();
    let best = |f: &dyn Fn() -> usize| {
        (0..5)
            .map(|_| {
                let t = std::time::Instant::now();
                std::hint::black_box(f());
                t.elapsed()
            })
            .min()
            .unwrap()
    };
    let walk = best(&|| entries.iter().filter(|e| e.access.bits() == 0xFFFF).count());
    let own = best(&|| usize::from(cf.own_inner_class().is_some()));
    let members = best(&|| cf.member_classes().count());
    let bound = walk * 20 + std::time::Duration::from_millis(5);
    assert!(
        own < bound && members < bound,
        "own_inner_class {own:?}, member_classes {members:?}, a walk {walk:?}"
    );
}

#[test]
fn an_empty_input_is_truncated() {
    assert_eq!(
        ClassFile::parse(&[]).unwrap_err(),
        Error::Truncated {
            at: ClassOffset(0),
            need: 4
        }
    );
}
