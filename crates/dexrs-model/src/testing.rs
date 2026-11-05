//! Hand-built programs for the unit tests: class definitions pushed
//! straight into a program, without DEX files behind them. Their methods
//! have no code, so the hierarchy and resolution see them like any other
//! class.

use dexrs_format::{AccessFlags, ClassDefIdx, MethodIdx};

use crate::ids::{ClassId, DexId, FieldId, MethodId, TypeId};
use crate::program::{ClassDef, DexInfo, DexMap, FieldDef, Loaded, MethodDef, Program, Role};

pub(crate) const PUBLIC: u32 = 0x1;
pub(crate) const PRIVATE: u32 = 0x2;
pub(crate) const PROTECTED: u32 = 0x4;
pub(crate) const STATIC: u32 = 0x8;
pub(crate) const FINAL: u32 = 0x10;
pub(crate) const INTERFACE: u32 = 0x200;
pub(crate) const ABSTRACT: u32 = 0x400;
pub(crate) const CONSTRUCTOR: u32 = 0x1_0000;

/// One class to define: its descriptor, flags, supertypes and members.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Class {
    desc: &'static str,
    access: u32,
    superclass: Option<&'static str>,
    interfaces: &'static [&'static str],
    methods: &'static [(&'static str, &'static str, u32)],
    fields: &'static [(&'static str, &'static str, u32)],
}

/// A public class extending `java.lang.Object`.
pub(crate) const fn class(desc: &'static str) -> Class {
    Class {
        desc,
        access: PUBLIC,
        superclass: Some("Ljava/lang/Object;"),
        interfaces: &[],
        methods: &[],
        fields: &[],
    }
}

/// A public interface.
pub(crate) const fn interface(desc: &'static str) -> Class {
    class(desc).access(PUBLIC | INTERFACE | ABSTRACT)
}

impl Class {
    pub(crate) const fn extends(mut self, s: &'static str) -> Self {
        self.superclass = Some(s);
        self
    }

    /// A class without superclass, like `java.lang.Object`.
    pub(crate) const fn root(mut self) -> Self {
        self.superclass = None;
        self
    }

    pub(crate) const fn implements(mut self, i: &'static [&'static str]) -> Self {
        self.interfaces = i;
        self
    }

    pub(crate) const fn access(mut self, a: u32) -> Self {
        self.access = a;
        self
    }

    /// Methods as (name, prototype descriptor, access flags).
    pub(crate) const fn methods(mut self, m: &'static [(&'static str, &'static str, u32)]) -> Self {
        self.methods = m;
        self
    }

    /// Fields as (name, type descriptor, access flags).
    pub(crate) const fn fields(mut self, f: &'static [(&'static str, &'static str, u32)]) -> Self {
        self.fields = f;
        self
    }
}

/// Splits `(params)ret` into its type descriptors.
fn parse_proto(proto: &str) -> (Vec<&str>, &str) {
    let body = proto.strip_prefix('(').unwrap();
    let (params, ret) = body.split_once(')').unwrap();
    let mut out = Vec::new();
    let mut rest = params;
    while !rest.is_empty() {
        let dims = rest.bytes().take_while(|&b| b == b'[').count();
        let len = if rest.as_bytes()[dims] == b'L' {
            rest.find(';').unwrap() + 1
        } else {
            dims + 1
        };
        out.push(&rest[..len]);
        rest = &rest[len..];
    }
    (out, ret)
}

/// Interns a method reference, declared or not.
pub(crate) fn method_ref(p: &mut Program<'_>, class: &str, name: &str, proto: &str) -> MethodId {
    let s = &mut p.symbols;
    let ty = s.intern_type(class).unwrap();
    let (params, ret) = parse_proto(proto);
    let params: Vec<TypeId> = params.iter().map(|d| s.intern_type(d).unwrap()).collect();
    let ret = s.intern_type(ret).unwrap();
    let proto = s.intern_proto(ret, &params).unwrap();
    let name = s.intern_string(name).unwrap();
    s.intern_method(ty, name, proto).unwrap()
}

