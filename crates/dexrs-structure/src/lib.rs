//! Region structuring, expression formation and out-of-SSA: typed SSA to AST.
//!
//! The contract is `docs/STRUCTURE.md` (§1, §2 and §4). [`structure`] turns one lifted
//! method ([`MethodIr`]) with its [`TypeTable`] into a statement tree
//! ([`dexrs_ast::Body`]) at the expression tier; [`structure_tier`] gives the statement
//! tier too and returns the [`Ledger`] the completeness check reads
//! ([`check_completeness`]). The IR is never changed: structuring builds its own region
//! tree over the lifted blocks.
//!
//! # Steps
//!
//! 1. **Monitor and exception regions** (`hier`): every block that can throw is keyed by
//!    its catch list; keys are split into their own catch clauses and the chain of
//!    enclosing `try` statements, and collapsed innermost first into single-entry `try`
//!    regions with their clause regions. A self-covering catch-all handler
//!    `Exception e; MonitorExit m; throw e` makes its region a `synchronized (m)`
//!    statement whose normal-exit `MonitorExit`s and handler are removed.
//! 2. **Loops, acyclic regions, switches** (`level`): each region is laid out by its
//!    dominator tree after Ramsey's "Beyond Relooper" (ICFP 2022): merge nodes are placed
//!    after the node that dominates them behind labeled blocks, loop headers wrap their
//!    code in `while (true)`, nodes a loop dominates but does not contain follow the loop.
//!    Short-circuit diamonds become `&&`/`||` conditions first, and multiple-entry cycles
//!    are split by duplicating nodes in the region tree. Labels that only reach where
//!    control goes anyway are removed afterwards.
//! 3. **Expressions and variables** (`form`): single-use values are inlined into their use
//!    under Java's evaluation order (`docs/STRUCTURE.md` §1); constants are typed per use;
//!    `NewInstance` fuses with its `<init>` into `new`, and `<init>` on `this` in a
//!    constructor becomes `super(..)`/`this(..)`; float and double comparisons keep NaN's
//!    result; type repairs are applied; phis become variables assigned by parallel
//!    copies on their edges (a temporary per cycle), or a conditional expression.
//! 4. **Finishing** (`finish`): `while` and `do-while` forms, `else` after a branch that
//!    cannot complete normally moved out, labels dropped where unneeded, `return`s turned
//!    into breaks in static initialisers, declarations placed.
//!
//! # Decisions where the contract is silent
//!
//! - The parameters other than `this` are the first locals of the body, in declaration
//!   order, with role `Param`; `this` is `ExprKind::This`, never a local.
//! - Variables are not coalesced: each value that is not inlined has its own variable,
//!   and each phi its own, so live ranges never interfere and captured values stay
//!   effectively final. A variable is declared in the innermost list that holds all its
//!   occurrences; its first assignment becomes the declaration when it lies directly in
//!   that list, otherwise the declaration takes the type's default value.
//! - A switch is wrapped in a labeled statement named by its own label until the finish
//!   step removes labels nothing names; `FillArrayData` becomes one `arr[k] = v;` per
//!   element, each element's bits read as the array's element type (a payload whose
//!   width is not that type's fails as malformed); a `Compare` used as a value prints a
//!   conditional expression with the same NaN result (`Long.compare` would need a method
//!   id the program may not intern), its operands stored in variables first when they
//!   have an effect, since it reads them twice.
//! - A type the code tests, casts to, allocates or names as a literal is printed as
//!   itself or not at all: an array of a class the program does not intern fails with
//!   [`Error::UnnamedType`]. Only an expression's static type (a field's, a return
//!   type) may stand in `java.lang.Object` for such a class.
//! - An effectful value computed before a `NewInstance` is never inlined into the `new`
//!   formed at its `<init>`: Java allocates before it evaluates the arguments.
//! - A catch clause's code must throw to exactly the chain enclosing its `try`;
//!   otherwise the method fails with [`Error::TryNesting`] rather than print a nesting
//!   that catches, or lets escape, what the bytecode does not.
//! - Kotlin output (Phase 4) structures exactly as Java does for now.
//!
//! # Bounds
//!
//! Every stage charges the [`Fuel`] it is given for the work it does, and no stage's
//! work grows faster than its input times the nesting depth:
//!
//! - catch lists are at most 256 entries ([`Error::TryNesting`] beyond); whether one
//!   nests in another is decided by one walk per split of it, not per suffix;
//! - a multiple-entry cycle is split only while the copies keep the region within four
//!   times its nodes plus 64 ([`Error::Irreducible`] otherwise, before copying);
//! - the layout lays a sequence of statements out by iteration (the node placed last
//!   after another, and the arm of an `if` whose other arm returns or throws, continue
//!   the list), so recursion grows with nesting only; it builds no region tree nesting
//!   deeper than twice `dexrs_ast::MAX_DEPTH`, and forms none deeper than
//!   `dexrs_ast::MAX_DEPTH` + 16 after label simplification ([`Error::TooDeep`]), so every
//!   walk over the tree, and dropping it, fits a 2 MiB stack in every build profile;
//! - the definitions waiting for their use are indexed, so a user touches only its
//!   operands and what it makes a statement;
//! - a source type has at most 64 nodes: a larger one prints raw at its outermost class,
//!   as one holding a hole does (`docs/TYPES.md` §3.2), and copying a type charges its
//!   nodes.

