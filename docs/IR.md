# The intermediate representation

One SSA IR carries a method from the lifter to the printers. Passes never
change its shape; they add side tables keyed by the IR's ids. This document is
the contract for `dexrs-ir` (definitions, verifier, printer) and `dexrs-lift`
(bytecode to IR). Read `docs/ARCHITECTURE.md` §4.6 first.

## 1. Shape

```rust
pub struct MethodIr {
    pub method: MethodId,                  // global id from dexrs-model
    pub entry: BlockId,
    pub blocks: Vec<Block>,                // BlockId indexes this
    pub insts: Vec<Inst>,                  // InstId indexes this
    pub values: Vec<Value>,                // ValueId indexes this
    pub operands: Vec<ValueId>,            // pool; Operands(start, len) slices it
    pub switch_tables: Vec<SwitchTable>,   // SwitchId indexes this
    pub array_data: Vec<ArrayData>,        // ArrayDataId indexes this
    pub params: Vec<ValueId>,              // incoming values in declaration order (this first)
    pub meta: MethodMeta,                  // registers, ins, outs, code units, debug tables, try ranges
}
```

Ids are `u32` newtypes: `BlockId`, `InstId`, `ValueId`, `SwitchId`,
`ArrayDataId`. There are no pointers and no `Rc`. Everything a pass needs to
look up is an index into one of the vectors above or into a side table. An IR instruction is an `Inst`; the decoder's `dexrs_insn::Insn` is a different
thing (one Dalvik instruction) and the two names are kept apart on purpose.

```rust
pub struct Block {
    pub insts: Vec<InstId>,        // in order; phis first, then Exception (if handler), then the rest
    pub term: Terminator,
    pub preds: Vec<Pred>,          // Pred { block: BlockId, edge: EdgeKind }
    pub succs: Vec<Succ>,          // Succ { block: BlockId, edge: EdgeKind }, derived from term and catches
    pub catches: Vec<Catch>,       // Catch { ty: Option<TypeId>, handler: BlockId }, in handler priority order; None = catch-all
    pub start: CodeUnit,           // first code unit covered, for provenance and ordering
    pub term_at: Option<CodeUnit>, // position of the terminator's own instruction; None when the block falls through
}

pub enum EdgeKind { Fallthrough, Jump, IfTrue, IfFalse, Switch(i32), SwitchDefault, Catch(Option<TypeId>) }
// A Goto's edge is Jump when term_at is Some (a goto instruction) and Fallthrough when it is None.
// InvokeKind is dexrs_model::InvokeKind, re-exported by dexrs-ir, not a second type.

pub enum Terminator {
    Goto(BlockId),
    If { cond: Cond, lhs: ValueId, rhs: Option<ValueId>, then_: BlockId, else_: BlockId }, // rhs None = compare with zero/null
    Switch { key: ValueId, table: SwitchId, default: BlockId },
    Return(Option<ValueId>),
    Throw(ValueId),
    Unreachable,                   // placeholder while building; never present in a verified method
}

pub struct Inst { pub op: Op, pub block: BlockId, pub at: CodeUnit }

pub struct Value { pub def: Def, pub hint: TypeHint }
pub enum Def { Inst(InstId), Phi(InstId), Param(u16), Exception(InstId) }
```

### Operations

Every operand is a `ValueId`. Literals are `Const` values. Registers do not
exist after lifting. Dalvik's `move*`, `move-result*` and `nop` have no `Op`:
moves rename, move-result folds into the producing invoke or
filled-new-array, nops vanish.

```
Const        { dst, value: ConstValue }            // I32(i32) | I64(i64) | String(StringId) | Class(TypeId) | MethodHandle(..) | MethodType(ProtoId)
Phi          { dst, args: Operands }               // one arg per predecessor, same order as block.preds
Exception    { dst }                               // first non-phi insn of a handler block; the caught value
Unary        { dst, op: UnOp, src }                // Neg/Not per kind, every conversion (I2L, I2F, ..., I2B, I2C, I2S)
Binary       { dst, op: BinOp, kind: NumKind, lhs, rhs }   // Add Sub Mul Div Rem And Or Xor Shl Shr Ushr over Int Long Float Double
Compare      { dst, op: CmpOp, lhs, rhs }          // CmplFloat CmpgFloat CmplDouble CmpgDouble CmpLong
InstanceOf   { dst, obj, ty: TypeId }
CheckCast    { dst, obj, ty: TypeId }              // defines a new value; the register is rebound to dst
ArrayLength  { dst, array }
NewInstance  { dst, ty: TypeId }
NewArray     { dst, ty: TypeId, len }              // ty is the array type
FilledNewArray { dst: Option<ValueId>, ty: TypeId, elems: Operands }
FillArrayData { array, data: ArrayDataId }
ArrayGet     { dst, kind: ElemKind, array, index }
ArrayPut     { kind, array, index, value }
InstanceGet  { dst, kind: ElemKind, obj, field: FieldId }
InstancePut  { kind, obj, field: FieldId, value }
StaticGet    { dst, kind, field: FieldId }
StaticPut    { kind, field: FieldId, value }
Invoke       { dst: Option<ValueId>, kind: InvokeKind, target: InvokeTarget, args: Operands }
MonitorEnter { obj }
MonitorExit  { obj }
```

