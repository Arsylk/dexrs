# The re-lowering verifier

This is the contract for `dexrs-verify` (`docs/ARCHITECTURE.md` §4.10): it re-lowers the AST
of a printed unit to IR and checks, for each original `MethodId`, that the result is
isomorphic, modulo names, to the IR the method was structured from, after one shared
canonicalisation. It covers both output targets, which is why it is its own document and not
a section of `docs/KOTLIN.md`: the Java lowering and every canonical rule apply to Java
output alone, and Kotlin output adds a lowering and the original-side rules of §6. Read
`docs/IR.md`, `docs/STRUCTURE.md`, `docs/DECOMPILE.md` and `docs/KOTLIN.md` first.

## 1. What is checked

For a unit at the end of finish (`docs/DECOMPILE.md` §10, after legalise, the checks and the
tier decisions of that round), the verifier takes:

- the unit's AST, every class, member and body as it will print;
- for each method with code, the *reference* IR `ref(m)`: `ir_of(m)` (`docs/DEOBF.md` §1.2),
  which is the lifted IR or the IR stage's cleaned IR. For a Kotlin unit it is still `ir_of`,
  not `kir_of` (`docs/KOTLIN.md` §3.1): the coroutine step's deletions are checked by §6, so
  no rewrite is checked against its own output.

It checks:

- every method printed at tier 1 or 2 (*checked methods*); tiers 3 and 4 are stubs and are not
  equivalent by construction, and their marker says so;
- every hidden member with code (*absorbed* or *regenerated* members, §5.2).

The verifier compares the AST with the reference. That the printed text denotes the AST (that
kotlinc or javac binds each printed call, property, literal and class literal to the member,
constant and type the AST carries) is the printer's rule (`docs/KOTLIN.md` §5.6), tested per
rule, not something the verifier checks.

A checked method is **accepted** when §4 holds between the canonical forms (§3) of its
re-lowering (§2) and of `ref(m)` (with §6 applied to `ref(m)` where a recorded rewrite asks
for it); **rejected** with the first mismatch otherwise; **unverified** when its re-lowering
needs a rule that does not exist (`no lowering: <node>`) or the verifier's budget runs out
(`budget`).

The verifier is a pure function of the unit's AST, the reference IRs, the program, the plan
and the options. It never changes the AST or an IR; what a rejection does is finish's
decision (§7).

## 2. Re-lowering

`lower(unit: &UnitAst, facts) -> Lowered { methods: BTreeMap<MethodId, MethodIr>, .. }` builds
one `MethodIr` per original method from the printed constructs, the way the target's compiler
and d8 would compile them and `dexrs-lift` would lift the result, but directly from the AST:
there is no bytecode, no register and no debug information in between. The result obeys IR
invariants 1 to 6 and 9 (`docs/IR.md` §4) and the lifter's block discipline (`docs/IR.md` §2:
a block split before every instruction that can throw inside a try range, catch edges from
the blocks that can throw, handler blocks starting with `Exception`) over the try regions the
AST prints, not `MethodMeta`'s ranges, which a lowering from the AST does not have. Each
instruction's `at` is its provenance's code unit or, for a synthesised node with no
provenance, the enclosing node's, so invariant 7's uniqueness is not required; there are no
local bindings, so invariant 8 is vacuous. SSA is built over the AST's locals by Braun et
al.'s construction, implemented in `dexrs-verify` (`dexrs-lift`'s is register-based and
crate-private), so phis arise where the AST's control flow joins assignments. Every lowered instruction carries the provenance of the AST node it comes from;
provenance is used for reporting and as the first candidate when §4 pairs blocks, never as a
reason to accept.

Member, field and type references are lowered as the ids the AST carries. The alias table
plays no part: printed names, local names and numbering are exactly what "modulo names"
leaves out.

### 2.1 Java

Each construct is lowered as javac `--release 17` and d8 at the variant's settings compile
it, written down per construct in `crates/dexrs-verify/src/java/` with a fixture test whose
re-lowering of a printed fixture method equals that method's d8 IR. In outline:

- expressions in JLS §15.7 order: literals as constants; operators by `java_type` (binary
  numeric promotion as conversion instructions, compound assignment with its narrowing
  conversion, `&&`, `||` and `?:` as control flow joined by phis, `+` on `String` as d8's
  desugared `StringBuilder` chain with operands evaluated first, prior art §7); boxing and
  unboxing where `java_type` says Java inserts them, as `valueOf` and `xxxValue` calls;
  casts as `CheckCast` for a narrowing reference conversion and as conversions for
  primitives, nothing for a widening one; calls with the invoke kind the AST records;
  `new C(..)` as `NewInstance` and the `<init>` call;
- statements as javac's control flow: loops, `switch` (with javac's two switches for a
  `String`, the recorded form for an enum: `$SwitchMap` read or `ordinal()`), `try` with each
  `finally` body copied on every normal exit and into a catch-all handler that rethrows,
  `synchronized` with javac's monitor handler, try-with-resources and `assert` as javac
  expands them;