#![forbid(unsafe_code)]
// Tests assert on inputs they built themselves, so unwrap, indexing and panic are the intended
// failure mode there, and hand-built IR names its values with single letters. The lints stay on
// for the library build, which --all-targets also runs.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic,
        clippy::many_single_char_names
    )
)]

mod check;
mod cx;
mod error;
mod finish;
mod form;
mod hier;
mod items;
mod jtype;
mod ledger;
mod level;
#[cfg(test)]
mod tests;
mod wait;

use dexrs_ast::{Body, MethodKind, Tier};
use dexrs_ir::{BlockId, DomTree, Fuel, MethodIr, Op, ValueId};
use dexrs_model::Program;
use dexrs_types::{Type, TypeTable, UnitSignatures};

pub use check::check_completeness;
pub use error::{Error, Result};
pub use ledger::{Ledger, Removal};

use crate::cx::{Cx, Special, UseRef, ValInfo};
use crate::jtype::Conv;

/// The deepest nesting of the region tree, after label simplification, that is formed
/// into statements: a little more than `dexrs_ast::verify` accepts, since the finish step
/// can still flatten a few levels. The former, the finish step and the completeness check
/// recurse once per level and stay well within a 2 MiB stack in every build profile.
const MAX_FORM_DEPTH: usize = dexrs_ast::MAX_DEPTH + 16;

/// The type information structuring reads: the method's [`TypeTable`] and the unit's
/// signatures, which name type variables.
#[derive(Clone, Copy, Debug)]
pub struct Typing<'a> {
    /// The inferred types of the method's values and constant uses, with the repairs.
    pub table: &'a TypeTable,
    /// The generic declarations of the method's unit.
    pub sigs: &'a UnitSignatures,
}

/// The language the structured tree is printed in. Structuring takes it (and so does
/// every cache key) because Kotlin turns more phis into expressions (Phase 4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OutputTarget {
    /// Java.
    #[default]
    Java,
    /// Kotlin (Phase 4; structured as Java for now).
    Kotlin,
}

/// A structured method: its body, the tier it was formed at, and the accounting the
/// completeness check verifies.
#[derive(Clone, Debug, PartialEq)]
pub struct Structured {
    /// The statements and the local table. The first [`params`](Self::params) locals are
    /// the parameters other than `this`, in declaration order.
    pub body: Body,
    /// [`Tier::Expression`] or [`Tier::Statement`].
    pub tier: Tier,
    /// How many locals at the start of the table are parameters.
    pub params: usize,
    /// What each instruction, block and edge became.
    pub ledger: Ledger,
}

