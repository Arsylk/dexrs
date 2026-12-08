//! Bytecode to SSA: block splitting, exception edges and on-the-fly SSA construction.
//!
//! The contract is `docs/IR.md` §2 and §3. [`lift`] turns the code item of one method
//! into a [`MethodIr`]: one forward pass that splits the reachable instructions into
//! blocks, derives every edge (exception edges included) and builds SSA form with
//! Braun et al.'s algorithm, with every Dalvik register access translated into values
//! and every table index into the program-wide ids of `dexrs-model`.
//!
//! # Control flow
//!
//! Only reachable code is lifted: the walk starts at code unit 0 and follows fallthrough,
//! branches, switch cases and, from every instruction that can throw inside a try range,
//! the handlers of that range. A handler that no reachable throwing instruction can
//! enter is not lifted, and neither are the instructions only it reaches. Blocks are split
//! at every branch target, after every branch, return and throw, where the covering try
//! range changes, at every handler entry, and inside a try range before every instruction
//! that can throw, so a catch edge leaves the block whose first instruction throws. A
//! `move-result*` cannot throw and stays in the block of the instruction whose result it
//! moves, whatever try range covers it.
//!
//! Two kinds of block cover no code of their own. When code unit 0 has predecessors, the
//! entry is an empty block that falls through into it. When a handler's first instruction
//! is also reached normally (not through a `move-exception`, which only a throw may
//! reach), the catch edges enter a block that holds the caught `Exception` and falls
//! through into the code. Both share the start of the block they lead to.
//!
//! # Values
//!
//! Registers become SSA values; `move*` renames, a `move-result*` becomes the result of
//! its invoke or `filled-new-array`, `move-exception` names the handler's `Exception`, and
//! `nop` vanishes. A wide value is one value keyed by its low register; a write to either
//! register of a pair kills it, and a wide read of anything but a live pair is an error.
//! Reading a register through a catch edge sees the state before the throwing
//! instruction: the throwing block's own writes do not count.
//!
//! Where paths that disagree on a register's width join (half of a wide value on one, a
//! one-register value or the other half on another), the register holds a conflict, as
//! in ART's verifier. `move` and `move-object` may copy a conflict, as ART allows; any
//! other read of it, `move-wide` included, is an error. A conflict that only moves copy
//! leaves nothing in the IR.
//!
//! Each value carries the [`TypeHint`](dexrs_ir::TypeHint) the bytecode proves:
//! `Exact` for parameters and `this`, field reads, invoke results, `new-instance`,
//! `new-array`, `filled-new-array` and `check-cast`, for `const-string`, `const-class`,
//! `const-method-handle` and `const-method-type` (their class, when the program interns
//! it; otherwise `Ref`), for a caught exception of one type and for the exception of a
//! catch-all (`java.lang.Throwable`, which every program interns); `Prim` for conversions,
//! compares, `array-length` and `instance-of`; `Null` for a `const 0` used directly where
//! Dalvik expects a reference; `Int32`, `Wide` or `Ref` otherwise. A phi has the join of
//! its operands' hints.
//!
//! # Local bindings
//!
//! The debug info's local variables ([`MethodMeta::locals`]) are tied to the values they
//! hold by the rule of `docs/IR.md` §6, decided once construction has pruned the dead
//! phis and given every phi its hint. A local range `(reg, start, end)` whose debug info
//! declares a type is bound to the value `reg` holds at `start` (written by the
//! instruction that ends there or earlier in its block, or brought by the block's phi
//! or by every path into it), and to every value written to exactly `reg` (the whole
//! pair for a wide local) by an instruction ending inside the range, or merged by a phi
//! for `reg` at a block start inside it; each binding needs a value of the local's
//! width whose hint does not contradict its type (a class contradicts a reference type
//! when it is provably no subtype of it). The first other write to `reg` or to a
//! register overlapping it ends the range's bindings, and
//! [`MethodIr::locals_ended`](dexrs_ir::MethodIr::locals_ended) counts the ranges ended
//! that way; a copy of a pruned phi, a primitive Java widens to the local's kind without
//! a conversion and a reference a `check-cast` in place replaces next bind nothing and
//! end nothing. Binding adds nothing to the IR but
//! [`MethodIr::local_bindings`](dexrs_ir::MethodIr::local_bindings), and its cost is
//! linear in the writes, phis and ranges whatever the debug info holds: ranges of one
//! register that overlap (debug info whose address wrapped) are bound once.
//!
//! # Fuel
//!
//! [`lift`] and [`lift_method`] charge their work to a [`Fuel`] budget as they go: one
//! unit per code unit, try range, handler entry, reachable instruction, edge and block
//! of the control-flow graph, per byte of debug info decoded (as the line table decodes
//! it, before each entry is kept, and again before the local variables decode it) and
//! per instruction lowered, one per step of SSA construction (each state walked, phi
//! created and phi operand examined), and one per local range, change of a register and
//! state or edge walked while binding locals. The count depends only on the input, so a
//! budget stops the same method at the same place every time. A lift whose fuel runs out
//! fails with [`Error::Budget`]. Independent of the fuel, a method that needs more than
//! 2^25 steps of SSA construction is [`Error::Malformed`], and the walks that find the
//! values at local range starts stop after 2^25 steps of their own and leave the
//! remaining starts unbound, so that an unlimited budget still bounds hostile input.
//!
//! # Errors
//!
//! Malformed bytecode is an [`Error`] naming the offending instruction's code unit, never
//! a panic. Debug info that cannot be decoded is not an error: the line table or the
//! local variables it cannot give stay empty, as ART's debugger then has none either.
//! Debug builds run [`dexrs_ir::verify()`] on every lifted method and report a failure as
//! [`Error::Verify`].
//!
//! # Example
//!
//! ```no_run
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! use dexrs_ir::Fuel;
//! use dexrs_model::{Program, Role};
//!
//! let bytes = std::fs::read("classes.dex")?;
//! let mut program = Program::new();
//! program.add_dex("classes.dex", dexrs_format::Dex::open(&bytes)?, Role::Primary)?;
//! program.finish()?;
//! for class in program.classes() {
//!     for method in class.methods.iter().filter(|m| m.code.is_some()) {
//!         let mut fuel = Fuel::new(1_000_000);
//!         let ir = dexrs_lift::lift_method(&program, method.id, &mut fuel)?;
//!         print!("{}", dexrs_ir::print(&ir, program.symbols()));
//!     }
//! }
//! # Ok(()) }
//! ```

