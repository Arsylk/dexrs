//! Builders for hand-built units: a symbol table, aliases and name environment, and short
//! constructors for AST nodes.

#![allow(dead_code, reason = "each test file uses part of the builder")]

pub mod units;

use dexrs_ast::{
    AliasTable, Body, ClassAlias, ClassAst, ClassNesting, Expr, ExprKind, FieldAst, JBinOp, JParam,
    JType, JUnOp, JavaOutput, Literal, LocalDecl, LocalId, MethodAst, MethodKind, NameEnv,
    PrintContext, PrintOptions, Provenance, Stmt, print_java,
};
use dexrs_ir::{InvokeKind, InvokeTarget};
use dexrs_model::{AccessFlags, ClassId, CodeUnit, FieldId, MethodId, Prim, Symbols, TypeId};

/// A program's worth of symbols and printer tables, built by hand.
pub struct World {
    pub sym: Symbols,
    pub aliases: AliasTable,
    pub env: NameEnv,
    pub opts: PrintOptions,
    next_class: u32,
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

/// Splits a method descriptor `(IJ[Ljava/lang/String;)V` into parameter and return
/// descriptors.
pub fn split_proto(desc: &str) -> (Vec<String>, String) {
    let inner = desc.strip_prefix('(').unwrap();
    let close = inner.find(')').unwrap();
    let (params, ret) = (&inner[..close], &inner[close + 1..]);
    let mut out = Vec::new();
    let b = params.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        while b[i] == b'[' {
            i += 1;
        }
        if b[i] == b'L' {
            while b[i] != b';' {
                i += 1;
            }
        }
        i += 1;
        out.push(params[start..i].to_owned());
    }
    (out, ret.to_owned())
}

impl World {
    pub fn new() -> Self {
        let mut w = Self {
            sym: Symbols::new(),
            aliases: AliasTable::new(),
            env: NameEnv::new(),
            opts: PrintOptions::default(),
            next_class: 0,
        };
        // Framework nesting the printer needs.
        let map = w.t("Ljava/util/Map;");
        let entry = w.t("Ljava/util/Map$Entry;");
        w.aliases
            .set_class(entry, ClassAlias::member("java.util", map, "Entry"));
        w
    }

    pub fn t(&mut self, desc: &str) -> TypeId {
        self.sym.intern_type(desc).unwrap()
    }

    pub fn s(&mut self, s: &str) -> dexrs_model::StringId {
        self.sym.intern_string(s).unwrap()
    }

    /// The source type of a descriptor.
    pub fn j(&mut self, desc: &str) -> JType {
        if let Some(rest) = desc.strip_prefix('[') {
            return self.j(rest).array_of();
        }
        match desc {
            "V" => JType::VOID,
            "Z" => JType::BOOLEAN,
            "B" => JType::BYTE,
            "S" => JType::SHORT,
            "C" => JType::CHAR,
            "I" => JType::INT,
            "J" => JType::LONG,
            "F" => JType::FLOAT,
            "D" => JType::DOUBLE,
            _ => JType::class(self.t(desc)),
        }
    }

    pub fn m(&mut self, class: &str, name: &str, proto: &str) -> MethodId {
        let c = self.t(class);
        let (params, ret) = split_proto(proto);
        let r = self.t(&ret);
        let ps: Vec<TypeId> = params.iter().map(|p| self.t(p)).collect();
        let proto = self.sym.intern_proto(r, &ps).unwrap();
        let n = self.s(name);
        self.sym.intern_method(c, n, proto).unwrap()
    }

    pub fn f(&mut self, class: &str, name: &str, ty: &str) -> FieldId {
        let c = self.t(class);
        let t = self.t(ty);
        let n = self.s(name);
        self.sym.intern_field(c, n, t).unwrap()
    }

    /// The return type of method `m`.
    pub fn ret(&mut self, m: MethodId) -> JType {
        let proto = self.sym.method(m).proto;
        let ret = self.sym.proto(proto).ret;
        let d = self.sym.type_desc(ret).to_owned();
        self.j(&d)
    }

    /// A new class of the unit with access flags `access`.
    pub fn class(&mut self, desc: &str, access: AccessFlags) -> ClassAst {
        let id = ClassId(self.next_class);
        self.next_class += 1;
        let ty = self.t(desc);
        ClassAst::new(id, ty, access)
    }