/// Structures a method at the expression tier (`docs/STRUCTURE.md` §2), runs the
/// completeness check (§4) and returns the body.
///
/// # Errors
///
/// [`Error`] says why the method falls back to the listing tier: an exhausted budget, a
/// `Bottom` type, an uninitialised object, a shape no Java statement nests, or a
/// completeness violation.
pub fn structure(
    ir: &MethodIr,
    types: &Typing<'_>,
    program: &Program<'_>,
    target: OutputTarget,
    fuel: &mut Fuel,
) -> Result<Body> {
    structure_tier(ir, types, program, target, Tier::Expression, fuel).map(|s| s.body)
}

/// Structures a method at `tier`: [`Tier::Expression`] inlines single-use values under
/// the effect-order rule; [`Tier::Statement`] stores every value that is not a constant,
/// a `new` or an argument of `super(..)`/`this(..)` in a variable, with the same control
/// flow. Any other tier is structured as the statement tier. The completeness check runs
/// before the result is returned.
///
/// # Errors
///
/// As for [`structure`].
pub fn structure_tier(
    ir: &MethodIr,
    types: &Typing<'_>,
    program: &Program<'_>,
    target: OutputTarget,
    tier: Tier,
    fuel: &mut Fuel,
) -> Result<Structured> {
    let tier = if tier == Tier::Expression {
        Tier::Expression
    } else {
        Tier::Statement
    };
    if let Some(i) = types
        .table
        .values()
        .iter()
        .position(|t| matches!(t, Type::Bottom))
    {
        return Err(Error::Bottom {
            value: ValueId::from_index(i).unwrap_or(ValueId(0)),
        });
    }
    let mut cx = context(ir, types, program, target, tier, fuel)?;
    setup(&mut cx)?;
    let hier = hier::build(&mut cx)?;
    count_uses(&mut cx)?;
    let mut items = level::layout(&mut cx, &hier)?;
    if items::depth(&items) > level::MAX_NEST {
        return Err(Error::TooDeep);
    }
    let mut uses = items::Uses::new();
    items::count_uses(&items, &mut uses);
    let work = items::simplify(&mut items, &mut uses, &|b| prints_nothing(&cx, b));
    cx.charge(work)?;
    // Forming, finishing and checking recurse once per level of the tree: deeper than a
    // body `dexrs_ast::verify` accepts, it fails here, before their recursion.
    if items::depth(&items) > MAX_FORM_DEPTH {
        return Err(Error::TooDeep);
    }
    let escaping = escaping_exceptions(&mut cx, &items)?;
    let mut former = form::Former::new(&mut cx)?;
    former.escaping = escaping;
    let stmts = former.method(&items)?;
    let params = former.params;
    let mut body = std::mem::take(&mut former.body);
    body.stmts = stmts;
    let mut next_label = items::max_label(&items).map_or(0, |l| l + 1);
    let facts = finish::MethodFacts {
        kind: cx.info.kind,
        declared_synchronized: cx.info.declared_synchronized,
        class: cx.info.class,
    };
    let (work, dropped) = finish::finish(&mut body, &facts, &mut next_label);
    cx.charge(work)?;
    if let Some(lock) = dropped {
        method_lock(&mut cx, &lock);
    }
    let s = Structured {
        body,
        tier,
        params,
        ledger: std::mem::take(&mut cx.ledger),
    };
    check::check(ir, &s, cx.fuel)?;
    Ok(s)
}

