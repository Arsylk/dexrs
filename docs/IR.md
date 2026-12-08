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
    pub local_bindings: Vec<LocalBinding>, // the values the debug locals hold (§6)
    pub locals_ended: u32,                 // local ranges a write ended early (§6)
    pub texts: Vec<Box<[u16]>>,            // TextId indexes this; empty unless the deobfuscation stage made the IR
    pub externs: Vec<ExternMethod>,        // ExternId indexes this; likewise
    pub extern_fields: Vec<ExternField>,   // ExternFieldId indexes this; likewise
}

pub struct ExternMethod { pub class: TypeId, pub name: Box<str>, pub descriptor: Box<str> }
pub struct ExternField  { pub class: TypeId, pub name: Box<str>, pub descriptor: Box<str> }

pub struct LocalBinding { pub local: LocalRangeId, pub value: ValueId, pub at: CodeUnit }
```

Ids are `u32` newtypes: `BlockId`, `InstId`, `ValueId`, `SwitchId`,
`ArrayDataId`, `LocalRangeId`, which indexes `meta.locals` (the debug
info's local variable ranges), and `TextId`, `ExternId` and `ExternFieldId`,
which index the three tables only the deobfuscation stage fills
(`docs/DEOBF.md` §2): a string the program's pool does not hold, as UTF-16
code units with lone surrogates kept, a framework method that has no
`MethodId` (its class has a `TypeId`; the method resolves from that class with
that descriptor by JVM method resolution over the class set,
`dexrs_types::resolve_framework_method`), and a framework static field that
has no `FieldId` (the class that declares it, which the read prints against,
its name and its type descriptor; plugin run P5).
A lifted IR has the three tables empty. `MethodIr::const_string(&self, symbols,
v: ValueId)` returns the UTF-16 code units of a `String` or `Text` constant
alike, and every IR reader of string constants goes through it
(`docs/DEOBF.md` §2.2). `CallSiteId` and `MethodHandleId` are
`dexrs_model::ids` types that `dexrs-ir` re-exports, as it does
`InvokeKind`. There are no pointers and no `Rc`. Everything a pass needs to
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
Const        { dst, value: ConstValue }            // I32(i32) | I64(i64) | String(StringId) | Text(TextId) | Class(TypeId) | MethodHandle(..) | MethodType(ProtoId)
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
StaticGet    { dst, kind, field: FieldTarget }   // Field(FieldId) | Extern(ExternFieldId)
StaticPut    { kind, field: FieldId, value }
Invoke       { dst: Option<ValueId>, kind: InvokeKind, target: InvokeTarget, args: Operands }
MonitorEnter { obj }
MonitorExit  { obj }
```

`ElemKind` is the Dalvik access width: `Int | Wide | Object | Boolean | Byte
| Char | Short`. `InvokeKind` is `Virtual | Super | Direct | Static |
Interface | Polymorphic | Custom`; `InvokeTarget` is `Method(MethodId)`,
`Polymorphic { method: MethodId, proto: ProtoId }`, `CallSite(CallSiteId)` or
`Extern(ExternId)` (deobfuscation stage only). `FieldTarget` is
`Field(FieldId)` or `Extern(ExternFieldId)` (deobfuscation stage only, for a
reflective static field read it makes direct); only `StaticGet` takes it, the
other field operations name a `FieldId`. `ConstValue::Text`,
`InvokeTarget::Extern` and `FieldTarget::Extern` keep the enums `Copy`. Every
consumer handles the three variants explicitly: a `Text` constant is a
`java.lang.String` constant like `String`, an `Extern` call is a call of the
class-set method its entry names, an `Extern` read is a read of the class-set
field its entry names.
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

