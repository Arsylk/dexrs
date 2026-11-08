//! Hand-built units for the pass tests: one method of a fixture class with a body the test
//! writes, over a fixture program joined to the platform-matched class set, and the Java
//! the printer makes of it.

use std::collections::BTreeMap;

use dexrs_ast::{
    Body, ClassAst, Expr, ExprKind, JBinOp, JParam, JType, JUnOp, LocalDecl, LocalId, MemberAst,
    MethodAst, MethodKind, PrintContext, PrintOptions, Stmt, UnitAst, print_java,
};
use dexrs_idioms::{MethodThrows, Pass, Plan, PlanParts, UnitFacts, UnitId, UnitParts};
use dexrs_ir::{Fuel, InvokeTarget, MethodIr};
use dexrs_model::{AccessFlags, FieldId, InvokeKind, MethodId, Program, TypeId};
use dexrs_types::UnitSignatures;

/// A fixture program with its signatures and a plan of one unit.
pub struct Hand<'p> {
    pub program: &'p Program<'p>,
    pub plan: Plan,
    pub sigs: UnitSignatures,
    pub top: dexrs_model::ClassId,
}

/// Lifts any method of the program (the `lift_other` of the facts).
pub fn lift<'p>(program: &'p Program<'p>) -> impl Fn(MethodId) -> Option<MethodIr> + Sync + 'p {
    move |m| super::lift_one(program, m)
}

impl<'p> Hand<'p> {
    /// The program, with a plan whose one unit holds `class` (a fixture class) and whose
    /// throws table is `throws`.
    pub fn new(
        program: &'p Program<'p>,
        class: &str,
        throws: BTreeMap<MethodId, MethodThrows>,
    ) -> Self {
        let mut b = UnitSignatures::builder(program);
        for c in program.classes() {
            b.add_class(c.ty);
        }
        let symbols = program.symbols();
        for m in symbols.method_ids() {
            let kind = program
                .xrefs_to_method(m)
                .iter()
                .find_map(dexrs_model::Site::invoke_kind);
            match kind {
                Some(k) => b.add_callee(m, k),
                None => b.add_method(m),
            }
        }
        for f in symbols.field_ids() {
            b.add_field(f);
        }
        let sigs = b.finish();
        let ty = symbols.lookup_type(class).expect("class");
        let top = program.class_id(ty).expect("defined class");
        let plan = Plan::new(
            program,
            PlanParts {
                units: vec![UnitParts {
                    top,
                    classes: vec![top],
                }],
                throws,
                ..PlanParts::default()
            },
        )
        .expect("plan");
        Self {
            program,
            plan,
            sigs,
            top,
        }
    }