fn context<'a, 'p>(
    ir: &'a MethodIr,
    types: &Typing<'a>,
    program: &'a Program<'p>,
    target: OutputTarget,
    tier: Tier,
    fuel: &'a mut Fuel,
) -> Result<Cx<'a, 'p>> {
    let edges: usize = ir.blocks.iter().map(|b| b.preds.len()).sum();
    fuel.consume(ir.blocks.len() as u64 + ir.insts.len() as u64 + edges as u64 + 1)?;
    let info = cx::method_info(ir, program)?;
    let symbols = program.symbols();
    let this = match info.kind {
        MethodKind::Instance | MethodKind::Constructor => ir.params.first().copied(),
        MethodKind::Static | MethodKind::StaticInit => None,
    };
    Ok(Cx {
        ir,
        table: types.table,
        program,
        conv: Conv {
            sigs: types.sigs,
            symbols,
            object: symbols.lookup_type("Ljava/lang/Object;"),
            work: std::cell::Cell::new(0),
        },
        tier,
        target,
        fuel,
        info,
        dom: DomTree::new(ir),
        vals: vec![ValInfo::default(); ir.values.len()],
        special: vec![Special::None; ir.insts.len()],
        ledger: Ledger::for_method(ir),
        pred_slot: cx::pred_slots(ir),
        this,
        throwable: symbols.lookup_type("Ljava/lang/Throwable;"),
    })
}

/// The region tree of a method after steps 1 to 4 of `docs/STRUCTURE.md` §2, before
/// expressions are formed, as text: one item per line, blocks and edges by id. For
/// debugging and tests; the tree is printable at every step.
///
/// # Errors
///
/// As for [`structure`].
pub fn region_tree(
    ir: &MethodIr,
    types: &Typing<'_>,
    program: &Program<'_>,
    target: OutputTarget,
    fuel: &mut Fuel,
) -> Result<String> {
    let mut cx = context(ir, types, program, target, Tier::Expression, fuel)?;
    setup(&mut cx)?;
    let hier = hier::build(&mut cx)?;
    count_uses(&mut cx)?;
    let mut items = level::layout(&mut cx, &hier)?;
    if items::depth(&items) > level::MAX_NEST {
        return Err(Error::TooDeep);
    }
    let (raw, lines) = items::dump(&items);
    cx.charge(lines)?;
    let mut uses = items::Uses::new();
    items::count_uses(&items, &mut uses);
    let work = items::simplify(&mut items, &mut uses, &|b| prints_nothing(&cx, b));
    cx.charge(work)?;
    let (simplified, lines) = items::dump(&items);
    cx.charge(lines)?;
    Ok(format!("{raw}--- simplified\n{simplified}"))
}

/// The exception values read outside the catch clause that declares them (an enclosing
/// handler reading the inner clause's exception, as Kotlin's `use` does): they get a copy
/// variable, assigned when the clause starts, for those reads.
fn escaping_exceptions(
    cx: &mut Cx<'_, '_>,
    items: &[items::Item],
) -> Result<std::collections::BTreeSet<ValueId>> {
    let ir = cx.ir;
    let clauses = items::clauses(items);
    // The blocks that read each clause's exception value: a phi argument is read on
    // its edge, in the predecessor. One pass over the method.
    let mut readers: std::collections::HashMap<ValueId, Vec<BlockId>> =
        std::collections::HashMap::new();
    for (h, _) in &clauses {
        if let Some(v) = cx.exception_value(*h) {
            readers.entry(v).or_default();
        }
    }
    cx.charge(ir.blocks.len() as u64 + ir.insts.len() as u64 + clauses.len() as u64)?;
    if readers.is_empty() {
        return Ok(std::collections::BTreeSet::new());
    }
    for b in ir.block_ids() {
        let Some(block) = ir.block(b) else { continue };
        for u in block.term.uses().into_iter().flatten() {
            if let Some(r) = readers.get_mut(&u) {
                r.push(b);
            }
        }
        for (_, inst) in ir.insts_of(b) {
            if let Op::Phi { args, .. } = inst.op {
                for (k, a) in ir.operands_of(args).iter().enumerate() {
                    if let (Some(r), Some(p)) = (readers.get_mut(a), block.preds.get(k)) {
                        r.push(p.block);
                    }
                }
            } else if !inst.op.is_exception() {
                for u in ir.uses_of(inst) {
                    if let Some(r) = readers.get_mut(&u) {
                        r.push(b);
                    }
                }
            }
        }
    }
    let mut out = std::collections::BTreeSet::new();
    for (h, inside) in clauses {
        let Some(v) = cx.exception_value(h) else {
            continue;
        };
        if out.contains(&v) {
            continue;
        }
        let r = readers.get(&v).map_or(&[][..], Vec::as_slice);
        cx.charge(r.len() as u64 + 1)?;
        if r.iter().any(|b| !inside.contains(b)) {
            out.insert(v);
        }
    }
    Ok(out)
}

