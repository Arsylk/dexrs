//! `docs/KOTLIN.md` §4.15, row 2 (`outline`):
//!
//! Inlines a static call to an R8-synthesised outline helper class (no metadata, synthetic, all
//! methods static, each called from multiple classes; `$$ExternalSyntheticOutline` names only
//! confirm) when the callee body is straight-line, reads only its parameters, and has no
//! `monitor` or exception handler. Refuses bodies with control flow, monitors, handlers, or
//! non-parameter reads.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ElvisDefault, Expr, ExprKind, JBinOp, JString, JType, JUnOp, KBlock, KInit, KLocal, KLog,
    KNull, KType, LambdaBody, Literal, LocalDecl, LocalId, MemberAst, Provenance, Stmt, Tier,
    UnitAst, WhenCond,
};
use dexrs_idioms::{IdiomTarget, Pass, UnitFacts, walk};
use dexrs_ir::{
    BinOp, BlockId, ConstValue, Def, Fuel, InstId, InvokeKind, InvokeTarget, MethodIr, NumKind, Op,
    Terminator, UnOp, ValueId,
};
use dexrs_model::{AccessFlags, ClassId, FieldId, MethodId, Prim, Program, TypeId};
use dexrs_types::{DeclaredTypes, Type, TypeTable, UnitSignatures, UseAt, UseSite};

use crate::pass::metadata::km_ast::planned_of;
use crate::plan::{KotlinProgram, shape};

fn desc_jtype(program: &Program<'_>, mut t: TypeId) -> Option<JType> {
    let s = program.symbols();
    let mut dims = 0usize;
    while let Some(c) = s.component_type(t) {
        dims += 1;
        if dims > 32 {
            return None;
        }
        t = c;
    }
    let mut ty = match s.prim(t) {
        Some(p) => JType::Prim(p),
        None => JType::class(t),
    };
    for _ in 0..dims {
        ty = JType::array_of(ty);
    }
    Some(ty)
}

/// Pass name in `docs/KOTLIN.md` §4.15.
pub(crate) const PASS_NAME: &str = "outline";

/// Row 2 of `docs/KOTLIN.md` §4.15 (`outline`).
pub(crate) struct OutlinePass;

/// Static instance registered in `pass::r8::ROWS`.
pub(crate) static OUTLINE: OutlinePass = OutlinePass;

/// Recursion bound of the rewrite walk; the result's nesting is checked against
/// `dexrs_ast::MAX_DEPTH` per body after rewriting (see `rewrite_body`).
const MAX_DEPTH: usize = walk::WALK_DEPTH;
/// Maximum number of IR instructions in an outline callee eligible for inlining.
const MAX_OUTLINE_INSTS: usize = 48;
/// Maximum number of `Goto`-chained basic blocks in a straight-line outline.
const MAX_OUTLINE_BLOCKS: usize = 16;

/// Validated, straight-line outline callee ready to be instantiated at a call site.
struct OutlineBody {
    ir: MethodIr,
    types: TypeTable,
    /// Ordered basic blocks along the straight-line `Goto` chain.
    chain: Vec<BlockId>,
    /// Final terminator of the last block in `chain` (`Return` or `Throw`).
    term_block: BlockId,
    /// Set of `<init>` `InstId`s paired with a preceding `NewInstance`.
    consumed_inits: BTreeSet<InstId>,
    /// Number of parameter values in `ir` (`0..param_count`).
    param_count: usize,
}

/// Result of inspecting a static callee for outlining.
enum CalleeCheck {
    /// Callee is not on an R8 outline class (skip silently).
    NotOutline,
    /// Callee is on an outline class, but failed exactness (log refusal).
    Refused(&'static str),
    /// Callee is an exact straight-line outline ready to inline.
    Ready(Box<OutlineBody>),
}

/// Output of instantiating an outline body at one call site.
enum InlinedResult {
    /// Returns a value expression (`prelude` statements run before `value`).
    Value { prelude: Vec<Stmt>, value: Expr },
    /// Returns `void` (`prelude` statements are the whole effect).
    Void { prelude: Vec<Stmt> },
    /// Terminates by throwing `exception` (`prelude` statements run before `throw`).
    Throw { prelude: Vec<Stmt>, exception: Expr },
}

struct OutlineCx<'a, 'p> {
    program: &'p Program<'p>,
    kp: &'a KotlinProgram,
    facts: &'a UnitFacts<'p>,
    class_cache: BTreeMap<ClassId, bool>,
    callee_cache: BTreeMap<MethodId, CalleeCheck>,
}

impl<'a, 'p> OutlineCx<'a, 'p> {
    fn new(facts: &'a UnitFacts<'p>, kp: &'a KotlinProgram) -> Self {
        Self {
            program: facts.program,
            kp,
            facts,
            class_cache: BTreeMap::new(),
            callee_cache: BTreeMap::new(),
        }
    }

    /// Checks whether `cid` matches the structural shape of an R8-synthesised outline class
    /// (`docs/KOTLIN.md` §4.15):
    /// - no Kotlin metadata
    /// - synthetic
    /// - no fields, non-empty methods, every method static (no `<init>`, no `<clinit>`)
    /// - each method called from at least 2 distinct classes
    ///
    /// (`$$ExternalSyntheticOutline` / `GeneratedOutlineSupport` names only confirm.)
    fn is_outline_class(&mut self, cid: ClassId, fuel: &mut Fuel) -> bool {
        if let Some(&cached) = self.class_cache.get(&cid) {
            return cached;
        }
        let ok = self.check_outline_class(cid, fuel);
        self.class_cache.insert(cid, ok);
        ok
    }

    fn check_outline_class(&self, cid: ClassId, fuel: &mut Fuel) -> bool {
        if fuel.consume(1).is_err() {
            return false;
        }
        // No Kotlin metadata.
        if self.kp.metadata(cid).is_some() || self.kp.is_kotlin_class(cid) {
            return false;
        }
        let Some(def) = self.program.get_class_by_id(cid) else {
            return false;
        };
        if !def.access.is_synthetic()
            || def.access.is_interface()
            || def.access.is_enum()
            || def.access.is_annotation()
        {
            return false;
        }
        // Pure static method holder: no fields, non-empty methods, all static with code, no <clinit>.
        if !def.fields.is_empty() || def.methods.is_empty() {
            return false;
        }
        // Exclude Kotlin runtime / structural classes recognised by other facts.
        let pf = self.kp.facts();
        if pf.is_mapping_class(cid)
            || pf.is_lambda_class(cid)
            || pf.machine(cid).is_some()
            || pf.singleton_holders().contains_key(&cid)
        {
            return false;
        }
        for md in &def.methods {
            if fuel.consume(1).is_err() {
                return false;
            }
            if !md.access.is_static()
                || md.access.is_abstract()
                || md.access.is_native()
                || md.code.is_none()
            {
                return false;
            }
            if shape::name(self.program, md.id) == "<clinit>" {
                return false;
            }
            if self.kp.runtime().role_of_method(md.id).is_some() {
                return false;
            }
            // Each method must be called from several (>= 2) distinct classes.
            let mut first_caller: Option<ClassId> = None;
            let mut several = false;
            for site in self.program.xrefs_to_method(md.id) {
                if fuel.consume(1).is_err() {
                    return false;
                }
                if let Some((caller_def, _)) = self.program.method_def(site.method) {
                    if caller_def.id == cid {
                        continue;
                    }
                    match first_caller {
                        None => first_caller = Some(caller_def.id),
                        Some(c) if c != caller_def.id => {
                            several = true;
                            break;
                        }
                        Some(_) => {}
                    }
                }
            }
            if !several {
                return false;
            }
        }
        true
    }

    /// Whether `m` is declared by an outline class (cheap: no callee lift).
    fn targets_outline_class(&mut self, m: MethodId, fuel: &mut Fuel) -> bool {
        let Some(cid) = self
            .program
            .symbols()
            .get_method(m)
            .and_then(|s| self.program.class_id(s.class))
        else {
            return false;
        };
        self.is_outline_class(cid, fuel)
    }

    fn get_callee(&mut self, m: MethodId, fuel: &mut Fuel) -> &CalleeCheck {
        if !self.callee_cache.contains_key(&m) {
            let check = self.analyze_callee(m, fuel);
            self.callee_cache.insert(m, check);
        }
        // Key was just inserted above if absent.
        self.callee_cache
            .get(&m)
            .unwrap_or(&CalleeCheck::NotOutline)
    }

