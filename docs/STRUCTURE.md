# Structuring and the AST

`dexrs-structure` turns a typed SSA method into a tree of statements and
expressions; `dexrs-ast` holds that tree and prints it as Java or Kotlin. This
is the contract for both. Read `docs/IR.md`,
`docs/TYPES.md` and `docs/DECOMPILE.md` first.

## 1. Principles

- **Pattern independent.** No "if the blocks look like this, emit that".
  Structuring is driven by the dominator tree, the loop forest and the
  conditions under which each block executes. Any reducible or irreducible
  graph structures; the result may contain labeled breaks and continues and,
  as a last resort, a `goto`-free state machine, but it is never wrong.
- **The IR is not changed.** Structuring builds a `Region` tree over the
  lifted blocks. Tail duplication and edge copies exist only in that tree: a
  region may name a `BlockId` more than once, and an edge-copy node holds the
  phi assignments of one CFG edge. No IR block, instruction or value is
  created, so the `TypeTable`, the dominators, the local bindings and the
  source map stay keyed by the lifted ids.
- **Expression oriented.** A phi at a join point whose arguments are the
  results of the two arms becomes a conditional expression (`?:` in Java,
  `if`/`when` in Kotlin), when the arms have no other effect. Switches with
  phi results become `when` expressions in Kotlin.
- **Effect order follows Java's evaluation order.** A single-use value
  defined at D may be inlined into its use U when every effectful
  instruction between D and U (a call, a store, a monitor operation, a
  throw, an allocation, a division that can trap, a field or array read that
  can throw) is itself inlined into U's expression at a position Java
  evaluates after D's (JLS §15.7, left to right, operands before the
  operation), and no effectful instruction that stays a statement lies
  between them. So `f(a(), b())` and `sb.append(x()).append(y())` keep their
  shape, and the arguments of `super(..)` are always expressions.
- **Exceptions and monitors first.** Monitor regions and try regions are
  placed before loops and conditionals, from the original try ranges, so
  that `catch` clause order and nesting match the bytecode.

## 2. Algorithm

