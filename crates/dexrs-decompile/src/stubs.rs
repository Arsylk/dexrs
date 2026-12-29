//! Bodies of the listing and bytecode tiers (`docs/DECOMPILE.md` §11).
//!
//! The method's IR listing (tier 3) or its smali (tier 4; when that fails, the error and
//! the code item's code units in hex) goes into a comment (in a Kotlin unit the method's
//! Java form instead, when it has one, [`crate::java_forms`]), followed by a body that keeps
//! the class compilable:
//!
//! - a method throws `new UnsupportedOperationException("dex-rs: <reason>")`;
//! - a constructor (not of an enum or record) first calls an accessible `super(..)` with
//!   every argument cast to its parameter type as the class sees it through its generic
//!   superclass (to its erasure when the class prints its header raw), then `if (true) {
//!   throw ..; }`;
//! - an enum constructor and a record's canonical constructor only throw; another record
//!   constructor calls the canonical one through `this(..)` first;
//! - a static initialiser is `static { if (true) { throw ..; } }`.
//!
//! The constructor `docs/DECOMPILE.md` §9 synthesises for a class R8 left without one calls
//! the same `super(..)`. Which classes get one, and the `throws` clause of each, is decided
//! once for the program at plan time ([`synthesised_table`]), so that a chain of such classes
//! is walked once, not again from each subclass, and a class and its subclasses agree.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use dexrs_ast::{
    Body, CtorKind, Expr, ExprKind, JParam, JType, Literal, LocalDecl, MethodAst, MethodKind, Stmt,
    SynthMethodAst, Tier,
};
use dexrs_idioms::{IdiomTarget, PassedCtor, Plan};
use dexrs_ir::{ConstValue, EdgeKind, Fuel, MethodIr, Op, Terminator};
use dexrs_model::{ClassDef, ClassId, MethodDef, MethodId, Program, Subtype, TypeId};

use crate::driver::{ClassInfo, Cx, MethodState};
use crate::names::{default_value, jtype_of, string_lit};

/// What kind of body a stub needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    /// A method: it throws.
    Method,
    /// A static initialiser: `if (true) { throw ..; }`.
    StaticInit,
    /// A constructor of an ordinary class: `super(..)`, then `if (true) { throw ..; }`.
    Ctor,
    /// An enum constructor or a record's canonical constructor: it only throws.
    ThrowOnly,
    /// A record constructor that is not canonical: `this(..)` to the canonical one with
    /// these parameter types, then `if (true) { throw ..; }`.
    RecordCtor(Option<MethodId>, Vec<JType>),
}

/// The stub shape of method `m` of class `info`.
pub(crate) fn shape_of(cx: &Cx<'_, '_>, info: &ClassInfo<'_>, m: &MethodAst) -> Shape {
    match m.kind {
        MethodKind::StaticInit => Shape::StaticInit,
        MethodKind::Instance | MethodKind::Static => Shape::Method,
        MethodKind::Constructor => {
            if info.def.access.is_enum() || cx.is_enum_base(info.def.superclass) {
                Shape::ThrowOnly
            } else if let Some(record) = &info.record {
                if record.canonical == Some(m.id) {
                    Shape::ThrowOnly
                } else {
                    Shape::RecordCtor(record.canonical, record.component_types.clone())
                }
            } else {
                Shape::Ctor
            }
        }
    }
}

/// The marker of a constructor a packer hollowed ([`hollowed`]), its placeholder's comment,
/// after `dex-rs: `.
pub(crate) const HOLLOWED: &str = "body removed by the packer";

/// Whether constructor `ir` (lifted from its code, not cleaned) is one a packer hollowed
/// (`docs/DECOMPILE.md` §11): its code reaches a `return` from the entry through ordinary
/// edges (no exception edge) and only instructions after which ART's verifier always goes
/// on (constants other than class, method handle and method type ones, phis, unary,
/// binary and compare operations), so it returns without calling a constructor on `this`,
/// which the verifier rejects in every class but `java.lang.Object` (the caller excludes
/// it). The method cannot run as it is: the packer restores its code at run time.
pub(crate) fn hollowed(ir: &MethodIr) -> bool {
    let mut seen = vec![false; ir.blocks.len()];
    let mut work = vec![ir.entry];
    while let Some(b) = work.pop() {
        let Some(slot) = seen.get_mut(b.index()) else {
            return false;
        };
        if std::mem::replace(slot, true) {
            continue;
        }
        let Some(block) = ir.blocks.get(b.index()) else {
            return false;
        };
        let goes_on = block.insts.iter().all(|&i| {
            ir.insts.get(i.index()).is_some_and(|inst| match &inst.op {
                Op::Const { value, .. } => !matches!(
                    value,
                    ConstValue::Class(_) | ConstValue::MethodHandle(_) | ConstValue::MethodType(_)
                ),
                Op::Phi { .. } | Op::Unary { .. } | Op::Binary { .. } | Op::Compare { .. } => true,
                _ => false,
            })
        });
        if !goes_on {
            continue;
        }
        match block.term {
            Terminator::Return(_) => return true,
            Terminator::Unreachable => continue,
            _ => {}
        }
        work.extend(
            block
                .succs
                .iter()
                .filter(|e| !matches!(e.edge, EdgeKind::Catch(_)))
                .map(|e| e.block),
        );
    }
    false
}