    pub fn facts<'a>(
        &'a self,
        lift: &'a (dyn Fn(MethodId) -> Option<MethodIr> + Sync),
    ) -> UnitFacts<'a> {
        UnitFacts {
            program: self.program,
            plan: &self.plan,
            sigs: &self.sigs,
            methods: &[],
            lift_other: lift,
            unit: UnitId(0),
        }
    }

    pub fn ty(&self, desc: &str) -> TypeId {
        self.program
            .symbols()
            .lookup_type(desc)
            .unwrap_or_else(|| panic!("type {desc}"))
    }

    pub fn class(&self, desc: &str) -> JType {
        JType::class(self.ty(desc))
    }

    pub fn m(&self, desc: &str) -> MethodId {
        self.program
            .symbols()
            .lookup_method_desc(desc)
            .unwrap_or_else(|| panic!("method {desc}"))
    }

    pub fn f(&self, desc: &str) -> FieldId {
        self.program
            .symbols()
            .lookup_field_desc(desc)
            .unwrap_or_else(|| panic!("field {desc}"))
    }

    pub fn string(&self) -> JType {
        self.class("Ljava/lang/String;")
    }

    pub fn s(&self, v: &str) -> Expr {
        Expr::lit(dexrs_ast::Literal::string(v), self.string())
    }

    /// A unit of the plan's class holding `method` (an existing method of it, re-declared)
    /// with parameters `params`, more locals `vars`, return type `ret` and body `stmts`.
    pub fn unit(
        &self,
        method: MethodId,
        kind: MethodKind,
        ret: JType,
        params: Vec<JType>,
        vars: Vec<JType>,
        stmts: Vec<Stmt>,
    ) -> UnitAst {
        let def = self.program.class_by_id(self.top);
        let mut class = ClassAst::new(self.top, def.ty, def.access);
        class.superclass = def.superclass.map(JType::class);
        let access = if kind.is_static() {
            AccessFlags(AccessFlags::PUBLIC.0 | AccessFlags::STATIC.0)
        } else {
            AccessFlags::PUBLIC
        };
        let mut m = MethodAst::new(method, kind, access, ret);
        let mut body = Body::new();
        for p in params {
            let l = body.add_local(LocalDecl::param(p)).unwrap();
            m.params.push(JParam {
                local: l,
                annotations: Vec::new(),
            });
        }
        for v in vars {
            body.add_local(LocalDecl::var(v));
        }
        body.stmts = stmts;
        m.body = body;
        class.members.push(MemberAst::Method(m));
        UnitAst {
            top: self.top,
            classes: vec![class],
        }
    }

    /// The Java of `unit`.
    pub fn java(&self, unit: &UnitAst) -> String {
        let options = PrintOptions::default();
        let ctx = PrintContext {
            symbols: self.program.symbols(),
            aliases: self.plan.aliases(),
            env: self.plan.env(),
            options: &options,
        };
        print_java(unit, &ctx).text
    }
}

/// Runs the expression pass named `name` (or legalise) once over `unit`.
pub fn run(name: &str, unit: &mut UnitAst, facts: &UnitFacts<'_>) -> bool {
    let pass: &dyn Pass = if name == dexrs_idioms::LEGALISE {
        dexrs_idioms::expr::legalise().expect("legalise")
    } else {
        dexrs_idioms::expr::passes()
            .into_iter()
            .find(|p| p.name() == name)
            .unwrap_or_else(|| panic!("pass {name}"))
    };
    pass.run(unit, facts, &mut Fuel::new(10_000_000))
}

/// The statements of the one method of `unit`.
pub fn body(unit: &UnitAst) -> &[Stmt] {
    for m in &unit.classes[0].members {
        if let MemberAst::Method(m) = m {
            return &m.body.stmts;
        }
    }
    panic!("no method");
}

// ---------------------------------------------------------------------------------------
// Builders

pub fn local(i: u32, ty: JType) -> Expr {
    Expr::local(LocalId(i), ty)
}

pub fn int(v: i32) -> Expr {
    Expr::lit(dexrs_ast::Literal::Int(v), JType::INT)
}

pub fn call(m: MethodId, kind: InvokeKind, recv: Option<Expr>, args: Vec<Expr>, ty: JType) -> Expr {
    Expr::synth(
        ExprKind::Call {
            recv: recv.map(Box::new),
            target: InvokeTarget::Method(m),
            kind,
            type_args: Vec::new(),
            args,
        },
        ty,
    )
}

pub fn new_obj(ty: JType, ctor: MethodId, args: Vec<Expr>) -> Expr {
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

pub fn assign(t: Expr, v: Expr) -> Stmt {
    let ty = t.ty.clone();
    Stmt::Expr(Expr::synth(
        ExprKind::Assign {
            target: Box::new(t),
            op: None,
            value: Box::new(v),
        },
        ty,
    ))
}

pub fn declare(l: u32, init: Expr) -> Stmt {
    Stmt::Declare {
        local: LocalId(l),
        init: Some(init),
    }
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

pub fn inc(e: Expr) -> Stmt {
    let ty = e.ty.clone();
    Stmt::Expr(Expr::synth(
        ExprKind::Unary {
            op: JUnOp::PostInc,
            e: Box::new(e),
        },
        ty,
    ))
}

pub fn index(arr: Expr, idx: Expr, ty: JType) -> Expr {
    Expr::synth(
        ExprKind::ArrayIndex {
            arr: Box::new(arr),
            idx: Box::new(idx),
        },
        ty,
    )
}