    /// Records `desc` as a member class `simple` of `outer`.
    pub fn nest(&mut self, desc: &str, outer: &str, simple: &str) {
        let ty = self.t(desc);
        let o = self.t(outer);
        let pkg = self.aliases.class_name(&self.sym, o).package.into_owned();
        self.aliases
            .set_class(ty, ClassAlias::member(&pkg, o, simple));
    }

    /// Records `desc` as a local or anonymous class `simple` declared in `outer`.
    pub fn local_class(&mut self, desc: &str, outer: &str, simple: &str, nesting: ClassNesting) {
        let ty = self.t(desc);
        let o = self.t(outer);
        let pkg = self.aliases.class_name(&self.sym, o).package.into_owned();
        self.aliases.set_class(
            ty,
            ClassAlias {
                package: pkg.into(),
                simple: simple.into(),
                outer: Some(o),
                nesting,
                renamed_from: None,
            },
        );
    }

    pub fn print(&self, unit: &dexrs_ast::UnitAst) -> JavaOutput {
        let ctx = PrintContext {
            symbols: &self.sym,
            aliases: &self.aliases,
            env: &self.env,
            options: &self.opts,
        };
        print_java(unit, &ctx)
    }

    // ---- expressions -------------------------------------------------------------------

    pub fn string(&mut self, s: &str) -> Expr {
        let t = self.j("Ljava/lang/String;");
        Expr::lit(Literal::string(s), t)
    }

    /// A call of `m` (class, name, proto) with receiver `recv` (`None` for static).
    pub fn call(
        &mut self,
        kind: InvokeKind,
        recv: Option<Expr>,
        class: &str,
        name: &str,
        proto: &str,
        args: Vec<Expr>,
    ) -> Expr {
        let m = self.m(class, name, proto);
        let ty = self.ret(m);
        Expr::synth(
            ExprKind::Call {
                recv: recv.map(Box::new),
                target: InvokeTarget::Method(m),
                kind,
                type_args: vec![],
                args,
            },
            ty,
        )
    }

    pub fn sfield(&mut self, class: &str, name: &str, ty: &str) -> Expr {
        let f = self.f(class, name, ty);
        let t = self.j(ty);
        Expr::synth(
            ExprKind::Field {
                obj: None,
                field: f,
            },
            t,
        )
    }

    pub fn ifield(&mut self, obj: Expr, class: &str, name: &str, ty: &str) -> Expr {
        let f = self.f(class, name, ty);
        let t = self.j(ty);
        Expr::synth(
            ExprKind::Field {
                obj: Some(Box::new(obj)),
                field: f,
            },
            t,
        )
    }

    /// `System.out.println(arg)` with `println(proto)`.
    pub fn println(&mut self, arg: Expr, proto: &str) -> Stmt {
        let out = self.sfield("Ljava/lang/System;", "out", "Ljava/io/PrintStream;");
        Stmt::Expr(self.call(
            InvokeKind::Virtual,
            Some(out),
            "Ljava/io/PrintStream;",
            "println",
            proto,
            vec![arg],
        ))
    }

    pub fn new_obj(&mut self, class: &str, proto: &str, args: Vec<Expr>) -> Expr {
        let ctor = self.m(class, "<init>", proto);
        let ty = self.j(class);
        Expr::synth(
            ExprKind::New {
                outer: None,
                ty: ty.clone(),
                ctor: Some(ctor),
                args,
                body: None,
            },
            ty,
        )
    }
}

// ---- free helpers ------------------------------------------------------------------------

pub fn int(v: i32) -> Expr {
    Expr::lit(Literal::Int(v), JType::INT)
}

pub fn boolean(v: bool) -> Expr {
    Expr::lit(Literal::Bool(v), JType::BOOLEAN)
}

pub fn null() -> Expr {
    Expr::lit(Literal::Null, JType::Null)
}

pub fn lit(l: Literal, ty: JType) -> Expr {
    Expr::lit(l, ty)
}

pub fn local(id: LocalId, ty: &JType) -> Expr {
    Expr::local(id, ty.clone())
}

pub fn this(ty: &JType) -> Expr {
    Expr::synth(ExprKind::This, ty.clone())
}

pub fn bin(op: JBinOp, l: Expr, r: Expr, ty: JType) -> Expr {
    Expr::synth(
        ExprKind::Binary {
            op,
            l: Box::new(l),
            r: Box::new(r),
        },
        ty,
    )
}