/// Counts methods in `dex_bytes` whose bodies a packer hollowed (`docs/DECOMPILE.md` §11):
/// methods rejected by ART's hard verifier checks during lifting, and constructors (outside
/// `java.lang.Object`) that return without calling a superclass or sibling constructor.
/// Returns `None` if `dex_bytes` cannot be opened as a DEX file.
#[must_use]
pub fn count_hollowed_dex_methods(dex_bytes: &[u8]) -> Option<u64> {
    let dex = dexrs_format::Dex::open(dex_bytes).ok()?;
    let mut program = dexrs_model::Program::new();
    program
        .add_dex("recovered.dex", dex, dexrs_model::Role::Primary)
        .ok()?;
    program.finish().ok()?;
    let lift_budget = crate::Budgets::default().lift;
    let syms = program.symbols();
    let mut count = 0u64;
    for cd in program.classes() {
        let is_java_object = syms.type_desc(cd.ty) == "Ljava/lang/Object;";
        let Some(dex) = program.get_dex(cd.dex) else {
            continue;
        };
        for md in &cd.methods {
            let Some(off) = md.code else {
                continue;
            };
            let Ok(code) = dex.code(off) else {
                continue;
            };
            let mut fuel = dexrs_ir::Fuel::new(lift_budget);
            match dexrs_lift::lift(&program, cd.dex, cd, md, &code, &mut fuel) {
                Ok(ir) => {
                    if !is_java_object
                        && syms
                            .get_method(md.id)
                            .and_then(|ms| syms.get_string(ms.name))
                            == Some("<init>")
                        && hollowed(&ir)
                    {
                        count = count.saturating_add(1);
                    }
                }
                Err(e) if e.verifier_rejects() => {
                    count = count.saturating_add(1);
                }
                Err(_) => {}
            }
        }
    }
    Some(count)
}

/// The reason text a stub's exception carries.
fn reason_text(st: &MethodState) -> String {
    st.reasons
        .last()
        .cloned()
        .unwrap_or_else(|| "fallback".to_owned())
}

/// Fills `body` (holding the parameters already) with the stub of `shape` for method
/// `m` at the state's tier, and the Java form, listing or smali comment; `generic` says whether the
/// class prints its generic header (a constructor's `super(..)` defaults are cast through it
/// only then, [`SuperCtor::call`]).
pub(crate) fn fill(
    cx: &Cx<'_, '_>,
    info: &ClassInfo<'_>,
    m: &mut MethodAst,
    body: &mut Body,
    shape: Shape,
    st: &MethodState,
    generic: bool,
) {
    if st.hollowed {
        fill_hollowed(cx, info, m, body, shape, generic);
        return;
    }
    let reason = reason_text(st);
    let comment = match (cx.java_form(st.id), st.tier) {
        (Some(java), _) => java.to_owned(),
        (None, Tier::Listing) => cx.listing(st.id),
        (None, _) => cx.smali(info, st.id),
    };
    m.tier = if st.tier < Tier::Listing {
        Tier::Bytecode
    } else {
        st.tier
    };
    let throw = throw_stmt(cx, &reason);
    let guarded = Stmt::If {
        cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
        then: vec![throw.clone()],
        else_: Vec::new(),
    };
    let mut stmts = vec![Stmt::Comment(comment.into())];
    if cx.target == IdiomTarget::Kotlin {
        // Kotlin's constructor call stands in the header: what precedes it does not print,
        // and the `throw` needs no guard after it.
        let call = match &shape {
            Shape::Ctor => Some(super_call(cx, info, generic)),
            Shape::RecordCtor(canonical, types) => {
                Some(record_this_call(cx, info, *canonical, types))
            }
            Shape::Method | Shape::StaticInit | Shape::ThrowOnly => None,
        };
        if let Some(call) = call {
            stmts.insert(0, call);
            stmts.push(throw);
            body.stmts = stmts;
            return;
        }
    }
    match shape {
        Shape::Method | Shape::ThrowOnly => stmts.push(throw),
        Shape::StaticInit => stmts.push(guarded),
        Shape::Ctor => {
            stmts.push(super_call(cx, info, generic));
            stmts.push(guarded);
        }
        Shape::RecordCtor(canonical, types) => {
            stmts.push(record_this_call(cx, info, canonical, &types));
            stmts.push(guarded);
        }
    }
    body.stmts = stmts;
}

/// A non-canonical record constructor's `this(<cast defaults>)` to the canonical one, whose
/// parameter types are `types`.
fn record_this_call(
    cx: &Cx<'_, '_>,
    info: &ClassInfo<'_>,
    canonical: Option<MethodId>,
    types: &[JType],
) -> Stmt {
    let same_arity = info
        .def
        .methods
        .iter()
        .filter(|d| Some(d.id) != canonical && arity(cx, d.id) == Some(types.len()))
        .count();
    Stmt::CtorCall {
        kind: CtorKind::This,
        outer: None,
        ctor: canonical,
        args: default_args(types, same_arity > 0 && is_ctor(cx, canonical)),
        implicit: false,
    }
}