/// Records the `synchronized` block dropped for the method's modifier: the outermost
/// recorded `MonitorEnter` on the dropped lock (a constant printed at the lock's code
/// unit, or `this`), whose lock literal is no longer printed.
fn method_lock(cx: &mut Cx<'_, '_>, lock: &dexrs_ast::Expr) {
    let ir = cx.ir;
    let mut best: Option<(usize, dexrs_ir::InstId, Option<dexrs_ir::InstId>)> = None;
    for (k, r) in cx.ledger.removed.iter().enumerate() {
        if *r != Some(Removal::MonitorEnter) {
            continue;
        }
        let Some(i) = dexrs_ir::InstId::from_index(k) else {
            continue;
        };
        let Some(Op::MonitorEnter { obj }) = ir.inst(i).map(|x| x.op) else {
            continue;
        };
        let def = ir.value(obj).and_then(|v| v.def.inst());
        let matches = match (&lock.prov, def.and_then(|d| ir.inst(d))) {
            (Some(p), Some(d)) => matches!(d.op, Op::Const { .. }) && d.at == p.at,
            (None, _) => Some(obj) == cx.this,
            _ => false,
        };
        if !matches {
            continue;
        }
        let rpo = ir
            .inst(i)
            .and_then(|x| cx.dom.rpo_number(x.block))
            .unwrap_or(usize::MAX);
        if best.is_none_or(|(r, _, _)| rpo < r) {
            best = Some((rpo, i, def.filter(|_| lock.prov.is_some())));
        }
    }
    if let Some((_, enter, konst)) = best {
        cx.ledger.method_lock = Some(enter);
        if let Some(c) = konst {
            if let Some(h) = cx.ledger.heads.get_mut(c.index()) {
                *h = h.saturating_sub(1);
            }
        }
    }
}

/// Whether block `b` prints no statement: it holds nothing but phis and constants.
fn prints_nothing(cx: &Cx<'_, '_>, b: BlockId) -> bool {
    cx.ir.insts_of(b).all(|(_, inst)| {
        matches!(
            inst.op,
            Op::Phi { .. }
                | Op::Const {
                    value: dexrs_ir::ConstValue::I32(_) | dexrs_ir::ConstValue::I64(_),
                    ..
                }
        )
    })
}