pub fn un(op: JUnOp, e: Expr, ty: JType) -> Expr {
    Expr::synth(ExprKind::Unary { op, e: Box::new(e) }, ty)
}

pub fn assign(target: Expr, value: Expr) -> Expr {
    let ty = target.ty.clone();
    Expr::synth(
        ExprKind::Assign {
            target: Box::new(target),
            op: None,
            value: Box::new(value),
        },
        ty,
    )
}

pub fn compound(target: Expr, op: JBinOp, value: Expr) -> Expr {
    let ty = target.ty.clone();
    Expr::synth(
        ExprKind::Assign {
            target: Box::new(target),
            op: Some(op),
            value: Box::new(value),
        },
        ty,
    )
}

pub fn cast(ty: JType, e: Expr) -> Expr {
    Expr::synth(
        ExprKind::Cast {
            ty: ty.clone(),
            e: Box::new(e),
        },
        ty,
    )
}

pub fn cond(c: Expr, t: Expr, e: Expr) -> Expr {
    let ty = t.ty.clone();
    Expr::synth(
        ExprKind::Cond {
            c: Box::new(c),
            t: Box::new(t),
            e: Box::new(e),
        },
        ty,
    )
}

pub fn index(arr: Expr, idx: Expr) -> Expr {
    let ty = arr.ty.component().cloned().unwrap_or(JType::Null);
    Expr::synth(
        ExprKind::ArrayIndex {
            arr: Box::new(arr),
            idx: Box::new(idx),
        },
        ty,
    )
}

/// `e` with provenance `(method, at)`.
pub fn at(e: Expr, method: MethodId, unit: u32) -> Expr {
    e.with_prov(Some(Provenance {
        method,
        at: CodeUnit(unit),
    }))
}

pub fn expr(e: Expr) -> Stmt {
    Stmt::Expr(e)
}

pub fn ret(e: Expr) -> Stmt {
    Stmt::Return(Some(e))
}

/// Builds a method: parameters and locals in its table, then statements.
pub struct Mb {
    pub m: MethodAst,
}

impl Mb {
    pub fn new(id: MethodId, kind: MethodKind, access: AccessFlags, ret: JType) -> Self {
        Self {
            m: MethodAst::new(id, kind, access, ret),
        }
    }

    pub fn param(&mut self, w: &mut World, ty: JType, name: &str) -> LocalId {
        let n = w.s(name);
        let id = self
            .m
            .body
            .add_local(LocalDecl::param(ty).named(n))
            .unwrap();
        self.m.params.push(JParam {
            local: id,
            annotations: vec![],
        });
        id
    }

    pub fn var(&mut self, w: &mut World, ty: JType, name: Option<&str>) -> LocalId {
        let mut d = LocalDecl::var(ty);
        if let Some(n) = name {
            d.name_hint = Some(dexrs_ast::NameHint::Dex(w.s(n)));
        }
        self.m.body.add_local(d).unwrap()
    }

    pub fn push(&mut self, s: Stmt) -> &mut Self {
        self.m.body.stmts.push(s);
        self
    }

    pub fn done(self) -> dexrs_ast::MemberAst {
        dexrs_ast::MemberAst::Method(self.m)
    }
}

pub fn field(
    id: FieldId,
    access: AccessFlags,
    ty: JType,
    init: Option<Expr>,
) -> dexrs_ast::MemberAst {
    let mut f = FieldAst::new(id, access, ty);
    f.init = init;
    dexrs_ast::MemberAst::Field(f)
}

/// `public`, `static`, ... combined.
pub fn acc(flags: &[AccessFlags]) -> AccessFlags {
    flags.iter().fold(AccessFlags::NONE, |a, f| a.with(*f))
}

pub fn decl(local: LocalId, init: Option<Expr>) -> Stmt {
    Stmt::Declare { local, init }
}

pub fn body(b: Vec<Stmt>) -> Body {
    Body {
        stmts: b,
        locals: vec![],
    }
}

pub const PUB: AccessFlags = AccessFlags::PUBLIC;
pub const PRIV: AccessFlags = AccessFlags::PRIVATE;
pub const STATIC: AccessFlags = AccessFlags::STATIC;
pub const FINAL: AccessFlags = AccessFlags::FINAL;

pub fn prim(p: Prim) -> JType {
    JType::Prim(p)
}