/// Fills `body` with the placeholder of a method a packer hollowed (`docs/DECOMPILE.md` §11):
/// the marker comment, then:
/// - for a constructor, the stub's constructor call (`super(<cast defaults>)`, a record
///   constructor's `this(..)`, none for an enum's), followed by `if (true) { throw ..; }`
///   with the marker as the reason only when the class declares a final instance field (whose
///   definite assignment javac checks) or is a record;
/// - for a static initialiser, `if (true) { throw ..; }`;
/// - for an ordinary method, `throw ..;`.
fn fill_hollowed(
    cx: &Cx<'_, '_>,
    info: &ClassInfo<'_>,
    m: &mut MethodAst,
    body: &mut Body,
    shape: Shape,
    generic: bool,
) {
    m.tier = Tier::Bytecode;
    m.hollowed = true;
    let mut stmts = vec![Stmt::Comment(format!("dex-rs: {HOLLOWED}").into())];
    let guarded = || Stmt::If {
        cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
        then: vec![throw_stmt(cx, HOLLOWED)],
        else_: Vec::new(),
    };
    let mut blank_finals = info.record.is_some()
        || info
            .def
            .fields
            .iter()
            .any(|f| !f.is_static && f.access.is_final());
    match shape {
        Shape::Ctor => {
            stmts.push(super_call(cx, info, generic));
            if blank_finals {
                stmts.push(guarded());
            }
        }
        Shape::RecordCtor(canonical, types) => {
            stmts.push(record_this_call(cx, info, canonical, &types));
            blank_finals = true;
            if blank_finals {
                stmts.push(guarded());
            }
        }
        Shape::ThrowOnly => {
            if blank_finals {
                stmts.push(guarded());
            }
        }
        Shape::StaticInit => stmts.push(guarded()),
        Shape::Method => stmts.push(throw_stmt(cx, HOLLOWED)),
    }
    body.stmts = stmts;
}

/// `throw new UnsupportedOperationException("dex-rs: <reason>");`, or with another
/// unchecked exception class when the program interns no `UnsupportedOperationException`,
/// or `throw null;` when it interns none of them.
pub(crate) fn throw_stmt(cx: &Cx<'_, '_>, reason: &str) -> Stmt {
    let s = cx.program.symbols();
    let text = format!("dex-rs: {reason}");
    let e = match cx.known.uoe {
        Some(ty) => Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(ty),
                ctor: cx.known.uoe_ctor,
                args: vec![string_lit(s, &text)],
                body: None,
            },
            JType::class(ty),
        ),
        None => Expr::lit(Literal::Null, JType::Null),
    };
    Stmt::Throw(e)
}

/// The text of what the constructor synthesised for a class without one throws
/// (`docs/DECOMPILE.md` §9), after `dex-rs: `.
const NO_CONSTRUCTOR: &str = "no constructor in the input";

/// `throw new AssertionError("dex-rs: no constructor in the input");`, the end of the
/// constructor synthesised for a class without one; [`throw_stmt`]'s exception with the
/// same text when the program does not intern `java.lang.AssertionError` (it has no
/// framework class set).
pub(crate) fn no_constructor_throw(cx: &Cx<'_, '_>) -> Stmt {
    let Some(ty) = cx.known.assertion_error else {
        return throw_stmt(cx, NO_CONSTRUCTOR);
    };
    let text = format!("dex-rs: {NO_CONSTRUCTOR}");
    Stmt::Throw(Expr::synth(
        ExprKind::New {
            outer: None,
            ty: JType::class(ty),
            ctor: cx.known.assertion_error_ctor,
            args: vec![string_lit(cx.program.symbols(), &text)],
            body: None,
        },
        JType::class(ty),
    ))
}

/// `throw new AbstractMethodError();`, what calling a method a class lacks does.
pub(crate) fn abstract_method_throw(cx: &Cx<'_, '_>) -> Stmt {
    let Some(ty) = cx.known.abstract_method_error else {
        return throw_stmt(cx, "abstract method not implemented in the input");
    };
    Stmt::Throw(Expr::synth(
        ExprKind::New {
            outer: None,
            ty: JType::class(ty),
            ctor: None,
            args: Vec::new(),
            body: None,
        },
        JType::class(ty),
    ))
}

/// An accessible `super(..)` call of class `info`'s superclass with cast default
/// arguments: the accessible constructor with the fewest parameters, in id or descriptor
/// order; `super()` when the superclass has no constructor the program can name. `generic`
/// says whether the class prints its generic header ([`SuperCtor::call`]).
fn super_call(cx: &Cx<'_, '_>, info: &ClassInfo<'_>, generic: bool) -> Stmt {
    View::of(cx)
        .in_unit(info.def)
        .best
        .map_or_else(|| ctor_call(None, &[], &[], 0), |b| b.call(cx, generic))
}

/// `super(<defaults>)` of constructor `ctor` with parameters `params` (as the class sees
/// them through its generic superclass: `seen`, else their erasures), the defaults cast
/// when `rivals` other constructors have as many parameters.
fn ctor_call(
    ctor: Option<MethodId>,
    params: &[JType],
    seen: &[Option<JType>],
    rivals: usize,
) -> Stmt {
    Stmt::CtorCall {
        kind: CtorKind::Super,
        outer: None,
        ctor,
        args: seen_default_args(params, seen, rivals > 0),
        implicit: false,
    }
}