Input the lifter refuses is an `Error` naming the instruction. `Error::verifier_rejects`
tells which refusals are ART's verifier's own hard failures, so that the method cannot
run as it is (a packer left a body that it restores at run time, `docs/DECOMPILE.md`
§11): a read of a register that holds no value on some path, a read of the wrong
width, a register outside the frame, control flow off the end, out of the code or into
an instruction, an invoke whose argument registers do not fit the prototype, a return,
field access or `move-result*` of the wrong type, a type operand of the wrong kind
(`check-cast`, `instance-of`, `new-instance`, `new-array`, `filled-new-array`), a
`move-result*` or `move-exception` out of place, an undefined opcode, and execution
entering a payload. A `move` or `move-object` of a register that holds no value is not
one (`UndefinedRegister { copy: true }`): ART merges "no value" with a value into a
conflict, which those may copy, and only a use of the copy fails. `move-wide` counts as
a copy too, conservatively (ART checks its register pair and rejects a conflict). The lifter's limits,
the budget, unresolved references and its own bugs are never one.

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
8. Every local binding names a range of `meta.locals` that declares a type
   and a live value (every value of a method is live, by rule 1) whose width
   matches that type, at a code unit inside the range (`start <= at <
   end`); the bindings strictly ascend by `(local, at, value)`, and
   `locals_ended` does not exceed the number of ranges.