1. **Monitor and exception regions.**
   - *synchronized.* javac and d8 protect a `synchronized` body with a
     catch-all handler that releases the monitor and rethrows, and that
     handler lies inside its own try range (its `monitor-exit` before
     `:try_end`). Because the lifter splits before every throwing instruction
     in a try range, the handler's `monitor-exit` starts a block whose catch
     edge leads back to the handler: a two-block cycle. A catch-all handler
     whose body is `monitor-exit m; throw e` and which covers itself this way
     is a *monitor handler*, and that edge its *monitor edge*; the structurer
     discards any natural loop that `dexrs_ir::Loops` reports whose only back
     edge is a monitor edge. The body of `Synchronized { lock: m, body }` is
     the code that runs while the lock is held: the blocks the `MonitorEnter
     m` reaches by normal edges up to the blocks that release the lock, a
     releasing block being one whose first instruction that can throw is
     `MonitorExit m` (instructions that cannot throw may precede it; R8 trims
     the handler's ranges to the code that can throw, so the code between the
     enter and an early exit may carry no catch edge). A releasing block
     after which no instruction can throw ends the body inside the statement,
     with its `return`, jump or `throw`; one followed by code that can throw
     is the statement's join, after it. Those `MonitorExit`s and the handler
     are removed. The region is formed only when the body has one entry and
     no edge leads back to the enter; every block the handler covers lies in
     some body (each belongs to the nearest enter on the lock that dominates
     it, so several regions may share a handler); every other block of the
     body throws nothing or throws to the monitor handler (or to a handler
     merged with it, below); every way out of the body passes a release (an
     edge leaving it comes from a releasing block or enters a join, and every
     `return` follows a release); no other `MonitorEnter m` or `MonitorExit
     m` lies in it, except those of a region on the same lock nested in it
     (R8 inlines a synchronized method into one that holds the lock; the
     inner region is formed first); and a releasing block that ends in
     `throw` has exactly the catch list the statement's exceptions escape
     with, the monitor handler's rethrow's. In Java that `throw` leaves the
     statement, releasing the lock once, and propagates with that chain; in
     the bytecode it goes where the block's catch list sends it, so a block
     covered otherwise (by another handler, or by the monitor handler itself,
     which would release the lock a second time) fails the region. An
     uncovered block whose only instruction that can throw is a `MonitorExit`
     of a lock some `MonitorEnter` of the method takes, before a `return` or
     a jump, belongs to no catch chain (javac leaves `monitor-exit; return`
     out of the handler's range, inside a catch clause too). When the method
     is `ACC_DECLARED_SYNCHRONIZED` and the block covers the whole body and
     locks `this` (or the class literal in a static method), the block is
     dropped and the modifier printed. R8 changes the shape: the monitor
     handler of a body may not cover itself (it covers only the throwing
     part), and the handler of a body that cannot throw is removed. A monitor
     handler that does not cover itself still makes a `Synchronized` region
     (the build retries without it when its region fails), and so does a
     `MonitorEnter m` / `MonitorExit m` pair in one block with nothing
     between them that can throw. A handler-less region over several blocks
     is not recognised. A monitor handler may also be entered through several
     catch-all handlers `e_i = exception; goto J` that merge, through blocks
     holding only phis, into one block `J` whose only instruction besides
     phis is `MonitorExit m` and which throws (itself, or by a jump to a
     block that only throws) the value the phis make of the `e_i`; R8 splits
     the body's ranges. javac's loop handler `l = exception; goto J`, or one
     of the handlers, may cover `J`, and the lock may reach `J` through those
     blocks' phis. They are one monitor handler whose keys all belong to the
     region; all its blocks, phis included, are removed, and no copy into
     their phis is emitted. A rethrow covered by a single catch-all into the
     monitor handler itself (or into one of its merged handlers, or the loop
     handler) names no enclosing chain; covered by that and anything else,
     the handler is not a monitor handler. R8 also shares one monitor handler
     between regions on different locks: its entry starts with a phi of the
     locks, `l = phi; e = exception; monitor-exit l; throw e`, each operand
     (but the phi itself, on the handler's own edge) a lock some `MonitorEnter`
     takes. Each block the handler covers then belongs to the region of the lock
     its catch edge brings; blocks of one node bringing different locks, or a
     block whose lock's enter does not start its region, fail the region (the
     handler would release another lock than the one the statement holds); a
     paired tail-merged normal exit releasing a phi of those locks is a shared
     join whose `monitor-exit` is removed once every predecessor is covered by
     a region carrying the matching lock. A monitor handler may also wrap its
     `monitor-exit` in provably empty static calls with pure arguments (no
     `<clinit>` effect, single `return-void`, e.g. Kotlin's
     `InlineMarker.finallyStart`/`finallyEnd`), end by jumping to a tail-merged
     `phi; throw` block shared with other catch paths, or run code between its
     release and the rethrow, `e = exception; monitor-exit m; S; throw e`
     (method tracing that instruments every exit: Weibo's `Smd.o`, Instagram's
     `0pq.A0A`). When the release ends its block and `S` lies in blocks of its
     own that the handler does not cover and that share one catch list (the
     rethrow's), the one non-split region it serves prints as `try {
     synchronized (m) { .. } } catch (Throwable e) { S; throw e; }`; when `m`
     may be `null` (not `this`, a new object or array, a string constant, or a
     defined class literal), `if (m == null) { throw null; }` precedes the `try`
     (binding `m` once if needed) so `NullPointerException` escapes outside the
     clause as `monitor-enter` did. A body that also leaves by `monitor-exit m; throw x` outside the
     handler keeps the monitor raw (the clause would run `S` for it), and so
     does `S` throwing to another chain than the statement's. Static calls
     that cannot throw and touch no memory count as non-throwing in uncovered
     blocks and may lie on either side of a release: a program leaf method the
     caller may access (same class, public member of a public class, or a
     non-private, non-protected member in the caller's package), static and not
     `synchronized`, at most 32 code units without tries, switches, backward
     branches or opcodes that can throw, whose class, superclasses and program
     interfaces have no `<clinit>` but a bare `return-void`; and the
     arithmetic methods of `Integer`, `Long`, `Math`, `Float` and `Double`
     that every API level has, by exact prototype (`Long.signum(J)I`,
     `Math.min(II)I`, ...), and so does a division or remainder by a constant
     other than zero. A field access on `this` cannot throw but never
     crosses a release. R8 also leaves out of its ranges the field accesses and
     array lengths of an object it knows is not null there (accessed before, or
     found so by a test, on every path): when no tree forms, or one that keeps a
     raw monitor, the tree is built again with those as code that cannot throw,
     and stands when it keeps none. A remaining `monitor-enter` whose entire locked region
     has `escape == None` (ProGuard/R8 dropped the rethrow monitor handler
     because an inner `catch (Throwable)` swallows every exception and releases
     the lock) still forms a `synchronized` statement.
     Monitor operations that match no such region become raw `Stmt::Monitor`
     nodes, which force a fallback tier.
   - *finally.* A catch-all handler whose body is duplicated on every exit of
     the try (matched by provenance and the shape of the instruction
     sequence) and that ends by rethrowing its exception becomes `Try {
     finally }`; the duplicates on the normal exits are removed. The match
     is a lockstep walk: operations equal once erased (members, types,
     constants, kinds), operands mapped value for value, terminators and
     catch lists paired, jump-only blocks passed over, lines equal when the
     method has debug lines (release and R8 builds match without them).
     Every normal exit of the try body and of its other clauses must start a
     copy; a `return` inside them must follow a copy covered as the handler
     is; the handler's code may not assign a variable that holds a value
     still read where a copy ran; the finally body leaves only by its
     rethrow (or by throwing). When any condition fails, the catch-all stays
     a catch clause with its duplicates, which is correct, only longer.
     `try { try { B } catch .. } finally { F }` prints as `try { B } catch ..
     finally { F }` (JLS §14.20.2).
   - *Handlers of an allocation.* A `NewInstance` prints in the `new` expression
     at its `<init>`. A handler that covers nothing but such allocations (R8
     splits a range between the two) is reached by nothing then: allocating
     throws only an `Error`. It is removed with the code only it leads to when it
     catches subclasses of `Exception`, or when the handler of the `<init>` for
     the same type goes on to the same block with the same values.
   - *try.* Every other try range becomes a try region with its handlers as
     catch clauses, in handler order. A catch clause's parameter is the
     handler's `Exception` value itself and is never copied to another local
     (javac's precise rethrow depends on it). When code outside the clause
     reads that value (Kotlin's `use`: an enclosing handler reads the inner
     clause's exception), the clause's first statement assigns it to a
     separate escape variable, which those reads use. Each block that can
     throw is keyed by its catch list. A key splits into its own entries,
     printed as the catch clauses of one `try`, and its parent, the chain of
     the enclosing statements; the split is the one the handlers' own code
     names (javac covers a catch clause by the enclosing ranges only). Catch
     lists are compared modulo shadowing: d8 and R8 drop a catch entry that
     an earlier entry of the same list catches entirely (a catch-all, the
     same class, or a superclass by the program's hierarchy), so a range
     whose list lacks an entry of the enclosing chain that one of its own
     entries shadows still lies inside that chain (`[IOException]` inside
     `catch (FileNotFoundException)`, `[<any>]` inside any chain). Of the
     chains a handler's code admits, the one it names, exactly or without the
     entries the own clauses shadow, is preferred to one it only nests in,
     and nesting that only the own entries' shadowing of the whole tail makes
     true comes last. Keys are collapsed innermost first into single-entry
     regions; a key whose blocks form no single region is split into several
     `try` statements, each with its own copy of the clauses. Every block of
     a `try` body throws to exactly its key or not at all, and every block of
     a catch clause throws to exactly the chain enclosing its `try` or not at
     all; otherwise the printed nesting would catch, or let escape, what the
     bytecode does not. Code a clause ends with that throws elsewhere, with all
     it leads to (the copy of an outer `finally` body before the clause's
     `return`), follows the statement instead of ending the clause, unless it
     leads back into the clause's chain. A catch clause may hold `try` statements of its own:
     when no build without this rule succeeds, the keys of the clause's code
     whose first handler the clause's handler dominates stand for the chain
     those statements lie in (their parents outwards, not past a
     `synchronized` key), the clause's chain is the one every remaining key
     nests in, a key ending in a catch-all whose handler lies outside the
     clause must be named by it, and a handler whose code throws nothing
     splits its key where the rest is the catch list of some block. Builds
     without this rule come first, so every method they structure keeps its
     tree. A shape that no such nesting expresses without duplicating a
     handler is a structuring failure with reason `structure: try nesting`.
2. **Loops.** From the loop forest (back edges on the dominator tree). Each
   loop is a region with a header; exits are refined: a single exit that
   post-dominates the body becomes the loop condition (`while`), a condition
   at the end becomes `do-while`, multiple exits become `break`s with labels
   only when nesting requires them.
3. **Acyclic regions.** For every remaining region, compute for each block
   the reaching condition (the boolean expression of branch outcomes under
   which it executes, over the region's entry). Blocks with the same
   condition are sequenced; blocks whose conditions are complementary form
   `if`/`else`; nested conditions nest. Conditions simplify structurally
   (shared prefixes factor out; `a && b` and `a || b` come back from
   short-circuit diamonds). Blocks reachable under several conditions are
   duplicated in the region tree when small (R8 merges shared tails) and
   otherwise emitted once after the conditional, the remaining control
   expressed as early `return`, `continue` or `break`.
4. **Switches.** `Switch` terminators become `switch` statements with case
   grouping for shared targets and fallthrough detection: a case target
   whose other predecessors all lie under one other case, and whose switch
   edge carries no copy (§2 step 6), follows that case and is entered by
   fall-through. A case body that
   cannot complete normally gets no trailing `break`, and no statement
   follows a statement that cannot complete normally (JLS §14.22). String
   and enum switches are recovered later by `dexrs-idioms`, which can read
   other methods; the structurer emits the plain switches.
5. **Expressions.** With the region tree fixed, SSA values become
   expressions under the effect-order rule of §1.
   - *Constructors.* `NewInstance v` and the `invoke-direct <init>` whose
     receiver is `v` form one `New` expression placed at the invoke; later
     uses of `v` read that expression's value. d8 shares one `NewInstance`
     between the arms of `c ? new A(x) : new A(y)`: when every use of `v`
     before its `<init>` is that `<init>`, and the `<init>`s lie on disjoint
     paths, each becomes its own `New` at its invoke (the allocation moves
     to the invoke, as for a single `<init>`). R8 removes a constructor call
     it proves always throws, or whose object nothing uses, and keeps the
     `NewInstance` for its class-initialisation effect: a `NewInstance` with
     no `<init>` and no use of its value prints that effect exactly when the
     instruction allocates (its class is defined by the program or the class
     set, is neither abstract nor an interface, and is not
     `java.lang.Class`; otherwise `new-instance` throws before initialising
     anything, or nothing is known, and it is a structuring failure), as a
     call of a synthesised `private static void dexrs$init(Class<?> c)`
     (`Class.forName(c.getName(), true, c.getClassLoader())`, a
     `ClassNotFoundException` rethrown as `NoClassDefFoundError`) with the
     class literal (no use: no instruction, phi, terminator, local copy or
     debug binding reads the value; the helper also needs `java.lang.Class`
     interned, otherwise it is the same structuring failure). Any other `NewInstance`
     whose `<init>` is missing or lies on more than one path is a
     structuring failure (`docs/DECOMPILE.md` §11): no tier can print an
     uninitialised object. In a constructor, the `invoke-direct
     <init>` on `this` becomes `CtorCall { Super | This, args }`. The
     structurer emits the statements that precede it in the bytecode
     (synthetic `this$0`/`val$x` stores) as they are; the inner-classes pass
     removes them. A `CtorCall` inside a chain of leading labeled blocks is
     hoisted out of them, and identical argument-free `<init>` calls on
     `this` on several paths reached from the entry through code without
     effect (R8's horizontal class merging) become one leading `CtorCall`
     without provenance. Finish checks that every tier 1 and 2 constructor
     body starts with its `CtorCall`, which a pass may have marked implicit
     (`docs/DECOMPILE.md` §10).
     The stub bodies of tiers 3 and 4 make their own call
     (`docs/DECOMPILE.md` §11).
   - *Constants* print as literals at each use, typed by that use
     (`docs/TYPES.md` §3.1); a constant becomes a local only when it feeds a
     phi.
   - *Comparisons.* A `Compare` of float or double kind feeding an `If`
     becomes one Java comparison that keeps the NaN result: for `cmpg`,
     `<0` is `a < b`, `<=0` is `a <= b`, `==0` is `a == b`, `!=0` is `a !=
     b`, `>0` is `!(a <= b)` and `>=0` is `!(a < b)`; for `cmpl` the mirror
     image (`>0` is `a > b`, `<0` is `!(a >= b)`, …). `cmp-long` maps
     directly. A float or double comparison is negated by wrapping it in
     `!(..)`, never by switching to the complementary operator. A `Compare`
     used as a value prints a conditional expression with the same result,
     NaN included: `a < b ? -1 : a == b ? 0 : 1` for `cmpg` and `cmp-long`,
     `a > b ? 1 : a == b ? 0 : -1` for `cmpl` (`Long.compare` needs a
     method id the program may not intern).
   - *Repairs* recorded by type inference (casts, `x != 0`, `(b ? 1 : 0)`,
     split variables) are applied here, with one exception: a `throw` whose
     operand the types repair with a cast (a debug local of a wider type
     binds it) casts to the operand's own class (what its definitions
     allocate, cast to, return, read or catch; the nearest common superclass
     for a phi), not to the use type `Throwable`, and has no cast when the
     printed operand's own static type already is a subclass of `Throwable`:
     javac checks a `throw` by its operand's static type (JLS §11.2.2). A
     catch parameter keeps a cast to its caught class.
6. **Variables (out of SSA).**
   - Phi webs whose live ranges do not interfere are coalesced into one
     variable, together with the values one debug local binds, and only when
     those live ranges do not interfere either; values captured by a lambda,
     anonymous or local class are never coalesced, so they stay effectively
     final. Unions are made in a fixed order (values one debug name owns,
     then each phi with its arguments; a handler's phi with all of them or
     none) and need equal source types, compatible names and at most one
     parameter; interference is checked over SSA liveness with the
     exception semantics of `docs/IR.md` §2 (Budimlić et al.). Never
     coalesced besides captured values: `this`, exception values, erasure
     casts, objects with several `<init>`s, and values that feed a
     constructor's `super`/`this` arguments. A constant joins a variable only
     through a debug local that owns it. A value bound by several locals belongs to the local that
     acquires it first (`docs/TYPES.md` §3.1a); each other such local is a
     copy of the value, assigned at its binding's `at`
     (`docs/DECOMPILE.md` §4).
   - The remaining copies of one edge are a parallel copy, sequentialised
     with a temporary for each cycle (Boissinot et al.); a value is inlined
     into a copy only if no earlier copy of the group writes a variable it
     reads. Copies of a normal edge whose predecessor has one successor go at
     the end of the predecessor's statements. Copies of a critical edge (the
     predecessor ends in an `if` or a `switch` with several successors) form
     that edge's edge-copy node (§1), placed at the start of the branch arm or
     switch case that takes the edge. Copies of an exception edge from B go
     before B's first statement, because the edge carries B's entry state
     (`docs/IR.md` §2). An edge with no arm of its own gets one: a loop whose
     back edge or condition exit carries copies prints as `while (true) { ..;
     if (!c) { <exit copies> break; } <back-edge copies> }` instead of
     `while` or `do-while`, and a switch case entered both by its label and
     by fallthrough is not entered by fallthrough when its switch edge
     carries copies (the shared tail is duplicated, step 3).
   - A variable without a debug type is declared with the most specific
     interface I its uses name when every use is the receiver of a method of
     I, an argument, returned or stored value whose slot accepts I (a slot
     erased to Object only when its generic type is Object), or a comparison,
     and its definitions are classes that implement I; I takes the type
     arguments the definition's type sees it with, and overloads are left to
     legalise. A phi copy on an edge out of a block whose local copy already
     assigned the variable that value, with nothing after it in the block
     writing the variable, is left out.
   - A variable is declared where Java's definite-assignment rules (JLS
     chapter 16) let every use see it assigned, not merely at the lowest
     common dominator: a definition inside a try never makes a variable
     definitely assigned in that try's catch or finally, so a variable read
     there is declared before the try, with an initialiser when it is not
     definitely assigned on entry. A JLS chapter 16 pass over the formed
     body decides it: a variable some read sees not definitely assigned gets
     its type's default as initialiser, every other one is declared `T x;`.
     Past a fixed work bound every variable declared on its own gets an
     initialiser, which is always correct. In a constructor no declaration
     precedes the `CtorCall` unless the variable occurs up to it. Names
     follow `docs/DECOMPILE.md` §7.

Every step is a pure function over the IR and the type table and produces or
refines the same `Region` tree; the tree is printable at every step for
debugging.

## 3. The AST

Language neutral, printed by two printers. A statement list is a `Body`, a
catch clause a `CatchClause`, a source type a `JType` and its operators
`JUnOp` and `JBinOp`, so that no AST type shares a name with an IR or
type-inference type. `dexrs-ast` depends
only on `dexrs-model` and the ids and `InvokeTarget` of `dexrs-ir`; `dexrs-structure` converts
`dexrs-types` results into `JType`.

```
JType   ::= Prim(p) | Class { ty: TypeId, args: [JTypeArg], outer: Option<JType> } | Array(JType)
          | TypeVar { owner, index, name } | Wildcard(..) | Null | Intersection([JType])
Expr    { kind: ExprKind, ty: JType, prov: Provenance }        // Provenance { method: MethodId, at: CodeUnit } or synthesised
ExprKind ::= Lit(Literal) | Local(LocalId) | This | Super | OuterThis(TypeId) | OuterSuper(TypeId)
          | Field { obj: Option<Expr>, field: FieldId } | ArrayIndex { arr, idx } | ArrayLength(arr)
          | Call { recv: Option<Expr>, target: InvokeTarget, kind: InvokeKind, type_args, args }
          | New { outer: Option<Expr>, ty: JType, args, body: Option<ClassId> }
          | NewArray { ty, dims, init } | ArrayLit(..)
          | Unary { op: JUnOp, e } | Binary { op: JBinOp, l, r } | Assign { target, op: Option<JBinOp>, value } | Cond { c, t, e }
          | Cast { ty, e } | InstanceOf { e, ty } | Lambda { params, body } | MethodRef { .. } | ClassLit(JType)
          | SynthCall { class: TypeId, name, recv, type_args, args }   // a call to a synthesised member (below)
          | ExternCall { class: TypeId, name, descriptor, kind, recv, args, type_args }   // plugin phase: a framework method without a MethodId (docs/DEOBF.md §2.2)
          | ExternField { class: TypeId, name, descriptor }   // plugin run P5: a framework static field without a FieldId, printed `Cls.name` (docs/DEOBF.md §2.2)
          | raw, no Java form: CallSite { site: CallSiteId, args } | MethodHandleConst(MethodHandleId) | MethodTypeConst(ProtoId)
          | Kotlin only (docs/KOTLIN.md §8): SafeCall, Elvis, NotNull, NotNullCast, SafeCast, StructEq, StringTemplate, When, IfExpr, TryExpr, Range, In, Is, Run, KCall, KNew, KLambda, CallableRef, PropertyRead, ObjectRef, BackingField, IsInitialized, LocalDelegate, CoroutineContext, Remember
Stmt    ::= Expr(Expr) | Declare { local: LocalId, init: Option<Expr> } | If { cond, then, else_ }
          | While { cond, body, label } | DoWhile { .. } | For { init, cond, update, body, label } | ForEach { var, iter, body, label }
          | Switch { subject, cases: [Case { labels, body }] } | Try { resources, body, catches: [CatchClause { types, param, body }], finally }
          | Synchronized { lock, body } | CtorCall { kind: Super | This, outer: Option<Expr>, args, implicit: bool }
          | LocalClass(ClassId) | Return(Option<Expr>) | Throw(Expr) | Break(label) | Continue(label)
          | Labeled { label, stmt } | Nested(Body) | Comment(String) | Assert { cond: Expr, message: Option<Expr> }
          | Kotlin only (docs/KOTLIN.md §8): ForIn { .. } | ComposeKey { .. }
          | raw, no Java form: Monitor { enter: bool, obj }
Body    { stmts: [Stmt], locals: [LocalDecl { name_hint: Option<NameHint>, ty: JType, values: [ValueId], is_final, origin: Option<MethodId> }] }
NameHint ::= Dex(StringId) | Proposed(Box<str>) | KotlinParam(Box<str>) | KotlinReceiver | KotlinLocal(Box<str>) | KotlinGenerated(Box<str>)
                                                               // origin (plugin phase): the method whose IR `values` index, set when an idiom moved the local from another body
```

In the plugin phase (`docs/DEOBF.md` §2.2) structure turns an
`InvokeTarget::Extern` call into `ExternCall`, a `StaticGet` of a
`FieldTarget::Extern` into `ExternField` (plugin run P5) and a
`ConstValue::Text` into `Literal::Str`, and `MethodAst` gains `notes: Vec<Box<str>>`, comment lines
printed before the method's declaration (`docs/DECOMPILE.md` §4, §7).

Calls and field nodes carry ids; the printers add names through the alias
table. The printer omits an implicit `CtorCall` (a no-argument `super()`, an
enum's `Enum` call and a record's `Record` call, which Java forbids writing).
`Comment` exists only for markers the printers must show (fallback tiers,
holes, renamed declarations, synthetic members and classes, anonymous
classes placed as local classes). A `UnitAst` holds the classes of a unit
with their declarations and members; classes, fields and methods carry
`hidden: Option<HiddenReason>` (`docs/DECOMPILE.md` §10).

Nesting is bounded: `dexrs_ast::MAX_DEPTH` (200) for statements and
expressions within one body, `MAX_TYPE_DEPTH` (64) for types, and 64 for
nested classes; a body past a bound fails `verify`, and the printer marks
what it cut. `OuterSuper(T)` is `T.super`, the receiver of a call to an
enclosing class's superclass method.

A class may also hold synthesised members, which no DEX id names
(`MemberAst::Synth(SynthMethodAst)`, called through `ExprKind::SynthCall`,
their type parameters owned by `JTypeVarOwner::Synth`): legalise's
`dexrs$sneaky` helper is one (`docs/DECOMPILE.md` §8). They carry their
printed name, which the alias table never assigns, and the source map
attributes a diagnostic inside one to the method that caused it.

`dexrs_ast::verify(&Body, MethodKind)` is structural: every local is
declared before use and in scope, labels resolve, a `CtorCall` appears only
as the first statement of a constructor body and every tier 1 and 2
constructor has one (possibly implicit), and no raw node is present. Type
compatibility is checked by `dexrs_idioms::check_types`, which needs
`java_type` (`docs/DECOMPILE.md` §8). Finish runs both after legalise; a
body that fails is reported with reason `verify`, `types`, or, for a raw
node, `no Java form: <node>` (`docs/DECOMPILE.md` §10, §11).

Finish runs `dexrs_ast::verify_method(&ClassAst, &MethodAst)`. It applies
`verify` to the body (an abstract or native method has none) and adds the
checks only the class allows. A method marked `compact`
(`MethodAst::compact`, printed as the compact canonical constructor `public R
{ .. }`) must be the record's canonical constructor
(`ClassAst::is_canonical_constructor`: the components' types in order,
compared without type arguments) with a body, no type parameters, no `throws`
clause, and no parameter annotation its component lacks
(`ClassAst::can_be_compact`). Its body must not call a constructor
explicitly, return outside a lambda, assign a component field, or read one
through `this` (JLS §8.10.4.2); a violation is `CompactNotCanonical`,
`CtorCallInCompact`, `ReturnInCompact` or `ComponentInCompact`.
`dexrs_ast::verify_enum_constant(JEnumConstantRef)` checks an enum constant's
arguments as static code. An enum's constants are `ClassAst::enum_constants`
(`JEnumConstant`, named by their `ACC_ENUM` field) and
`ClassAst::named_enum_constants` (`(ordinal, JEnumConstantNamed)`: a constant
whose field R8 removed, printed under its `name`).
`ClassAst::enum_constants_in_order` (and `_mut`) yields both kinds in ordinal
order as `JEnumConstantRef` (`JEnumConstantMut`). `UnitAst::index()`
(`UnitAstIndex`) and `UnitSlots` find classes and members by id in constant
time.

## 4. Fallback tiers and the completeness check

Per method, in order, each taken when the previous one fails:

1. expression tier: the full structuring above;
2. statement tier: every value that is not a constant, a `New` or a
   `CtorCall` argument becomes a local; control flow as in tier 1;
3. listing tier: the IR printed in a comment, with a compilable stub body;
4. bytecode tier: the smali printed in a comment, with a compilable stub
   body.

The stub bodies are defined in `docs/DECOMPILE.md` §11. The tier is recorded
per method and reported; tiers 2 to 4 are visible in the output as a marker
comment, never silent.

**Completeness check.** It runs on the structurer's output, before the
idioms: every IR instruction appears in the AST exactly once (a `Const`
once per use, as a literal or as the initialiser of the local it becomes; a
`Phi` as its variable and its edge copies), or once per recorded duplicate
(finally bodies, tail duplication), or was removed by a recorded rule (the
monitor operations of a recognised region; the `Exception` and rethrow of a
monitor or finally handler absorbed into `Synchronized` or `Try { finally
}`; constructor fusion; erasure casts that `docs/TYPES.md` §3.2 leaves
unprinted); every terminator edge is represented; every use lies within the
scope of its definition or declaration. A violation is a structuring
failure.

## 5. Tests

- Unit tests over hand-built IR for each structuring rule: irreducible
  graphs, shared tails, nested finally, synchronized blocks including the
  self-covering handler, loops with multiple exits, switch fallthrough,
  parallel copies with swaps and lost copies, exception-edge copies,
  declarations read in a catch, NaN comparisons with every operator and
  negation, constructor fusion across blocks.
- Golden tests on fixture methods (`fixtures/ast/...`), regenerated with
  `UPDATE_GOLDEN=1`.
- The completeness check runs on every method of every fixture and of both
  real applications.
- Recompilation and execution equivalence: `docs/DECOMPILE.md` §13.