/// The body of the constructor synthesised for class `info`, which the input
/// leaves without one (`docs/DECOMPILE.md` §9: R8 removes every constructor of a class it
/// proves never instantiated), and its `throws` clause: the stub's `super(<cast
/// defaults>)` of [`super_call`]'s choice (`generic` as there), then `throw`ing `exception`
/// (`throw new AssertionError("dex-rs: no constructor in the input")`), declaring what that
/// superclass constructor declares (nothing calls the constructor, so the clause only has
/// to let it compile). A superclass R8 left without a constructor either offers the one
/// this rule synthesises for it, `super()` with its clause. `None` when javac's default
/// constructor compiles, the superclass having an accessible constructor without
/// parameters that declares no checked exception, or when no superclass constructor is
/// accessible or the superclass is unknown: there is then nothing better to print than
/// the default. When the plan holds the program's decisions ([`synthesised_table`]) the
/// class gets one only when the plan says so, which is what its subclasses read.
pub(crate) fn synthesised_ctor(
    cx: &Cx<'_, '_>,
    info: &ClassInfo<'_>,
    exception: Stmt,
    generic: bool,
) -> Option<(Vec<Stmt>, Vec<TypeId>)> {
    let v = View::of(cx);
    if v.plan.has_synthesised_ctors() && v.plan.synthesised_ctor(info.def.id).is_none() {
        return None;
    }
    let best = synthesised_choice(v.in_unit(info.def))?;
    Some((vec![best.call(cx, generic), exception], best.throws))
}

/// The constructor class `info` prints for `passed`, a superclass constructor the program
/// runs directly on new instances of the class (`docs/DECOMPILE.md` §9, "Constructors R8
/// removed"): `C(params) { super(params); }`, with that constructor's parameter types as the
/// class sees them through its generic superclass when it prints its generic header
/// (`generic`), else their erasures, and its `throws` clause. The instruction runs none of
/// the class's own code, so a blank final field keeps its default value, which Java makes
/// the constructor assign.
pub(crate) fn passed_ctor(
    cx: &Cx<'_, '_>,
    info: &ClassInfo<'_>,
    passed: &PassedCtor,
    generic: bool,
) -> SynthMethodAst {
    let s = cx.program.symbols();
    let mut out =
        SynthMethodAst::constructor(dexrs_ast::MemberKey::Class(info.def.id), passed.access);
    let seen = if generic && passed.params.iter().any(|&t| s.is_reference(t)) {
        dexrs_idioms::seen_super_ctor_params(
            cx.program,
            cx.plan.hierarchy().map(|h| &h.decls),
            info.def.ty,
            passed.ctor,
            &mut Fuel::new(SEEN_FUEL),
        )
    } else {
        Vec::new()
    };
    let mut args = Vec::with_capacity(passed.params.len());
    for (i, &t) in passed.params.iter().enumerate() {
        let erased = jtype_of(s, t);
        let ty = seen
            .get(i)
            .and_then(Option::as_ref)
            .filter(|x| erased.is_reference() && x.is_reference())
            .cloned()
            .unwrap_or(erased);
        let Some(local) = out.body.add_local(LocalDecl::param(ty.clone())) else {
            break;
        };
        out.params.push(JParam {
            local,
            annotations: Vec::new(),
        });
        args.push(Expr::local(local, ty));
    }
    out.body.stmts.push(Stmt::CtorCall {
        kind: CtorKind::Super,
        outer: None,
        ctor: Some(passed.ctor),
        implicit: args.is_empty() && info.def.superclass == Some(cx.program.object_type()),
        args,
    });
    for f in &info.def.fields {
        if f.is_static || !f.access.is_final() {
            continue;
        }
        let Some(ty) = s.get_field(f.id).map(|x| jtype_of(s, x.ty)) else {
            continue;
        };
        let target = Expr::synth(
            ExprKind::Field {
                obj: Some(Box::new(Expr::synth(
                    ExprKind::This,
                    JType::class(info.def.ty),
                ))),
                field: f.id,
            },
            ty.clone(),
        );
        out.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(target),
                op: None,
                value: Box::new(blank_value(&ty)),
            },
            ty,
        )));
    }
    out.throws = View::of(cx)
        .ctor_throws(passed.ctor)
        .into_iter()
        .map(JType::class)
        .collect();
    out
}

/// The value a field of type `ty` has before anything assigns it.
fn blank_value(ty: &JType) -> Expr {
    if ty.is_primitive() {
        default_value(ty)
    } else {
        Expr::lit(Literal::Null, JType::Null)
    }
}

/// The superclass constructor the constructor synthesised for a class calls, of the class's
/// candidates `ctors`: `None` when javac's default constructor compiles or nothing better
/// can be printed ([`synthesised_ctor`]).
fn synthesised_choice(ctors: SuperCtors) -> Option<SuperCtor> {
    let SuperCtors { best, plain } = ctors;
    best.filter(|b| !plain && b.rank <= ACCESSIBLE)
}

/// How many superclasses without a constructor a class may have above it (up to the chain's
/// top, whose superclass has a constructor or is not a program class) for the constructor
/// `docs/DECOMPILE.md` §9 synthesises for it to be decided: a class with more, or on or below
/// a cycle of such classes, counts as getting none, and so does every class below it. This
/// is the answer of following at most that many such superclasses up from the class itself.
const MAX_SYNTHESISED_CHAIN: u32 = 64;

