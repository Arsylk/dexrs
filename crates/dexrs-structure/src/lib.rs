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
//!    enclosing `try` statements (the chain the handlers' own code names when the rest of
//!    the list is that chain without the entries the own clauses shadow), and collapsed
//!    innermost first into single-entry `try` regions with their clause regions. A
//!    catch-all handler `Exception e; MonitorExit m; throw e` (covering itself, as javac
//!    and d8 emit it, or not, as R8 does) makes its region a `synchronized (m)` statement
//!    whose normal-exit `MonitorExit`s and handler are removed: the body is the code the
//!    `MonitorEnter` reaches before a block releases the lock (R8 leaves the code between
//!    them without catch edges where nothing can throw), a releasing block followed by
//!    code that can throw being the statement's join; a releasing block that ends in
//!    `throw` must throw to exactly the chain the statement escapes with. Several
//!    catch-all handlers `Exception e_i; goto J` that merge into one `phi(e_i);
//!    MonitorExit m; throw` (R8 splits the body's ranges) are one monitor handler, whose
//!    keys all belong to the region. A last catch-all whose
//!    code every normal exit of its `try` duplicates (`finally`) becomes the statement's
//!    `finally` block, its copies removed (`finally`). A `MonitorEnter`/`MonitorExit` pair
//!    of one block with nothing that can throw between them is a `synchronized` statement
//!    too (R8 drops the handler of such a body).
//! 2. **Loops, acyclic regions, switches** (`level`): each region is laid out by its
//!    dominator tree after Ramsey's "Beyond Relooper" (ICFP 2022): merge nodes are placed
//!    after the node that dominates them behind labeled blocks, loop headers wrap their
//!    code in `while (true)`, nodes a loop dominates but does not contain follow the loop.
//!    Short-circuit diamonds become `&&`/`||` conditions first, and multiple-entry cycles
//!    are split by duplicating nodes in the region tree. A switch case whose target only
//!    one other case's code reaches, by edges without copies, follows that case, which
//!    falls through into it. Labels that only reach where control goes anyway are removed
//!    afterwards.
//! 3. **Expressions and variables** (`coalesce`, `form`): phi webs and the values one
//!    debug local owns share a variable where their live ranges do not interfere
//!    (`coalesce`); every other local that binds an owned value is a copy assigned where
//!    it binds it. Single-use values are inlined into their use under Java's evaluation
//!    order (`docs/STRUCTURE.md` §1); constants are typed per use; `NewInstance` fuses with
//!    its `<init>` into `new` (one `new` per `<init>` when d8 shares the allocation between
//!    the arms of a conditional), and `<init>` on `this` in a constructor becomes
//!    `super(..)`/`this(..)`; float and double comparisons keep NaN's result; type repairs
//!    are applied; phis become variables assigned by parallel copies on their edges (a
//!    temporary per cycle), or a conditional expression.
//! 4. **Finishing** (`finish`): `while` and `do-while` forms, `else` after a branch that
//!    cannot complete normally moved out, labels dropped where unneeded, `return`s turned
//!    into breaks in static initialisers, a constructor's call hoisted out of leading
//!    labeled blocks, declarations placed by JLS chapter 16 definite assignment.
//!
//! # Decisions where the contract is silent
//!
//! - The parameters other than `this` are the first locals of the body, in declaration
//!   order, with role `Param`; `this` is `ExprKind::This`, never a local. A parameter
//!   shares its variable only with the values of its own debug name.
//! - Coalescing: a value only one phi reads, and a constant, join that phi's variable only
//!   through the debug local that owns them; a value that joins a group is assigned at
//!   its definition, never inlined; a handler phi joins a group with all its arguments or
//!   none; ranges without a name group nothing; whatever a constructor's
//!   `super(..)`/`this(..)` arguments are computed from stays out of every group. A store
//!   to a shared variable first makes every waiting definition a statement. A method
//!   whose liveness would take more than `coalesce::MAX_LIVE_WORDS` words keeps one
//!   variable per value.
//! - A variable is declared in the innermost list that holds all its occurrences; its
//!   first assignment becomes the declaration when it lies directly in that list,
//!   otherwise it is declared without an initialiser when every read sees it definitely
//!   assigned (JLS chapter 16, the `try` rules of §16.2.15 included), and with the type's
//!   default value otherwise. In a constructor nothing is declared before its call that
//!   the call does not need.
//! - A local copy of a range without a name, or of the owner's own name, is not printed.
//! - `finally`: the copies are matched instruction by instruction, operands value for
//!   value (or sharing a variable), with debug line numbers equal when the method has
//!   local variable information; a copy must be entered by exits of the statement only,
//!   leave by edges without copies, and define nothing read after it; the other clauses
//!   of the statement must throw nothing the handler does not cover. Otherwise the
//!   catch-all stays a catch clause.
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
//! - A `NewInstance` with no `<init>` that nothing reads (no instruction, phi, terminator,
//!   local copy or debug-local binding) and that allocates (its class is defined by the
//!   program or the class set, is neither abstract nor an interface, and is not
//!   `java.lang.Class`: for any other the instruction throws before it initialises
//!   anything) prints its class-initialisation effect as
//!   `dexrs$init(X.class);` (`docs/STRUCTURE.md` §2 step 5): an
//!   [`ExprKind::SynthCall`](dexrs_ast::ExprKind::SynthCall) naming the method's own
//!   class, which finish declares, carrying the allocation's provenance, with a
//!   synthesised class literal typed `Class<X>`. A program that does not intern
//!   `java.lang.Class` keeps the structuring failure (no helper could be declared there
//!   either). The deobfuscation stage's `Text` constants print as string literals of
//!   their UTF-16 code units and its `Extern` calls as
//!   [`ExprKind::ExternCall`](dexrs_ast::ExprKind::ExternCall) (`docs/DEOBF.md` §2.2).
//! - An effectful value computed before a `NewInstance` is never inlined into the `new`
//!   formed at its `<init>`: Java allocates before it evaluates the arguments. An earlier
//!   effectful definition whose one use is the same as the value being defined, and reads
//!   it first, waits on while that value inlines effectful operands.
//! - A catch clause's code must throw to exactly the chain enclosing its `try`;
//!   otherwise the method fails with [`Error::TryNesting`] rather than print a nesting
//!   that catches, or lets escape, what the bytecode does not.
//! - Catch lists are compared modulo shadowing: an entry an earlier entry catches all of
//!   (a catch-all, the same class, or a superclass, by the program's hierarchy) is one d8
//!   and R8 drop, so `[IOException]` nests in `[FileNotFoundException]` and `[<any>]` in
//!   any chain. Nesting that the own entries' shadowing alone makes true (the whole tail
//!   shadowed) is only a loose match, and a chain the handler's code names exactly (or
//!   with the entries the own clauses shadow left out) is preferred to a longer one it
//!   merely nests in.
//! - When no build without it succeeds, a catch clause may hold `try` statements of its
//!   own: the keys of its code whose first handler the clause's handler dominates stand
//!   for the chain those statements lie in (their parents, outwards, not past a
//!   `synchronized` key), the clause's chain is the one every remaining key nests in, a
//!   key ending in a catch-all whose handler lies outside the clause must be named by it,
//!   and a handler whose code throws nothing splits its key where the rest is the catch
//!   list of some block. Builds without this rule come first, so that every method they
//!   structure keeps its tree.
//! - An uncovered block whose only instruction that can throw is a `MonitorExit` of a
//!   lock the method takes, before a `return` or a jump, carries no catch key: it ends a
//!   `synchronized` body (javac's `catch (E e) { ..; return; }` inside one).
//! - A variable without a debug type is declared with the interface its uses name when
//!   every use is the receiver of a method of that interface (the most specific one when
//!   several), an argument, returned or stored value whose slot accepts it, or a
//!   comparison, and its definitions are classes that implement it (`ArrayList` values
//!   used through `List` declare `List`), so that javac calls the interface as the
//!   original does.
//! - A phi copy on an edge out of a block whose local copy already assigned the same
//!   value to the variable, nothing after it writing the variable, is left out.
//! - An `invoke-super` on anything but `this` keeps its receiver: Java has no form for
//!   it, and `dexrs_ast::verify` rejects the call.
//! - A `throw` whose operand the types repair with a cast (a debug local of a wider type
//!   binds it) casts to the operand's own class (what its definitions allocate, cast to,
//!   return, read or catch; the nearest common superclass for a phi), not to the use type
//!   `Throwable`, and leaves the cast out when the printed operand's own static type (an
//!   allocation, a cast, a variable declared so) already is a subclass of `Throwable`:
//!   javac checks a `throw` by its operand's static type (JLS §11.2.2). A catch parameter
//!   keeps a cast to its caught class, since its variable carries the widened type.
//! - A monitor handler R8 left (it does not cover itself) whose region does not match is
//!   taken as an ordinary catch-all; [`Ledger::monitor_catch_alls`] records why.
//! - Kotlin output (Phase 4) structures exactly as Java does for now.
//!
//! # Bounds
//!
//! Every stage charges the [`Fuel`] it is given for the work it does, and no stage's
//! work grows faster than its input times the nesting depth:
//!
//! - catch lists are at most 256 entries ([`Error::TryNesting`] beyond); whether one
//!   nests in another is decided by one walk per split of it, not per suffix, and which
//!   suffixes of a list are catch lists of blocks by one walk from its end over a trie of
//!   those lists' suffixes;
//! - the values the method locks are collected once for all builds of the region tree,
//!   so a block that releases a lock is classified in time linear in its instructions;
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
mod coalesce;
mod cx;
mod error;
mod finally;
mod finish;
mod form;
mod hier;
mod items;
mod jtype;
mod ledger;
mod level;
#[cfg(test)]
mod tests;
mod view;
mod wait;