`ElemKind` is the Dalvik access width: `Int | Wide | Object | Boolean | Byte
| Char | Short`. `InvokeKind` is `Virtual | Super | Direct | Static |
Interface | Polymorphic | Custom`; `InvokeTarget` is `Method(MethodId)`,
`Polymorphic { method: MethodId, proto: ProtoId }` or `CallSite(CallSiteId)`.
`dst` of an invoke is `Some` only when a `move-result*` consumed the result.

### Wide values

A `long` or `double` occupies a register pair in Dalvik and is one value here.
The lifter keys SSA variables by the low register and records the width; a
write to either register of a live pair kills the pair, and a wide read of a
register whose current definition is not wide is an error of the input, not a
panic.

### Type hints

The lifter records what the bytecode itself proves about each value in
`TypeHint`, and nothing more. `dexrs-types` owns inference; it starts from
these hints and never overwrites them.

```
Unknown                  // nothing known yet (should not survive lifting)
Int32                    // one of int, float, boolean, byte, char, short; also null when used as a reference
Wide                     // long or double
Ref                      // some reference type
Exact(TypeId)            // declared by a proto, field, new-instance, new-array, const-class, check-cast
Prim(Prim)               // exact primitive proven by the instruction (array-length -> I, instance-of -> Z, conversions, compares)
Null                     // const 0 proven to flow into a reference use
```

## 2. Control flow and exceptions

Blocks are split at every branch target, after every branch, return and
throw, at every try-range boundary, at every handler entry and, inside a try
range, **before every instruction that can throw**. The last rule is what
makes exception edges precise: an exception edge from block `B` carries the
register state at the **entry** of `B`, which is the state immediately before
the throwing instruction because that instruction is first in its block.

Concretely, when building SSA, reading a variable through an exception edge
from predecessor `B` does not consult `B`'s own definitions; it recurses to
`B`'s predecessors as if `B` defined nothing. Normal edges read `B`'s end
state as usual.

A handler block's first non-phi instruction is `Exception { dst }`. Its
`TypeHint` is `Exact(catch type)` for a single catch type, `Ref` when the
block is reached through catch edges with different types (type inference
computes the join), and `Exact(java.lang.Throwable)` for catch-all only.

Only reachable code is lifted. The lifter walks from the entry and from the
handlers of every try range that covers reachable code; instructions never
reached are not in the IR (the disassembler shows them; the decompiler has
nothing to say about them). A try range covering no reachable instruction
contributes no edges.

`Block.catches` keeps the original handler order so that structuring can
rebuild `catch` clause order; `Block.succs` lists catch successors after the
terminator's successors.

Decisions the lifter takes where the rules above are silent:

- **Handler reachability.** A handler is lifted only when a reachable
  instruction that can throw inside its try range can enter it. A try range
  that covers only non-throwing reachable code contributes no edge, and its
  handler is not lifted unless something else reaches it.
- **Range boundaries.** A try-range boundary is where the covering range
  changes between an instruction and the one it falls into. A `move-result*`
  takes the coverage of the invoke or `filled-new-array` it follows, because
  it cannot throw, so the pair is never split.
- **Synthetic blocks.** When code unit 0 has predecessors, an empty entry
  block `B0` falls through to it. When a handler's first instruction is also
  reached normally, a handler block (phis, `Exception`, fallthrough) is put in
  front of it; a `move-exception` reached normally is rejected, as ART rejects
  it. Block ids follow code order, so the entry is always `B0`.
- **Catch order.** Each type is caught once per block: the first handler for
  a type wins, as at run time, and a shadowed duplicate is not lifted. The
  catch-all comes last. `MethodMeta.tries` keeps every handler as the file
  lists it.