/// The constructors `docs/DECOMPILE.md` §9 synthesises for the classes R8 left without one,
/// decided once for the whole program at plan time ([`Plan::with_synthesised_ctors`]): every
/// class that gets one, with that constructor's `throws` clause. A class gets one under the
/// skeleton's conditions (`skeleton::synthesised_ctor`: not an interface, a record, an enum
/// or an enum constant's body; no constructor of its own) by the same choice
/// ([`synthesised_choice`]), a superclass without a constructor offering the one decided for
/// it, so the class and its subclasses agree. Each class is decided after its superclass,
/// along an iterative walk up each chain of superclasses without a constructor that stops
/// at the first class already decided; every class's constructors are listed once. The
/// cost is linear in the classes and their methods however long the chains are or however
/// many classes extend one; a chain longer than [`MAX_SYNTHESISED_CHAIN`] and a cycle end
/// in classes that get none.
pub(crate) fn synthesised_table(
    program: &Program<'_>,
    plan: &Plan,
) -> BTreeMap<ClassId, Box<[TypeId]>> {
    let v = View { program, plan };
    let mut chains = Chains::default();
    for def in program.classes() {
        chains.resolve(v, def);
    }
    chains
        .state
        .into_iter()
        .filter_map(|(c, st)| match st {
            Decision::Decided {
                throws: Some(t), ..
            } => Some((c, t.into_boxed_slice())),
            _ => None,
        })
        .collect()
}

/// What [`synthesised_table`] knows about a class it reached.
enum Decision {
    /// On the walk being resolved.
    OnChain,
    /// Decided: how many superclasses without a constructor it has above it (`u32::MAX` on a
    /// cycle) and the `throws` clause of the constructor it gets, `None` for none.
    Decided {
        height: u32,
        throws: Option<Vec<TypeId>>,
    },
}

/// The memo of [`synthesised_table`].
#[derive(Default)]
struct Chains<'d> {
    /// The constructors of each class asked about as a superclass, in declaration order.
    ctors: BTreeMap<ClassId, Vec<&'d MethodDef>>,
    /// The decision for each class reached.
    state: BTreeMap<ClassId, Decision>,
}

impl<'d> Chains<'d> {
    /// The constructors of class `def`, listed once.
    fn ctors(&mut self, program: &Program<'_>, def: &'d ClassDef) -> &[&'d MethodDef] {
        self.ctors
            .entry(def.id)
            .or_insert_with(|| ctors_of(program, def).collect())
    }

    /// Whether class `def` may get a synthesised constructor: it has none of its own and is
    /// not a class that never gets one.
    fn may_get_one(&self, v: View<'_, '_>, def: &ClassDef) -> bool {
        if never_synthesised(v.program, def) || !v.plan.passed_ctors(def.id).is_empty() {
            return false;
        }
        match self.ctors.get(&def.id) {
            Some(list) => list.is_empty(),
            None => !has_ctor(v.program, def),
        }
    }

    /// The `throws` clause of the constructor decided for class `def`, `None` when it gets
    /// none or is not decided.
    fn throws_of(&self, def: &ClassDef) -> Option<Vec<TypeId>> {
        match self.state.get(&def.id) {
            Some(Decision::Decided { throws, .. }) => throws.clone(),
            _ => None,
        }
    }

    /// Decides class `start` and the superclasses without a constructor above it that are not
    /// decided yet, top first.
    fn resolve(&mut self, v: View<'d, '_>, start: &'d ClassDef) {
        if self.state.contains_key(&start.id) || !self.may_get_one(v, start) {
            return;
        }
        let mut chain: Vec<&'d ClassDef> = Vec::new();
        let mut cur = start;
        // The height of the last class of the walk.
        let top = loop {
            self.state.insert(cur.id, Decision::OnChain);
            chain.push(cur);
            let Some(sup) = cur.superclass.and_then(|t| v.program.class(t)) else {
                break 0;
            };
            if !self.ctors(v.program, sup).is_empty() {
                break 0;
            }
            match self.state.get(&sup.id) {
                Some(Decision::Decided { height, .. }) => break height.saturating_add(1),
                Some(Decision::OnChain) => break u32::MAX,
                None => {}
            }
            if !self.may_get_one(v, sup) {
                self.state.insert(
                    sup.id,
                    Decision::Decided {
                        height: 0,
                        throws: None,
                    },
                );
                break 1;
            }
            cur = sup;
        };
        let mut height = top;
        while let Some(c) = chain.pop() {
            let throws = if height > MAX_SYNTHESISED_CHAIN {
                None
            } else {
                let sup = c.superclass.and_then(|t| v.program.class(t));
                let ctors = sup.map_or_else(Vec::new, |d| self.ctors(v.program, d).to_vec());
                let ctors = v.super_ctors(c, &ctors, |d| self.throws_of(d));
                synthesised_choice(ctors).map(|b| b.throws)
            };
            self.state
                .insert(c.id, Decision::Decided { height, throws });
            height = height.saturating_add(1);
        }
    }
}