    fn analyze_callee(&mut self, m: MethodId, fuel: &mut Fuel) -> CalleeCheck {
        let Some(msym) = self.program.symbols().get_method(m) else {
            return CalleeCheck::NotOutline;
        };
        let Some(cid) = self.program.class_id(msym.class) else {
            return CalleeCheck::NotOutline;
        };
        if !self.is_outline_class(cid, fuel) {
            return CalleeCheck::NotOutline;
        }
        // Bound the lift by the DEX code size first: an outline of at most
        // `MAX_OUTLINE_INSTS` IR instructions never needs more than a few code units each.
        let small = self.program.method_def(m).is_some_and(|(cd, idx)| {
            cd.methods
                .get(idx)
                .and_then(|md| shape::code_units(self.program, md, cd))
                .is_some_and(|n| n <= MAX_OUTLINE_INSTS.saturating_mul(4))
        });
        if !small {
            return CalleeCheck::Refused("outline body too large");
        }
        if fuel.is_exhausted() {
            return CalleeCheck::Refused("budget exhausted");
        }
        let Some(ir) = self.facts.ir(m) else {
            return CalleeCheck::Refused("cannot lift outline body");
        };
        let ir = ir.into_owned();
        if fuel.consume((ir.insts.len() as u64).max(1)).is_err() {
            return CalleeCheck::Refused("budget exhausted");
        }
        if ir.insts.len() > MAX_OUTLINE_INSTS || ir.blocks.len() > MAX_OUTLINE_BLOCKS {
            return CalleeCheck::Refused("outline body too large");
        }

        // Reject any exception handlers across the whole IR.
        for b in ir.block_ids() {
            if let Some(blk) = ir.block(b) {
                if !blk.catches.is_empty() {
                    return CalleeCheck::Refused("has exception handler");
                }
            }
        }

        // Walk straight-line Goto chain from entry.
        let mut visited = BTreeSet::new();
        let mut chain = Vec::new();
        let mut cur = ir.entry;
        let term_block;
        loop {
            if !visited.insert(cur) || chain.len() >= MAX_OUTLINE_BLOCKS {
                return CalleeCheck::Refused("body has control flow");
            }
            let Some(blk) = ir.block(cur) else {
                return CalleeCheck::Refused("invalid block");
            };
            chain.push(cur);
            match blk.term {
                Terminator::Goto(target) => cur = target,
                Terminator::Return(_) | Terminator::Throw(_) => {
                    term_block = cur;
                    break;
                }
                Terminator::If { .. } | Terminator::Switch { .. } | Terminator::Unreachable => {
                    return CalleeCheck::Refused("body has control flow");
                }
            }
        }
        if chain.len() != ir.blocks.len() {
            return CalleeCheck::Refused("body has control flow");
        }

        // Inspect every instruction for forbidden operations and pair NewInstance with <init>.
        let mut uninit_objs: BTreeSet<ValueId> = BTreeSet::new();
        let mut consumed_inits: BTreeSet<InstId> = BTreeSet::new();

        for &bid in &chain {
            let Some(blk) = ir.block(bid) else {
                return CalleeCheck::Refused("invalid block");
            };
            for &iid in &blk.insts {
                let Some(inst) = ir.inst(iid) else {
                    return CalleeCheck::Refused("invalid instruction");
                };
                match inst.op {
                    Op::Phi { .. } | Op::Exception { .. } => {
                        return CalleeCheck::Refused("body has control flow");
                    }
                    Op::MonitorEnter { .. } | Op::MonitorExit { .. } => {
                        return CalleeCheck::Refused("body has monitor");
                    }
                    Op::StaticGet { .. } | Op::StaticPut { .. } => {
                        return CalleeCheck::Refused("reads non-parameter state");
                    }
                    Op::FillArrayData { .. } | Op::Compare { .. } => {
                        return CalleeCheck::Refused("unsupported outline op");
                    }
                    Op::Const { value, .. } => {
                        if matches!(
                            value,
                            ConstValue::MethodHandle(_)
                                | ConstValue::MethodType(_)
                                | ConstValue::Text(_)
                        ) {
                            return CalleeCheck::Refused("unsupported constant");
                        }
                    }
                    Op::NewInstance { dst, .. } => {
                        uninit_objs.insert(dst);
                    }
                    Op::Invoke {
                        dst,
                        kind,
                        target,
                        args,
                    } => {
                        let InvokeTarget::Method(target_m) = target else {
                            return CalleeCheck::Refused("unsupported invoke target");
                        };
                        // Reject calls into the outline class itself or into any other outline
                        // class: inlined bodies then never contain outline calls, so inlining
                        // cannot cascade across rounds (mutual recursion or DAG fan-out would
                        // otherwise grow the caller exponentially).
                        let target_cid = self
                            .program
                            .symbols()
                            .get_method(target_m)
                            .and_then(|s| self.program.class_id(s.class));
                        if target_cid == Some(cid) {
                            return CalleeCheck::Refused("recursive outline");
                        }
                        if let Some(tc) = target_cid {
                            if self.is_outline_class(tc, fuel) {
                                return CalleeCheck::Refused("outline calls another outline");
                            }
                            // An exhausted check answers "not an outline"; never trust it.
                            if fuel.is_exhausted() {
                                return CalleeCheck::Refused("budget exhausted");
                            }
                        }
                        let arg_vals = ir.operands_of(args);
                        let is_ctor = kind == InvokeKind::Direct
                            && shape::name(self.program, target_m) == "<init>";
                        if is_ctor {
                            let Some(&recv) = arg_vals.first() else {
                                return CalleeCheck::Refused("malformed constructor call");
                            };
                            if dst.is_some() || !uninit_objs.remove(&recv) {
                                return CalleeCheck::Refused("unpaired constructor call");
                            }
                            // Arguments to <init> must not use any uninitialised objects.
                            if arg_vals.iter().skip(1).any(|v| uninit_objs.contains(v)) {
                                return CalleeCheck::Refused("uninitialised object used");
                            }
                            consumed_inits.insert(iid);
                        } else {
                            if kind == InvokeKind::Super {
                                return CalleeCheck::Refused("super call in outline");
                            }
                            if arg_vals.iter().any(|v| uninit_objs.contains(v)) {
                                return CalleeCheck::Refused("uninitialised object used");
                            }
                        }
                    }
                    _ => {
                        if ir.uses_of(inst).any(|v| uninit_objs.contains(&v)) {
                            return CalleeCheck::Refused("uninitialised object used");
                        }
                    }
                }
            }
        }
        if !uninit_objs.is_empty() {
            return CalleeCheck::Refused("unpaired new-instance");
        }

        // Infer exact types for constants and intermediate locals.
        let sigs = UnitSignatures::of_irs(self.program, [&ir]);
        let decl = DeclaredTypes::of_method(&ir, self.program, &sigs);
        let types = dexrs_types::infer(&ir, self.program, &decl, &sigs, fuel);
        if types.budget_exhausted() {
            return CalleeCheck::Refused("budget exhausted");
        }

        let param_count = self
            .program
            .symbols()
            .get_proto(msym.proto)
            .map_or(0, |p| p.params.len());

        CalleeCheck::Ready(Box::new(OutlineBody {
            ir,
            types,
            chain,
            term_block,
            consumed_inits,
            param_count,
        }))
    }
}

/// Checks that every type, method, and field referenced by `body` is accessible from `caller_cid`.
fn outline_accessible_from(
    program: &Program<'_>,
    body: &OutlineBody,
    caller_cid: ClassId,
    fuel: &mut Fuel,
) -> bool {
    let caller_pkg = package_of_class(program, caller_cid);
    for &bid in &body.chain {
        let Some(blk) = body.ir.block(bid) else {
            return false;
        };
        for &iid in &blk.insts {
            if fuel.consume(1).is_err() {
                return false;
            }
            let Some(inst) = body.ir.inst(iid) else {
                return false;
            };
            match inst.op {
                Op::Const {
                    value: ConstValue::Class(ty),
                    ..
                }
                | Op::InstanceOf { ty, .. }
                | Op::CheckCast { ty, .. }
                | Op::NewInstance { ty, .. }
                | Op::NewArray { ty, .. }
                | Op::FilledNewArray { ty, .. } => {
                    if !type_accessible_from(program, ty, caller_cid, caller_pkg) {
                        return false;
                    }
                }
                Op::InstanceGet { field, .. } | Op::InstancePut { field, .. } => {
                    if !field_accessible_from(program, field, caller_cid, caller_pkg) {
                        return false;
                    }
                }
                Op::Invoke {
                    target: InvokeTarget::Method(m),
                    ..
                } if !method_accessible_from(program, m, caller_cid, caller_pkg) => {
                    return false;
                }
                _ => {}
            }
        }
    }
    true
}

fn package_of_class<'a>(program: &'a Program<'_>, cid: ClassId) -> &'a str {
    let Some(def) = program.get_class_by_id(cid) else {
        return "";
    };
    package_of_desc(program.symbols().type_desc(def.ty))
}

fn package_of_desc(desc: &str) -> &str {
    let inner = desc.trim_start_matches('[');
    let Some(body) = inner.strip_prefix('L').and_then(|s| s.strip_suffix(';')) else {
        return "";
    };
    body.rsplit_once('/').map_or("", |(pkg, _)| pkg)
}

fn type_accessible_from(
    program: &Program<'_>,
    mut ty: TypeId,
    caller_cid: ClassId,
    caller_pkg: &str,
) -> bool {
    let s = program.symbols();
    let mut steps = 0usize;
    while let Some(comp) = s.component_type(ty) {
        steps += 1;
        if steps > 16 {
            return false;
        }
        ty = comp;
    }
    if s.prim(ty).is_some() {
        return true;
    }
    let Some(cid) = program.class_id(ty) else {
        // External/framework type: accessible if not private/package-private (assumed public).
        return true;
    };
    if cid == caller_cid {
        return true;
    }
    let Some(def) = program.get_class_by_id(cid) else {
        return false;
    };
    access_visible(def.access, package_of_desc(s.type_desc(ty)), caller_pkg)
}

fn field_accessible_from(
    program: &Program<'_>,
    field: FieldId,
    caller_cid: ClassId,
    caller_pkg: &str,
) -> bool {
    let Some(fsym) = program.symbols().get_field(field) else {
        return false;
    };
    if !type_accessible_from(program, fsym.class, caller_cid, caller_pkg) {
        return false;
    }
    let Some((cd, idx)) = program.field_def(field) else {
        // Not declared by its reference class: an inherited member of a program class has an
        // unknown declaring class and visibility, so refuse; a framework member reachable
        // from the outline itself is public.
        return program.class_id(fsym.class).is_none();
    };
    if cd.id == caller_cid {
        return true;
    }
    let Some(fd) = cd.fields.get(idx) else {
        return false;
    };
    access_visible(
        fd.access,
        package_of_desc(program.symbols().type_desc(cd.ty)),
        caller_pkg,
    )
}

fn method_accessible_from(
    program: &Program<'_>,
    method: MethodId,
    caller_cid: ClassId,
    caller_pkg: &str,
) -> bool {
    let Some(msym) = program.symbols().get_method(method) else {
        return false;
    };
    if !type_accessible_from(program, msym.class, caller_cid, caller_pkg) {
        return false;
    }
    let Some((cd, idx)) = program.method_def(method) else {
        // See `field_accessible_from`: inherited program members are refused.
        return program.class_id(msym.class).is_none();
    };
    if cd.id == caller_cid {
        return true;
    }
    let Some(md) = cd.methods.get(idx) else {
        return false;
    };
    access_visible(
        md.access,
        package_of_desc(program.symbols().type_desc(cd.ty)),
        caller_pkg,
    )
}

fn access_visible(access: AccessFlags, owner_pkg: &str, caller_pkg: &str) -> bool {
    if access.is_public() {
        true
    } else if access.is_private() || access.is_protected() {
        false
    } else {
        // Package-private.
        owner_pkg == caller_pkg
    }
}

/// Converts a `dexrs_types::Type` into a `JType`, returning `None` if unresolved (`Hole`/`Bottom`).
fn type_to_jtype(ty: &Type) -> Option<JType> {
    match ty {
        Type::Prim(p) => Some(JType::Prim(*p)),
        Type::Class { ty: t, .. } => Some(JType::class(*t)),
        Type::Array(elem) => Some(JType::array_of(type_to_jtype(elem)?)),
        Type::Null => Some(JType::Null),
        Type::TypeVar(_) | Type::Hole(_) | Type::Bottom => None,
    }
}

/// Whether `e` is a simple, side-effect-free expression that cannot be mutated by an outline body
/// (so it may be duplicated or reordered without affecting evaluation order).
fn is_pure_simple_arg(e: &Expr) -> bool {
    matches!(
        e.kind,
        ExprKind::Lit(_) | ExprKind::Local(_) | ExprKind::This | ExprKind::OuterThis(_)
    )
}

/// Whether `e` can neither have an observable side effect, throw, nor read mutable state, so
/// it may be dropped, duplicated or reordered freely. Conservative: anything not listed (calls,
/// allocations, field and array reads, reference casts, integer division) is impure.
fn expr_is_pure(e: &Expr, depth: usize) -> bool {
    if depth >= 64 {
        return false;
    }
    match &e.kind {
        ExprKind::Lit(_)
        | ExprKind::Local(_)
        | ExprKind::This
        | ExprKind::OuterThis(_)
        | ExprKind::ClassLit(_) => true,
        ExprKind::Unary { op, e: inner } => !op.is_increment() && expr_is_pure(inner, depth + 1),
        ExprKind::Binary { op, l, r } => {
            let traps = matches!(op, JBinOp::Div | JBinOp::Rem)
                && !(l.ty == JType::FLOAT
                    || l.ty == JType::DOUBLE
                    || r.ty == JType::FLOAT
                    || r.ty == JType::DOUBLE);
            !traps && expr_is_pure(l, depth + 1) && expr_is_pure(r, depth + 1)
        }
        ExprKind::Cast { ty, e: inner } => {
            ty.is_primitive() && inner.ty.is_primitive() && expr_is_pure(inner, depth + 1)
        }
        ExprKind::InstanceOf { e: inner, .. } => expr_is_pure(inner, depth + 1),
        _ => false,
    }
}

/// Whether an IR instruction can have an observable side effect or throw an exception.
fn inst_has_effect(op: &Op) -> bool {
    match *op {
        Op::Const { .. } | Op::Unary { .. } | Op::InstanceOf { .. } | Op::NewInstance { .. } => {
            false
        }
        Op::Binary { op: bin, kind, .. } => {
            matches!(bin, BinOp::Div | BinOp::Rem) && matches!(kind, NumKind::Int | NumKind::Long)
        }
        _ => true,
    }
}

/// Builds a `val` temporary local declaration with Kotlin type inference enabled
/// (`explicit_type: false`) so `print_kotlin` emits `val tmp = init` without spuriously
/// widening a non-null initialiser like `StringBuilder()` to `StringBuilder?`.
fn temp_val_decl(init: &Expr) -> LocalDecl {
    let mut decl = LocalDecl::var(init.ty.clone());
    decl.is_final = true;
    let non_null = init.ty.is_primitive()
        || matches!(
            init.kind,
            ExprKind::New { .. }
                | ExprKind::NewArray { .. }
                | ExprKind::ArrayLit(_)
                | ExprKind::Lit(Literal::Str(_))
                | ExprKind::ClassLit(_)
        );
    let (kty, knull) = if non_null {
        (KType::not_null(init.ty.clone()), KNull::NotNull)
    } else if matches!(init.kind, ExprKind::Lit(Literal::Null)) {
        (KType::nullable(init.ty.clone()), KNull::Nullable)
    } else {
        (KType::platform(init.ty.clone()), KNull::Platform)
    };
    decl.kotlin = Some(KLocal {
        ty: kty,
        null: knull,
        explicit_type: false,
    });
    decl
}

/// Instantiates `body` for a call site with `args`, adding any needed temporaries into `locals`.
/// Returns `Err(reason)` if translation fails (never modifies `locals` on error).
fn instantiate_outline(
    program: &Program<'_>,
    body: &OutlineBody,
    args: &[Expr],
    call_prov: Option<Provenance>,
    locals: &mut Vec<LocalDecl>,
) -> Result<InlinedResult, &'static str> {
    if args.len() != body.param_count {
        return Err("argument count mismatch");
    }