#![forbid(unsafe_code)]
// Tests assert on inputs they built themselves, so unwrap, indexing and panic are the intended
// failure mode there. The lints stay on for the library build, which --all-targets also runs.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

mod bind;
mod cfg;
mod error;
mod lower;
mod meta;
mod ssa;
#[cfg(test)]
mod testdex;
#[cfg(test)]
mod tests;

use dexrs_format::Code;
use dexrs_insn::CodeUnit;
use dexrs_ir::{Fuel, MethodIr, MethodMeta};
use dexrs_model::{ClassDef, DexId, MethodDef, MethodId, Program};

pub use error::{Error, Result};

use crate::lower::{Category, Ctx, category};

/// Lifts the code item `code` of `method`, which `class` defines in DEX entry `dex`, into
/// SSA form.
///
/// `class` is a definition of `program` (a winning or a shadowed one) and `method` one
/// of its [`methods`](ClassDef::methods); `code` is the code item at `method.code`. The
/// method's prototype, `this` (for an instance method) and every symbol the instructions
/// name come from `program`, and its debug info is read through
/// [`MethodDef::encoded`]. A `method` whose per-file index does not name it in entry
/// `dex` is [`Error::NotDefined`]. See the [crate documentation](crate) for what the IR
/// holds and which input is rejected.
///
/// The work is charged to `fuel` as it is done (see [Fuel](crate#fuel)); when it runs
/// out the lift stops with [`Error::Budget`] and `fuel` is empty. On success `fuel` keeps
/// what is left, for the stages that follow.
pub fn lift(
    program: &Program<'_>,
    dex: DexId,
    class: &ClassDef,
    method: &MethodDef,
    code: &Code<'_>,
    fuel: &mut Fuel,
) -> Result<MethodIr> {
    lift_with(program, dex, class, method, code, fuel, lower::SSA_BUDGET)
}