/// The constructors class `def` declares, in declaration order.
pub(crate) fn ctors_of<'d>(
    program: &Program<'_>,
    def: &'d ClassDef,
) -> impl Iterator<Item = &'d MethodDef> {
    let s = program.symbols();
    def.methods
        .iter()
        .filter(move |m| s.get_method(m.id).and_then(|x| s.get_string(x.name)) == Some("<init>"))
}

/// Whether class `def` declares a constructor.
pub(crate) fn has_ctor(program: &Program<'_>, def: &ClassDef) -> bool {
    ctors_of(program, def).next().is_some()
}

/// Whether class `def` never gets a synthesised constructor, whatever its superclass offers:
/// an interface, a record, an enum or an enum constant's body.
pub(crate) fn never_synthesised(program: &Program<'_>, def: &ClassDef) -> bool {
    def.access.is_interface()
        || is_record_class(program, def)
        || crate::skeleton::extends_an_enum_of(
            program,
            program.symbols().lookup_type("Ljava/lang/Enum;"),
            def,
        )
}

/// Whether class `def`'s superclass makes it a record (`java.lang.Record`, or R8's
/// `RecordTag`), as the driver's record shape requires.
fn is_record_class(program: &Program<'_>, def: &ClassDef) -> bool {
    let s = program.symbols();
    def.superclass.is_some_and(|sup| {
        matches!(
            s.type_desc(sup),
            "Ljava/lang/Record;" | "Lcom/android/tools/r8/RecordTag;"
        )
    })
}

/// The worst rank of [`View::super_ctors`] at which a constructor is accessible from the
/// subclass.
const ACCESSIBLE: u8 = 1;

/// The superclass constructor a stub calls: one candidate of [`View::super_ctors`].
struct SuperCtor {
    /// The constructor, `None` for a framework one the program does not reference or for
    /// the one `docs/DECOMPILE.md` §9 synthesises for a superclass without one.
    ctor: Option<MethodId>,
    /// Its parameter types (erased).
    params: Vec<JType>,
    /// The class whose `super(..)` calls it, through whose generic superclass its
    /// parameter types are seen ([`dexrs_idioms::seen_super_ctor_params`]) when the call's
    /// defaults are cast.
    class: TypeId,
    /// How many other candidates have as many parameters.
    rivals: usize,
    /// How accessible it is from the subclass: 0 public or protected, 1 package-private
    /// in the same package or private in the same unit, 3 neither.
    rank: u8,
    /// The `throws` clause it declares (prints).
    throws: Vec<TypeId>,
}

impl SuperCtor {
    /// The `super(<defaults>)` call of it in a constructor of [`Self::class`], its `null`
    /// defaults cast when another constructor of the superclass has as many parameters
    /// (`docs/DECOMPILE.md` §11): to the parameter types that class sees through its generic
    /// superclass when it prints its generic header (`generic`), else to their erasures. A
    /// class printed raw (listed in `erase_class`, or whose header falls back to its
    /// erasure) extends the raw superclass, where a seen type can name a type variable the
    /// class no longer declares (`(U) null`) or make the call ambiguous among the erased
    /// constructors, while the erasure selects the one constructor.
    fn call(&self, cx: &Cx<'_, '_>, generic: bool) -> Stmt {
        let seen = match self.ctor {
            Some(c)
                if generic && self.rivals > 0 && self.params.iter().any(JType::is_reference) =>
            {
                dexrs_idioms::seen_super_ctor_params(
                    cx.program,
                    cx.plan.hierarchy().map(|h| &h.decls),
                    self.class,
                    c,
                    &mut Fuel::new(SEEN_FUEL),
                )
            }
            _ => Vec::new(),
        };
        ctor_call(self.ctor, &self.params, &seen, self.rivals)
    }
}

/// The superclass constructors of a class as the stub rule sees them.
struct SuperCtors {
    /// The one a stub calls: the most accessible, then with the fewest parameters, then the
    /// first in id or descriptor order.
    best: Option<SuperCtor>,
    /// Whether one without parameters is accessible ([`ACCESSIBLE`]) and declares no
    /// checked exception: javac's default constructor of the class compiles (it can
    /// declare none, JLS §8.8.9).
    plain: bool,
}

/// Default arguments for parameters of `types`: primitives always cast (`(byte) 0`), a
/// reference cast to its erased type only when another constructor of the same arity
/// makes the call ambiguous (a plain `null` fits a generic parameter, which a cast to the
/// erasure would not).
fn default_args(types: &[JType], ambiguous: bool) -> Vec<Expr> {
    seen_default_args(types, &[], ambiguous)
}

/// [`default_args`], a reference cast to the type the class sees (`seen`, by position) when
/// the signatures give one: `(Integer) null` for `Base(T extends Number)` under `extends
/// Base<Integer>`, where the erasure `(Number) null` would fit neither `Base(T)` nor a
/// `Base(String)` beside it (`docs/DECOMPILE.md` §11).
fn seen_default_args(types: &[JType], seen: &[Option<JType>], ambiguous: bool) -> Vec<Expr> {
    types
        .iter()
        .enumerate()
        .map(|(i, t)| {
            if t.is_primitive() {
                default_value(t)
            } else if ambiguous {
                let ty = seen
                    .get(i)
                    .and_then(Option::as_ref)
                    .filter(|x| x.is_reference())
                    .unwrap_or(t);
                default_value(ty)
            } else {
                Expr::lit(Literal::Null, JType::Null)
            }
        })
        .collect()
}