use dexrs_ast::{Body, MethodKind, Tier};
use dexrs_ir::{BlockId, DomTree, Fuel, MethodIr, Op, ValueId};
use dexrs_model::{Program, TypeId};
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

/// The language the structured tree is printed in. Structuring takes it, as every cache key
/// does (`docs/ARCHITECTURE.md` §4.10), and the driver passes the unit's real language; the
/// structurer stores it and reads it nowhere, since it structures both targets alike: Kotlin's
/// extra expression forms are made by passes (`docs/KOTLIN.md` §1.1, §4.14).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OutputTarget {
    /// Java.
    #[default]
    Java,
    /// Kotlin (`docs/KOTLIN.md`): a unit the Kotlin plan marks Kotlin, structured as Java.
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
    cx.vars = coalesce::coalesce(&mut cx)?;
    note_const_locals(&mut cx);
    let hier = hier::build(&mut cx)?;
    inline_syncs(&mut cx)?;
    count_uses(&mut cx)?;
    let mut items = level::layout(&mut cx, &hier)?;
    if items::depth(&items) > level::MAX_NEST {
        return Err(Error::TooDeep);
    }
    let mut uses = items::Uses::new();
    items::count_uses(&items, &mut uses);
    // A second pass sees the loops and switches the first one left in tail position.
    for _ in 0..2 {
        let work = items::simplify(&mut items, &mut uses, &|it| item_prints_nothing(&cx, it));
        cx.charge(work)?;
    }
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
    let dropped = finish::finish(&mut body, &facts, &mut next_label, cx.fuel)?;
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
        vars: coalesce::Vars::default(),
        shared_inits: std::collections::HashMap::new(),
        inline_sync: std::collections::HashMap::new(),
        second_try: false,
        non_null: std::cell::OnceCell::new(),
        users: None,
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
    cx.vars = coalesce::coalesce(&mut cx)?;
    note_const_locals(&mut cx);
    let hier = hier::build(&mut cx)?;
    inline_syncs(&mut cx)?;
    count_uses(&mut cx)?;
    let mut items = level::layout(&mut cx, &hier)?;
    if items::depth(&items) > level::MAX_NEST {
        return Err(Error::TooDeep);
    }
    let (raw, lines) = items::dump(&items);
    cx.charge(lines)?;
    let mut uses = items::Uses::new();
    items::count_uses(&items, &mut uses);
    // A second pass sees the loops and switches the first one left in tail position.
    for _ in 0..2 {
        let work = items::simplify(&mut items, &mut uses, &|it| item_prints_nothing(&cx, it));
        cx.charge(work)?;
    }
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