9. Every `TextId`, `ExternId` and `ExternFieldId` an instruction uses indexes
   its table; an `Extern` entry's class is a valid `TypeId` of a class, its
   name is not empty and its descriptor is a well-formed method descriptor
   (an extern field's, a well-formed field descriptor); a `Text` constant is
   hinted `Exact(java.lang.String)` (`Ref` when the program does not intern
   that class, as for `const-string`). `ir::verify` checks the indices and
   that an `Extern` call's kind is neither `Polymorphic` nor `Custom`;
   `verify_with` checks the entries, the hints, and an extern field read's
   kind against its descriptor (rule 6, as for a field's type).

`verify` checks the invariants that need no symbols. `verify_with(&ir,
&symbols)` adds the width checks that need prototypes and field types:
invoke arguments and results (an `Extern` call's from its descriptor),
returned values, parameters, values hinted `Exact`, and bound values against
their local's declared type. A `Text` constant is hinted
`Exact(java.lang.String)`. The first error wins and names the block, instruction,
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

A `Text` constant prints as `const text "<escaped UTF-16>"` (the escapes of
`dexrs_ast::JString`), an `Extern` call names its entry as
`extern Lclass;->name(descriptor)` and an extern field read as
`sget.<kind> extern Lclass;->name:descriptor`, so a cleaned IR prints as
completely as a lifted one.

After the blocks come the array payloads, the try ranges, the line table,
the local variables (one line each, headed by their `LocalRangeId`), one
line per binding and, when a write ended ranges early, their count:

```
local l0 r1 @0002..@0008 "i" I
local l1 r0 @0001..@0009 "s" I
bind l0 "i" v3 @0002
bind l0 "i" v7 @0007
bind l1 "s" v1 @0001
locals ended early: 1
```

Golden files live under `fixtures/ir/<fixture>/<class>/<method>.ir` for a
curated subset of methods; the lifter's tests regenerate them with
`UPDATE_GOLDEN=1` and otherwise diff.

## 6. Local bindings

The debug info's local variables are `meta.locals`: `(reg, start, end)`
ranges with a name, a declared type and a generic signature, as ART's
debugger computes them. `local_bindings` ties each range to the SSA values
its register holds. The lifter records every instruction's write to a
register while it builds SSA and decides the bindings after phi pruning,
when phi hints and `Null` hints are final. It binds each range whose debug
info declares a type:

- to the value current in `reg` at `start` (what `read_variable` returns
  there: what the instruction that ends at `start`, or an earlier one of
  its block, wrote, or else the phi at the block's start or the one value
  every path into the block brings), with `at = start`, when that value
  has the local's width and its hint does not contradict the declared
  type;
- to every value that an instruction at `p` of `n` code units writes to
  exactly `reg` (the whole pair for a wide local) with `start < p + n <
  end` (`at = p + n`), and every phi placed for `reg` at a block start `b`
  with `start < b < end` (`at = b`), under the same width and hint
  condition. A value written by the instruction that ends a range belongs to
  the range that opens there.

A hint contradicts the declared type when it is `Prim` or `Exact` of
another primitive kind (exactly: `char` contradicts `int`) or of a class
that is provably not a subtype of the declared one (`Program::is_subtype`
answers `No`: so a proper supertype contradicts, `java.lang.Object` most
often, and a class whose relation the program cannot tell does not), `Wide`
for a reference, `Int32` for a reference unless the value is a `Const` 0 (§1
gives a null `Null` only at a direct reference use), or `Ref` for a
primitive. In code order, the first other write to `reg`, or to a register
overlapping it, and the first other phi for them ends the binding for the
rest of the range; `locals_ended` counts the ranges ended this way, for the
method report. Three kinds of change bind nothing and end nothing, and are
not counted:

- a write of a value that does not survive pruning (a copy of a phi nothing
  uses), whichever registers it writes: no statement assigns it;
- a value whose primitive kind Java widens to the declared one without a
  conversion instruction (JLS §5.1.2: `byte`, `short` or `char` into `int`,
  `byte` into `short`), as `int c = s.charAt(i)` writes it: Java assigns it
  to the local, but its kind is not the local's;
- a reference that contradicts a reference local when the next change of
  the local's registers is a `check-cast` of that very value written to
  `reg` (`x = (T) expr` evaluates `expr` into `x`'s register and casts it in
  place): the cast is the assignment, and is judged in its turn.

The same values at a range's start bind nothing either. A range with no
declared type, or one of `void`, is not bound. Ranges of one register never
overlap in debug info whose address only grows; a `DBG_ADVANCE_PC` that
wraps the address (ART's address is a `uint32_t`) can make them overlap, and
then of the ranges of a register that overlap one bound before, in order of
start and then of position in `meta.locals`, none is bound or counted. So
every change is examined for the ranges of at most three registers, and
binding stays linear in the changes and ranges whatever the debug info
holds. Bindings are remapped through compaction and pruning and sorted by
`(local, at, value)`.

Binding reads what construction left and creates nothing: when no read
computed the state of `reg` at a block start, the lifter walks back to the
writes and computed states that reach it, through catch edges as entry
states, and binds the one value they agree on; when they disagree no phi
exists to bind, and the range gets no binding at its start. A walk resolves
every state it enters, by strongly connected component (each state of a
cycle holds what the whole cycle brings), and the lifter remembers the
result per register, so no state is walked twice for one register. The
walks of one method take at most 2^25 steps in all, independent of the fuel;
once they are spent, a start that needs a new walk gets no binding.

## 7. Fuel

`Fuel` is a deterministic work budget counted in work units, not time:
`Fuel::new(units)`, `consume(units) -> Result<(), FuelExhausted>` (a failed
charge empties it), `remaining()`, `is_exhausted()` and
`Fuel::unlimited()`. Every stage of a method (lift, infer, structure, the
idioms) takes `&mut Fuel`; `lift` and `lift_method` charge one unit per code
unit, try range, handler entry, reachable instruction, edge and block, per
byte of the debug info item (charged as the line table decodes it, before
each entry is kept, and again before the local variables decode it), per
instruction lowered, per step of SSA construction (each state walked, phi
created and phi operand examined), and per local range, register change and
state or edge walked while binding, and fail with reason `budget` when it
runs out. The same input with the same budget stops at the same place on any
machine. Independently, SSA construction stops at 2^25 steps with a
malformed-input error, and the walks of binding stop at 2^25 steps of their
own, leaving the remaining range starts unbound (§6), so an unlimited budget
still bounds hostile input. A run of debug opcodes that emit nothing
(`DBG_ADVANCE_PC`, `DBG_ADVANCE_LINE`) is decoded in one step of
`dexrs-format`'s event iterator and charged when it ends; it is linear in
its bytes and keeps nothing.