/// The work [`dexrs_idioms::seen_super_ctor_params`] may take for one stub's call.
const SEEN_FUEL: u64 = 1 << 12;

/// The parameter count of method `m`.
fn arity(cx: &Cx<'_, '_>, m: MethodId) -> Option<usize> {
    let s = cx.program.symbols();
    let sym = s.get_method(m)?;
    if s.get_string(sym.name) != Some("<init>") {
        return None;
    }
    s.get_proto(sym.proto).map(|p| p.params.len())
}

/// Whether `m` is a constructor (a canonical constructor may be missing).
fn is_ctor(cx: &Cx<'_, '_>, m: Option<MethodId>) -> bool {
    m.and_then(|m| arity(cx, m)).is_some()
}

/// The program-wide facts a stub's choice of superclass constructor reads: the same in a
/// unit and at plan time ([`synthesised_table`]), so that both choose alike.
#[derive(Clone, Copy)]
struct View<'p, 'a> {
    program: &'p Program<'a>,
    plan: &'p Plan,
}

impl<'p, 'a> View<'p, 'a> {
    /// The view of unit `cx`.
    fn of(cx: &Cx<'p, 'a>) -> Self {
        Self {
            program: cx.program,
            plan: cx.plan,
        }
    }

    /// Whether `throws` names a checked exception: one that is neither a `RuntimeException`
    /// nor an `Error` (nor a subclass of one).
    fn declares_checked(self, throws: &[TypeId]) -> bool {
        let known = self.plan.known();
        let unchecked = [known.runtime_exception, known.error];
        throws.iter().any(|&t| {
            !unchecked
                .iter()
                .flatten()
                .any(|&u| t == u || self.program.is_subtype(t, u) == Subtype::Yes)
        })
    }

    /// The `throws` clause of constructor `ctor`: the plan's for a program one, else the
    /// framework class set's.
    fn ctor_throws(self, ctor: MethodId) -> Vec<TypeId> {
        if let Some(t) = self.plan.throws(ctor) {
            return t.printed.to_vec();
        }
        let p = self.program;
        p.symbols()
            .get_method(ctor)
            .filter(|m| p.class(m.class).is_none())
            .and_then(|m| {
                p.framework_methods(m.class, "<init>")
                    .into_iter()
                    .find(|f| f.id == Some(ctor))
            })
            .map(|f| f.decl.throws.to_vec())
            .unwrap_or_default()
    }

    /// [`super_ctors`](Self::super_ctors) of class `def` in a unit: the superclass's
    /// constructors read from its definition, a superclass without one offering the
    /// constructor the plan synthesises for it.
    fn in_unit(self, def: &ClassDef) -> SuperCtors {
        let ctors: Vec<&MethodDef> = def
            .superclass
            .and_then(|t| self.program.class(t))
            .map_or_else(Vec::new, |d| ctors_of(self.program, d).collect());
        self.super_ctors(def, &ctors, |d| {
            self.plan.synthesised_ctor(d.id).map(<[TypeId]>::to_vec)
        })
    }

    /// The constructors of the superclass of class `def` a stub may call: the one it calls,
    /// with its parameter types, rank, `throws` clause and how many other candidate
    /// constructors have its arity, and whether one without parameters is accessible and
    /// declares no checked exception. `ctors` are the constructors of a program superclass
    /// (in declaration order); one without any offers the one `docs/DECOMPILE.md` §9
    /// synthesises for it when `synthesised` says it gets one, with its `throws` clause:
    /// `protected` (`def` extends it), without parameters, called as `super()`. The
    /// constructors it prints for superclass constructors the program runs on it
    /// ([`Plan::passed_ctors`]) count as its own.
    fn super_ctors(
        self,
        def: &ClassDef,
        ctors: &[&MethodDef],
        synthesised: impl FnOnce(&ClassDef) -> Option<Vec<TypeId>>,
    ) -> SuperCtors {
        let p = self.program;
        let s = p.symbols();
        let Some(sup) = def.superclass else {
            return SuperCtors {
                best: None,
                plain: false,
            };
        };
        let own_pkg = package_of(s.type_desc(def.ty));
        let mut best: Option<SuperCtor> = None;
        let mut arities: Vec<usize> = Vec::new();
        let mut plain = false;
        let mut consider = |rank: u8,
                            ctor: Option<MethodId>,
                            params: Vec<JType>,
                            throws: &[TypeId],
                            unmarked: bool| {
            arities.push(params.len());
            plain |= unmarked
                && params.is_empty()
                && rank <= ACCESSIBLE
                && !self.declares_checked(throws);
            let key = (rank, params.len());
            if best.as_ref().is_none_or(|b| key < (b.rank, b.params.len())) {
                best = Some(SuperCtor {
                    ctor,
                    params,
                    class: def.ty,
                    rivals: 0,
                    rank,
                    throws: throws.to_vec(),
                });
            }
        };
        if let Some(sdef) = p.class(sup) {
            let same_unit = self
                .plan
                .unit_of(sdef.id)
                .is_some_and(|u| self.plan.unit_of(def.id) == Some(u));
            let same_pkg = package_of(s.type_desc(sup)) == own_pkg;
            for m in ctors {
                let Some(sym) = s.get_method(m.id) else {
                    continue;
                };
                let a = m.access;
                let rank = if a.is_public() || a.is_protected() {
                    0
                } else if a.is_private() {
                    if same_unit { 1 } else { 3 }
                } else if same_pkg {
                    1
                } else {
                    3
                };
                let params = s
                    .get_proto(sym.proto)
                    .map(|pr| pr.params.iter().map(|&t| jtype_of(s, t)).collect())
                    .unwrap_or_default();
                let throws = self.plan.throws(m.id).map_or(&[][..], |t| &t.printed);
                consider(rank, Some(m.id), params, throws, true);
            }
            for q in self.plan.passed_ctors(sdef.id) {
                let params: Vec<JType> = q.params.iter().map(|&t| jtype_of(s, t)).collect();
                let throws = self.ctor_throws(q.ctor);
                // One that leads with markers has another arity, and is no default
                // constructor's `super()`; the printer adds them to a call of it.
                let rank = if q.markers == 0 { 0 } else { ACCESSIBLE };
                consider(rank, Some(q.ctor), params, &throws, q.markers == 0);
            }
            if ctors.is_empty() {
                if let Some(throws) = synthesised(sdef) {
                    consider(0, None, Vec::new(), &throws, true);
                }
            }
        } else {
            for f in p.framework_methods(sup, "<init>") {
                let a = f.decl.access;
                if !(a.is_public() || a.is_protected()) {
                    continue;
                }
                let Some(params) = descriptor_params(s, &f.descriptor) else {
                    continue;
                };
                consider(0, f.id, params, &f.decl.throws, true);
            }
        }
        let best = best.map(|b| {
            let n = b.params.len();
            let rivals = arities
                .iter()
                .filter(|&&a| a == n)
                .count()
                .saturating_sub(1);
            SuperCtor { rivals, ..b }
        });
        SuperCtors { best, plain }
    }
}