/// Records in the ledger the constants that print as an assignment to their variable.
fn note_const_locals(cx: &mut Cx<'_, '_>) {
    let ir = cx.ir;
    for (k, inst) in ir.insts.iter().enumerate() {
        if let Op::Const { dst, .. } = inst.op {
            if cx.vars.is_const_var(dst) {
                if let Some(i) = dexrs_ir::InstId::from_index(k) {
                    cx.ledger.const_locals.push(i);
                }
            }
        }
    }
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

/// Whether an item prints no statement: a block that holds nothing but phis and
/// constants printed at their uses, or an edge whose copies all assign a variable its own
/// value.
fn item_prints_nothing(cx: &Cx<'_, '_>, it: &items::Item) -> bool {
    match it {
        items::Item::Block(b) => prints_nothing(cx, *b),
        items::Item::Copies(e) => cx
            .edge_copies(*e)
            .is_ok_and(|cs| cs.iter().all(|c| cx.vars.same(c.src, c.dst))),
        _ => false,
    }
}

/// Whether block `b` prints no statement: it holds nothing but phis and constants
/// printed at their uses, and no local copy.
fn prints_nothing(cx: &Cx<'_, '_>, b: BlockId) -> bool {
    !cx.vars.copy_at.contains_key(&b)
        && cx.ir.insts_of(b).all(|(_, inst)| match inst.op {
            Op::Phi { .. } => true,
            Op::Const {
                dst,
                value: dexrs_ir::ConstValue::I32(_) | dexrs_ir::ConstValue::I64(_),
            } => !cx.vars.is_const_var(dst),
            _ => false,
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
    let mut walks: Option<Walks> = None;
    // Which values anything reads, computed when an allocation has no <init>.
    let mut read: Option<Vec<bool>> = None;
    // `dexrs$init(X.class)` needs `java.lang.Class` for the literal's type.
    let class_type = symbols.lookup_type("Ljava/lang/Class;");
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
            Op::NewInstance { dst, ty } => {
                let calls = inits.get(dst.index()).cloned().unwrap_or_default();
                if calls.is_empty() {
                    // R8 keeps an allocation whose constructor call it removed for its
                    // class-initialisation effect: with nothing reading the object, it
                    // prints that effect exactly, when allocating would succeed.
                    if read.is_none() {
                        read = Some(read_values(cx)?);
                    }
                    let unread = read
                        .as_ref()
                        .is_some_and(|r| !r.get(dst.index()).copied().unwrap_or(true));
                    if unread && class_type.is_some() && instantiable(cx.program, ty) {
                        if let Some(s) = cx.special.get_mut(k) {
                            *s = Special::ClassInit;
                        }
                        continue;
                    }
                    return Err(Error::Uninitialised {
                        inst: i,
                        why: "a NewInstance without its <init>",
                    });
                }
                // d8 shares one allocation between the arms of `c ? new A(x) : new A(y)`:
                // each <init> becomes its own `new` when nothing else reads the object
                // before them and none follows another.
                if calls.len() > 1 && !shared_allocation(cx, i, dst, &calls, &mut walks, &inits)? {
                    return Err(Error::Uninitialised {
                        inst: i,
                        why: "a NewInstance whose <init> lies on more than one path",
                    });
                }
                for call in &calls {
                    if let Some(s) = cx.special.get_mut(call.index()) {
                        *s = Special::NewInit(dst);
                    }
                    cx.ledger.fused.push(*call);
                }
                if calls.len() > 1 {
                    cx.shared_inits.insert(dst, calls.len() as u32);
                }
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
    hoist_ctor_calls(cx)?;
    Ok(())
}

/// Whether `new-instance ty` allocates, so that an allocation nothing reads has one
/// effect, the initialisation of `ty` that `dexrs$init(ty.class)` prints: `ty` is a class
/// the program or the class set defines, neither abstract nor an interface, and not
/// `java.lang.Class`. For the others the instruction throws before it initialises
/// anything (`InstantiationError` for an abstract class or an interface, as `new` does,
/// JVMS §6.5; ART refuses to allocate a `Class`), and nothing is known of a class neither
/// defines.
fn instantiable(program: &Program<'_>, ty: TypeId) -> bool {
    let s = program.symbols();
    if !s.is_class(ty) || s.type_desc(ty) == "Ljava/lang/Class;" {
        return false;
    }
    let access = match program.class(ty) {
        Some(def) => def.access,
        None => match program.class_decl(ty) {
            Some(d) => d.class_access,
            None => return false,
        },
    };
    !access.is_abstract() && !access.is_interface()
}

/// Which values of the method anything reads: an instruction (a phi included), a
/// terminator, a local copy the type table records, or a debug local's binding.
fn read_values(cx: &mut Cx<'_, '_>) -> Result<Vec<bool>> {
    let ir = cx.ir;
    cx.charge(ir.insts.len() as u64 + ir.blocks.len() as u64 + ir.local_bindings.len() as u64)?;
    let mut read = vec![false; ir.values.len()];
    let mut mark = |v: ValueId| {
        if let Some(r) = read.get_mut(v.index()) {
            *r = true;
        }
    };
    for inst in &ir.insts {
        ir.uses_of(inst).for_each(&mut mark);
    }
    for b in &ir.blocks {
        b.term.uses().into_iter().flatten().for_each(&mut mark);
    }
    for c in cx.table.copies() {
        mark(c.value);
    }
    for b in &ir.local_bindings {
        mark(b.value);
    }
    Ok(read)
}

/// R8's horizontal class merging leaves one argument-free `super()` per merged class, on
/// disjoint paths that nothing with an effect precedes: they become one leading call
/// (`Removal::CtorCallHoisted`).
fn hoist_ctor_calls(cx: &mut Cx<'_, '_>) -> Result<()> {
    let ir = cx.ir;
    let calls = cx.ledger.ctor_insts.clone();
    if calls.len() < 2 {
        return Ok(());
    }
    let mut target = None;
    for &c in &calls {
        let Some(Op::Invoke {
            target: t, args, ..
        }) = ir.inst(c).map(|x| x.op)
        else {
            return Ok(());
        };
        if ir.operands_of(args).len() != 1 || target.is_some_and(|x| x != t) {
            return Ok(());
        }
        target = Some(t);
    }
    // Every path from the entry reaches one of the calls through code without effect.
    let mut seen = vec![false; ir.blocks.len()];
    let mut stack = vec![ir.entry];
    while let Some(b) = stack.pop() {
        if seen.get(b.index()) != Some(&false) {
            continue;
        }
        if let Some(x) = seen.get_mut(b.index()) {
            *x = true;
        }
        let block = cx.block(b)?;
        cx.charge(block.insts.len() as u64 + 1)?;
        let mut reached = false;
        for &i in &block.insts {
            if matches!(cx.special(i), Special::CtorCall { .. }) {
                reached = true;
                break;
            }
            // A constant, a string's included, has no effect anyone could see.
            let op = cx.inst(i)?.op;
            if !matches!(op, Op::Const { .. }) && crate::cx::op_effectful(ir, &op) {
                return Ok(());
            }
        }
        if reached {
            continue;
        }
        if !matches!(
            block.term,
            dexrs_ir::Terminator::Goto(_)
                | dexrs_ir::Terminator::If { .. }
                | dexrs_ir::Terminator::Switch { .. }
        ) {
            return Ok(());
        }
        stack.extend(
            block
                .succs
                .iter()
                .filter(|s| !s.edge.is_catch())
                .map(|s| s.block),
        );
    }
    for &c in &calls {
        cx.ledger.remove(c, Removal::CtorCallHoisted);
    }
    cx.ledger.hoisted_ctor = calls.first().copied();
    Ok(())
}

/// What the checks of shared allocations reuse across a method: for each instruction, the
/// value whose `<init>` it calls and its index in its block; a visit stamp per block.
struct Walks {
    owner: Vec<u32>,
    index: Vec<u32>,
    stamp: Vec<u32>,
    round: u32,
}

impl Walks {
    /// Built once per method that shares an allocation, in one pass over it.
    fn new(cx: &mut Cx<'_, '_>, inits: &[Vec<dexrs_ir::InstId>]) -> Result<Self> {
        let ir = cx.ir;
        cx.charge(ir.insts.len() as u64 + ir.blocks.len() as u64 + inits.len() as u64)?;
        let mut owner = vec![u32::MAX; ir.insts.len()];
        for (v, calls) in inits.iter().enumerate() {
            for c in calls {
                if let Some(slot) = owner.get_mut(c.index()) {
                    *slot = v as u32;
                }
            }
        }
        let mut index = vec![0u32; ir.insts.len()];
        for blk in &ir.blocks {
            for (k, i) in blk.insts.iter().enumerate() {
                if let Some(slot) = index.get_mut(i.index()) {
                    *slot = k as u32;
                }
            }
        }
        Ok(Self {
            owner,
            index,
            stamp: vec![0; ir.blocks.len()],
            round: 0,
        })
    }

    /// A fresh stamp: no block is marked with it yet.
    fn next(&mut self) -> u32 {
        self.round += 1;
        self.round
    }

    /// Marks block `b` with stamp `g`, returning whether it was marked already.
    fn seen(&mut self, b: BlockId, g: u32) -> bool {
        match self.stamp.get_mut(b.index()) {
            Some(s) if *s == g => true,
            Some(s) => {
                *s = g;
                false
            }
            None => true,
        }
    }
}

/// Whether the `<init>` calls `calls` of the object `v` that `NewInstance` `new` allocates
/// lie on disjoint paths, and every path from the allocation reaches one of them before
/// any other use of `v` (`docs/STRUCTURE.md` §2 step 5): a walk forward from the
/// allocation that stops at the calls, then one walk from all the calls at once, which
/// must reach none of them (none follows another, or itself around a loop) before the
/// allocation runs again. Each block is visited at most once per walk and each
/// instruction is recognised as a call in constant time.
fn shared_allocation(
    cx: &mut Cx<'_, '_>,
    new: dexrs_ir::InstId,
    v: ValueId,
    calls: &[dexrs_ir::InstId],
    walks: &mut Option<Walks>,
    inits: &[Vec<dexrs_ir::InstId>],
) -> Result<bool> {
    let ir = cx.ir;
    let Some(start) = ir.inst(new).map(|x| x.block) else {
        return Ok(false);
    };
    if walks.is_none() {
        *walks = Some(Walks::new(cx, inits)?);
    }
    let Some(w) = walks.as_mut() else {
        return Ok(false);
    };
    let is_call = |w: &Walks, i: dexrs_ir::InstId| w.owner.get(i.index()) == Some(&v.0);
    let pos = |w: &Walks, i: dexrs_ir::InstId| w.index.get(i.index()).map(|&k| k as usize);
    // From the allocation: nothing reads the object before an <init>.
    let g = w.next();
    let Some(k) = pos(w, new) else {
        return Ok(false);
    };
    let mut stack: Vec<(BlockId, usize, bool)> = vec![(start, k + 1, true)];
    while let Some((b, at, source)) = stack.pop() {
        if !source && (b == start || w.seen(b, g)) {
            continue;
        }
        let Some(block) = ir.block(b) else { continue };
        cx.charge(block.insts.len().saturating_sub(at) as u64 + 1)?;
        let mut stopped = false;
        for &i in block.insts.get(at..).unwrap_or(&[]) {
            let Some(inst) = ir.inst(i) else { continue };
            if is_call(w, i) {
                stopped = true;
                break;
            }
            if let Op::Phi { args, .. } = inst.op {
                // The object reaches this block through an edge: read before an <init>.
                if ir.operands_of(args).contains(&v) {
                    return Ok(false);
                }
                continue;
            }
            if ir.uses_of(inst).any(|u| u == v) {
                return Ok(false);
            }
        }
        if stopped {
            continue;
        }
        if block.term.uses().into_iter().flatten().any(|u| u == v) {
            return Ok(false);
        }
        for s in &block.succs {
            stack.push((s.block, 0, false));
        }
    }
    // From every call at once: no call reaches a call.
    let g = w.next();
    stack.clear();
    for &c in calls {
        let (Some(inst), Some(k)) = (ir.inst(c), pos(w, c)) else {
            return Ok(false);
        };
        if !cx.dom.dominates(start, inst.block) {
            return Ok(false);
        }
        stack.push((inst.block, k + 1, true));
    }
    cx.charge(calls.len() as u64)?;
    while let Some((b, at, source)) = stack.pop() {
        if !source && (b == start || w.seen(b, g)) {
            continue;
        }
        let Some(block) = ir.block(b) else { continue };
        cx.charge(block.insts.len().saturating_sub(at) as u64 + 1)?;
        if block
            .insts
            .get(at..)
            .unwrap_or(&[])
            .iter()
            .any(|&i| is_call(w, i))
        {
            return Ok(false);
        }
        for s in &block.succs {
            stack.push((s.block, 0, false));
        }
    }
    Ok(true)
}

/// R8 drops the handler of a `synchronized` body that cannot throw
/// (`docs/STRUCTURE.md` §2 step 1): a `MonitorEnter` and a `MonitorExit` of the same lock
/// in one block, no region took and nothing between them can throw, are a `synchronized`
/// statement.
fn inline_syncs(cx: &mut Cx<'_, '_>) -> Result<()> {
    let ir = cx.ir;
    for b in ir.block_ids() {
        let block = cx.block(b)?;
        cx.charge(block.insts.len() as u64 + 1)?;
        let mut open: Option<(dexrs_ir::InstId, ValueId)> = None;
        for &i in &block.insts {
            let op = cx.inst(i)?.op;
            if cx.removed(i) {
                if matches!(op, Op::MonitorEnter { .. } | Op::MonitorExit { .. }) {
                    open = None;
                }
                continue;
            }
            match op {
                Op::MonitorEnter { obj } => open = Some((i, obj)),
                Op::MonitorExit { obj } => {
                    if let Some((enter, lock)) = open.take() {
                        if lock == obj {
                            cx.inline_sync.insert(enter, i);
                            cx.ledger.remove(enter, Removal::MonitorEnter);
                            cx.ledger.remove(i, Removal::MonitorExit);
                        }
                    }
                }
                ref op if crate::cx::op_may_throw(op) => open = None,
                _ => {}
            }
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
    // The values local copies read, in blocks that are emitted.
    let copies = cx.table.copies();
    for (b, list) in &cx.vars.copy_at {
        if absorbed_blocks.get(b.index()).copied().unwrap_or(false) {
            continue;
        }
        for &(_, k) in list {
            if let Some(c) = copies.get(k) {
                uses.push((c.value, UseRef::Copy(k)));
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