- **Hints.** `Exact` for parameters (prototype types), `this`, field reads,
  invoke results, `new-instance`, `new-array`, `filled-new-array`,
  `check-cast` and a caught exception of one type; `const-string`,
  `const-class`, `const-method-handle` and `const-method-type` give
  `Exact(java.lang.String / Class / invoke.MethodHandle / invoke.MethodType)`
  (`Ref` when the program does not intern that class);
  `Prim` for the conversions, `cmp*`, `array-length` and `instance-of`;
  `Int32`, `Wide` or `Ref` for arithmetic and `aget*`; `Null` for a `const 0`
  used directly where a reference is required. Phi hints are a monotone join
  of their operands.
- **Rejections.** Bytecode that ART's verifier rejects is a lift error naming
  the instruction: overlapping or unsorted try ranges, flow into a payload or
  off the end of the code, a `move-result*` not directly after its producer,
  category mismatches in returns, invoke arguments and field accesses, and the
  like. Nine hand-written methods of the smali fixtures are such bytecode:
  they exist to exercise every opcode for the decoder and disassembler
  oracles, which do not verify, and the lifter's tests list them as expected
  rejections.

## 3. Construction

`dexrs-lift` builds the IR in one forward pass with Braun, Buchwald, Hack,
Leißa, Mallon and Zwinkau's on-the-fly SSA construction: `write_variable`,
`read_variable` with incomplete phis for blocks whose predecessors are not yet
all seen, `seal_block` once they are, and trivial-phi removal. After the pass,
dead phis are pruned. No dominance frontiers are computed for construction.

Dominators (`DomTree { idom, children, rpo, dfs numbers }`) use
Cooper, Harvey and Kennedy's iterative algorithm over the full graph including
exception edges, and are provided by `dexrs-ir` as a side table. Loop
detection (back edges, natural loops with their headers, bodies and exits) is
also a side table in `dexrs-ir`.

Memory: one `MethodIr` is one arena. Vectors are sized from the code item on
lifting (instruction count bounds `insts` and `values`, block splits bound
`blocks`). Nothing per instruction is boxed.

## 4. Invariants (checked by `ir::verify`)

1. Every `ValueId` referenced by an instruction, phi, terminator or `params`
   is defined exactly once, and `Value.def` points back at that definition.
2. A use is dominated by its definition. For a phi, the argument for
   predecessor `P` is dominated-at-the-end-of `P` for normal edges and
   dominated-at-the-entry-of `P` for exception edges. Parameters dominate
   everything.
3. Phis come first in a block and have exactly `preds.len()` arguments in
   predecessor order. `Exception` appears only in handler blocks, exactly
   once, right after the phis, and handler blocks are entered only through
   catch edges.
4. `succs` is exactly what the terminator and `catches` imply, and `preds` is
   its transpose. The entry block has no predecessors. Every block is
   reachable from the entry. No `Unreachable` terminators remain.
5. No `Move`, `MoveResult` or `Nop` exists. An `Invoke` with `dst: Some` is
   the only producer of its value.
6. Widths agree: a value hinted `Wide` is used only where Dalvik expects a
   pair, and vice versa. Operands slices lie inside the pool.
7. Every `at` is a code unit inside the method's code, and among the blocks
   that cover code (an instruction other than a phi or `Exception`, or a
   terminator position) every `start` is unique. Synthetic entry and handler
   blocks share the start of the block they lead to.

`verify` checks the invariants that need no symbols. `verify_with(&ir,
&symbols)` adds the width checks that need prototypes and field types:
invoke arguments and results, returned values, parameters, and values
hinted `Exact`. The first error wins and names the block, instruction,
value and invariant.

`verify` is run by the lifter's tests on every method of every fixture and
of the real applications, and by the driver in debug builds.

## 5. Printing

`ir::print(&MethodIr, &Symbols) -> String` renders the canonical textual form
used by golden tests and debugging. It is deterministic and complete:

```
method Lcom/x/Y;->foo(I)I  regs=4 ins=2 outs=1 units=18
B0 @0000:
  v0 = param 0            ; this : Lcom/x/Y;
  v1 = param 1            ; I
  v2 = const i32 10       @0000  ; int32
  v3 = binary add.int v1, v2   @0002  ; prim I
  if ge v3, v1 -> B2 else B1   @0004
B1 @0006  preds: B0(iffalse):
  ...
B3 @0010  preds: B1(catch Ljava/lang/Exception;) B2(catch Ljava/lang/Exception;):
  v9 = phi [B1: v4, B2: v6]   @0010  ; int32
  v10 = exception          ; Ljava/lang/Exception;
  ...
```

Golden files live under `fixtures/ir/<fixture>/<class>/<method>.ir` for a
curated subset of methods; the lifter's tests regenerate them with
`UPDATE_GOLDEN=1` and otherwise diff.