    let ir = &body.ir;
    let s = program.symbols();

    // Flatten instructions in execution order (skipping NewInstance which pairs with <init>).
    let mut flat_insts: Vec<InstId> = Vec::new();
    for &bid in &body.chain {
        if let Some(blk) = ir.block(bid) {
            flat_insts.extend_from_slice(&blk.insts);
        }
    }

    // Count uses of each ValueId across instructions and the final terminator.
    let mut use_counts: BTreeMap<ValueId, usize> = BTreeMap::new();
    let mut param_use_order: Vec<usize> = Vec::new();
    let mut param_uses: Vec<usize> = vec![0; body.param_count];

    let record_val_use = |v: ValueId,
                          use_counts: &mut BTreeMap<ValueId, usize>,
                          param_uses: &mut Vec<usize>,
                          param_use_order: &mut Vec<usize>| {
        *use_counts.entry(v).or_insert(0) += 1;
        if let Some(Def::Param(pidx)) = ir.value(v).map(|val| val.def) {
            let idx = pidx as usize;
            if let Some(slot) = param_uses.get_mut(idx) {
                *slot += 1;
            }
            param_use_order.push(idx);
        }
    };

    for &iid in &flat_insts {
        let Some(inst) = ir.inst(iid) else {
            return Err("invalid instruction");
        };
        if matches!(inst.op, Op::NewInstance { .. }) {
            continue;
        }
        if body.consumed_inits.contains(&iid) {
            // For a paired <init>(recv, a0, a1, ...), skip arg 0 (the uninit receiver).
            if let Op::Invoke { args: op_args, .. } = inst.op {
                for &v in ir.operands_of(op_args).iter().skip(1) {
                    record_val_use(v, &mut use_counts, &mut param_uses, &mut param_use_order);
                }
            }
            continue;
        }
        for v in ir.uses_of(inst) {
            record_val_use(v, &mut use_counts, &mut param_uses, &mut param_use_order);
        }
    }
    let term = ir
        .block(body.term_block)
        .map(|b| b.term)
        .ok_or("missing terminator")?;
    for v in term.uses().into_iter().flatten() {
        record_val_use(v, &mut use_counts, &mut param_uses, &mut param_use_order);
    }

    // Determine whether we can substitute arguments directly without hoisting into prelude locals:
    // Exact when every non-pure argument is evaluated at most once, never dropped, and in strict
    // left-to-right order before any effectful instruction of the outline!
    let mut need_arg_hoist = false;
    let mut last_non_pure_idx: Option<usize> = None;
    for (i, a) in args.iter().enumerate() {
        if !is_pure_simple_arg(a) {
            last_non_pure_idx = Some(i);
            let cnt = param_uses.get(i).copied().unwrap_or(0);
            if cnt != 1 {
                need_arg_hoist = true;
            }
        }
    }
    if !need_arg_hoist && last_non_pure_idx.is_some() {
        // Check that non-pure parameters appear in strictly increasing index order.
        let mut prev: Option<usize> = None;
        for &pidx in &param_use_order {
            if args.get(pidx).is_some_and(|a| !is_pure_simple_arg(a)) {
                if prev.is_some_and(|p| pidx <= p) {
                    need_arg_hoist = true;
                    break;
                }
                prev = Some(pidx);
            }
        }
    }
    // Also check if any effectful outline instruction executes before a non-pure parameter is read.
    if !need_arg_hoist && last_non_pure_idx.is_some() {
        let mut seen_effect = false;
        let mut first_use_seen = vec![false; body.param_count];
        for &iid in &flat_insts {
            let Some(inst) = ir.inst(iid) else {
                return Err("invalid instruction");
            };
            if matches!(inst.op, Op::NewInstance { .. }) {
                continue;
            }
            let uses: Vec<ValueId> = if body.consumed_inits.contains(&iid) {
                match inst.op {
                    Op::Invoke { args: op_args, .. } => {
                        ir.operands_of(op_args).iter().skip(1).copied().collect()
                    }
                    _ => Vec::new(),
                }
            } else {
                ir.uses_of(inst).collect()
            };
            for v in uses {
                if let Some(Def::Param(pidx)) = ir.value(v).map(|val| val.def) {
                    let idx = pidx as usize;
                    if args.get(idx).is_some_and(|a| !is_pure_simple_arg(a))
                        && !first_use_seen.get(idx).copied().unwrap_or(true)
                        && seen_effect
                    {
                        need_arg_hoist = true;
                    }
                    if let Some(slot) = first_use_seen.get_mut(idx) {
                        *slot = true;
                    }
                }
            }
            if inst_has_effect(&inst.op) {
                seen_effect = true;
            }
        }
        // The terminator (`return p` / `throw p`) reads its operand after every instruction.
        if seen_effect {
            for v in term.uses().into_iter().flatten() {
                if let Some(Def::Param(pidx)) = ir.value(v).map(|val| val.def) {
                    let idx = pidx as usize;
                    if args.get(idx).is_some_and(|a| !is_pure_simple_arg(a))
                        && !first_use_seen.get(idx).copied().unwrap_or(true)
                    {
                        need_arg_hoist = true;
                    }
                }
            }
        }
    }

    // Build workspace copy of new locals so we can roll back cleanly on any error.
    let saved_locals_len = locals.len();
    let res = (|| -> Result<InlinedResult, &'static str> {
        let mut prelude: Vec<Stmt> = Vec::new();
        let mut param_exprs: Vec<Expr> = Vec::with_capacity(args.len());

        if need_arg_hoist {
            // Hoist all non-pure arguments up through `last_non_pure_idx` in exact left-to-right order.
            let hoist_up_to = last_non_pure_idx.unwrap_or(0);
            for (i, a) in args.iter().enumerate() {
                if i <= hoist_up_to && !is_pure_simple_arg(a) {
                    let decl = temp_val_decl(a);
                    let lid = LocalId::from_index(locals.len()).ok_or("too many locals")?;
                    locals.push(decl);
                    prelude.push(Stmt::Declare {
                        local: lid,
                        init: Some(a.clone()),
                    });
                    param_exprs.push(Expr::new(ExprKind::Local(lid), a.ty.clone(), call_prov));
                } else {
                    param_exprs.push(a.clone());
                }
            }
        } else {
            param_exprs.extend(args.iter().cloned());
        }

        // Map from SSA ValueId -> either an inline Expr (for single-use / constants) or a bound LocalId.
        let mut val_exprs: BTreeMap<ValueId, Expr> = BTreeMap::new();
        // Values whose expressions have effects and haven't been consumed yet; if another
        // effectful instruction runs before they are consumed, we flush them to a temp local.
        let mut pending_effectful: Vec<(ValueId, Expr)> = Vec::new();

        let flush_pending = |pending: &mut Vec<(ValueId, Expr)>,
                             val_exprs: &mut BTreeMap<ValueId, Expr>,
                             prelude: &mut Vec<Stmt>,
                             locals: &mut Vec<LocalDecl>|
         -> Result<(), &'static str> {
            for (v, expr) in pending.drain(..) {
                let decl = temp_val_decl(&expr);
                let lid = LocalId::from_index(locals.len()).ok_or("too many locals")?;
                locals.push(decl);
                let ty = expr.ty.clone();
                prelude.push(Stmt::Declare {
                    local: lid,
                    init: Some(expr),
                });
                val_exprs.insert(v, Expr::new(ExprKind::Local(lid), ty, call_prov));
            }
            Ok(())
        };