/// Marks the instructions that print differently: `<init>` calls (fused with their
/// `NewInstance`, or `super(..)`/`this(..)` in a constructor) and unprinted erasure
/// casts.
fn setup(cx: &mut Cx<'_, '_>) -> Result<()> {
    let ir = cx.ir;
    let symbols = cx.symbols();
    // NewInstance -> its <init> calls.
    let mut inits: Vec<Vec<dexrs_ir::InstId>> = vec![Vec::new(); ir.values.len()];
    for (k, inst) in ir.insts.iter().enumerate() {
        let Some(i) = dexrs_ir::InstId::from_index(k) else {
            continue;
        };
        if let Some((recv, _)) = cx::init_receiver(ir, symbols, &inst.op) {
            if let Some(v) = inits.get_mut(recv.index()) {
                v.push(i);
            }
        }
    }
    for (k, inst) in ir.insts.iter().enumerate() {
        cx.charge(1)?;
        let Some(i) = dexrs_ir::InstId::from_index(k) else {
            continue;
        };
        match inst.op {
            Op::NewInstance { dst, .. } => {
                let calls = inits.get(dst.index()).cloned().unwrap_or_default();
                let [call] = calls.as_slice() else {
                    return Err(Error::Uninitialised {
                        inst: i,
                        why: if calls.is_empty() {
                            "a NewInstance without its <init>"
                        } else {
                            "a NewInstance whose <init> lies on more than one path"
                        },
                    });
                };
                if let Some(s) = cx.special.get_mut(call.index()) {
                    *s = Special::NewInit(dst);
                }
                cx.ledger.fused.push(*call);
                cx.ledger.remove(i, Removal::ConstructorFusion);
            }
            Op::CheckCast { .. } if cx.table.erasure_cast(i).is_some_and(|c| !c.printed) => {
                if let Some(s) = cx.special.get_mut(k) {
                    *s = Special::Transparent;
                }
                cx.ledger.remove(i, Removal::ErasureCast);
            }
            _ => {}
        }
    }
    // <init> on `this` in a constructor; every other <init> must complete a NewInstance.
    for (k, inst) in ir.insts.iter().enumerate() {
        let Some(i) = dexrs_ir::InstId::from_index(k) else {
            continue;
        };
        let Some((recv, m)) = cx::init_receiver(ir, symbols, &inst.op) else {
            continue;
        };
        if cx.special(i) != Special::None {
            continue;
        }
        if cx.info.kind == MethodKind::Constructor && Some(recv) == cx.this {
            let own = symbols
                .get_method(m)
                .is_some_and(|s| s.class == cx.info.class);
            if let Some(s) = cx.special.get_mut(k) {
                *s = Special::CtorCall { this: own };
            }
            cx.ledger.ctor_insts.push(i);
        } else {
            return Err(Error::Uninitialised {
                inst: i,
                why: "an <init> call on a value that is not a new object or this",
            });
        }
    }
    Ok(())
}

/// Counts the printed uses of every value: by the instructions and terminators that stay,
/// the phi arguments, and the lock of each `synchronized` statement.
fn count_uses(cx: &mut Cx<'_, '_>) -> Result<()> {
    let ir = cx.ir;
    let mut uses: Vec<(ValueId, UseRef)> = Vec::new();
    let mut must_var: Vec<ValueId> = Vec::new();
    let mut absorbed_blocks = vec![false; ir.blocks.len()];
    for b in &cx.ledger.handler_blocks {
        if let Some(x) = absorbed_blocks.get_mut(b.index()) {
            *x = true;
        }
    }
    for b in ir.block_ids() {
        cx.charge(1)?;
        let block = cx.block(b)?;
        let absorbed = absorbed_blocks.get(b.index()).copied().unwrap_or(false);
        for &i in &block.insts {
            let inst = cx.inst(i)?;
            match inst.op {
                Op::Phi { args, .. } => {
                    for &a in ir.operands_of(args) {
                        uses.push((a, UseRef::Phi(i)));
                    }
                    continue;
                }
                Op::Exception { .. } => continue,
                _ => {}
            }
            match cx.ledger.removed.get(i.index()).copied().flatten() {
                Some(Removal::MonitorEnter) => {
                    if let Op::MonitorEnter { obj } = inst.op {
                        uses.push((obj, UseRef::Inst(i)));
                    }
                    continue;
                }
                Some(Removal::ErasureCast) | None => {}
                Some(_) => continue,
            }
            let skip_receiver = matches!(cx.special(i), Special::NewInit(_));
            for (k, u) in ir.uses_of(inst).enumerate() {
                if skip_receiver && k == 0 {
                    continue;
                }
                uses.push((u, UseRef::Inst(i)));
            }
            if let Op::FillArrayData { array, .. } = inst.op {
                must_var.push(array);
            }
        }
        if !absorbed {
            for u in block.term.uses().into_iter().flatten() {
                uses.push((u, UseRef::Term(b)));
            }
        }
    }
    for (v, r) in uses {
        if let Some(info) = cx.vals.get_mut(v.index()) {
            info.uses += 1;
            info.user = Some(r);
        }
    }
    for v in must_var {
        if let Some(info) = cx.vals.get_mut(v.index()) {
            info.must_var = true;
        }
    }
    Ok(())
}