- unit-level folds back into their methods: field initialisers into each constructor after
  its `super(..)` and into `<clinit>` in declaration order (`docs/ARCHITECTURE.md` §4.10),
  enum constants into `<clinit>`, record members as d8 writes them, an inner or anonymous
  class's dropped constructor parameters and their stores before `super(..)` as the
  inner-classes pass recorded them, a lambda as the creation its fold recorded (`new C(..)`
  of the folded d8 class, or the `invoke-custom` it came from, `ExprKind::Lambda`'s `origin`)
  with its body lowered into the implementation method or the class's interface method. The
  Java records are `JavaFold`'s: an enum constructor's name and ordinal at the
  parameters R8 left them (`EnumCtor`), the printed field that keeps an enum's array
  (`EnumArray`), and one constructor call for those of the branches after it
  (`BranchedCall`: back in each branch with the arguments its test chooses). The other
  records are `docs/KOTLIN.md` §8's, which K1 adds to the Java nodes and the `COMMON` passes
  fill, Java output unchanged;
- legalise's helpers by what they do: `throw dexrs$sneaky(e)` as `throw e`, `dexrs$pre(x)` as
  its check followed by `x`, the bodies of `dexrs$arg`, `dexrs$clinit` and `dexrs$super$`
  helpers inlined at their call (the last as `invoke-super`), `dexrs$init(C.class)` as an
  unused `NewInstance` of `C`, `if (false) { throw (X) null; }` as nothing, as javac compiles
  it.

### 2.2 Kotlin

As kotlinc 2.4.21 and d8 compile the construct, written down per construct in
`crates/dexrs-verify/src/kotlin/` with the kotlinc lowering it follows (the prior-art note's
citations) and a fixture test like the Java ones. Every runtime member the lowering emits is
the member the runtime map resolved for its role (`docs/KOTLIN.md` §2.2), so a lowering
against an obfuscated program emits the renamed members, and against a d8 build the
referenced stdlib members. A role the map found inlined (the program has no member for it,
`docs/KOTLIN.md` §2.2) lowers as its inlined body where §2.2 gives that body (`Boxing.box*` as
`new B(x)`, the lateinit throw as `throw new X(m)`); any other unresolved role makes the
construct `no lowering`. In outline, what the passes of `docs/KOTLIN.md` §4 remove comes
back:

- parameter checks at entry for each parameter the declaration prints non-null where kotlinc
  checks (§4.8; by the *printed* visibility, since an `@InlineOnly` function is `private` in
  the class file and prints and recompiles as a public `inline fun`, and for the array of a
  `vararg` parameter whatever its element type), `checkNotNullExpressionValue` after a platform-typed expression in a checked
  position (the explicit `val x: T = e`, an argument, a return) with kotlinc's message,
  `checkNotNull` for `!!`;
- the cast kotlinc's bridge makes of a parameter erased to `Object`, for an override in a class
  without metadata whose interface names the parameter's type as its type argument
  (`object : FlowCollector<B> { override suspend fun emit(value: B) }`), on entry;
- a call whose declared return type is a type variable (or an array of one), where the AST types
  the call as what its use needs, as the call and the `CheckCast` to that type (the return,
  argument, variable, `?:` or `?.` type); the operand of an `as` as its erased value alone, so
  `f(x) as Number` has no cast to `f`'s own result type before the one to `Number`;
- `a.compareTo(b)` on two `Int`s or `Long`s as the `Compare` role's call;
- the body of a function printed `@Synchronized`, its parameter checks included, under the
  monitor of `this` (of the class, when static), as d8 writes `ACC_SYNCHRONIZED`;
- `==` on references as the `areEqual` overload kotlinc chooses for the operands' Kotlin
  types (the IEEE `(Double, Double)` and `Float` forms included), on non-null primitives as
  the comparison, `===` as the reference comparison;
- `x as T` with a non-null `T`, on an operand whose Kotlin type is nullable or a platform
  type, as the `checkNotNull(Object, String)` role call with kotlinc's message (`"null cannot
  be cast to non-null type "` and the rendering of `T`), then `CheckCast`; on an operand with
  a non-null Kotlin type as the `CheckCast` alone; `as T?` as the `CheckCast` alone; `as?` as
  the `instanceof` form;
- property syntax as the accessor calls, or the field access kotlinc uses for a private
  property; Java property syntax (`PropRef::JavaGetter`) as the getter or setter call;
  `object` and companion references as their `INSTANCE` and `Companion` reads;
- a `KCall` with omitted defaults as the `$default` call with its recorded stub, its
  constant masks and placeholders; `when` on an enum as the mapping read (the mapping class
  and field the fold recorded), with the recorded exception class's throw for a dropped
  `else`; string templates as d8's chain in the unit's string-concat mode (`docs/KOTLIN.md`
  §4.7), a template with a branching expression in an `Indy` unit after all its expressions;
  a `vararg` call's elements as an array of its explicit type argument where it has one, else
  of the type its elements share; a call whose declared result is a type parameter as the call
  and the cast to its argument; ranges and counted loops as kotlinc's loop shapes; `?.`, `?:` and smart casts as
  their branches;
- implicit boxing as `valueOf` calls, except in the body of a suspend function or suspend
  lambda, where every boxing, and every explicit `valueOf` of a box (which kotlinc rewrites
  too), is the `Boxing` role's call; a `Unit` result as the `Unit` read and `return`;
- a lambda as the creation its fold recorded, as in Java, a `@Composable` one that no factory
  call wrapped (`origin` `KotlinClass`) too; a suspend lambda as the creation
  `new C(captures, null)`, its parameters as the reads of the fields `create` stores;
- a `KCall` with `suspend` set (`docs/KOTLIN.md` §8), `g(a)`, as `g(a, CONT)`, where `CONT`
  is the method's continuation placeholder (§6.1); `coroutineContext` as the Continuation
  role's context getter on `CONT`;
- under Compose elision (`docs/KOTLIN.md` §4.4), a composable is lowered with its JVM
  parameters, the Composer and the masks included, so §4's initial state pairs them, and in
  any method (a composable, a composable lambda's block, or a method that only creates a
  composable lambda):
  - a `KCall` with `composable` set as the call with the pseudo-value `COMPOSE` (§6.3) in
    place of its Composer and `$changed` arguments; each parameter the call omits (one with a
    default) as the zero value of its JVM type, and the callee's `$default` masks as
    constants with the bit of each omitted parameter set, which §4 compares with the
    reference's (they decide which defaults run, so they are not scaffolding); for the
    invocation of a `@Composable` function value, the `invoke` with `COMPOSE` in place of the
    Composer and the boxed mask;
  - `remember(k_1, .., k_n) { calc }` as the pseudo-instruction `RememberKeys(k_1, .., k_n)`
    followed by `calc`, whose value is the expression's; a key that is a parameter or a
    receiver lowers as the read of that parameter's value, like any read of it;
  - `key(k_1, .., k_n) { body }` (`Stmt::ComposeKey`) as the pseudo-instruction
    `MovableKeys(k_1, .., k_n)` followed by `body`, each key lowered as an `Any?` argument
    (boxed as kotlinc boxes one);
  - a `@Composable` lambda as the pseudo-instruction `ComposableLambda(C, captures..)` (§6.3),
    `C` the block class its `origin` names and the captures in the order of `C`'s
    constructor, with its body lowered into `C`'s implementation method as for any lambda;
  - a parameter default `p: T = e` as the default block of `docs/KOTLIN.md` §4.5's stub shape
    at the method's entry, `if (($default & (1 << i)) != 0) p = e`, over the method's
    `$default` parameter.

## 3. Canonicalisation

The same rules apply to both sides, except those marked *original side*. Each rule is exact:
the two forms it identifies behave the same in every execution, so no rule can make the
verifier accept a method that behaves differently from its reference. A rule that is not
exact is not added to make a rejection go away; a rejection is a decompiler bug or a gap in
§2, and is fixed there.

1. **Control flow.** A block with no instruction and a `Goto` is threaded into its
   successor; `Fallthrough` and `Jump` edges are the same kind. The entry block stays when
   another block jumps to its successor: a loop header that became the entry would seem
   reached by its back edge alone, and the rules that read the only edge into a block would
   fold the loop's exit test. Last, a block in a `try` is split before every instruction that
   can throw, as the lifter splits the bytecode, so one `filled-new-array` and a store per
   element have the same blocks.
2. **Conditions.** Each `If`, with the `Compare` that feeds it when there is one, is reduced to
   the predicate it decides, NaN outcome included (`docs/STRUCTURE.md` §2 step 5's table):
   `rhs: None` is a comparison with `0` or `null`, operands are ordered with a constant on the
   right and the relation mirrored, and an `If` whose successors are swapped under the negated
   predicate is the same `If`. A float or double predicate is never negated into its
   complementary relation (NaN). A value the bytecode types `boolean` compared with `1`
   (`x == true`) is compared with `0` under the negated predicate.
3. **Switches.** A chain of `If`s comparing one value with distinct integer constants, each
   block of the chain holding nothing else, is a `Switch` on that value; a `Switch` case whose
   target is the default target is dropped; packed and sparse forms are one form.
4. **Constants.** `Const` instructions are removed and each operand that was a constant
   compares by kind and value: an `I32` by its bits, an `I64` likewise, `null` as an `I32` 0
   at a reference use, a `String` or `Text` constant by its UTF-16 content, a class constant
   by its `TypeId`. Constant sharing and rematerialisation by d8 then do not matter.
5. **Arithmetic.** An integral `Add`, `Mul`, `And`, `Or` or `Xor` matches with its operands in
   either order; integral `x - k` is `x + (-k)` for a constant `k`, and `k - x` is the
   reverse-subtract d8 writes; nothing is reassociated, and floating operations are compared
   as they are.
6. **Dead code.** An instruction that cannot throw, has no effect and has no use is removed,
   repeatedly; so is a phi with no use, and a phi whose operands are all one value is that
   value.
7. **Casts.** A `CheckCast` whose operand is `null`, or whose operand's type is a subtype of the
   target (`Program::is_subtype` answers `Yes` for the type each side's own typing gives:
   the `TypeTable` for the reference, `java_type` or `kotlin_type` for the lowering), is its
   operand: it cannot fail and changes no value. R8 removes such casts; legalise adds some.
   In a Kotlin unit so is a `CheckCast` that every path reaches with the value already tested
   (`InstanceOf`) or cast to a subtype of the target, and one of a phi each of whose operands
   is `null` or tested on its own edge (`y as? T`, which kotlinc casts after the join).
8. **Resolution.** A method or field reference compares by its resolved declaration
   (`resolve_method`, `resolve_field`): javac names the receiver's static type, R8 rebinds to
   the declaring class. `invoke-direct` and `invoke-virtual` of a private method of the
   calling class are one kind. An interface method, an external one included, is the
   declaration of its highest super-interface (`Closeable.close` is `AutoCloseable.close`),
   and a member called through a multi-file facade is the part class's.
9. **Accessors and forwarders.** A call of a method whose body is one of the accessor shapes of
   `docs/DECOMPILE.md` §8 (the accessors row: one field read, one field write, or one call
   and return; javac's, d8's and kotlinc's accessors, `$r8$lambda$` forwarders), or a final
   accessor of the default shape of `docs/KOTLIN.md` §4.9, is replaced by that body with its
   arguments substituted, to a depth of 8. The call also initialises the accessor's class, so
   it is replaced only when that cannot be missed: the class is init-free or the caller's own,
   an argument proves that an instance of it exists, or the body's first effect triggers the
   initialisation itself. In a Kotlin unit the last holds when that effect is an access of a
   `private` instance member of the accessor's class: kotlinc emits no nest-mate access, so
   `outer.f = v` in another class *is* `Owner.access$setF$p(outer, v)`, which evaluates the
   operands, initialises `Owner`, and only then throws for a `null` receiver. The access
   stands for all of that on both sides. A body with an effect before the access is not
   replaced; one that reaches another member, swaps its arguments or does more is replaced by
   exactly what it does, and so differs from the printed access. So is a call of a member the runtime map resolved
   to a role (`docs/KOTLIN.md` §2.2) whose resolved body, after §3, is straight-line with no
   handler, and whose class has no `<clinit>` or one the IR stage found init-pure
   (`docs/DEOBF.md` §4.2; without a stage, only a class with no `<clinit>` qualifies),
   since inlining the call drops the initialisation of the role's class, and R8 merges the
   runtime into other classes (hink's `Intrinsics` shares a class with `R.styleable` arrays):
   a call of the role and the role's body inlined in place (R8's inlining of
   `Boxing.box*` into `new B(x)`, of a null check) are then one form. A frame more or less is
   not observable to the program (its stack traces are not compared by any oracle either).
   On the reference side, V2 also inlines a call of an R8 outline that `docs/KOTLIN.md`
   §4.15's outline row accepts (straight-line, parameter-only, no `monitor` or handler), so
   a method that row rewrote compares equal.
10. **Null checks.** An unused `Objects.requireNonNull(x)`, an unused `x.getClass()` (R8's
    null check, prior art §16) and a call of a null-check role on `x` (`docs/KOTLIN.md` §2.2)
    are one canonical `NullCheck(x)`; a `NullCheck` of the result of the `CheckCast` just
    before it checks the operand, before the cast (which lets `null` through); a `NullCheck(x)`
    directly followed, with nothing between, by an instruction that dereferences or checks `x`
    is removed (the dereference throws the
    same `NullPointerException` there; the messages of `NullPointerException` are not part of
    the compared behaviour, as under the oracle's `-XX:-ShowCodeDetailsInExceptionMessages`,
    `docs/DECOMPILE.md` §13.3). *Original side, Kotlin target, D6 (a):* a
    `NullCheck(p)` of a parameter at the lowered method's entry that the reference's entry
    lacks is removed from the lowering and counted as `param-check-added` (`docs/KOTLIN.md`
    §11); a check of `p` further down in the reference is the body's own and is compared.
    After that, in a Kotlin unit, a `NullCheck(x)` is removed where `x` is known non-null: past
    a test of `x` against `null` or an instruction that dereferences or checks `x`, or for a
    phi of values each non-null on its edge. An entry check the lowering added never proves
    that, so a check the body makes stays where the reference has it.
11. **String builders.** `new StringBuilder()` followed by `append(c)` of a `String` constant
    `c`, with nothing between, is `new StringBuilder(c)`, R8's fold.
12. **Monitors.** A monitor handler (`docs/STRUCTURE.md` §2 step 1) is one canonical node
    "release `m` and rethrow", and the catch edges into it are compared on the blocks that
    can throw, which is all R8 keeps them on.
13. **Catch lists.** A block's catch list is compared modulo shadowing, as the structurer
    compares them (an entry an earlier entry of the list catches entirely is dropped). A
    block that cannot throw has none: nothing in it can, or only accesses of an object that
    is not null on any path there (`this`; and, in a second attempt at a method the first
    one rejects, one accessed before or found not null by a test), which R8 leaves out of its
    ranges and javac covers.
14. **Kotlin equality and concatenation.** A call of the `areEqual(Object, Object)` role
    whose operands both have one enum type (by each side's own typing) is the reference
    comparison `a == b`, since `Enum.equals` is final and is identity; this is the form
    kotlinc emits for `==` there. No rule equates `areEqual(a, null)` with `a == null`: it
    calls `a.equals(null)`, a user method whose result and effects Java's contract does not
    fix. A call of the `stringPlus` role on `(a, b)` is the concat chain of
    `a` and `b` (`stringPlus` is `self + other`, and kotlinc 2.4.21 compiles `a + b` to the
    chain).
15. **Empty reflective varargs (Kotlin).** A new array of length 0 used only as the vararg of
    `Class.getMethod`, `getDeclaredMethod`, `getConstructor` or `getDeclaredConstructor`,
    `Method.invoke` or `Constructor.newInstance` is `null`: these exact methods document `null`
    as no arguments (`dexrs_kotlin::null_vararg_is_empty`), and Kotlin output leaves such an
    argument out (`docs/KOTLIN.md` §3.3). A null check (rule 10) of the result of
    `Arrays.copyOf` or `copyOfRange` is dropped, since both return a new array or throw.
16. **Null selections.** A branch on `x == null` (or `x == 0`) whose two edges enter one block
    where every phi takes one value from both, or `null` from the null edge and `x` from the
    other, is removed: the phi is `x` on both. d8 keeps such a branch from `x?.value`.

Java constructors have a rule of their own, since Java writes no statement before `super(..)`:
the superclass call moves before what precedes it when nothing can tell. Stores into the
object's own non-volatile fields cross a constructor that keeps the object to itself (up to
`Object`: its own fields and the next constructor only, a listed framework constructor, or an
AIDL stub's `attachInterface(this, ..)` that no program class overrides). Everything that does
not use the object crosses a *pure* constructor, which only stores into its own fields and
creates objects whose creation has no effect (`dexrs_idioms::QUIET_CREATIONS`, or a pure
constructor of a class without a static initialiser), also from a later block to the start of
the method when its arguments are parameters and constants; and a pure call in a constructor
that then throws on every path without using the object is dropped. Each needs a class
without `finalize()`: an object whose constructor throws is then never seen.

## 4. Isomorphic modulo names

Names are everything that does not exist in the IR's semantics: local names, value and block
numbering, block order, the register allocation and copies the lifter already erased, and
debug information. Everything else is compared: operations with their kinds, member and type
ids (after §3.8), constants by value, the order of effects within a block, control flow and
exception edges.

The two canonical IRs `L` (lowered) and `R` (reference) are **isomorphic modulo names** when
the following simulation exists (§11 D9 of `docs/KOTLIN.md` explains why this reading and not
a bijection of blocks).

- A *state* is a pair of blocks `(b_L, b_R)` with a relation `M ⊆ values(L) × values(R)`, the
  pairs known to hold equal values on every execution that reaches both blocks together.
- The initial state is `(entry_L, entry_R)` with `M` pairing the parameters in order (and,
  for a coroutine, `CONT` with `CONT`, §6.1).
- **Instructions.** The instructions of `b_L` and `b_R`, in order, correspond one to one: the
  same operation, kind and ids, and for each operand position a pair in `M` (a constant
  operand by §3.4). The values each pair defines join `M`.
- **Terminators.** The same terminator kind with related operands; for an `If` the same
  predicate (§3.2), its `then` successors paired and its `else` successors paired; for a
  `Switch` the same key set (§3.3), each key's successors paired and the defaults paired; a
  `Return` of related values; a `Throw` of related values.
- **Exception edges.** The catch lists are equal (by type, §3.13) and each pair of handlers is
  paired, with the relation of the state's *entry* (an exception edge carries a block's entry
  state, `docs/IR.md` §2).
- **Transfer.** Along a paired edge `(e_L, e_R)` into `(c_L, c_R)`, `M` keeps the pairs whose
  values are still defined (both dominate the targets), adds `(p_L, p_R)` for each pair of
  phis whose operands on `e_L` and `e_R` are related, and adds `(v, p_R)` for each phi `p_R`
  of `c_R` whose operand on `e_R` is related to a value `v` that `c_L` uses without a phi
  (and symmetrically). On an execution along those edges the phi holds that operand, so every
  added pair holds.
- **Fixpoint.** The relation of a state is the intersection of the relations all its incoming
  paired edges carry, computed by a worklist from the initial state; the instruction and
  terminator conditions must hold under the fixpoint relation of their state. The number of
  states is at most `|blocks(L)| × |blocks(R)|`, and the relations only shrink, so the
  computation ends; it is charged to the verifier's fuel.
- **Coverage.** Every block and every edge of `R` reachable from its entry is the second
  component of some reachable state or paired edge, and every block and edge of `L` the
  first. Nothing of either side is left unmatched.
- **Determinism of the pairing.** From each state, each successor edge of `b_L` is paired
  with exactly one successor edge of `b_R` by the terminator rule, so a state has one
  successor state per edge and no search is needed.

Several states may share `b_R` (a tail the structurer duplicated, `docs/STRUCTURE.md` §2
step 3, a `finally` body javac copies and R8 merged) or share `b_L`. Where neither side
duplicated anything, the states are a bijection of blocks and the relation a bijection of
values, which is graph isomorphism in the plain sense.

A mismatch is reported with its kind (`block`, `instruction`, `operand`, `terminator`,
`catch`, `coverage`), the state's blocks and the provenance of the two instructions.

## 5. What each pass owes the verifier

### 5.1 Printed constructs

Every pass whose rewrite §2's lowering does not invert by itself records, in the AST node it
makes, what the lowering needs (`docs/KOTLIN.md` §8: the folded class, stub, mapping or
member ids). The rows of `docs/DECOMPILE.md` §8 and §8.1 and of `docs/KOTLIN.md` §4 each name
their verification: **regenerate** (§2 emits the removed code again) or **canonicalise** (§3
for both targets, §6 on the original side). A pass with neither is not allowed in a stage
that has the verifier; until a pass has one, a method it changed is `unverified: no lowering:
<pass>`, reported per pass.

The tidy passes of `docs/DECOMPILE.md` §8.1 need nothing: they rewrite into forms javac
compiles to the same IR after §3 (a guard clause, a merged condition, a constant local
inlined), and §4 checks that it is so.

### 5.2 Hidden members

A hidden member with code is one of:

- **absorbed**: its calls are inlined by §3.9 (accessors, forwarders) or its body is lowered
  inside another member (a lambda's implementation method, an inlined local class's
  methods); it is accepted when every call of it in the reference IRs of the unit lies in a
  checked or absorbed method;
- **regenerated**: the compiler writes it again from the printed declaration (a bridge,
  javac's default constructor, `values`/`valueOf`/`$values`, a record's members as d8 desugars
  them, and for Kotlin the generated members of `docs/KOTLIN.md` §4.1, §4.5, §4.9 to §4.12:
  `$default` stubs, accessors, data members, interface bridges and `DefaultImpls`,
  `@JvmStatic` proxies, `$cp` accessors, `$delegate` helpers, `$ENTRIES` and `getEntries`,
  `$$forInline` copies, each named by its `HideKind::Kotlin` rule, `docs/KOTLIN.md` §8); §2
  lowers the member from the declaration by the compiler's rule, and the result is compared with its `ref` by §4 like a
  checked method; or
- **accepted (canonical)**: what the Compose plugin, not the compiler's rule, regenerates: a
  restart lambda's class and implementation method (`KotlinHide::ComposeRestart`), accepted
  when §6.3's check 5 holds for the tail that names it; and a singleton holder
  (`KotlinHide::ComposeSingletons`) with its `<clinit>` and getters, accepted when §6.3's
  check 6 holds for it. Both are counted apart. The block classes a holder creates are
  absorbed: their implementation methods are lowered from the printed lambdas. A `$stable`
  field (`KotlinHide::ComposeStability`) is not code and is not checked.

A hidden member that is none of these is reported `hidden: unverified: <pass>`.

## 6. Canonicalisation on the original side

Some rewrites remove code that re-lowering cannot regenerate exactly, because its shape
depends on the compiler's liveness, slot order or a plugin's analysis (prior art §18). For
them the verifier applies the rewrite's recorded deletions to the reference, checks the
conditions below that make the deletion exact without trusting the recogniser, and compares
the rest by §4.

### 6.1 Coroutines

For each method the Kotlin IR step inverted, its `Inversion` record (`docs/KOTLIN.md` §3.1)
lists the deleted edges `E_d`, blocks `B_d` and instructions `I_d` of `ir_of(m)`, and the role
of each instruction of `I_d`. The verifier checks:

1. **Unreachability** (a CFG fact, no Kotlin knowledge): each edge of `E_d` is an edge of the
   dispatch other than key 0 (an edge of a `Switch`, after §3.3, whose key is a read of an
   `int` field of `CONT`'s value, after check 3's replacement, and whose target for key 0 is
   a block that remains) or the taken edge of an exit test (an `If` comparing with the
   sentinel the result of an invoke whose last argument is `CONT` and which the lowered side
   pairs with a suspend call, whose taken branch reaches a `Return` through blocks with only
   phis); and, with `E_d` removed from `ir_of(m)`, the blocks unreachable from the entry are
   exactly `B_d`. So a user `switch (this.state)` or a user test against the sentinel after a
   call that prints as no suspend call cannot be recorded as the machine.
2. **Dead stores** (an `xrefs` fact, plus the references the IR stage added,
   `StagePlan::added_refs`): every field that an instruction of `I_d` writes is read, in the
   whole program, only by instructions of `I_d`, by blocks of `B_d`, and by the continuation
   class's `invokeSuspend` (which is hidden with it); a reflective read through
   `@DebugMetadata` is not a program read. For a suspend lambda, a read of a parameter field
   before the dispatch is also allowed when every deleted store into that field stores the
   value of that read (kotlinc spills a parameter live across a point into its own field).
   Since the fallback-reduction stage (Wave 3) a `ParamFieldStore` of another value is also
   accepted (`docs/KOTLIN.md` §4.2, deletable instructions): a self-spill (a post-dispatch
   `check-cast` of the parameter, or a phi on a remaining edge, stored back into its own
   field) or a dead parameter's field reused as a spill slot. The check then requires that
   the whole-program read condition above holds for the field, that every remaining write to
   `this.f` is a deleted `ParamFieldStore`, and that a breadth-first walk over the remaining
   successors and catch handlers reaches no remaining read of `f` from any store that is not
   a self-spill. Like the rest of check 2, this is a CFG and `xrefs` fact and uses no
   recogniser.
3. **Kinds**: every instruction of `I_d` in a remaining block is of a deletable kind
   (`docs/KOTLIN.md` §4.2) for its recorded role, and every value it defines is used only by
   `I_d`, by `B_d`, or is the prologue's continuation value, which the canonical reference
   replaces by one pseudo-instruction `CONT = ContinuationOf(completion)` at the prologue's
   place (for a suspend lambda, `CONT` is `this` and there is no prologue). The remaining
   uses of `CONT` are the last arguments of suspend calls and receivers of the Continuation
   role's context getter (`docs/KOTLIN.md` §4.2 (E7)).

The recorded roles (`dexrs_kotlin::DeletedRole`) are `LabelStore`, `SpillStore`,
`ParamFieldStore`, `NullOutSpill`, `ThrowOnFailure`, `ResultRead`, `LabelRead`, `Sentinel`,
`Prologue` and `ExitTest`. K4 adds no role; it widens two:
- `Sentinel` also covers a `getCOROUTINE_SUSPENDED` call whose result d8 dropped (an invoke
  with no destination), so check 3 accepts it with no defined value; since Wave 3 the step
  deletes such a call in a tail-call suspend function too, and judges sentinel liveness per
  sentinel value (a builder tail's `S'` stays, a dead exit-test `S` is deleted);
- `ExitTest` also covers the checks a tail-call suspend function deletes
  (`invert_tail_call`).

The builder rows of `docs/KOTLIN.md` §4.2 (`suspendCoroutine`, `suspendCancellableCoroutine`,
`suspendCoroutineUninterceptedOrReturn`) delete nothing of their own: the prefix, `S'`, the
probe test and the probe call stay in `kir_of`, because kotlinc re-inlines the builder and
regenerates them, and a builder point in a machine deletes only what any point deletes. The
sites are recorded on the plan (`BuilderSite`), not in `Inversion`. V2 extends the checks for
them:
1. check 1 also accepts, as an exit test, an `If` comparing with the sentinel the `r` of a
   recorded builder tail directly before it, which the lowered side pairs with the builder
   call; `r` is then not an invoke with `CONT` last, and may itself be a sentinel;
2. check 3's remaining uses of `CONT` also include any use inside a recorded
   `suspendCoroutineUninterceptedOrReturn` region (mapped to the lowered lambda parameter),
   `intercepted(CONT)` in a recorded `CancellableContinuationImpl` or `SafeContinuation`
   prefix, and `probe(CONT)` in a recorded tail;
3. the reference's prefix and tail compare instruction for instruction with the builder the
   lowered side re-inlines from the `--kotlin-lib` jar (which is why the
   `suspendCancellableCoroutine` row requires mode 1 with `initCancellability`; an older
   kotlinx body would compare unequal and is refused up front);
4. an `sget` of `CoroutineSingletons.COROUTINE_SUSPENDED` and a `getCOROUTINE_SUSPENDED` call
   compare equal, on both sides and in body values;
5. R8's `(int, Continuation)` order of the CCI constructor is canonicalised by parameter
   role (needed since Wave 3: the CCI roles resolve by shape on R8-renamed kotlinx, and
   mobywatel's sites are accepted; `.r8o` sites, which have no probe test, are still
   refused);
6. since Wave 3 the builder rows also fire at a point of a named machine and inside a suspend
   lambda's `invokeSuspend`: a builder point deletes only what any point deletes, and its
   `S'`, test and probe stay in the reference; where kotlinc's try range is split between
   the prefix and the tail, the prefix block and the tail's test block have equal handler
   lists and the next split block has a single goto predecessor (catch-handler parity), so
   the reference's handlers match the lowered side's;
7. for use (b) in a function without a machine (the builder as a tail call's `X_j`,
   including a Unit tail), `invert_tail_call` deletes the check (`ExitTest`) and its sentinel
   `S''`; the completion's uses are then checked on `ir_of(m)`, before the deletion, against
   the recorded `BuilderSite`.

For a suspend lambda, the null completion of each creation is checked at the parameter
index the class's `<init>` (or its base's `<init>`, when R8 removed the class's) forwards to
`super(arity, completion)`, or as a value R8 constant-propagated to `null`, not at an assumed
trailing position; a tail-call suspend function's continuation argument is located by the
callee's continuation position (`suspend_call_cont_arg_pos`, which handles `$default`
stubs).

The canonical reference is then `ir_of(m)` without `E_d`, `B_d` and `I_d`, with `CONT`, and
§3 applied; the lowered side is §2.2's, each suspend call taking `CONT` as its last argument.
Tail-call suspend functions are handled the same way, with no dispatch and `CONT` the
completion parameter.

Checks 1 and 2 use no recogniser, so the deletion of control flow and of state is verified
independently of the step that made it. Check 3 relies on the runtime map's roles (a deleted
call is a `throwOnFailure`, a `nullOutSpilledVariable`, the sentinel load), so for those few
instructions the verifier is only as good as the roles; the roles are checked separately
against R8's mapping files on the obfuscated fixture variants (`docs/KOTLIN.md` §10.1). A role
resolved from the program's own member is recognised from the callee's body, so a call is
deleted only when its callee does what the role says; a role resolved from a reference to a
member no program class defines (a d8 build of a program with the stdlib on the class path,
`docs/KOTLIN.md` §2.2) has no body to read, and there the check relies on the runtime name,
which kotlinc fixes and only a shrinker that processes the stdlib changes.

### 6.2 Other original-side forms

These canonical forms of §3 apply only to the reference, because only a compiler after the
source produces them: R8's null-check conversion and removal (§3.10), R8's `StringBuilder`
fold (§3.11), R8's switch-to-if-chain rewrite (§3.3, which applies to both sides but only the
reference ever needs it), and kotlinc's `nullOutSpilledVariable(x)` written as a `null` store
(prior art §18).

### 6.3 Compose elision

Elision is the default (`docs/KOTLIN.md` §4.4, §11 D5; under `--compose-plain` no Compose
code reaches a Kotlin unit). Each changed method's `ComposeElision` record
(`MethodAst::compose`, `docs/KOTLIN.md` §8) lists, in `ir_of(m)`'s ids, the deleted edges
`E_d`, blocks `B_d` and instructions `I_d`, each instruction with its `ComposeRole`, and the
restart tails, as §6.1's record does for a machine. A *scaffolding test* is an `If` or
`Switch` terminator whose tested values an instruction of `I_d` defines (the skip test,
`isTraceInProgress()`, the defaults-group test, the `remember` tests, the null test of
`endRestartGroup()`, the tests that build `$dirty`). The checks run on `ir_of(m)` itself,
whose ids the record uses; §3 is applied afterwards, to the canonical reference. The
verifier checks:

1. **Edges and blocks.** Every edge of `E_d` leaves a scaffolding test. With `E_d` removed,
   the blocks unreachable from the entry are exactly `B_d`, and every instruction of a block
   of `B_d` is in `I_d`. With `B_d` and the instructions of `I_d` then removed (those with the
   roles `RememberKey`, `RememberParam` and `StartMovableGroup` are replaced instead, below),
   the *reduction* leaves no scaffolding test: repeatedly, a scaffolding test with one edge
   left becomes a `Goto` along it, and one whose successors are all one block, once §3.1 has
   threaded the blocks left empty, becomes a `Goto` to that block (the nested tests that
   build `$dirty` reduce from the inside out).
2. **Kinds.** Every instruction of `I_d` is, for its recorded role: a call of a member of the
   Composer role or of a Compose role of `docs/KOTLIN.md` §2.2 (`startRestartGroup`,
   `endRestartGroup`, `updateScope`, `getSkipping`, `skipToGroupEnd`, `changed`,
   `changedInstance`, `isTraceInProgress`, `traceEventStart`, `traceEventEnd`,
   `startDefaults`, `endDefaults`, `getDefaultsInvalid`, `rememberedValue`,
   `updateRememberedValue`, the read of X's companion field and its `getEmpty`,
   `startReplaceGroup` and `endReplaceGroup` or their `Replaceable` forms, `startMovableGroup`,
   `endMovableGroup`, `joinKey`, `updateChangedFlags`); an integral arithmetic instruction,
   compare or phi whose operands are `$changed`, `$default`, constants or values of `I_d`;
   `Integer.valueOf` of such a value (the boxed mask of a function-value call); a constant;
   or the creation (`NewInstance` and its `<init>` call) of a restart tail's class. An
   instruction with the role `RememberParam { slot }` is an `And` of a value derived, through
   instructions of `I_d`, from `$changed_w` alone among the mask parameters and the constant
   `7 << s`, with `w = slot / 10`, `s = 3 (slot % 10) + 1`, whose result is used only by one
   equality comparison with the constant `2 << s` (a scaffolding test or a compare of
   `I_d`).
3. **Uses.** Every value an instruction of `I_d` defines is used only by instructions of
   `I_d`, by scaffolding tests, as a phi operand on an edge of `E_d` or from a block of
   `B_d`, as the Composer and `$changed` arguments of a composable call (`docs/KOTLIN.md`
   §4.4's composable-call row), or as the Composer operand of a composable-lambda call
   (below). A composable call's `$default` masks are not values of `I_d`.
4. **Pairing.** The restart key (the constant `startRestartGroup` takes) equals the trace key
   (`traceEventStart`'s first argument); the skipping side of the skip test, which `E_d`
   removes, holds only `skipToGroupEnd()`; every `startReplaceGroup` of `I_d` has one
   `endReplaceGroup` of `I_d` on every path from it; every `startMovableGroup` of `I_d` has one
   `endMovableGroup` of `I_d` on every path from it with no `Return` or `Throw` between them,
   and its second operand is a value `I_d` does not define (one key) or the root of a tree of
   `joinKey` calls of `I_d` whose results are used only by the tree and by that start; every
   `RememberParam { slot }` names a slot that, by `docs/KOTLIN.md` §4.4's slot order over the
   method's metadata, is a real parameter's, that parameter declares no default in the
   metadata (so no default assignment writes it), and the slot equals the one the
   instruction's mask constant gives.
5. **Restart tails.** Each tail names one `endRestartGroup` call of `I_d` before a `Return`,
   whose null test is a scaffolding test whose non-null side lies in `B_d`. Its class is a
   lambda class (`docs/DECOMPILE.md` §8's d8 shape or an R8 lambda-group case) created only
   there, whose `invoke` calls, directly or through the implementation method the tail names,
   the method itself with the captured values in order, its Composer argument and
   `updateChangedFlags($changed | 1)` (and the captured `$default` masks), then returns
   `Unit`. By `xrefs`, nothing else in the program names the class or the implementation
   method. The class and the implementation method are then hidden members **accepted
   (canonical)** (§5.2).
6. **Singleton holders.** A holder (`KotlinHide::ComposeSingletons`) has exactly the shape of
   `docs/KOTLIN.md` §4.4's holder row: its `<clinit>` creates `INSTANCE` and then stores into
   each other field the result of one `composableLambdaInstance` role call with constant key
   and `tracked` operands whose block operand is the creation of a class with no constructor
   parameters; each other method returns one field; by `xrefs` (with
   `StagePlan::added_refs`), each getter is called at exactly one site, on `INSTANCE`, in a
   method of the unit's file group that this check's canonicalisation (below) rewrote, and
   nothing else names the holder or its fields. The holder is then a hidden member
   **accepted (canonical)** (§5.2).

The canonical reference is `ir_of(m)` after check 1's removal and reduction, with these
replacements, and with §3 applied:

- **Composer and masks.** The Composer and `$changed` arguments of each composable call (and
  the Composer and boxed mask of each `@Composable` function value's `invoke`) are replaced by
  one pseudo-value `COMPOSE`, and the lowering's composable `KCall`s take `COMPOSE` in those
  positions (§2.2); §4 pairs `COMPOSE` with `COMPOSE` as it pairs `CONT`. The `$default`
  arguments and the arguments in the positions they mark stay and are compared.
- **`remember` keys.** The key tests of one `remember` shape, the instructions of `I_d` with
  the roles `RememberKey` (a keyed test, `changed(k)` or `changedInstance(k)`) and
  `RememberParam` (an intrinsic test), are replaced by one pseudo-instruction
  `RememberKeys(k_1, .., k_n)` at the first one's place, with one operand per test in
  evaluation order: a keyed test's `k`, and for an intrinsic test the value of the parameter
  its slot names (the method's parameter value, which no default assignment writes, check 4). For
  `remember { calc }` it has no operand and stands at the `rememberedValue` call's place.
  Removing the cached path leaves `calc` on the path, and the result's phi then has one
  operand, `calc`'s value (§3.6). §4 compares `RememberKeys` with the lowering's like any
  instruction, so the printed keys must be the reference's, in order, an intrinsic key
  being the very parameter whose bits the test read (`docs/KOTLIN.md` §11, D10).
- **`key` blocks.** Each `startMovableGroup` is replaced by one pseudo-instruction
  `MovableKeys(k_1, .., k_n)` whose operands are its second operand when it is one key, or
  the leaves of its `joinKey` tree, left to right; the `endMovableGroup` and `joinKey` calls
  are removed with `I_d`. The group key constant is dropped, as the restart key is.
- **Composable lambdas.** A call of a composable-lambda role (`rememberComposableLambda`,
  `composableLambda`, `composableLambdaInstance`) whose key and `tracked` operands are
  constants and whose block operand is the creation `new C` with its `<init>` call, used by
  nothing else, is replaced by one pseudo-instruction `ComposableLambda(C, a_1, .., a_k)` at
  the call's place, `a_i` the `<init>` call's arguments; the creation is removed with it.
  A getter call on a holder's `INSTANCE` (the read of `INSTANCE` and the call) is replaced by
  `ComposableLambda(C)`, `C` the class the holder's `<clinit>` creates for the field that
  getter returns. The lowering emits `ComposableLambda` for a `@Composable` lambda (§2.2).
  Keys, `tracked` and the wrapper have no source meaning (prior art §15.4); the block's body is
  checked in `C`'s implementation method, which has its own record.
- **Defaults.** A defaults group's scaffolding (`startDefaults`, `getDefaultsInvalid`,
  `endDefaults` and the `($changed & 1) == 0` test) is in `I_d`, so the default assignments
  `if (($default & b) != 0) p = e` that remain compare with the lowering's default blocks
  (§2.2), as do the default blocks the plugin emits without a group.

It then compares the rest.

A method accepted this way is **accepted (canonical)**, counted apart from accepted methods
and never as exact; it keeps its tier under `Enforce` and its marker comment
(`/* dex-rs: Compose boilerplate elided */`), and an acceptance criterion that asks for every
method accepted counts it as accepted.

## 7. Modes and place in finish

`DecompileOptions::verify: Option<VerifyMode>`, `VerifyMode` being `Off`, `Report` or
`Enforce`; CLI `--verify off|report|enforce`. The defaults (`docs/KOTLIN.md` §11, D8, decided
2026-11-18) are `Off` for `--target java`, so Java exports stay byte-identical, `report.json`
included, and `Enforce` for `--target kotlin`; `None` means the target's default. `--verify
report` turns the Java report on. Without `--verify`, the default is taken per unit, by the
language the unit prints in, not by `--target`: a Java unit under `--target kotlin` runs at
the Java default (`off`) and prints exactly as under `--target java`; only Kotlin units get
`Enforce` (the user, 2026-12-06: a Java APK exported with `--target kotlin` must not drop
methods that `--target java` prints). An explicit `--verify <mode>` applies to every unit.
The fixture oracles and the stage gates always run in
`Report` mode. The mode is part of the cache key (`docs/ARCHITECTURE.md` §4.10; the cache
lands in Phase 5).

- `Report`: after finish has settled every method of the unit, the verifier runs once over the
  unit and records its results. The output does not change.
- `Enforce`: the verifier runs after each finish round, over the unit as that round prints it.
  A rejected checked method drops one tier, reason `relower: <kind>` (`verify` already names
  the AST's structural check, `docs/DECOMPILE.md` §11), and is rebuilt as
  `docs/DECOMPILE.md` §10 rebuilds any method; the rounds repeat until no checked method is
  rejected. An unverified method keeps its tier and prints the marker comment
  `/* dex-rs: not verified: <reason> */`, so output is verified or marked, as
  `docs/ARCHITECTURE.md` §1 requires.
- Fuel: `Budgets::verify` per method, for its lowering, canonicalisation and simulation;
  exhaustion is `unverified: budget`, never a rejection.

`dexrs-verify` depends on `dexrs-json`, `dexrs-kotlin` (roles, inversion records, `kotlin_type`),
`dexrs-idioms` (`java_type`, `Scope`, the accessor shapes of §3.9), `dexrs-ast`,
`dexrs-types`, `dexrs-ir` and `dexrs-model`, all below it (`docs/ARCHITECTURE.md` §2);
`dexrs-decompile` calls it.

## 8. The report

`report.json` gains a `verify` section when the mode is not `Off` (absent otherwise, so a
Java run at its default is unchanged), written after the `kotlin` section
(`docs/KOTLIN.md` §6.2) and before `timings`: the mode; per target and per tier, the methods
checked, accepted, accepted (canonical), rejected and unverified (`budget`, `no lowering`); the
rejection rate (rejected over checked) per target and tier; rejections by kind (§4) and, for
coroutines, by failed check (§6.1, 1 to 3); per pass, the methods it changed and how many of
them were rejected or unverified; hidden members absorbed, regenerated and accepted,
rejected, unverified, and the restart lambdas and singleton holders accepted (canonical);
`param-check-added`; and, per rejected method, its id, the mismatch kind,
the provenance on both sides and the passes that changed it, in `MethodId` order. The real
application tests print the rejection rates of both targets and the time the verifier adds.

## 9. Tests

- Unit tests for each canonical rule of §3 with a negative test for every case its exactness
  excludes (a float predicate negated, a non-commutative operation swapped, a `CheckCast` whose
  subtype test answers `Unknown`, a `NullCheck` separated from its dereference by a call).
- Unit tests of §4 over hand-built IR pairs: a duplicated tail (accepted), a duplicated tail
  whose copies differ (rejected), a loop, an exception edge carrying the entry state, a phi on
  one side only, an extra and a missing block (coverage).
- **Mutation sensitivity.** On every tier-1 method of the Java and Kotlin fixtures' d8
  variants, a fixed set of AST mutations (swap the operands of a non-commutative operation,
  change a constant, remove a statement with an effect, change a call's target to an overload,
  swap two statements with effects, negate a condition, drop a cast that can fail) each yields
  a rejection, apart from mutants listed with the reason they are equivalent; the test prints
  the mutants per operator and fails on any accepted mutant not so listed.
- Coroutine checks: a hand-built inversion that deletes a reachable block, one that deletes a
  store whose field another method reads, one that records a user `switch (this.state)` as
  the dispatch, one that records a user `if (r == COROUTINE_SUSPENDED) return r` after a
  call that is not suspend as an exit test, and one that deletes a call of no deletable kind,
  each rejected.
- Compose checks (§6.3): a hand-built record that deletes a block holding a user call, one
  whose deleted edge leaves a test of a user value (`if (c.getSkipping()) userCall()` with
  `c` not the Composer), one whose restart and trace keys differ, one whose restart lambda
  passes the arguments in another order, one that drops a `changed(k)` key from
  `RememberKeys`, one that leaves a `startReplaceGroup` without its end on a path, one whose
  `RememberParam` slot names another parameter than its mask constant gives (a printed
  `remember(b)` for a test of `a`'s bits), one whose intrinsic test names a defaulted
  parameter, one that prints the keys of a `key` block in another order, one that drops an
  omitted argument's `$default` bit (a composable call printed with the default where the
  original passed a value), and one whose holder getter is called at two sites, each
  rejected; and the fixture composables of the `compose` set, each accepted (canonical).
- Acceptance is `docs/ROADMAP.md` Phase 4's.