/// Interns a field reference, declared or not.
pub(crate) fn field_ref(p: &mut Program<'_>, class: &str, name: &str, ty: &str) -> FieldId {
    let s = &mut p.symbols;
    let class = s.intern_type(class).unwrap();
    let ty = s.intern_type(ty).unwrap();
    let name = s.intern_string(name).unwrap();
    s.intern_field(class, name, ty).unwrap()
}

/// The interned type `desc`.
pub(crate) fn ty(p: &Program<'_>, desc: &str) -> TypeId {
    p.symbols
        .lookup_type(desc)
        .unwrap_or_else(|| panic!("{desc} is not interned"))
}

/// The class `desc` names.
pub(crate) fn id(p: &Program<'_>, desc: &str) -> ClassId {
    p.class_id(ty(p, desc))
        .unwrap_or_else(|| panic!("{desc} is not defined"))
}

/// A program of one entry per element of `entries`, in order, not finished.
pub(crate) fn program(entries: &[(Role, &[Class])]) -> Program<'static> {
    let mut p = Program::new();
    for (n, (role, classes)) in entries.iter().enumerate() {
        let dex = DexId(n as u16);
        let mut defs = Vec::new();
        for (i, c) in classes.iter().enumerate() {
            let ty = p.symbols.intern_type(c.desc).unwrap();
            let superclass = c.superclass.map(|s| p.symbols.intern_type(s).unwrap());
            let interfaces: std::sync::Arc<[TypeId]> = c
                .interfaces
                .iter()
                .map(|d| p.symbols.intern_type(d).unwrap())
                .collect();
            let mut methods: Vec<MethodDef> = c
                .methods
                .iter()
                .map(|&(name, proto, access)| {
                    let id = method_ref(&mut p, c.desc, name, proto);
                    let access = AccessFlags(access);
                    MethodDef {
                        id,
                        // No file stands behind a hand-built class.
                        idx: MethodIdx::NONE,
                        access,
                        is_direct: access.is_static()
                            || access.is_private()
                            || access.is_constructor(),
                        index_in_class_data: 0,
                        code: None,
                    }
                })
                .collect();
            methods.sort_by_key(|m| !m.is_direct);
            for (k, m) in methods.iter_mut().enumerate() {
                m.index_in_class_data = k as u32;
            }
            let mut fields: Vec<FieldDef> = c
                .fields
                .iter()
                .map(|&(name, fty, access)| FieldDef {
                    id: field_ref(&mut p, c.desc, name, fty),
                    access: AccessFlags(access),
                    is_static: AccessFlags(access).is_static(),
                    index_in_class_data: 0,
                })
                .collect();
            fields.sort_by_key(|f| !f.is_static);
            for (k, f) in fields.iter_mut().enumerate() {
                f.index_in_class_data = k as u32;
            }
            defs.push(ClassDef {
                id: ClassId(0),
                ty,
                dex,
                def_idx: ClassDefIdx(i as u32),
                access: AccessFlags(c.access),
                superclass,
                interfaces,
                source_file: None,
                fields: fields.into_boxed_slice(),
                methods: methods.into_boxed_slice(),
                duplicates: Box::default(),
            });
        }
        let interface_bytes = defs.iter().map(|d| d.interfaces.len() * 4).sum();
        p.commit(
            dex,
            Loaded {
                map: DexMap::default(),
                defs,
                anomalies: Vec::new(),
                interface_bytes,
            },
        )
        .unwrap();
        p.infos.push(DexInfo {
            name: format!("test{n}.dex").into(),
            role: *role,
            art_loadable: true,
            class_defs: classes.len() as u32,
        });
    }
    p
}

/// `java.lang.Object` with the members the platform gives it.
pub(crate) const OBJECT: Class = class("Ljava/lang/Object;").root().methods(&[
    ("<init>", "()V", PUBLIC | CONSTRUCTOR),
    ("toString", "()Ljava/lang/String;", PUBLIC),
    ("hashCode", "()I", PUBLIC),
    ("clone", "()Ljava/lang/Object;", PROTECTED),
    ("getClass", "()Ljava/lang/Class;", PUBLIC | FINAL),
]);