/// The package part of a class descriptor.
pub(crate) fn package_of(desc: &str) -> &str {
    desc.rsplit_once('/').map_or("", |(p, _)| p)
}

/// The parameter types of a method descriptor, `None` when one names a class the program
/// does not intern.
fn descriptor_params(s: &dexrs_model::Symbols, desc: &str) -> Option<Vec<JType>> {
    let inner = desc.strip_prefix('(')?.split_once(')')?.0;
    let mut out = Vec::new();
    let mut rest = inner;
    while !rest.is_empty() {
        let dims = rest.len() - rest.trim_start_matches('[').len();
        let after = rest.get(dims..)?;
        let len = if after.starts_with('L') {
            after.find(';')? + 1
        } else {
            1
        };
        let one = rest.get(..dims + len)?;
        let ty: TypeId = s.lookup_type(one)?;
        out.push(jtype_of(s, ty));
        rest = rest.get(dims + len..)?;
    }
    Some(out)
}

/// The hex code units of a code item, for a bytecode-tier comment whose smali failed.
pub(crate) fn hex_units(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (i, pair) in bytes.chunks(2).enumerate() {
        if i > 0 {
            out.push(if i % 16 == 0 { '\n' } else { ' ' });
        }
        let lo = pair.first().copied().unwrap_or(0);
        let hi = pair.get(1).copied().unwrap_or(0);
        let _ = write!(out, "{:04x}", u16::from_le_bytes([lo, hi]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A constructor whose code is `return-void` alone; with `init`, a `super()` call on
    /// `this` first.
    fn ctor(init: bool) -> MethodIr {
        use dexrs_insn::CodeUnit;
        use dexrs_ir::{InvokeKind, InvokeTarget, IrBuilder, MethodMeta, NameTable, TypeHint};
        let mut names = NameTable::new();
        let method = names.add_method("Lx/A;", "<init>", "V", &[]);
        let sup = names.add_method("Lx/B;", "<init>", "V", &[]);
        let meta = MethodMeta {
            registers: 1,
            ins: 1,
            units: 4,
            ..MethodMeta::default()
        };
        let mut b = IrBuilder::new(method, meta);
        let entry = b.new_block(CodeUnit(0));
        let this = b.new_param(TypeHint::Ref);
        if init {
            let args = b.operands(&[this]);
            b.push_inst(
                entry,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(sup),
                    args,
                },
                CodeUnit(0),
            );
        }
        b.set_term(entry, Terminator::Return(None), Some(CodeUnit(3)));
        b.finish().unwrap()
    }

    #[test]
    fn hollowed_constructor_returns_without_a_constructor_call() {
        assert!(hollowed(&ctor(false)));
        assert!(!hollowed(&ctor(true)));
    }

    #[test]
    fn hex_units_are_little_endian_sixteen_per_line() {
        assert_eq!(hex_units(&[0x12, 0x00, 0x0e, 0x00]), "0012 000e");
        let long: Vec<u8> = (0..34).collect();
        assert_eq!(hex_units(&long).lines().count(), 2);
    }

    #[test]
    fn count_hollowed_dex_methods_rejects_non_dex() {
        assert_eq!(count_hollowed_dex_methods(b"not a dex"), None);
    }
}