        // Set once the current instruction has inlined a pending entry (reset per instruction).
        let popped_this_inst = std::cell::Cell::new(false);
        let resolve_operand = |v: ValueId,
                               site: UseSite,
                               val_exprs: &mut BTreeMap<ValueId, Expr>,
                               pending: &mut Vec<(ValueId, Expr)>,
                               prelude: &mut Vec<Stmt>,
                               locals: &mut Vec<LocalDecl>|
         -> Result<Expr, &'static str> {
            // Parameter?
            if let Some(Def::Param(pidx)) = ir.value(v).map(|val| val.def) {
                return param_exprs
                    .get(pidx as usize)
                    .cloned()
                    .ok_or("missing param");
            }
            // Constant?
            if let Some(Def::Inst(ciid)) = ir.value(v).map(|val| val.def) {
                if let Some(Op::Const { value, .. }) = ir.inst(ciid).map(|i| i.op) {
                    let ty = body
                        .types
                        .const_use(site)
                        .unwrap_or_else(|| body.types.value(v));
                    return const_to_expr(program, value, ty, call_prov);
                }
            }
            // A pending effectful value is deferred into its consumer, which is evaluated after
            // every entry still pending. Inlining is exact only for the youngest pending entry,
            // and only once per consuming instruction (a second pop would be older than the
            // first yet evaluated after it in left-to-right order). Otherwise every entry up to
            // and including `v` is bound to a temporary, in execution order.
            if let Some(pos) = pending.iter().position(|(pv, _)| *pv == v) {
                if pos + 1 == pending.len() && !popped_this_inst.get() {
                    popped_this_inst.set(true);
                    if let Some((_, expr)) = pending.pop() {
                        return Ok(expr);
                    }
                }
                let prefix: Vec<(ValueId, Expr)> = pending.drain(..=pos).collect();
                for (pv, pexpr) in prefix {
                    let decl = temp_val_decl(&pexpr);
                    let lid = LocalId::from_index(locals.len()).ok_or("too many locals")?;
                    locals.push(decl);
                    let ty = pexpr.ty.clone();
                    prelude.push(Stmt::Declare {
                        local: lid,
                        init: Some(pexpr),
                    });
                    val_exprs.insert(pv, Expr::new(ExprKind::Local(lid), ty, call_prov));
                }
            }
            if let Some(e) = val_exprs.get(&v) {
                return Ok(e.clone());
            }
            Err("unresolved outline operand")
        };

        let store_value = |dst: ValueId,
                           expr: Expr,
                           has_effect: bool,
                           use_counts: &BTreeMap<ValueId, usize>,
                           val_exprs: &mut BTreeMap<ValueId, Expr>,
                           pending: &mut Vec<(ValueId, Expr)>,
                           prelude: &mut Vec<Stmt>,
                           locals: &mut Vec<LocalDecl>|
         -> Result<(), &'static str> {
            // Effectfulness is transitive: a pure op wrapping an inlined effectful operand (or a
            // deferred non-pure argument) stays ordered and is never dropped when dead.
            let has_effect = has_effect || !expr_is_pure(&expr, 0);
            let uses = use_counts.get(&dst).copied().unwrap_or(0);
            if uses == 0 {
                if has_effect {
                    flush_pending(pending, val_exprs, prelude, locals)?;
                    if expr.is_statement_expression() {
                        prelude.push(Stmt::Expr(expr));
                    } else {
                        let decl = temp_val_decl(&expr);
                        let lid = LocalId::from_index(locals.len()).ok_or("too many locals")?;
                        locals.push(decl);
                        prelude.push(Stmt::Declare {
                            local: lid,
                            init: Some(expr),
                        });
                    }
                }
                return Ok(());
            }
            if uses == 1 {
                if has_effect {
                    pending.push((dst, expr));
                } else {
                    val_exprs.insert(dst, expr);
                }
                return Ok(());
            }
            // Used multiple times: bind to a fresh val local.
            flush_pending(pending, val_exprs, prelude, locals)?;
            let decl = temp_val_decl(&expr);
            let lid = LocalId::from_index(locals.len()).ok_or("too many locals")?;
            locals.push(decl);
            let ty = expr.ty.clone();
            prelude.push(Stmt::Declare {
                local: lid,
                init: Some(expr),
            });
            val_exprs.insert(dst, Expr::new(ExprKind::Local(lid), ty, call_prov));
            Ok(())
        };

        for &iid in &flat_insts {
            let Some(inst) = ir.inst(iid) else {
                return Err("invalid instruction");
            };
            popped_this_inst.set(false);
            match inst.op {
                Op::Const { .. } | Op::NewInstance { .. } => {}
                Op::Unary { dst, op, src } => {
                    let src_e = resolve_operand(
                        src,
                        UseSite {
                            at: UseAt::Inst(iid),
                            slot: 0,
                        },
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                    let expr = translate_unary(op, src_e, call_prov);
                    store_value(
                        dst,
                        expr,
                        false,
                        &use_counts,
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                }
                Op::Binary {
                    dst,
                    op,
                    kind,
                    lhs,
                    rhs,
                } => {
                    let lhs_e = resolve_operand(
                        lhs,
                        UseSite {
                            at: UseAt::Inst(iid),
                            slot: 0,
                        },
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                    let rhs_e = resolve_operand(
                        rhs,
                        UseSite {
                            at: UseAt::Inst(iid),
                            slot: 1,
                        },
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                    let ty = match kind {
                        // Dalvik computes `boolean & | ^ boolean` (and `!b` as `b ^ 1`) on ints.
                        NumKind::Int
                            if matches!(op, BinOp::And | BinOp::Or | BinOp::Xor)
                                && matches!(body.types.value(dst), Type::Prim(Prim::Boolean)) =>
                        {
                            JType::BOOLEAN
                        }
                        NumKind::Int => JType::INT,
                        NumKind::Long => JType::LONG,
                        NumKind::Float => JType::FLOAT,
                        NumKind::Double => JType::DOUBLE,
                    };
                    let expr = Expr::new(
                        ExprKind::Binary {
                            op: map_binop(op),
                            l: Box::new(lhs_e),
                            r: Box::new(rhs_e),
                        },
                        ty,
                        call_prov,
                    );
                    let eff = inst_has_effect(&inst.op);
                    store_value(
                        dst,
                        expr,
                        eff,
                        &use_counts,
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                }
                Op::InstanceOf { dst, obj, ty } => {
                    let obj_e = resolve_operand(
                        obj,
                        UseSite {
                            at: UseAt::Inst(iid),
                            slot: 0,
                        },
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                    let jty = desc_jtype(program, ty).ok_or("bad type")?;
                    let expr = Expr::new(
                        ExprKind::InstanceOf {
                            e: Box::new(obj_e),
                            ty: jty,
                        },
                        JType::BOOLEAN,
                        call_prov,
                    );
                    store_value(
                        dst,
                        expr,
                        false,
                        &use_counts,
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                }
                Op::CheckCast { dst, obj, ty } => {
                    let obj_e = resolve_operand(
                        obj,
                        UseSite {
                            at: UseAt::Inst(iid),
                            slot: 0,
                        },
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                    let jty = desc_jtype(program, ty).ok_or("bad type")?;
                    let expr = Expr::new(
                        ExprKind::Cast {
                            ty: jty.clone(),
                            e: Box::new(obj_e),
                        },
                        jty,
                        call_prov,
                    );
                    store_value(
                        dst,
                        expr,
                        true,
                        &use_counts,
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                }
                Op::ArrayLength { dst, array } => {
                    let arr_e = resolve_operand(
                        array,
                        UseSite {
                            at: UseAt::Inst(iid),
                            slot: 0,
                        },
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                    let expr = Expr::new(
                        ExprKind::ArrayLength(Box::new(arr_e)),
                        JType::INT,
                        call_prov,
                    );
                    store_value(
                        dst,
                        expr,
                        true,
                        &use_counts,
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                }
                Op::NewArray { dst, ty, len } => {
                    let len_e = resolve_operand(
                        len,
                        UseSite {
                            at: UseAt::Inst(iid),
                            slot: 0,
                        },
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                    let jty = desc_jtype(program, ty).ok_or("bad array type")?;
                    let expr = Expr::new(
                        ExprKind::NewArray {
                            ty: jty.clone(),
                            dims: vec![len_e],
                            init: None,
                        },
                        jty,
                        call_prov,
                    );
                    store_value(
                        dst,
                        expr,
                        true,
                        &use_counts,
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                }
                Op::FilledNewArray { dst, ty, elems } => {
                    let elem_vals = ir.operands_of(elems);
                    let mut items = Vec::with_capacity(elem_vals.len());
                    for (slot, &v) in elem_vals.iter().enumerate() {
                        items.push(resolve_operand(
                            v,
                            UseSite {
                                at: UseAt::Inst(iid),
                                slot: u32::try_from(slot).unwrap_or(u32::MAX),
                            },
                            &mut val_exprs,
                            &mut pending_effectful,
                            &mut prelude,
                            locals,
                        )?);
                    }
                    let jty = desc_jtype(program, ty).ok_or("bad array type")?;
                    let expr = Expr::new(
                        ExprKind::NewArray {
                            ty: jty.clone(),
                            dims: Vec::new(),
                            init: Some(items),
                        },
                        jty,
                        call_prov,
                    );
                    if let Some(d) = dst {
                        store_value(
                            d,
                            expr,
                            true,
                            &use_counts,
                            &mut val_exprs,
                            &mut pending_effectful,
                            &mut prelude,
                            locals,
                        )?;
                    } else {
                        flush_pending(
                            &mut pending_effectful,
                            &mut val_exprs,
                            &mut prelude,
                            locals,
                        )?;
                        prelude.push(Stmt::Expr(expr));
                    }
                }
                Op::ArrayGet {
                    dst, array, index, ..
                } => {
                    let arr_e = resolve_operand(
                        array,
                        UseSite {
                            at: UseAt::Inst(iid),
                            slot: 0,
                        },
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                    let idx_e = resolve_operand(
                        index,
                        UseSite {
                            at: UseAt::Inst(iid),
                            slot: 1,
                        },
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                    let res_ty =
                        type_to_jtype(body.types.value(dst)).ok_or("unresolved aget type")?;
                    let expr = Expr::new(
                        ExprKind::ArrayIndex {
                            arr: Box::new(arr_e),
                            idx: Box::new(idx_e),
                        },
                        res_ty,
                        call_prov,
                    );
                    store_value(
                        dst,
                        expr,
                        true,
                        &use_counts,
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                }
                Op::ArrayPut {
                    array,
                    index,
                    value,
                    ..
                } => {
                    let arr_e = resolve_operand(
                        array,
                        UseSite {
                            at: UseAt::Inst(iid),
                            slot: 0,
                        },
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                    let idx_e = resolve_operand(
                        index,
                        UseSite {
                            at: UseAt::Inst(iid),
                            slot: 1,
                        },
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                    let val_e = resolve_operand(
                        value,
                        UseSite {
                            at: UseAt::Inst(iid),
                            slot: 2,
                        },
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                    flush_pending(&mut pending_effectful, &mut val_exprs, &mut prelude, locals)?;
                    let elem_ty = val_e.ty.clone();
                    prelude.push(Stmt::Expr(Expr::new(
                        ExprKind::Assign {
                            target: Box::new(Expr::new(
                                ExprKind::ArrayIndex {
                                    arr: Box::new(arr_e),
                                    idx: Box::new(idx_e),
                                },
                                elem_ty.clone(),
                                call_prov,
                            )),
                            op: None,
                            value: Box::new(val_e),
                        },
                        elem_ty,
                        call_prov,
                    )));
                }
                Op::InstanceGet {
                    dst, obj, field, ..
                } => {
                    let obj_e = resolve_operand(
                        obj,
                        UseSite {
                            at: UseAt::Inst(iid),
                            slot: 0,
                        },
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                    let fty = s
                        .get_field(field)
                        .and_then(|f| desc_jtype(program, f.ty))
                        .ok_or("bad field type")?;
                    let expr = Expr::new(
                        ExprKind::Field {
                            obj: Some(Box::new(obj_e)),
                            field,
                        },
                        fty,
                        call_prov,
                    );
                    store_value(
                        dst,
                        expr,
                        true,
                        &use_counts,
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                }
                Op::InstancePut {
                    obj, field, value, ..
                } => {
                    let obj_e = resolve_operand(
                        obj,
                        UseSite {
                            at: UseAt::Inst(iid),
                            slot: 0,
                        },
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                    let val_e = resolve_operand(
                        value,
                        UseSite {
                            at: UseAt::Inst(iid),
                            slot: 1,
                        },
                        &mut val_exprs,
                        &mut pending_effectful,
                        &mut prelude,
                        locals,
                    )?;
                    flush_pending(&mut pending_effectful, &mut val_exprs, &mut prelude, locals)?;
                    let fty = s
                        .get_field(field)
                        .and_then(|f| desc_jtype(program, f.ty))
                        .ok_or("bad field type")?;
                    prelude.push(Stmt::Expr(Expr::new(
                        ExprKind::Assign {
                            target: Box::new(Expr::new(
                                ExprKind::Field {
                                    obj: Some(Box::new(obj_e)),
                                    field,
                                },
                                fty.clone(),
                                call_prov,
                            )),
                            op: None,
                            value: Box::new(val_e),
                        },
                        fty,
                        call_prov,
                    )));
                }
                Op::Invoke {
                    dst,
                    kind,
                    target: InvokeTarget::Method(target_m),
                    args: op_args,
                } => {
                    let arg_vals = ir.operands_of(op_args);
                    if body.consumed_inits.contains(&iid) {
                        let &recv_val = arg_vals.first().ok_or("missing ctor receiver")?;
                        let ctor_ty = s
                            .get_method(target_m)
                            .and_then(|m| desc_jtype(program, m.class))
                            .ok_or("bad ctor type")?;
                        let mut ctor_args = Vec::with_capacity(arg_vals.len().saturating_sub(1));
                        for (i, &v) in arg_vals.iter().skip(1).enumerate() {
                            ctor_args.push(resolve_operand(
                                v,
                                UseSite {
                                    at: UseAt::Inst(iid),
                                    slot: u32::try_from(i + 1).unwrap_or(u32::MAX),
                                },
                                &mut val_exprs,
                                &mut pending_effectful,
                                &mut prelude,
                                locals,
                            )?);
                        }
                        let expr = Expr::new(
                            ExprKind::New {
                                outer: None,
                                ty: ctor_ty.clone(),
                                ctor: Some(target_m),
                                args: ctor_args,
                                body: None,
                            },
                            ctor_ty,
                            call_prov,
                        );
                        store_value(
                            recv_val,
                            expr,
                            true,
                            &use_counts,
                            &mut val_exprs,
                            &mut pending_effectful,
                            &mut prelude,
                            locals,
                        )?;
                    } else {
                        let (recv, call_args) = if kind == InvokeKind::Static {
                            let mut ca = Vec::with_capacity(arg_vals.len());
                            for (i, &v) in arg_vals.iter().enumerate() {
                                ca.push(resolve_operand(
                                    v,
                                    UseSite {
                                        at: UseAt::Inst(iid),
                                        slot: u32::try_from(i).unwrap_or(u32::MAX),
                                    },
                                    &mut val_exprs,
                                    &mut pending_effectful,
                                    &mut prelude,
                                    locals,
                                )?);
                            }
                            (None, ca)
                        } else {
                            let &rv = arg_vals.first().ok_or("missing receiver")?;
                            let recv_e = resolve_operand(
                                rv,
                                UseSite {
                                    at: UseAt::Inst(iid),
                                    slot: 0,
                                },
                                &mut val_exprs,
                                &mut pending_effectful,
                                &mut prelude,
                                locals,
                            )?;
                            let mut ca = Vec::with_capacity(arg_vals.len().saturating_sub(1));
                            for (i, &v) in arg_vals.iter().skip(1).enumerate() {
                                ca.push(resolve_operand(
                                    v,
                                    UseSite {
                                        at: UseAt::Inst(iid),
                                        slot: u32::try_from(i + 1).unwrap_or(u32::MAX),
                                    },
                                    &mut val_exprs,
                                    &mut pending_effectful,
                                    &mut prelude,
                                    locals,
                                )?);
                            }
                            (Some(Box::new(recv_e)), ca)
                        };
                        let ret_ty = s
                            .get_method(target_m)
                            .and_then(|m| s.get_proto(m.proto))
                            .and_then(|p| desc_jtype(program, p.ret))
                            .ok_or("bad return type")?;
                        let expr = Expr::new(
                            ExprKind::Call {
                                recv,
                                target: InvokeTarget::Method(target_m),
                                kind,
                                type_args: Vec::new(),
                                args: call_args,
                            },
                            ret_ty,
                            call_prov,
                        );
                        if let Some(d) = dst {
                            store_value(
                                d,
                                expr,
                                true,
                                &use_counts,
                                &mut val_exprs,
                                &mut pending_effectful,
                                &mut prelude,
                                locals,
                            )?;
                        } else {
                            flush_pending(
                                &mut pending_effectful,
                                &mut val_exprs,
                                &mut prelude,
                                locals,
                            )?;
                            prelude.push(Stmt::Expr(expr));
                        }
                    }
                }
                _ => return Err("unsupported outline op"),
            }
        }

        popped_this_inst.set(false);
        match term {
            Terminator::Return(Some(v)) => {
                let value = resolve_operand(
                    v,
                    UseSite {
                        at: UseAt::Term(body.term_block),
                        slot: 0,
                    },
                    &mut val_exprs,
                    &mut pending_effectful,
                    &mut prelude,
                    locals,
                )?;
                flush_pending(&mut pending_effectful, &mut val_exprs, &mut prelude, locals)?;
                Ok(InlinedResult::Value { prelude, value })
            }
            Terminator::Return(None) => {
                flush_pending(&mut pending_effectful, &mut val_exprs, &mut prelude, locals)?;
                Ok(InlinedResult::Void { prelude })
            }
            Terminator::Throw(exception) => {
                let exc = resolve_operand(
                    exception,
                    UseSite {
                        at: UseAt::Term(body.term_block),
                        slot: 0,
                    },
                    &mut val_exprs,
                    &mut pending_effectful,
                    &mut prelude,
                    locals,
                )?;
                flush_pending(&mut pending_effectful, &mut val_exprs, &mut prelude, locals)?;
                Ok(InlinedResult::Throw {
                    prelude,
                    exception: exc,
                })
            }
            _ => Err("body has control flow"),
        }
    })();

    if res.is_err() {
        locals.truncate(saved_locals_len);
    }
    res
}

fn const_to_expr(
    program: &Program<'_>,
    value: ConstValue,
    ty: &Type,
    prov: Option<Provenance>,
) -> Result<Expr, &'static str> {
    let s = program.symbols();
    match value {
        ConstValue::I32(bits) => match ty {
            Type::Prim(Prim::Boolean) => Ok(Expr::new(
                ExprKind::Lit(Literal::Bool(bits != 0)),
                JType::BOOLEAN,
                prov,
            )),
            Type::Prim(Prim::Byte) => Ok(Expr::new(
                ExprKind::Lit(Literal::Byte(bits as i8)),
                JType::BYTE,
                prov,
            )),
            Type::Prim(Prim::Short) => Ok(Expr::new(
                ExprKind::Lit(Literal::Short(bits as i16)),
                JType::SHORT,
                prov,
            )),
            Type::Prim(Prim::Char) => Ok(Expr::new(
                ExprKind::Lit(Literal::Char(bits as u16)),
                JType::CHAR,
                prov,
            )),
            Type::Prim(Prim::Float) => Ok(Expr::new(
                ExprKind::Lit(Literal::Float(bits as u32)),
                JType::FLOAT,
                prov,
            )),
            Type::Null | Type::Class { .. } | Type::Array(_) if bits == 0 => {
                Ok(Expr::new(ExprKind::Lit(Literal::Null), JType::Null, prov))
            }
            _ => Ok(Expr::new(
                ExprKind::Lit(Literal::Int(bits)),
                JType::INT,
                prov,
            )),
        },
        ConstValue::I64(bits) => match ty {
            Type::Prim(Prim::Double) => Ok(Expr::new(
                ExprKind::Lit(Literal::Double(bits as u64)),
                JType::DOUBLE,
                prov,
            )),
            _ => Ok(Expr::new(
                ExprKind::Lit(Literal::Long(bits)),
                JType::LONG,
                prov,
            )),
        },
        ConstValue::String(sid) => {
            let text = s.get_string(sid).ok_or("missing string")?;
            let str_ty = s
                .lookup_type("Ljava/lang/String;")
                .map_or(JType::Null, JType::class);
            Ok(Expr::new(
                ExprKind::Lit(Literal::Str(JString::from(text))),
                str_ty,
                prov,
            ))
        }
        ConstValue::Class(tid) => {
            let jty = desc_jtype(program, tid).ok_or("bad class const")?;
            let cls_ty = s
                .lookup_type("Ljava/lang/Class;")
                .map_or(JType::Null, JType::class);
            Ok(Expr::new(ExprKind::ClassLit(jty), cls_ty, prov))
        }
        ConstValue::Text(_) | ConstValue::MethodHandle(_) | ConstValue::MethodType(_) => {
            Err("unsupported constant")
        }
    }
}

fn translate_unary(op: UnOp, src: Expr, prov: Option<Provenance>) -> Expr {
    match op {
        UnOp::NegInt => Expr::new(
            ExprKind::Unary {
                op: JUnOp::Neg,
                e: Box::new(src),
            },
            JType::INT,
            prov,
        ),
        UnOp::NotInt => Expr::new(
            ExprKind::Unary {
                op: JUnOp::BitNot,
                e: Box::new(src),
            },
            JType::INT,
            prov,
        ),
        UnOp::NegLong => Expr::new(
            ExprKind::Unary {
                op: JUnOp::Neg,
                e: Box::new(src),
            },
            JType::LONG,
            prov,
        ),
        UnOp::NotLong => Expr::new(
            ExprKind::Unary {
                op: JUnOp::BitNot,
                e: Box::new(src),
            },
            JType::LONG,
            prov,
        ),
        UnOp::NegFloat => Expr::new(
            ExprKind::Unary {
                op: JUnOp::Neg,
                e: Box::new(src),
            },
            JType::FLOAT,
            prov,
        ),
        UnOp::NegDouble => Expr::new(
            ExprKind::Unary {
                op: JUnOp::Neg,
                e: Box::new(src),
            },
            JType::DOUBLE,
            prov,
        ),
        UnOp::IntToLong | UnOp::FloatToLong | UnOp::DoubleToLong => Expr::new(
            ExprKind::Cast {
                ty: JType::LONG,
                e: Box::new(src),
            },
            JType::LONG,
            prov,
        ),
        UnOp::IntToFloat | UnOp::LongToFloat | UnOp::DoubleToFloat => Expr::new(
            ExprKind::Cast {
                ty: JType::FLOAT,
                e: Box::new(src),
            },
            JType::FLOAT,
            prov,
        ),
        UnOp::IntToDouble | UnOp::LongToDouble | UnOp::FloatToDouble => Expr::new(
            ExprKind::Cast {
                ty: JType::DOUBLE,
                e: Box::new(src),
            },
            JType::DOUBLE,
            prov,
        ),
        UnOp::LongToInt | UnOp::FloatToInt | UnOp::DoubleToInt => Expr::new(
            ExprKind::Cast {
                ty: JType::INT,
                e: Box::new(src),
            },
            JType::INT,
            prov,
        ),
        UnOp::IntToByte => Expr::new(
            ExprKind::Cast {
                ty: JType::BYTE,
                e: Box::new(src),
            },
            JType::BYTE,
            prov,
        ),
        UnOp::IntToChar => Expr::new(
            ExprKind::Cast {
                ty: JType::CHAR,
                e: Box::new(src),
            },
            JType::CHAR,
            prov,
        ),
        UnOp::IntToShort => Expr::new(
            ExprKind::Cast {
                ty: JType::SHORT,
                e: Box::new(src),
            },
            JType::SHORT,
            prov,
        ),
    }
}

const fn map_binop(op: BinOp) -> JBinOp {
    match op {
        BinOp::Add => JBinOp::Add,
        BinOp::Sub => JBinOp::Sub,
        BinOp::Mul => JBinOp::Mul,
        BinOp::Div => JBinOp::Div,
        BinOp::Rem => JBinOp::Rem,
        BinOp::And => JBinOp::And,
        BinOp::Or => JBinOp::Or,
        BinOp::Xor => JBinOp::Xor,
        BinOp::Shl => JBinOp::Shl,
        BinOp::Shr => JBinOp::Shr,
        BinOp::Ushr => JBinOp::Ushr,
    }
}

fn clear_refusals(log: &mut Vec<(&'static str, KLog)>) {
    log.retain(|(p, k)| !(*p == PASS_NAME && matches!(k, KLog::Refused(_))));
}

/// Checks if `e` is a static call to a `MethodId`, returning `(target, prov)`.
fn as_static_call(e: &Expr) -> Option<(MethodId, Option<Provenance>)> {
    match &e.kind {
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            ..
        } => Some((*m, e.prov)),
        _ => None,
    }
}

fn static_call_args(e: &Expr) -> Option<&[Expr]> {
    match &e.kind {
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(_),
            kind: InvokeKind::Static,
            args,
            ..
        } => Some(args),
        _ => None,
    }
}

/// Where an outline call sits, which decides the results that may replace it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// A whole statement `Outline.m(..);`: any result.
    Stmt,
    /// `x = Outline.m(..)`, `return Outline.m(..)`, `throw Outline.m(..)`: a value, or a
    /// throw replacing the whole statement.
    ValueOrThrow,
    /// `val x = Outline.m(..)`: a value only (replacing the declaration with a `throw` would
    /// leave later uses of `x` undeclared).
    Decl,
    /// Nested inside an expression: a value only.
    Expr,
}

fn try_inline_call(
    e: &Expr,
    slot: Slot,
    caller_cid: ClassId,
    cx: &mut OutlineCx<'_, '_>,
    locals: &mut Vec<LocalDecl>,
    log: &mut Vec<(&'static str, KLog)>,
    fuel: &mut Fuel,
) -> Option<InlinedResult> {
    let (callee, prov) = as_static_call(e)?;
    let args = static_call_args(e)?;
    let program = cx.program;
    match cx.get_callee(callee, fuel) {
        CalleeCheck::NotOutline => None,
        CalleeCheck::Refused(why) => {
            log.push((PASS_NAME, KLog::Refused((*why).into())));
            None
        }
        CalleeCheck::Ready(body) => {
            // Every instantiation costs the callee's size (statements and temporaries built).
            let cost = u64::try_from(body.ir.insts.len())
                .unwrap_or(u64::MAX)
                .saturating_add(1);
            if fuel.consume(cost).is_err() {
                return None;
            }
            if !outline_accessible_from(program, body, caller_cid, fuel) {
                log.push((PASS_NAME, KLog::Refused("inaccessible member".into())));
                return None;
            }
            let saved_locals = locals.len();
            match instantiate_outline(program, body, args, prov, locals) {
                Ok(res) => {
                    let fits = match &res {
                        InlinedResult::Value { .. } => true,
                        InlinedResult::Throw { .. } => {
                            matches!(slot, Slot::Stmt | Slot::ValueOrThrow)
                        }
                        InlinedResult::Void { .. } => slot == Slot::Stmt,
                    };
                    if fits {
                        Some(res)
                    } else {
                        // Roll back the temporaries the discarded instantiation declared.
                        locals.truncate(saved_locals);
                        let why = if slot == Slot::Decl {
                            "throwing outline in declaration"
                        } else {
                            "non-value outline in expression position"
                        };
                        log.push((PASS_NAME, KLog::Refused(why.into())));
                        None
                    }
                }
                Err(why) => {
                    log.push((PASS_NAME, KLog::Refused(why.into())));
                    None
                }
            }
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "threaded pass state for statement-level outline inlining"
)]
fn rewrite_stmt_list(
    stmts: &mut Vec<Stmt>,
    caller_cid: ClassId,
    cx: &mut OutlineCx<'_, '_>,
    locals: &mut Vec<LocalDecl>,
    log: &mut Vec<(&'static str, KLog)>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    let old = std::mem::take(stmts);
    let mut out = Vec::with_capacity(old.len());

    for mut stmt in old {
        if fuel.consume(1).is_err() {
            out.push(stmt);
            continue;
        }
        // Call positions (`Outline.m(..);`, `x = ..`, `val x = ..`, `return ..`, `throw ..`)
        // are handled out of line: this recursive frame stays small (deep bodies run on
        // 2 MiB worker stacks).
        if matches!(
            stmt,
            Stmt::Expr(_) | Stmt::Declare { .. } | Stmt::Return(Some(_)) | Stmt::Throw(_)
        ) {
            changed |= rewrite_call_stmt(stmt, &mut out, caller_cid, cx, locals, log, fuel, depth);
            continue;
        }
        // Rewrite nested statements and argument sub-expressions.
        match &mut stmt {
            Stmt::If { cond, then, else_ } => {
                changed |= rewrite_expr(cond, caller_cid, cx, locals, log, fuel, depth + 1, true);
                changed |= rewrite_stmt_list(then, caller_cid, cx, locals, log, fuel, depth + 1);
                changed |= rewrite_stmt_list(else_, caller_cid, cx, locals, log, fuel, depth + 1);
            }
            Stmt::While { cond, body, .. } | Stmt::DoWhile { body, cond, .. } => {
                changed |= rewrite_expr(cond, caller_cid, cx, locals, log, fuel, depth + 1, true);
                changed |= rewrite_stmt_list(body, caller_cid, cx, locals, log, fuel, depth + 1);
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                changed |= rewrite_stmt_list(init, caller_cid, cx, locals, log, fuel, depth + 1);
                if let Some(c) = cond {
                    changed |= rewrite_expr(c, caller_cid, cx, locals, log, fuel, depth + 1, true);
                }
                for u in update {
                    changed |= rewrite_expr(u, caller_cid, cx, locals, log, fuel, depth + 1, true);
                }
                changed |= rewrite_stmt_list(body, caller_cid, cx, locals, log, fuel, depth + 1);
            }
            Stmt::ForEach { iter, body, .. } => {
                changed |= rewrite_expr(iter, caller_cid, cx, locals, log, fuel, depth + 1, true);
                changed |= rewrite_stmt_list(body, caller_cid, cx, locals, log, fuel, depth + 1);
            }
            Stmt::ForIn { range, body, .. } => {
                changed |= rewrite_expr(range, caller_cid, cx, locals, log, fuel, depth + 1, true);
                changed |= rewrite_stmt_list(body, caller_cid, cx, locals, log, fuel, depth + 1);
            }
            Stmt::Switch { subject, cases } => {
                changed |=
                    rewrite_expr(subject, caller_cid, cx, locals, log, fuel, depth + 1, true);
                for c in cases {
                    changed |= rewrite_stmt_list(
                        &mut c.body,
                        caller_cid,
                        cx,
                        locals,
                        log,
                        fuel,
                        depth + 1,
                    );
                }
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                for r in resources {
                    if let Some(init) = &mut r.init {
                        changed |=
                            rewrite_expr(init, caller_cid, cx, locals, log, fuel, depth + 1, true);
                    }
                }
                changed |= rewrite_stmt_list(body, caller_cid, cx, locals, log, fuel, depth + 1);
                for c in catches {
                    changed |= rewrite_stmt_list(
                        &mut c.body,
                        caller_cid,
                        cx,
                        locals,
                        log,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(f) = finally {
                    changed |= rewrite_stmt_list(f, caller_cid, cx, locals, log, fuel, depth + 1);
                }
            }
            Stmt::Synchronized { lock, body } => {
                changed |= rewrite_expr(lock, caller_cid, cx, locals, log, fuel, depth + 1, true);
                changed |= rewrite_stmt_list(body, caller_cid, cx, locals, log, fuel, depth + 1);
            }
            Stmt::Assert { cond, message } => {
                changed |= rewrite_expr(cond, caller_cid, cx, locals, log, fuel, depth + 1, true);
                if let Some(m) = message {
                    changed |= rewrite_expr(m, caller_cid, cx, locals, log, fuel, depth + 1, true);
                }
            }
            Stmt::CtorCall { outer, args, .. } => {
                if let Some(o) = outer {
                    changed |= rewrite_expr(o, caller_cid, cx, locals, log, fuel, depth + 1, true);
                }
                for a in args {
                    changed |= rewrite_expr(a, caller_cid, cx, locals, log, fuel, depth + 1, true);
                }
            }
            Stmt::Labeled { stmt: inner, .. } => {
                let mut single = vec![std::mem::replace(&mut **inner, Stmt::Nested(Vec::new()))];
                changed |=
                    rewrite_stmt_list(&mut single, caller_cid, cx, locals, log, fuel, depth + 1);
                **inner = if single.len() == 1 {
                    single.pop().unwrap_or(Stmt::Nested(Vec::new()))
                } else {
                    Stmt::Nested(single)
                };
            }
            Stmt::Nested(body) => {
                changed |= rewrite_stmt_list(body, caller_cid, cx, locals, log, fuel, depth + 1);
            }
            Stmt::ComposeKey { keys, body } => {
                for k in keys {
                    changed |= rewrite_expr(k, caller_cid, cx, locals, log, fuel, depth + 1, true);
                }
                changed |= rewrite_stmt_list(body, caller_cid, cx, locals, log, fuel, depth + 1);
            }
            Stmt::Monitor { obj, .. } => {
                changed |= rewrite_expr(obj, caller_cid, cx, locals, log, fuel, depth + 1, true);
            }
            Stmt::Expr(_)
            | Stmt::Declare { .. }
            | Stmt::Return(_)
            | Stmt::Throw(_)
            | Stmt::LocalClass(_)
            | Stmt::Break(_)
            | Stmt::Continue(_)
            | Stmt::Comment(_) => {}
        }
        out.push(stmt);
    }

    *stmts = out;
    changed
}

/// The call-position statements of [`rewrite_stmt_list`]: inlines a top-level outline call of
/// `stmt` (after its arguments), pushing the result (or `stmt` itself) onto `out`.
#[allow(
    clippy::too_many_arguments,
    reason = "threaded pass state for statement-level outline inlining"
)]
#[inline(never)]
fn rewrite_call_stmt(
    mut stmt: Stmt,
    out: &mut Vec<Stmt>,
    caller_cid: ClassId,
    cx: &mut OutlineCx<'_, '_>,
    locals: &mut Vec<LocalDecl>,
    log: &mut Vec<(&'static str, KLog)>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    let mut changed = false;
    match &mut stmt {
        Stmt::Expr(e) => {
            // Check direct statement-position outline call: `Outline.m(args)` or `x = Outline.m(args)`.
            if let ExprKind::Assign {
                target,
                op: None,
                value,
            } = &mut e.kind
            {
                if matches!(target.kind, ExprKind::Local(_)) {
                    changed |=
                        rewrite_expr(value, caller_cid, cx, locals, log, fuel, depth + 1, false);
                    if let Some(inlined) = try_inline_call(
                        value,
                        Slot::ValueOrThrow,
                        caller_cid,
                        cx,
                        locals,
                        log,
                        fuel,
                    ) {
                        match inlined {
                            InlinedResult::Value { prelude, value: v } => {
                                out.extend(prelude);
                                **value = v;
                                out.push(stmt);
                                log.push((PASS_NAME, KLog::Rewrite));
                                changed = true;
                                return changed;
                            }
                            InlinedResult::Throw { prelude, exception } => {
                                out.extend(prelude);
                                out.push(Stmt::Throw(exception));
                                log.push((PASS_NAME, KLog::Rewrite));
                                changed = true;
                                return changed;
                            }
                            InlinedResult::Void { .. } => {}
                        }
                    }
                    out.push(stmt);
                    return changed;
                }
            }
            // First rewrite sub-expressions of `e` (excluding top-level `e` itself if it's a static call).
            if as_static_call(e).is_some() {
                if let ExprKind::Call { args, .. } = &mut e.kind {
                    for a in args {
                        changed |=
                            rewrite_expr(a, caller_cid, cx, locals, log, fuel, depth + 1, true);
                    }
                }
                if let Some(inlined) =
                    try_inline_call(e, Slot::Stmt, caller_cid, cx, locals, log, fuel)
                {
                    match inlined {
                        InlinedResult::Void { prelude } => {
                            out.extend(prelude);
                            log.push((PASS_NAME, KLog::Rewrite));
                            changed = true;
                            return changed;
                        }
                        InlinedResult::Value { prelude, value } => {
                            out.extend(prelude);
                            // The result is discarded, but its evaluation (calls, traps,
                            // casts, field reads) must stay: kept as a statement where
                            // that is one, else bound to an unused `val`.
                            if value.is_statement_expression() {
                                out.push(Stmt::Expr(value));
                            } else if !expr_is_pure(&value, 0) {
                                match LocalId::from_index(locals.len()) {
                                    Some(lid) => {
                                        locals.push(temp_val_decl(&value));
                                        out.push(Stmt::Declare {
                                            local: lid,
                                            init: Some(value),
                                        });
                                    }
                                    // No local index left: keep the value as a statement.
                                    None => out.push(Stmt::Expr(value)),
                                }
                            }
                            log.push((PASS_NAME, KLog::Rewrite));
                            changed = true;
                            return changed;
                        }
                        InlinedResult::Throw { prelude, exception } => {
                            out.extend(prelude);
                            out.push(Stmt::Throw(exception));
                            log.push((PASS_NAME, KLog::Rewrite));
                            changed = true;
                            return changed;
                        }
                    }
                }
            } else {
                changed |= rewrite_expr(e, caller_cid, cx, locals, log, fuel, depth + 1, true);
            }
        }
        Stmt::Declare {
            local,
            init: Some(init_e),
        } => {
            if as_static_call(init_e).is_some() {
                if let ExprKind::Call { args, .. } = &mut init_e.kind {
                    for a in args {
                        changed |=
                            rewrite_expr(a, caller_cid, cx, locals, log, fuel, depth + 1, true);
                    }
                }
                if let Some(inlined) =
                    try_inline_call(init_e, Slot::Decl, caller_cid, cx, locals, log, fuel)
                {
                    match inlined {
                        InlinedResult::Value { prelude, value } => {
                            let lid = *local;
                            out.extend(prelude);
                            out.push(Stmt::Declare {
                                local: lid,
                                init: Some(value),
                            });
                            log.push((PASS_NAME, KLog::Rewrite));
                            changed = true;
                            return changed;
                        }
                        // `Slot::Decl` admits values only (see `try_inline_call`).
                        InlinedResult::Throw { .. } | InlinedResult::Void { .. } => {}
                    }
                }
            } else {
                changed |= rewrite_expr(init_e, caller_cid, cx, locals, log, fuel, depth + 1, true);
            }
        }
        Stmt::Return(Some(ret_e)) => {
            if as_static_call(ret_e).is_some() {
                if let ExprKind::Call { args, .. } = &mut ret_e.kind {
                    for a in args {
                        changed |=
                            rewrite_expr(a, caller_cid, cx, locals, log, fuel, depth + 1, true);
                    }
                }
                if let Some(inlined) =
                    try_inline_call(ret_e, Slot::ValueOrThrow, caller_cid, cx, locals, log, fuel)
                {
                    match inlined {
                        InlinedResult::Value { prelude, value } => {
                            out.extend(prelude);
                            out.push(Stmt::Return(Some(value)));
                            log.push((PASS_NAME, KLog::Rewrite));
                            changed = true;
                            return changed;
                        }
                        InlinedResult::Throw { prelude, exception } => {
                            out.extend(prelude);
                            out.push(Stmt::Throw(exception));
                            log.push((PASS_NAME, KLog::Rewrite));
                            changed = true;
                            return changed;
                        }
                        InlinedResult::Void { .. } => {}
                    }
                }
            } else {
                changed |= rewrite_expr(ret_e, caller_cid, cx, locals, log, fuel, depth + 1, true);
            }
        }
        Stmt::Throw(exc_e) => {
            if as_static_call(exc_e).is_some() {
                if let ExprKind::Call { args, .. } = &mut exc_e.kind {
                    for a in args {
                        changed |=
                            rewrite_expr(a, caller_cid, cx, locals, log, fuel, depth + 1, true);
                    }
                }
                if let Some(inlined) =
                    try_inline_call(exc_e, Slot::ValueOrThrow, caller_cid, cx, locals, log, fuel)
                {
                    match inlined {
                        InlinedResult::Value { prelude, value } => {
                            out.extend(prelude);
                            out.push(Stmt::Throw(value));
                            log.push((PASS_NAME, KLog::Rewrite));
                            changed = true;
                            return changed;
                        }
                        InlinedResult::Throw { prelude, exception } => {
                            out.extend(prelude);
                            out.push(Stmt::Throw(exception));
                            log.push((PASS_NAME, KLog::Rewrite));
                            changed = true;
                            return changed;
                        }
                        InlinedResult::Void { .. } => {}
                    }
                }
            } else {
                changed |= rewrite_expr(exc_e, caller_cid, cx, locals, log, fuel, depth + 1, true);
            }
        }
        _ => {}
    }
    out.push(stmt);
    changed
}

#[allow(
    clippy::too_many_arguments,
    reason = "threaded pass state for KBlock outline inlining"
)]
fn rewrite_kblock(
    block: &mut KBlock,
    caller_cid: ClassId,
    cx: &mut OutlineCx<'_, '_>,
    locals: &mut Vec<LocalDecl>,
    log: &mut Vec<(&'static str, KLog)>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH || fuel.is_exhausted() {
        return false;
    }
    let mut changed = rewrite_stmt_list(
        &mut block.stmts,
        caller_cid,
        cx,
        locals,
        log,
        fuel,
        depth + 1,
    );
    if let Some(v) = &mut block.value {
        changed |= rewrite_expr(v, caller_cid, cx, locals, log, fuel, depth + 1, true);
    }
    changed
}

#[allow(
    clippy::too_many_arguments,
    reason = "threaded pass state for expression-level outline inlining"
)]
fn rewrite_expr(
    e: &mut Expr,
    caller_cid: ClassId,
    cx: &mut OutlineCx<'_, '_>,
    locals: &mut Vec<LocalDecl>,
    log: &mut Vec<(&'static str, KLog)>,
    fuel: &mut Fuel,
    depth: usize,
    inline_self: bool,
) -> bool {
    if depth >= MAX_DEPTH || fuel.is_exhausted() || fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;

    match &mut e.kind {
        ExprKind::Lambda { body, .. } => match body {
            LambdaBody::Expr(inner) => {
                changed |= rewrite_expr(inner, caller_cid, cx, locals, log, fuel, depth + 1, true);
            }
            LambdaBody::Block(stmts) => {
                changed |= rewrite_stmt_list(stmts, caller_cid, cx, locals, log, fuel, depth + 1);
            }
        },
        ExprKind::KLambda(kl) => {
            changed |= rewrite_kblock(&mut kl.body, caller_cid, cx, locals, log, fuel, depth + 1);
        }
        ExprKind::When(w) => {
            if let Some(s) = &mut w.subject {
                changed |=
                    rewrite_expr(&mut s.e, caller_cid, cx, locals, log, fuel, depth + 1, true);
            }
            for arm in &mut w.arms {
                for cond in &mut arm.conds {
                    match cond {
                        WhenCond::Value(v) | WhenCond::In { range: v, .. } => {
                            changed |=
                                rewrite_expr(v, caller_cid, cx, locals, log, fuel, depth + 1, true);
                        }
                        WhenCond::Null | WhenCond::Is { .. } => {}
                    }
                }
                changed |=
                    rewrite_kblock(&mut arm.body, caller_cid, cx, locals, log, fuel, depth + 1);
            }
            if let Some(el) = &mut w.else_ {
                changed |= rewrite_kblock(el, caller_cid, cx, locals, log, fuel, depth + 1);
            }
        }
        ExprKind::IfExpr { cond, then, else_ } => {
            changed |= rewrite_expr(cond, caller_cid, cx, locals, log, fuel, depth + 1, true);
            changed |= rewrite_kblock(then, caller_cid, cx, locals, log, fuel, depth + 1);
            changed |= rewrite_kblock(else_, caller_cid, cx, locals, log, fuel, depth + 1);
        }
        ExprKind::TryExpr {
            body,
            catches,
            finally,
        } => {
            changed |= rewrite_kblock(body, caller_cid, cx, locals, log, fuel, depth + 1);
            for c in catches {
                changed |=
                    rewrite_kblock(&mut c.body, caller_cid, cx, locals, log, fuel, depth + 1);
            }
            if let Some(f) = finally {
                changed |= rewrite_stmt_list(f, caller_cid, cx, locals, log, fuel, depth + 1);
            }
        }
        ExprKind::Run(b) => {
            changed |= rewrite_kblock(b, caller_cid, cx, locals, log, fuel, depth + 1);
        }
        ExprKind::Remember { keys, calc } => {
            for k in keys {
                changed |= rewrite_expr(k, caller_cid, cx, locals, log, fuel, depth + 1, true);
            }
            changed |= rewrite_kblock(calc, caller_cid, cx, locals, log, fuel, depth + 1);
        }
        ExprKind::Elvis { value, default } => {
            changed |= rewrite_expr(value, caller_cid, cx, locals, log, fuel, depth + 1, true);
            match &mut **default {
                ElvisDefault::Expr(d) | ElvisDefault::Throw(d) | ElvisDefault::Return(Some(d)) => {
                    changed |= rewrite_expr(d, caller_cid, cx, locals, log, fuel, depth + 1, true);
                }
                ElvisDefault::Return(None) | ElvisDefault::Break(_) | ElvisDefault::Continue(_) => {
                }
            }
        }
        _ => {
            e.for_each_child_mut(|child| {
                changed |= rewrite_expr(child, caller_cid, cx, locals, log, fuel, depth + 1, true);
            });
        }
    }

    if !inline_self {
        return changed;
    }

    if let Some(inlined) = try_inline_call(e, Slot::Expr, caller_cid, cx, locals, log, fuel) {
        match inlined {
            InlinedResult::Value { prelude, value } => {
                if prelude.is_empty() {
                    *e = value;
                } else {
                    let ty = value.ty.clone();
                    let prov = e.prov;
                    *e = Expr::new(
                        ExprKind::Run(Box::new(KBlock {
                            stmts: prelude,
                            value: Some(Box::new(value)),
                        })),
                        ty,
                        prov,
                    );
                }
                log.push((PASS_NAME, KLog::Rewrite));
                return true;
            }
            // `Slot::Expr` only admits values (`try_inline_call` refuses and rolls back the rest).
            InlinedResult::Void { .. } | InlinedResult::Throw { .. } => {}
        }
    }

    changed
}

/// Whether `stmts` holds a static call into an outline class (charging one fuel per
/// expression visited); bodies without one are left untouched (no reallocation).
fn has_outline_call(stmts: &[Stmt], cx: &mut OutlineCx<'_, '_>, fuel: &mut Fuel) -> bool {
    let mut hit = false;
    walk::for_each_expr(stmts, &mut |e| {
        if hit || fuel.consume(1).is_err() {
            return;
        }
        if let Some((m, _)) = as_static_call(e) {
            hit = cx.targets_outline_class(m, fuel);
        }
    });
    hit && !fuel.is_exhausted()
}

/// Inlines the outline calls of one body transactionally: when the result nests deeper than
/// `dexrs_ast::MAX_DEPTH` (which the verifier and printers enforce), the body, its locals and
/// its log entries are restored and the inlining is refused.
fn rewrite_body(
    stmts: &mut Vec<Stmt>,
    locals: &mut Vec<LocalDecl>,
    caller_cid: ClassId,
    cx: &mut OutlineCx<'_, '_>,
    log: &mut Vec<(&'static str, KLog)>,
    fuel: &mut Fuel,
) -> bool {
    if !has_outline_call(stmts, cx, fuel) {
        return false;
    }
    let saved = stmts.clone();
    let saved_locals = locals.len();
    let saved_log = log.len();
    let changed = rewrite_stmt_list(stmts, caller_cid, cx, locals, log, fuel, 0);
    if changed && walk::nesting(stmts, dexrs_ast::MAX_DEPTH) > dexrs_ast::MAX_DEPTH {
        *stmts = saved;
        locals.truncate(saved_locals);
        log.truncate(saved_log);
        log.push((PASS_NAME, KLog::Refused("inlined body too deep".into())));
        return false;
    }
    changed
}

/// [`rewrite_body`] for a property initialiser expression.
fn rewrite_init_expr(
    init: &mut Expr,
    locals: &mut Vec<LocalDecl>,
    caller_cid: ClassId,
    cx: &mut OutlineCx<'_, '_>,
    log: &mut Vec<(&'static str, KLog)>,
    fuel: &mut Fuel,
) -> bool {
    let mut hit = false;
    walk::for_each_expr_in(init, &mut |e| {
        if hit || fuel.consume(1).is_err() {
            return;
        }
        if let Some((m, _)) = as_static_call(e) {
            hit = cx.targets_outline_class(m, fuel);
        }
    });
    if !hit || fuel.is_exhausted() {
        return false;
    }
    let saved = init.clone();
    let saved_locals = locals.len();
    let saved_log = log.len();
    let changed = rewrite_expr(init, caller_cid, cx, locals, log, fuel, 0, true);
    if changed && walk::expr_nesting_of(init, dexrs_ast::MAX_DEPTH) > dexrs_ast::MAX_DEPTH {
        *init = saved;
        locals.truncate(saved_locals);
        log.truncate(saved_log);
        log.push((PASS_NAME, KLog::Refused("inlined body too deep".into())));
        return false;
    }
    changed
}

impl Pass for OutlinePass {
    fn name(&self) -> &'static str {
        PASS_NAME
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        if fuel.is_exhausted() {
            return false;
        }
        let mut cx = OutlineCx::new(facts, &planned.program);
        let mut changed = false;

        for class in &mut unit.classes {
            if class.hidden.is_some() {
                continue;
            }
            if fuel.consume(1).is_err() {
                return changed;
            }
            let cid = class.id;
            clear_refusals(&mut class.kotlin_log);

            for mem in &mut class.members {
                if let MemberAst::Method(m) = mem {
                    if m.hidden.is_none() && m.tier < Tier::Listing && !m.has_no_body() {
                        clear_refusals(&mut m.kotlin_log);
                        changed |= rewrite_body(
                            &mut m.body.stmts,
                            &mut m.body.locals,
                            cid,
                            &mut cx,
                            &mut m.kotlin_log,
                            fuel,
                        );
                    }
                }
            }

            if let Some(kd) = class.kotlin.as_deref_mut() {
                for prop in &mut kd.properties {
                    if let Some(init) = &mut prop.init {
                        changed |= rewrite_init_expr(
                            init,
                            &mut kd.locals,
                            cid,
                            &mut cx,
                            &mut class.kotlin_log,
                            fuel,
                        );
                    }
                    if let Some(gb) = &mut prop.get_body {
                        changed |= rewrite_body(
                            &mut gb.stmts,
                            &mut gb.locals,
                            cid,
                            &mut cx,
                            &mut class.kotlin_log,
                            fuel,
                        );
                    }
                    if let Some(sb) = &mut prop.set_body {
                        changed |= rewrite_body(
                            &mut sb.stmts,
                            &mut sb.locals,
                            cid,
                            &mut cx,
                            &mut class.kotlin_log,
                            fuel,
                        );
                    }
                }
                for item in &mut kd.init_order {
                    if let KInit::Block(ss) = item {
                        changed |= rewrite_body(
                            ss,
                            &mut kd.locals,
                            cid,
                            &mut cx,
                            &mut class.kotlin_log,
                            fuel,
                        );
                    }
                }
            }
        }

        changed
    }
}

#[cfg(test)]
mod tests {
    use super::{access_visible, package_of_desc};
    use dexrs_model::AccessFlags;

    #[test]
    fn package_and_visibility_checks_are_exact() {
        assert_eq!(package_of_desc("Lfx/r8test/Box;"), "fx/r8test");
        assert_eq!(package_of_desc("[Lfx/r8test/Box;"), "fx/r8test");
        assert_eq!(package_of_desc("LRoot;"), "");
        assert!(access_visible(AccessFlags::PUBLIC, "a", "b"));
        assert!(!access_visible(AccessFlags::PRIVATE, "a", "a"));
        assert!(!access_visible(AccessFlags::PROTECTED, "a", "b"));
        assert!(access_visible(AccessFlags::NONE, "a/b", "a/b"));
        assert!(!access_visible(AccessFlags::NONE, "a/b", "a/c"));
    }
}