/// [`lift`] with `ssa_budget` steps of SSA construction instead of
/// [`SSA_BUDGET`](lower::SSA_BUDGET), so tests can reach the bound with small methods.
pub(crate) fn lift_with(
    program: &Program<'_>,
    dex: DexId,
    class: &ClassDef,
    method: &MethodDef,
    code: &Code<'_>,
    fuel: &mut Fuel,
    ssa_budget: u64,
) -> Result<MethodIr> {
    if class.dex != dex {
        return Err(Error::WrongDex {
            given: dex,
            class: class.dex,
        });
    }
    let not_defined = Error::NotDefined { method: method.id };
    let symbols = program.symbols();
    let map = program.dex_map(dex).ok_or(not_defined.clone())?;
    let file = program.get_dex(dex).ok_or(not_defined.clone())?;
    // The definition must be the one its own entry lists: its per-file index names it.
    if map.method(method.idx) != Some(method.id) {
        return Err(not_defined);
    }
    let sym = symbols.get_method(method.id).ok_or(not_defined.clone())?;
    let proto = symbols.get_proto(sym.proto).ok_or(not_defined)?;

    let units = code.insns_size();
    if units == 0 {
        return Err(Error::EmptyCode);
    }
    let this = (!method.access.is_static()).then_some(class.ty);
    if this.is_some() && !symbols.is_class(class.ty) {
        return Err(Error::Malformed {
            at: CodeUnit(0),
            what: "the method's class is not a class type",
        });
    }
    let mut param_words = u32::from(this.is_some());
    for &p in &proto.params {
        param_words += match category(symbols, p) {
            Category::Narrow | Category::Reference => 1,
            Category::Wide => 2,
            Category::Void | Category::Invalid => {
                return Err(Error::Malformed {
                    at: CodeUnit(0),
                    what: "a parameter of the method's prototype has no register width",
                });
            }
        };
    }
    if code.ins_size > code.registers_size || u32::from(code.ins_size) != param_words {
        return Err(Error::BadFrame {
            registers: code.registers_size,
            ins: code.ins_size,
            param_words,
        });
    }

    // Decoding and splitting visit every code unit and handler entry about once.
    fuel.consume(u64::from(units).saturating_add(u64::from(code.tries_size()).saturating_mul(2)))?;
    let (tries, regions) = cfg::read_tries(code, map, symbols, units)?;
    let handlers: usize = regions.iter().map(|r| r.handlers.len()).sum();
    fuel.consume(handlers as u64)?;
    let graph = cfg::build(code.insns, units, &regions)?;
    fuel.consume(
        (graph.insns.len() as u64)
            .saturating_add(graph.succs.len() as u64)
            .saturating_add(graph.blocks.len() as u64),
    )?;
    let mut meta = MethodMeta {
        registers: code.registers_size,
        ins: code.ins_size,
        outs: code.outs_size,
        units,
        tries,
        lines: Vec::new(),
        locals: Vec::new(),
    };
    if code.debug_info_off.is_some() {
        // The line table is charged as it is decoded. The local variables decode the
        // same bytes again, inside dexrs-format, so they are charged before.
        let (lines, bytes) = meta::lines(file, code, fuel)?;
        meta.lines = lines;
        fuel.consume(bytes)?;
        meta.locals = meta::locals(file, map, &method.encoded(), code).unwrap_or_default();
    }

    let ctx = Ctx {
        program,
        symbols,
        map,
        dex: file,
        dex_id: dex,
        code: code.insns,
        ret: proto.ret,
        string: symbols.lookup_type("Ljava/lang/String;"),
        class: symbols.lookup_type("Ljava/lang/Class;"),
        method_handle: symbols.lookup_type("Ljava/lang/invoke/MethodHandle;"),
        method_type: symbols.lookup_type("Ljava/lang/invoke/MethodType;"),
        throwable: program.throwable_type(),
        ssa_budget,
    };
    let ir = lower::lower(&ctx, &graph, method.id, meta, this, &proto.params, fuel)
        .map_err(|e| mark_copy(e, code.insns))?;
    if cfg!(debug_assertions) {
        dexrs_ir::verify(&ir).map_err(Error::Verify)?;
    }
    Ok(ir)
}

/// Marks an [`Error::UndefinedRegister`] whose reading instruction is a `move`,
/// `move-wide` or `move-object` (any width of index) as a copy.
fn mark_copy(e: Error, insns: &[u8]) -> Error {
    match e {
        Error::UndefinedRegister { at, reg, .. } => {
            // The opcode is the low byte of the instruction's first code unit.
            let op = (at.0 as usize)
                .checked_mul(2)
                .and_then(|i| insns.get(i))
                .map(|&b| dexrs_insn::Opcode::from_byte(b));
            let copy = matches!(
                op,
                Some(
                    dexrs_insn::Opcode::Move
                        | dexrs_insn::Opcode::MoveFrom16
                        | dexrs_insn::Opcode::Move16
                        | dexrs_insn::Opcode::MoveWide
                        | dexrs_insn::Opcode::MoveWideFrom16
                        | dexrs_insn::Opcode::MoveWide16
                        | dexrs_insn::Opcode::MoveObject
                        | dexrs_insn::Opcode::MoveObjectFrom16
                        | dexrs_insn::Opcode::MoveObject16
                )
            );
            Error::UndefinedRegister { at, reg, copy }
        }
        e => e,
    }
}

/// Lifts method `method` of `program`: the winning definition of its class, read through
/// [`Program::method_def`], so `program` must be finished. The work is charged to `fuel`
/// as [`lift`] charges it.
///
/// Fails with [`Error::NotDefined`] when no class of the program defines the method and
/// with [`Error::NoCode`] when it is abstract or native; otherwise as [`lift`] does.
pub fn lift_method(program: &Program<'_>, method: MethodId, fuel: &mut Fuel) -> Result<MethodIr> {
    let not_defined = Error::NotDefined { method };
    let (class, index) = program.method_def(method).ok_or(not_defined.clone())?;
    let def = class.methods.get(index).ok_or(not_defined.clone())?;
    let off = def.code.ok_or(Error::NoCode { method })?;
    let dex = program.get_dex(class.dex).ok_or(not_defined)?;
    let code = dex
        .code(off)
        .map_err(|source| Error::Format { at: None, source })?;
    lift(program, class.dex, class, def, &code, fuel)
}
