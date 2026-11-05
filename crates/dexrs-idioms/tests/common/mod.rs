//! Shared helpers of the integration tests: a fixture program joined to the
//! platform-matched class set, the unit signatures of everything it names, an empty plan,
//! and short builders for expressions over its ids.

#![allow(dead_code, reason = "each test file uses part of the helpers")]
#![allow(
    clippy::print_stderr,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test support: a skip is reported on stderr, and failures are the test's"
)]

use std::sync::LazyLock;

use dexrs_ast::{Expr, ExprKind, JBinOp, JType, JTypeArg, JUnOp, Literal, LocalDecl, LocalId};
use dexrs_container::Artifact;
use dexrs_idioms::{Plan, PlanParts, UnitFacts, UnitId};
use dexrs_ir::{InvokeTarget, MethodIr};
use dexrs_model::{ClassSet, FieldId, InvokeKind, MethodId, Program, Role, TypeId};
use dexrs_types::UnitSignatures;

/// The platform-matched class set of `docs/DECOMPILE.md` §3, `None` (with the reason
/// printed) when its inputs are missing.
pub fn class_set(test: &str) -> Option<&'static ClassSet> {
    static SET: LazyLock<Option<ClassSet>> = LazyLock::new(|| {
        let path = dexrs_testkit::platform_class_set_or_skip("dexrs-idioms tests")?;
        let bytes = std::fs::read(path).expect("read the class set");
        Some(ClassSet::from_bytes(bytes).expect("parse the class set"))
    });
    let set = SET.as_ref();
    if set.is_none() {
        eprintln!("skipping {test}: no platform class set");
    }
    set
}

/// Runs `f` over fixture `fixture` (`fixtures/dex/<fixture>.dex`) joined to the platform
/// class set, finished and indexed; `None` when the class set is missing.
pub fn with_program<R>(fixture: &str, test: &str, f: impl FnOnce(&Program<'_>) -> R) -> Option<R> {
    let path = dexrs_testkit::fixtures_dir().join(format!("{fixture}.dex"));
    with_program_at(&path, test, f)
}

/// [`with_program`] over the DEX file or APK at `path`.
pub fn with_program_at<R>(
    path: &std::path::Path,
    test: &str,
    f: impl FnOnce(&Program<'_>) -> R,
) -> Option<R> {
    let set = class_set(test)?;
    let artifact = Artifact::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(set).expect("framework");
    for e in &entries {
        let dex = e.open().expect("open entry");
        program
            .add_dex(&e.to_string(), dex, Role::Primary)
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    Some(f(&program))
}

/// A lifter that lifts nothing.
pub fn no_lift(_: MethodId) -> Option<MethodIr> {
    None
}

/// A program with its signatures and an empty plan.
pub struct World<'p> {
    pub program: &'p Program<'p>,
    pub plan: Plan,
    pub sigs: UnitSignatures,
}

impl<'p> World<'p> {
    /// Signatures of every class the program defines and every member it defines or names
    /// (each callee with the kind of its first invoke site).
    pub fn new(program: &'p Program<'p>) -> Self {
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
        let plan = Plan::new(program, PlanParts::default()).expect("plan");
        Self {
            program,
            plan,
            sigs,
        }
    }

    pub fn facts(&self) -> UnitFacts<'_> {
        UnitFacts {
            program: self.program,
            plan: &self.plan,
            sigs: &self.sigs,
            methods: &[],
            lift_other: &no_lift,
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

    pub fn generic(&self, desc: &str, args: Vec<JTypeArg>) -> JType {
        JType::generic(self.ty(desc), args)
    }

    /// `Lc;->name(..)r`.
    pub fn method(&self, desc: &str) -> MethodId {
        self.program
            .symbols()
            .lookup_method_desc(desc)
            .unwrap_or_else(|| panic!("method {desc}"))
    }

    /// `Lc;->name:t`.
    pub fn field(&self, desc: &str) -> FieldId {
        self.program
            .symbols()
            .lookup_field_desc(desc)
            .unwrap_or_else(|| panic!("field {desc}"))
    }

    pub fn string(&self) -> JType {
        self.class("Ljava/lang/String;")
    }

    pub fn object(&self) -> JType {
        self.class("Ljava/lang/Object;")
    }
}

/// `List<String>`-style argument.
pub fn arg(t: JType) -> JTypeArg {
    JTypeArg::Type(t)
}

/// A local table with these types.
pub fn locals(types: &[JType]) -> Vec<LocalDecl> {
    types.iter().map(|t| LocalDecl::var(t.clone())).collect()
}

pub fn local(i: u32, locals: &[LocalDecl]) -> Expr {
    Expr::local(LocalId(i), locals[i as usize].ty.clone())
}

pub fn int(v: i32) -> Expr {
    Expr::lit(Literal::Int(v), JType::INT)
}

pub fn long(v: i64) -> Expr {
    Expr::lit(Literal::Long(v), JType::LONG)
}

pub fn boolean(v: bool) -> Expr {
    Expr::lit(Literal::Bool(v), JType::BOOLEAN)
}

pub fn null() -> Expr {
    Expr::lit(Literal::Null, JType::Null)
}

pub fn string_lit(w: &World<'_>, s: &str) -> Expr {
    Expr::lit(Literal::string(s), w.string())
}

/// A call; `ty` is what the structurer would have recorded (the descriptor's type).
pub fn call(recv: Option<Expr>, m: MethodId, kind: InvokeKind, args: Vec<Expr>, ty: JType) -> Expr {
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

pub fn field(obj: Option<Expr>, f: FieldId, ty: JType) -> Expr {
    Expr::synth(
        ExprKind::Field {
            obj: obj.map(Box::new),
            field: f,
        },
        ty,
    )
}

pub fn bin(op: JBinOp, l: Expr, r: Expr) -> Expr {
    Expr::synth(
        ExprKind::Binary {
            op,
            l: Box::new(l),
            r: Box::new(r),
        },
        JType::Null,
    )
}

pub fn un(op: JUnOp, e: Expr) -> Expr {
    Expr::synth(ExprKind::Unary { op, e: Box::new(e) }, JType::Null)
}

pub fn cond(c: Expr, t: Expr, e: Expr) -> Expr {
    Expr::synth(
        ExprKind::Cond {
            c: Box::new(c),
            t: Box::new(t),
            e: Box::new(e),
        },
        JType::Null,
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
