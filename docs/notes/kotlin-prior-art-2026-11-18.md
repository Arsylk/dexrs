# Kotlin prior art for Phase 4 (2026-11-18)

Input for the design of `dexrs-kotlin`'s recovery passes, the Kotlin printer
and `dexrs-verify` (`docs/ARCHITECTURE.md` §4.9, §4.10; `docs/ROADMAP.md`
Phase 4). It is organised by recovery pass. Each section gives what kotlinc,
d8 and R8 emit, how to recognise it after renaming, what a naive rewrite gets
wrong, and how jadx (upstream and the user's fork) handles it. Most sections
end with a draft row in the `docs/DECOMPILE.md` §8 shape: pattern, then the
condition under which the rewrite is exact, then the rewrite. The rows are
drafts to argue over and are not yet contract.

Sources, in order of preference:

- Kotlin compiler and stdlib source: JetBrains/kotlin, `master` as fetched
  on 2026-11-18. Paths are relative to the repository root.
- The coroutine codegen design document that ships next to the code,
  `compiler/backend/src/org/jetbrains/kotlin/codegen/coroutines/coroutines-codegen.md`.
  It is cited as "codegen.md" with its section name.
- The dex-rs fixture corpus. This is real kotlinc 2.4.21 + d8 9.2.4 +
  R8 9.5.28 output at min-api 26 and `-jvm-target 17` (`fixtures/README.md`).
  It is cited as `fixtures/ref/kotlin-<set>[.r8].baksmali/<class>.smali`.
- The jadx fork at /opt/github/jadx, branch `feature/kotlin-suspend-p1`, with
  its working tree as of today.

A claim with no source is marked UNVERIFIED.

**Limits of the fixture corpus.** The `.r8` variants are built with
`-dontobfuscate`, `-keep class ** { *; }` and `-keepkotlinmetadata`, and
kotlin-stdlib is only on the classpath (`fixtures/src/kotlin/r8-default.cfg`,
`fixtures/README.md`). So the corpus shows R8's body optimisations, but it
cannot show any of the following:

- renamed members;
- class merging or enum unboxing;
- stdlib code inlined into app code. `getCOROUTINE_SUSPENDED`,
  `throwOnFailure`, `Intrinsics.*` and `Boxing.box*` stay calls in every
  fixture.

Real release APKs have all three. The jadx fork's smali fixtures
(`jadx-core/src/test/smali/kotlin/TestSuspend*`) hand-model the renamed
shapes. Phase 4 needs a third variant: the stdlib as program input, obfuscated
(see §18).

---

## 1. The user's jadx work: `SuspendMachineLinearizer`

Files, all in `jadx-core/src/main/java/jadx/core/dex/visitors/kotlin/`:

- `SuspendDetection.java`: resolves the runtime classes.
- `MarkSuspendVisitor.java`: adds info comments.
- `SuspendMachineLinearizer.java`: does the CFG surgery.

Alongside them are `SuspendCallAttr`, the `await ` prefix in
`jadx/core/codegen/InsnGen.java:860`, and `HANDOFF-suspend-decompilation.md`.
The linearizer is committed on the branch (66ac4a75..ffa32043). The only
uncommitted change to it is `Locale.ROOT` in the continuation rename, at line
732. The other uncommitted core changes concern general structuring:
node-splitting in `FixMultiEntryLoops` and shared-exit-path splitting in
`BlockProcessor` and `RegionMakerVisitor`. They are not Kotlin-specific. They
matter here because a coroutine state machine that is *not* linearized is a
multi-entry loop as soon as a suspension point sits inside a loop (§2.1).

### 1.1 Recognising the runtime (`SuspendDetection.resolve`)

Recognition tries names first, then structure.

- **By name.** It looks for `kotlin.coroutines.Continuation` and the five
  bases `BaseContinuationImpl`, `ContinuationImpl`,
  `RestrictedContinuationImpl`, `SuspendLambda` and `RestrictedSuspendLambda`
  (`KNOWN_BASE_TYPES`).
- **By structure** (`resolveStructurally`), with two parts that must
  corroborate each other:
  - The *Continuation interface*: an interface with exactly two methods, one
    `void (Object)` and one `()` returning an object type
    (`findContinuationTypeNames`, `matchesResumeWithContextShape`).
  - The *state-machine base*: an abstract non-interface class that implements
    one of those interfaces, holds a field of that interface type (the
    completion), and declares an abstract `Object (Object)` method
    (`findStateMachineBaseClasses`).

  An interface counts only when a qualifying base implements it.
- The base set is then closed under subclassing (`addTransitiveSubclasses`, a
  BFS over a superclass index).
- When structural detection fired (`usedStructural()`), the classes are
  renamed:
  - the interface to `Continuation`;
  - abstract bases to `ContinuationImpl`, with a numeric suffix on collision;
  - each concrete continuation that is not a lambda to `<Fn>Continuation`
    (`renameContinuationClass`). This also happens when linearization is later
    refused.

### 1.2 Recognising the state machine (`match`, gates 1 to 3)

- **Gate 1, the entry shape (`isSuspendEntry`).** One of two shapes:
  - a *suspend signature*: the last parameter's type is a resolved
    Continuation or state-machine type, and the method returns `Object`;
  - an *`invokeSuspend` body*: a non-static, non-abstract `Object (Object)`
    method whose class's direct superclass is in the state-machine set. The
    method name is not checked.
- **Gate 2, the dispatch.** One of two forms:
  - The switch form (`findDispatchSwitch`): a `SWITCH` whose register is
    defined by an `IGET` of an `int` field owned by a state-machine class. The
    field type is checked through `FieldInfo` because pre-SSA register types
    are unknown. Case 0's target is the entry. Every other target and the
    default are "resume entries".
  - The if-chain form (`findDispatchIfChain`), which d8 and R8 produce for
    small switches. `if (label ==/!= 0)` on such a field, where the branch
    taken when the label is 0 must *directly contain a call with a suspend
    signature* (`blockHasSuspendCall`). That last condition was the fix for a
    real bug. The prologue's `(label & MIN_VALUE) == 0` test compares a
    state-machine `int` field with 0 too, and was matched as the dispatch.
- **Gate 3, at least one suspension point (`findSuspensionPoints`).** The
  matcher looks at every IF reachable from case 0 that has two distinct
  successors, one of which is a *sentinel exit*. A sentinel exit is a chain of
  at most 8 blocks, each holding only MOVEs and having one successor, that
  ends in a `RETURN` of a register the IF compares (`isSentinelReturnBranch`).
  The producer is found in one of two ways:
  - Preferred: the last invoke with a result, in an immediate predecessor of
    the IF block, that has a suspend signature (`findInvokeBefore(.., true)`).
    jadx gives every IF its own block (`BlockSplitter.SEPARATE_INSNS`), so the
    call sits in the predecessor.
  - Relaxed: any invoke with a result, accepted only when the IF compares a
    register in the "sentinel set". The set holds the results of calls *named*
    `getCOROUTINE_SUSPENDED`, closed over MOVEs, for the whole method
    (`collectCoroutineSuspendedRegs`). This path covers
    `crossinline block.invoke(cont)`. Such an invoke keeps the `await` marker
    only when its owner starts with `kotlin.jvm.functions.Function`
    (`isFunctionalInvoke`).

### 1.3 Invariants checked before mutating (gates 4 to 7)

- **Gate 4** (`hasUnrecognizedSuspensionExit`): no IF reachable from case 0
  has a sentinel-exit-shaped branch unless it is a matched point. This makes
  the transform all or nothing per method. Removing the dispatch while an
  unrecognised exit survives leaves a read of a dead sentinel, which shows up
  as an uninitialised variable.
- **Gate 5** (`hasExceptionHandling`): the method has no `TRY_BLOCK`, no
  `EXC_HANDLER` and no exception handlers at all.
- **Gate 6** (`validateLinearChain`): the case-0 region is acyclic. The check
  is a Kahn topological sort over `linearBlocks`, the blocks reachable from
  case 0 without entering a sentinel exit. This also refuses every loop.
- **Gate 7**, for `invokeSuspend` bodies only
  (`linearizationOrphansBlocks`): the planned edge removals are simulated, and
  the match is refused if a surviving block becomes unreachable from the
  entry. The simulation keeps the dispatch's case-0 edge only and drops each
  exit edge.

These gates run before any mutation. `apply` mutates the CFG in place, and a
throw halfway through corrupts the method; `visit` catches it and adds a debug
comment.

### 1.4 The rebuild (`apply`)

The pass runs pre-SSA, after `BlockProcessor` and before `BlockFinisher`. The
steps, in order:

1. Each preferred-path call and each functional invoke gets a `SuspendCallAttr`.
2. A renamed `throwOnFailure` is removed (`removeRenamedFailureCheck`). Only
   the *first* invoke of the case-0 block is considered, and it must meet two
   conditions:
   - It has the failure-check shape: static, `void (Object)`, one register
     argument, and a callee whose *input bytecode* contains `instance-of`,
     `throw` and `return` with nothing outside {nop, move, check-cast, iget,
     if, goto}.
   - Its argument traces, through MOVEs, back to an `IGET` of an `Object`
     field of the continuation class. The trace may cross only one
     unambiguous predecessor edge (`readsSavedResult`).
3. Setup blocks feeding the dispatch are cleared when they hold only MOVE,
   CONST, any SGET, `IGET` of a continuation field, or a call named
   `getCOROUTINE_SUSPENDED` (`cleanSetupBlock`, `isSetupInsn`).
4. In the linear blocks, these are removed: every `IPUT` to a field of the
   continuation class, and every call *named* `throwOnFailure` or
   `nullOutSpilledVariable` (`isCpsBoilerplate`).
5. Each point's IF is removed and its exit edge cut. The dispatch is replaced
   by a single edge to case 0.
6. For an `invokeSuspend` body, the exact label `IGET` instruction is removed,
   matched by identity (`stripDeadDispatchReads`).
7. These are disconnected: the exit subtrees and the subtrees reachable from
   resume entries, minus every block still reachable from case 0.
8. The prologue is collapsed to the block holding `<init>` of the continuation
   class (`simplifyPrologue`).
9. The CFG is recomputed in the order the handoff's "gotchas" give.

Two things are *not* removed: the continuation creation, and the Continuation
argument at each call. The output is pseudo-Java with an `await` prefix
(handoff "After"):

```java
FetchContinuation c = new FetchContinuation(this, continuation);
await f0.a(10L, c);
return "fetched-" + str;
```

The tests use `disableCompilation()` for that reason
(`TestSuspendLinearize.java`).

### 1.5 What it refuses

The match is refused, and the state machine is kept intact (renamed when
obfuscated), in these cases:

- a method that is not suspend-shaped, or has no dispatch;
- no sentinel exit;
- any unrecognised sentinel exit, including the `suspendCoroutine` intrinsic's
  `SafeContinuation.getOrThrow()` exit, whose producer sits two blocks back
  behind the inlined `DebugProbesKt.probeCoroutineSuspended` check;
- any try/catch in the method;
- any cycle in case 0;
- for lambdas, an orphaned block.

Tail-call suspend functions have no dispatch, so Gate 2 refuses them; §2.3
shows they are a legitimate shape. `MarkSuspendVisitor` still comments them.

### 1.6 Open problems the handoff lists

- Get the maintainers' decision on the non-compilable `await`: off by default,
  or behind an option.
- `suspendCoroutine` exits: the producer search would have to look past the
  probe check. `suspendCancellableCoroutine` is untested.
- Loops and try/catch around suspension points. The handoff says these "need
  state-graph analysis"; §2.4 disputes that.
- `@DebugMetadata` naming is unused. R8 usually strips the annotation.
- A residual dead `getCOROUTINE_SUSPENDED()` statement in
  `RestrictedSuspendLambda` (sequence) bodies.
- `CombineKt$zipImpl$1$1` in kotlinx: a correct linearization shifts field
  type inference in a nested sibling class, which then fails
  `FinishTypeInference`.
- A gate checking that the switch keys equal the number of points plus one
  was reverted. On real input it refused about 21 valid methods ("Kotlin does
  not always emit exactly one case per point").

### 1.7 Observations against the compiler's construction

These are points of comparison, not defects found by running anything.

- **Case 0 holds the whole linear flow by construction.**
  `CoroutineTransformerMethodVisitor.transformCallAndReturnStateLabel` emits
  this sequence at each point:
  1. `label = id`
  2. the call
  3. `dup; aload SUSPENDED; if_acmpne Lcont`
  4. `aload SUSPENDED; areturn`
  5. `Lstate_id:` unspill, the `throwOnFailure` check unless hoisted,
     `aload $result`
  6. `Lcont:`

  `Lstate_id` is reached only from the `tableswitch`
  (`generateStateMachinesTableswitch`). So the user's model is exactly
  kotlinc's: "drop the switch's edges to states 1..N and each exit edge, then
  drop the unreachable blocks".
- **Switch keys.** `generateStateMachinesTableswitch` emits
  `TableSwitchInsnNode(0, suspensionPoints.size, default, firstState, stateLabels..)`.
  The keys are exactly 0..N, one state per point (codegen.md, "State-Machine":
  "each call gets a state, and each state gets a call"). So when a real APK
  shows a mismatch, either d8/R8 rewrote the switch (if-chains, as in every
  `.r8` fixture; merged targets), or the matcher's point count was off. The
  handoff's evidence does not separate the two. It is worth checking before
  dex-rs takes a position.
- **Names the pass depends on**, which R8 renames or inlines when the stdlib
  is program code:
  - `getCOROUTINE_SUSPENDED`, at lines 440 and 831. Its body is
    `CoroutineSingletons.COROUTINE_SUSPENDED`
    (`libraries/stdlib/src/kotlin/coroutines/intrinsics/Intrinsics.kt:57`).
    Once R8 inlines it, the sentinel is an `sget-object` of a constant of an
    internal three-constant enum,
    `CoroutineSingletons { COROUTINE_SUSPENDED, UNDECIDED, RESUMED }`
    (`Intrinsics.kt:64`). After that, the relaxed path's sentinel set is
    empty.
  - `throwOnFailure` and `nullOutSpilledVariable`, at line 882.
  - `kotlin.jvm.functions.Function`, at line 568.
  - The renamed-failure-check fallback looks only at the first call of the
    case-0 block. When R8 inlines `throwOnFailure` instead of renaming it, the
    check becomes `instance-of Result$Failure` and `throw` in the body, and
    none of the paths removes it (UNVERIFIED on real input; the fixture
    corpus cannot show it).
- **`isSetupInsn` is loose.** It accepts any `SGET` and any `IGET` of a
  continuation field. A pre-dispatch block that reads a program static for the
  user's code would be cleared.

  In kotlinc 2.4.21 `invokeSuspend` bodies, the block before the dispatch also
  holds the lambda-parameter reads. In `CoroutinesKt$viaLambda$2` that block is
  `iget v0, p0, ..I$0` (the parameter `it`), then `getCOROUTINE_SUSPENDED`,
  then `iget label` (§2.2). `IGET` of the lambda's own class counts as a
  continuation field, so `isSetupInsn` accepts all three, and `cleanSetupBlock`
  runs for lambdas too (line 666). So it may clear the parameter read and leave
  `it` uninitialised. Only a run would confirm this. The jadx fixture
  `jadx-core/src/test/smali/kotlin/TestSuspendLambda/TestLambda.smali` has no
  such read: its captured `$input` field is read inside case 0. So no test
  exercises this path.
- **The anchors the code does not use, and which survive renaming:**
  - the `-0x80000000` mask and subtract in the named-function prologue;
  - the `"call to 'resume' before 'invoke' with coroutine"` string in the
    default branch;
  - the continuation class's `invokeSuspend` shape
    (`result = p; label |= MIN_VALUE; return Outer.f(<zeros>, this)`);
  - `IS_SUSPEND` in the function's Kotlin metadata flags, when metadata
    survives;
  - `@DebugMetadata` (§2.5).
- **Merged continuations.** R8 merges coroutine continuation classes
  horizontally (§16). After that, one class serves several suspend functions,
  and its `invokeSuspend` switches on `$r8$classId`. Two parts of the pass
  assume one continuation class per function:
  - `renameContinuationClass` names the class after "its" function;
  - `findContinuationCreation` takes the first block calling `<init>` of the
    class.

  On merged input the constructor also takes the class id. Whether the user's
  real-APK runs met merged continuations is not recorded.

---

## 2. Coroutines: CPS functions, suspend lambdas, intrinsics

### 2.1 Suspend functions: what kotlinc emits

- **Signature.** The function gets a `$completion: Continuation<in R>` last
  parameter and returns `Object`, which is `R | COROUTINE_SUSPENDED`
  (codegen.md, "Continuation Passing Style" and "JVM_IR:
  AddContinuationLowering"; `AddContinuationLowering` in
  `compiler/ir/backend.jvm/lower`). The parameter is named `$completion` in
  the metadata and the LVT. The fixtures show
  `.param p1, "$completion"` and `.local v0, "$continuation"`, and
  `$result` (`fixtures/ref/kotlin-coroutines.baksmali/fx/kotlin/coroutines/CoroutinesKt.smali`, `loop`).
- **The state machine is built on bytecode, not on IR.** It is built by
  `compiler/backend/src/org/jetbrains/kotlin/codegen/coroutines/CoroutineTransformerMethodVisitor.kt`.
  The input is the method plus suspend markers: calls to
  `kotlin.jvm.internal.InlineMarker.mark(0|1)` around each suspension point
  (codegen.md, "JVM: Suspend Markers"). They are removed
  (`dropSuspensionMarkers`) and never reach a DEX, except in the `$$forInline`
  copies of inline suspend functions.
- **Prologue**
  (`prepareMethodNodePreludeForNamedFunction`, lines 628-720):

  ```
  if (completion instanceof F$1 && (((F$1) completion).label & 0x80000000) != 0) {
      cont = (F$1) completion; cont.label -= 0x80000000;
  } else cont = new F$1(completion);      // (this, completion) for members
  $result = cont.result;
  ```

  The sign bit tells a resumption apart from a recursive call (codegen.md,
  "Start"). The constant and the shape survive R8: in the `.r8` `loop`
  fixture, `const/high16 v2, -0x80000000; and-int v3, v1, v2; if-eqz v3; sub-int/2addr v1, v2; iput v1, ..label`.
- **Dispatch**
  (`generateStateMachinesTableswitch`):
  1. `SUSPENDED = getCOROUTINE_SUSPENDED()` is loaded once into a local
     (`loadCoroutineSuspendedMarker`).
  2. Optionally the hoisted `throwOnFailure($result)` follows.
  3. Then `tableswitch(cont.label) 0..N`.
  4. The default branch does
     `throw IllegalStateException("call to 'resume' before 'invoke' with coroutine")`,
     with the entry line number (KT-51936, see the comment there).

  `throwOnFailure` is hoisted only for lambdas with no try/catch around any
  point (`shouldHoistThrowOnFailure`). Otherwise it is emitted at the start of
  state 0 and on each resume path (`generateResumeWithExceptionCheck`, which
  calls `kotlin/ResultKt.throwOnFailure(Object)V`). The 2.4.21 fixtures show
  it per state even in a lambda without try/catch
  (`CoroutinesKt$viaLambda$2.smali`, both variants). The likely cause is
  drift between `master` (read here) and 2.4.21 (UNVERIFIED). A recogniser
  has to accept both placements.

  d8 keeps the `packed-switch`. R8 turns small ones into if-chains:
  `if-eqz v2 :case0; if-ne v2, 1 :default; <resume 1>` in `.r8` `loop`, and a
  three-way chain in `.r8` `guarded`.
- **At each point** (`transformCallAndReturnStateLabel`): the sequence listed
  in §1.7. The resume path restores the spilled locals from the fields, checks
  `throwOnFailure($result)`, then joins the direct path at `Lcont` with
  `$result` as the call's value. On the direct path the locals are still in
  registers (codegen.md, "Variables Spilling": "There is no reason to restore
  them right after the call if the call did not return COROUTINE_SUSPENDED").
- **Spills.**
  - Fields are named `<first char of the descriptor>$<index>`
    (`fieldNameForVar`, line 1589): `L$0`, `I$0`, `J$0`. The fixtures also
    show `Z$0:Z` (`.r8` `guarded`). That contradicts codegen.md's "I for
    booleans", which is out of date.
  - Only live variables are spilled (`calculateVariablesToSpill`).
  - Reference slots that are dead are cleared. Under API version ≥ 2.2 this is
    done with `SpillingKt.nullOutSpilledVariable(x)`, which returns `null`
    (`libraries/stdlib/jvm/src/kotlin/coroutines/jvm/internal/Spilling.kt`);
    a debugger swaps in a body that returns its argument. Below 2.2 it is a
    plain `null` store, and with `-Xdebug` nothing is cleared (codegen.md,
    "Spilled Variables Cleanup"). Two fixture occurrences:
    `CoroutinesKt.smali`, `CoroutinesKt$evensThenOdds$1.smali`.
- **Parameters.** Parameters are locals and are spilled like locals. The
  continuation's `invokeSuspend` calls the function back with `null` or 0 for
  every argument. So parameter null checks
  (`Intrinsics.checkNotNullParameter`) sit at the start of state 0, not at the
  method entry (codegen.md, "JVM: Parameters").
- **The continuation class** `F$1` extends `ContinuationImpl` (codegen.md,
  "JVM: Layout"). Its members:
  - package-private `int label`, `Object result` and the spill fields;
  - `<init>(Continuation)`, or `(Outer, Continuation)` for members;
  - `invokeSuspend(Object)`, which does
    `result = p; label |= MIN_VALUE; return Outer.f(0/null.., this)`.
    This is confirmed in `.r8` `CoroutinesKt$loop$1.smali`:
    `iput-object p1, ..result; iget p1, ..label; const/high16 v0, -0x80000000;
    or-int/2addr p1, v0; iput p1, ..label; const/4 p1, 0x0;
    invoke-static {p1, p0}, CoroutinesKt;->loop(ILContinuation;)`.

  Member suspend functions that may be overridden get a static
  `f$suspendImpl` (`SUSPEND_IMPL_NAME_SUFFIX` in `coroutineCodegenUtil.kt`).
- **Primitive results** are boxed with
  `kotlin.coroutines.jvm.internal.Boxing.boxInt(I)` and its siblings
  (16 calls in `.r8` coroutines). These *allocate*: `java.lang.Integer(primitive)`,
  not `valueOf`, except `boxBoolean` and `boxByte`
  (`libraries/stdlib/jvm/src/kotlin/coroutines/jvm/internal/boxing.kt`).
- **Loops** (fixture `loop`, both variants). The resume case unspills
  `I$0..I$2` and jumps to the middle of the loop body (`goto :goto_2`). The
  loop therefore has two entries: the header and the resume label. That CFG is
  irreducible. After the resume edge is deleted, what remains is the
  reducible source loop with its back edge to `:goto_1`.
- **try/catch around a point**
  (`splitTryCatchBlocksContainingSuspensionPoint`). Each enclosing try range
  is split in two. The call and the exit `return` fall between the halves, and
  so does the unspill code: "spilled variables are being restored outside of
  TCB". The resume path's `throwOnFailure` lies *inside* the second half
  (fixture `.r8` `guarded`: `:try_start_0 invoke-static {p1}, ..throwOnFailure ..:try_end_0 .catch IllegalStateException`).
  So an exception passed to `resumeWith` is caught by the user's `catch`, as
  the source says. d8/R8 then give the halves different catch entry blocks
  for their register moves (`:catch_0`..`:catch_3`), and two exits share one
  `return-object v1` block (`:cond_4`).

### 2.2 Suspend lambdas

- **Layout** (codegen.md, "Suspend Lambda Layout"; fixture
  `CoroutinesKt$viaLambda$2.smali`):
  - `extends SuspendLambda implements FunctionN`, where N is the arity plus 1;
  - `<init>(captures.., Continuation)` calls `SuspendLambda(arity, completion)`.
    In the fixture it is `const/4 v0, 0x2` (`Function2`).
  - `create(Object.., Continuation)` makes a fresh instance and stores each
    parameter into its spill field. The fixture stores `it` into
    `.field synthetic I$0:I`.
  - `invoke(P.., Continuation)` returns `((L) create(..)).invokeSuspend(Unit.INSTANCE)`;
  - a bridge `invoke(Object, Object)`;
  - `invokeSuspend(Object $result)` with the machine. The continuation is
    `this`.
- **Restricted variants.** `sequence {}` and `iterator {}` extend
  `RestrictedSuspendLambda` (codegen.md, "Coroutine Superclasses").
- **Parameter fields.** `invokeSuspend` reads the parameter fields before the
  dispatch (`iget v0, p0, ..I$0` with `.local v0, "it"`). Those reads are the
  lambda's parameters, not boilerplate. Recovering `{ it -> .. }` means
  mapping each field that `create` writes from its N-th parameter to that
  parameter. The local's name comes from the LVT, or from `@DebugMetadata`
  (`n = {"it"}, s = {"I$0"}`).
- **Since API 2.2** the parameter slots are excluded from clean-up
  (`collectSuspendLambdaParameterSlots`, `SuspendLambdaParameterMarker`).
- **Flow builders** are kotlinx library code, not a lowering. They are
  defined in `kotlinx-coroutines-core/common/src/flow/Builders.kt`
  (Kotlin/kotlinx.coroutines, `master`):
  - `public fun <T> flow(block: suspend FlowCollector<T>.() -> Unit): Flow<T> = SafeFlow(block)`;
  - `private class SafeFlow<T>(..) : AbstractFlow<T>()` with
    `collectSafely`;
  - `flowOf(..)` is built on `flow { }`.

  At the call site, `flow { .. }` is therefore `new SafeFlow(<suspend lambda>)`,
  and the body is a suspend lambda with receiver `FlowCollector`, which is
  §2.2's shape. `collect { }` passes a `FlowCollector`, which is a SAM
  (§8). After R8 renames kotlinx, `SafeFlow` is recognisable only as a
  class with a single constructor that takes a `Function2` and stores it.
  The printer can show `flow { }` only when the class is identified, by name
  or by metadata.

### 2.3 Tail-call functions and the intrinsics

- **Tail calls.** A named function whose every reachable suspension point is
  in tail position and outside try/catch gets *no continuation class and no
  state machine* (`TailCallOptimization.kt`,
  `allSuspensionPointsAreTailCalls`; codegen.md, "Tail-Call Optimization").
  `addCoroutineSuspendedChecks` still inserts
  `dup; SUSPENDED; if_acmpne L; areturn; L:` after a point unless the next
  meaningful instruction is `ARETURN`. A `Unit` function therefore reads
  `r = g(cont); if (r == SUSPENDED) return r; return Unit.INSTANCE;`. This
  shape has no dispatch, and the inversion has to cover it.
  `insertAsyncStackTraceEntriesForTailCallFunction` adds debug-only entries.
  A suspend function with no suspension point is an ordinary body with the
  extra parameter (`immediate` in the fixture).
- **`suspendCoroutine { }`** (codegen.md, "suspendCoroutine",
  "SafeContinuation") inlines to:

  ```
  safe = new SafeContinuation(IntrinsicsKt.intercepted(cont));
  <block body with safe as its parameter>;
  r = safe.getOrThrow();
  if (r == SUSPENDED) DebugProbesKt.probeCoroutineSuspended(cont);
  ```

  This is followed by `return r` in a tail position (fixture `.r8` `await`),
  or by the usual sentinel check inside a machine. It is the open problem of
  §1.6. Inverting it means recognising the inlined stdlib function as a
  whole: the `SafeContinuation` creation, the probe call and `getOrThrow`.
  It does not reduce to an ordinary suspension point.
- **`suspendCoroutineUninterceptedOrReturn { c -> e }`** inlines `e` with `c`
  as the continuation. Its value *is* the point's result, and it counts as a
  suspension point (codegen.md, "JVM: Suspend Markers").

### 2.4 Inverting the machine exactly

The rule that follows from §2.1 is mechanical:

1. In the method, delete the dispatch's edges to states 1..N and to default.
2. Delete each exit edge.
3. Delete everything now unreachable, exception edges and handler blocks
   included. Handlers entered only from resume halves (`:catch_0` above)
   become unreachable too.
4. What remains is the source CFG plus the spill, label and result-check
   statements. Loops come back reducible.
5. The try ranges that kotlinc split can be merged again: same handler,
   adjacent once the exit and unspill blocks are gone.

The jadx refusals of loops and try/catch (gates 5 and 6) protect jadx's
pre-SSA region machinery. They are not forced by the construction. What must
be proved to delete the remaining statements:

- **Spill fields and `label`.** Their only readers are the deleted resume
  blocks, the continuation class's own `invokeSuspend`, and reflective
  debugger access (`DebugMetadata.kt`, `getSpilledVariableFieldMapping`). So
  the condition is: no other program reference to those fields.
- **`throwOnFailure($result)` in state 0.** For a named function, `$result`
  is the `result` field of a continuation that was either just created (null)
  or resumed. For a lambda, it is the argument of `invokeSuspend`. Dropping
  it is exact *relative to re-lowering*: kotlinc puts it back. It is not
  exact as Java. A Java target keeps it, or prints it as a comment.
- **The exit check.** `if (r == SUSPENDED) return SUSPENDED` is what a
  Kotlin suspend call means. It goes away only when the printed call is a
  Kotlin suspend call. A Java target keeps it, or marks it, which is what
  jadx's `await` does.
- **The continuation object.** In state 0 it is passed to every call. In
  Kotlin output it disappears. The class is hidden only when its only users
  are the function, its own `invokeSuspend`, and the `instanceof`/`new` in
  the prologue.
- **`Boxing.boxX(v)` at a return.** It disappears into Kotlin's implicit
  boxing, exact relative to re-lowering. In Java output it must not become
  `Integer.valueOf`, because `boxInt` allocates (§2.1).

### 2.5 `@DebugMetadata`

`kotlin.coroutines.jvm.internal.DebugMetadata` is runtime-retained on every
continuation and lambda class
(`libraries/stdlib/jvm/src/kotlin/coroutines/jvm/internal/DebugMetadata.kt`).
Its fields:

| field | content |
|---|---|
| `v` | version (2 since 2.2) |
| `f` | source file |
| `l` | line per state |
| `n` | local names |
| `s` | spill field names |
| `i` | index to label |
| `m` | method name |
| `c` | class name |
| `nl` | next line numbers (2.2+) |

The fixture shows `c = "fx.kotlin.coroutines.CoroutinesKt$viaLambda$2"`,
`m = "invokeSuspend"`, `n = {"it"}`, `s = {"I$0"}`. `c` and `m` are strings,
and R8 does not rewrite them without `-adaptclassstrings` (UNVERIFIED). When
the annotation survives obfuscation, they give back the original class and
function names, and `n`/`s`/`i` give the spill-to-local map per state. The
handoff reports R8 builds usually strip it.

### 2.6 Draft rows

| pass | pattern | exactness condition | rewrite |
|---|---|---|---|
| suspend function | a method whose last parameter is the Continuation type (by name, or the structural pair of §1.1) and which returns `Object`; prologue `instanceof C` + `label & 0x80000000` + `new C(completion)`; `SUSPENDED` loaded once; a dispatch on `C.label`, as a switch with keys 0..N or an if-chain equivalent to one, whose default is the `IllegalStateException` string; at each point a `label = k` store, a call whose last argument is the continuation, and an `if (r == SUSPENDED) return SUSPENDED` | every non-zero target is reached only from the dispatch; the fields of `C` written in the body are read only by deleted blocks and by `C` itself; `C` is used only by this method's prologue and by `C.invokeSuspend`, whose body is `result = p; label \|= MIN_VALUE; return f(zeros, this)` (for a class R8 merged, §16: the case of `invokeSuspend` that this function's class-id constant selects, and `C` is hidden only when every function sharing it is inverted); every IF comparing against `SUSPENDED` is a matched point (jadx's Gate 4) | delete the dispatch's other edges, the exit edges and the unreachable blocks; drop the spill, label and `nullOutSpilledVariable` stores, and drop `throwOnFailure($result)` and the prologue; in Kotlin, `suspend fun` with the continuation argument dropped from calls and `C` hidden; in Java, keep the exit checks or mark them |
| tail-call suspend function | a suspend signature, no dispatch, a call passing the completion followed by `return` or by the exit check | the exit check compares against `SUSPENDED` and returns it | drop the check; Kotlin `suspend fun` |
| suspend lambda | a class extending a `SuspendLambda`-shaped base with `create`/`invoke`/`invokeSuspend` as in §2.2 | `create` only stores its parameters into fields; the reads before the dispatch read only those fields | apply the suspend-function row to `invokeSuspend`; parameters from `create`'s stores; print as `suspend` lambda `{ p -> .. }` at the single creation site |
| `suspendCoroutine` | the inlined shape of §2.3 | the `SafeContinuation` and the probe are the stdlib's (by name, or by shape) | `suspendCoroutine { c -> body }` |

### 2.7 How the jadx fork handles it

See §1. Upstream jadx has nothing beyond var names from intrinsics (§14).
Upstream issues: #2219 (incorrect coroutine decompile) and #2536 (Kotlin
decompiler feature), per the handoff; §17 has their content.

---

## 3. Compiler defaults, and the null-check intrinsics (intrinsics removal)

The facts in §3 to §13 were read from `kotlin-compiler-embeddable-2.4.21-sources.jar`,
the exact compiler that built the fixtures. Each repository path was confirmed
to exist on `master`. Line numbers drift between versions, so the citations
use function names.

### 3.1 Defaults that decide the shapes

The help text is in
`compiler/cli/cli-base/gen/org/jetbrains/kotlin/cli/common/arguments/K2JVMCompilerArguments.kt`.
The effective values are resolved in
`compiler/backend/src/org/jetbrains/kotlin/codegen/state/JvmBackendConfig.kt`,
from the feature since-versions in
`core/language.version-settings/src/org/jetbrains/kotlin/config/LanguageVersionSettings.kt`.

| option | default | since |
|---|---|---|
| `-Xlambdas` | `indy` | LV 2.0 (`LightweightLambdas`, KT-45375); `class` before |
| `-Xsam-conversions` | `indy` | LV 1.5 (`SamWrapperClassesAreSynthetic`) |
| `-Xstring-concat` | `indy-with-constants` for target ≥ 9, `inline` below | `compiler/config.jvm/.../JvmStringConcat.kt` |
| `-jvm-default` | `enable` (formerly `all-compatibility`) | LV 2.2 (`JvmDefaultEnableByDefault`, KT-71768); `disable` before; `-Xjvm-default` deprecated since 2.2.0 |
| `-Xwhen-expressions` | `indy` (`SwitchBootstraps.typeSwitch`) for target ≥ 21, `inline` below | |
| `-Xno-param-assertions`, `-Xno-call-assertions`, `-Xno-receiver-assertions` | all off | `compiler/cli/cli-jvm/.../jvmArguments.kt` |

`JvmDefaultMode.kt` defines `DISABLE`, `ENABLE` and `NO_COMPATIBILITY`
(formerly `all`).

So a 2.x APK built with defaults has these properties:

- indy lambdas and SAMs, which d8 turns into classes (§8);
- indy string concatenation, which d8 desugars (§7);
- interface default methods plus `DefaultImpls` bridges (§5);
- an inline `when` below target 21.

Older libraries inside the same APK differ, typically using `disable` and
class lambdas. Every row therefore needs both forms.

### 3.2 What kotlinc emits

**Parameter checks.** These come from `ExpressionCodegen.generateNonNullAssertions`
(`compiler/ir/backend.jvm/codegen/src/.../ExpressionCodegen.kt`), not from a
lowering. The shape is
`Intrinsics.checkNotNullParameter(p, "<name>")` at method entry, for
non-null reference parameters. `checkParameterIsNotNull` is the form used
without unified null checks.

- Extension receivers are checked under the name `"<this>"`.
- Dispatch receivers are never checked.
- No check is emitted in these cases:
  - private functions, except operators;
  - synthetic origins;
  - inline lambdas;
  - inline-class `-impl` methods;
  - bridges and `@JvmStatic` wrappers;
  - continuation and suspend-lambda classes;
  - **any `suspend` function**, where the check sits at the start of state 0
    instead (§2.1).

**Platform-type values.** `TypeOperatorLowering` (`compiler/ir/backend.jvm/lower/`)
emits `checkNotNullExpressionValue(v, "callee(...)")`, trimmed to 50
characters, or `checkNotNull(v)` when there is no text. Example:
`"toUpperCase(...)"` in `kotlin-basics.baksmali/.../Account.smali`.
`JvmArgumentNullabilityAssertionsLowering` only decides where these are
dropped.

**Other intrinsics.**

| source | emits |
|---|---|
| `!!` | `checkNotNull(Object)` (`BasicsKt.forceLength`) |
| `lateinit` getter | `if (f == null) throwUninitializedPropertyAccessException("<prop>")` followed by a dead `return null` (`JvmLateinitLowering`, `LateinitLowering`) |
| `lateinit` backing field | **public**, taking the setter's visibility |
| `::x.isInitialized` | a bare null test |
| `==` on references | `Intrinsics.areEqual` (`intrinsics/Equals.kt`); not for enums, class literals or same-type primitives |
| `String?.plus` | `stringPlus` (absent from the fixtures) |

`checkReturnedValueIsNotNull` and `checkFieldIsNotNull` are not emitted by
2.4.21. Only R8 still models them.

### 3.3 What d8 and R8 do

d8 keeps all of them. R8 rewrites every null-check intrinsic into an unused
`getClass()`, or deletes it (§16). That loses the parameter-name strings. R8
keeps `areEqual`, `throwUninitializedPropertyAccessException` and
`reifiedOperationMarker`.

### 3.4 Recognising them, and the pitfalls

- **Recognition.** A call to a `kotlin.jvm.internal.Intrinsics` method with
  the `(Object, String)V` or `(Object)V` shape. When the stdlib is
  obfuscated, the class is the one that holds those methods, and the
  `"<this>"` and parameter-name strings identify it. After R8, an unused
  `getClass()` on a parameter at entry.
- **Pitfalls.**
  - Neither form proves a nullability, either way. javac and d8 also produce
    `getClass()` checks, and a check is absent for private functions,
    primitives and `-Xno-param-assertions`. Types come from metadata or
    inference.
  - Deleting a check is exact only in Kotlin output, where the re-lowered
    declaration regenerates it: the parameter is printed non-null, the
    function is not private, and so on. In Java output it is a real
    `NullPointerException` and stays.
  - A `checkNotNullExpressionValue` on a platform call is regenerated only
    when the printed expression keeps a platform type, which means a Kotlin
    declaration with no explicit nullable type.
  - The jadx precedent is `ProcessKotlinInternals`'s `APPLY_AND_HIDE` (§14).
    It deletes checks in Java output.

| pass | pattern | exactness condition | rewrite |
|---|---|---|---|
| intrinsics removal | `checkNotNullParameter(p, "n")` (or the R8 `p.getClass()` with no use) at entry, before any other effect; `checkNotNullExpressionValue(e, ..)` right after a platform call; `checkNotNull(e)` | Kotlin target; the printed declaration is one kotlinc would check (non-private and so on, §3.2) with `p` non-null; for an expression check, the printed expression has a platform type, or is `e!!` | delete the check; `"n"` names `p` (above debug info, below metadata, §18); `checkNotNull(e)` prints `e!!` |

---

## 4. Property folding, companions and objects

### 4.1 Accessors and backing fields

These come from `JvmPropertiesLowering` (`compiler/ir/backend.jvm/lower/`)
and `JvmAbi` (`core/compiler.common.jvm/.../load/java/JvmAbi.kt`).

- **Getter and setter names.** The getter is `get` + the capitalised name,
  unless the name starts with `is` followed by a character that is not a
  lowercase letter (`startsWithIsPrefix`). So `isEmpty` gets the getter
  `isEmpty()Z`, and `island` gets `getIsland`. The setter drops the `is`. Its
  parameter is `<set-?>` unless the source names it.
- **Backing fields** are private, and also final for a `val`.
- **Private properties.** A private property with default accessors has *no*
  accessor methods; calls are replaced by field access (`needsAccessor`).
- **`const val`.** A `static final` field with a DEX static value. Uses are
  inlined at the use site.
- **`@JvmField`.** A public field with no accessors.
- **Top-level properties.** These live in the file facade (`k = 2`): a
  private static field, static accessors, and initialisation in `<clinit>`.
- **`<getter>$annotations()`.** A `public static synthetic` method with an
  empty body that carries the property's annotations. It takes the
  extension receiver if there is one. Examples:
  `Renamed.getOldName$annotations` carries `@Deprecated`, and
  `Holder$Companion.getCount$annotations` carries `@JvmStatic`.

### 4.2 Companions and objects

**Companion.** A `public static final` nested `Outer$Companion` (or the
companion's own name).

- Constructors: a private `<init>()` and a synthetic
  `<init>(DefaultConstructorMarker)`.
- The outer class has `public static final Companion`, set first in
  `<clinit>` by `new Companion(null)` (`kotlin-classes.baksmali/.../Temperature.smali`).
- `MoveOrCopyCompanionObjectFieldsLowering` (file
  `MoveCompanionObjectFieldsLowering.kt`) moves the companion's backing
  fields to the outer class as statics. Public `const`s are *copied*.
- The companion reaches moved private fields through
  `static synthetic access$get<X>$cp()` on the outer class.

**`object`.** `static final INSTANCE`, a private constructor, static
backing fields on the object class itself, and instance methods that read
them with `sget`.

**`@JvmStatic`** (`JvmStaticAnnotationLowering.kt`).

- In an object, the function itself is static.
- In a companion, the instance method stays, and a static proxy
  `sget Companion; invoke-virtual` is added on the outer class.

### 4.3 What d8 and R8 do, recognition and pitfalls

- **d8 and R8.** d8 changes nothing. The fixture R8 run is pinned. In real
  apps R8 inlines trivial accessors and `$cp` accessors, and can
  class-inline companions (UNVERIFIED in the corpus).
- **Recognition.**
  - Accessors: a field together with methods whose bodies are only
    `get field; return` or `[check;] put field; return`. The names only
    confirm.
  - Companions: a nested final class whose constructors are only `()` and
    `(DefaultConstructorMarker)`, held in a `public static final` field of the
    outer class that `<clinit>` sets.
  - Objects: a self-typed `static final` field set by `new Self()` in
    `<clinit>`.
  - When metadata is present, `KmProperty` gives the names, the flags (`val`,
    `var`, `lateinit`, `const`) and the getter and setter signatures.
- **Pitfalls.**
  - A getter with a body is a custom accessor and must not fold into
    `val x`.
  - Keep `isX` as the property name.
  - Never invent accessors for a private property.
  - Fields printed on the outer class must move back into the companion.
  - `$cp` accessors, `@JvmStatic` proxies and `$annotations` methods must be
    hidden, with their annotations moved onto the property.
  - The `DefaultConstructorMarker` constructor of a companion is not a
    `$default` constructor (§5).
  - jadx renames the companion and hides an empty one (§14), but does not
    fold properties.

| pass | pattern | exactness condition | rewrite |
|---|---|---|---|
| property folding | a field `f` with a getter and optionally a setter of the default shape (the setter may hold the parameter check); for a top-level or companion property, the field where §4.2 puts it | the class prints as Kotlin; no other method writes `f` except the setter, constructors or initialisers, and the class's own code (which kotlinc compiles to field access when the property is private, or to the getter when it is not: re-lowering reproduces that choice only if every read in the class's code uses the form kotlinc would use) | `val`/`var` with default accessors; accessor calls print as property reads and writes; the accessors and `$annotations` are hidden |
| companion and object | §4.2 shapes | every moved field is accessed only through the companion's accessors or `$cp` accessors, or is a copied `const` | `companion object { .. }` / `object X`; moved fields printed inside; proxies and `$cp` accessors hidden |

---

## 5. `$default` methods and interface defaults (generated members)

### 5.1 `$default`

These come from `JvmDefaultArgumentStubGenerator` (`compiler/ir/backend.jvm/lower/`),
built on `DefaultArgumentStubGenerator` (`compiler/ir/backend.common/.../lower/`).
`JvmDefaultParameterInjector` rewrites the call sites, and
`StaticDefaultFunctionLowering` makes member stubs static.

- **Name and flags.** `<name>$default` (`JvmAbi.DEFAULT_PARAMS_IMPL_SUFFIX`),
  static, final, synthetic.
- **Parameters.** `[receiver] [extension receiver] params.. mask0..maskK marker`,
  with one `int` mask per 32 parameters.
  - Bit *i* is the *i*-th non-receiver parameter, whether or not it has a
    default.
  - The marker is a `DefaultConstructorMarker` for constructors and an
    `Object` handler for functions.
  - Defaulted reference parameters become nullable.
- **Body.** One block per default: `if ((mask & (1 << i)) != 0) p_i = <default>`,
  then the call to the real function. Fixture `FunctionsKt.greet$default`:
  `and-int/lit8 p4, p3, 0x1; if-eqz p4, :cond_0; const-string p0, "world"`, and
  so on.
- **Super calls.** Members of a non-final class first check
  `if (handler != null) throw UnsupportedOperationException("Super calls with default arguments not supported ...")`
  (`generateSuperCallHandlerCheckIfNeeded`).
- **Call sites.** `f$default(args, 0/null placeholders, mask, null)`.
- **`@JvmOverloads`** overloads call the `$default` constructor with a
  constant mask.

### 5.2 Interface default methods

In 2.2+, under `enable`: `InterfaceLowering`,
`InheritedDefaultMethodsOnClassesLowering`,
`GenerateJvmDefaultCompatibilityBridges` and `InterfaceDefaultCallsLowering`;
the semantics are in `ClassFakeOverrideReplacement.kt`. Fixture:
`kotlin-classes.baksmali/.../Named*.smali` and `Animal.smali`.

- The interface holds real default methods, plus
  `static synthetic access$<m>$jd($this)` doing
  `invoke-super Named.m()`.
- `Named$DefaultImpls` (`k = 3`) holds `@Deprecated public static m(Named)`
  methods that call the `$jd` accessor. It exists for binary compatibility.
- Each class implementing the interface directly gets `bridge` methods doing
  `invoke-super Named.m()`. Subclasses get none.

The other two modes:

- `no-compatibility` emits only the default methods.
- `disable`, the pre-2.2 default and still common in libraries, emits
  abstract interface methods. The bodies are `static` in `DefaultImpls`,
  taking `$this` first, and each implementing class has a non-bridge
  forwarder `invoke-static DefaultImpls.m(this, ..)`.

Below min-api 24, d8 moves default methods into `$-CC` companion classes
(UNVERIFIED in the corpus, which is min-api 26).

### 5.3 Recognition and pitfalls

- **Recognition.**
  - `$default`: a static method whose parameters end in `int.., Object` or
    `int.., DefaultConstructorMarker`, with a body of mask tests and
    assignments followed by one tail call that forwards the leading
    parameters to a method with the descriptor minus the masks and marker.
  - Interface defaults: a class method whose only effect is `invoke-super`
    (or `invoke-static DefaultImpls`) of the same signature.
- **Pitfalls.**
  - A `(.., DefaultConstructorMarker)` constructor *without* an `int` is
    kotlinc's synthetic accessor for a private constructor. It is not a
    defaults stub (`Temperature.<init>(DLDefaultConstructorMarker;)V`).
  - Call-site placeholders are not arguments.
  - The default expressions move into the declaration.
  - The defaults of a member `copy$default` are `this.field`.
  - A library compiled with `disable` has no interface body; its
    `DefaultImpls` body *is* the default implementation.
  - jadx: `parseDefaultMethods` was never wired up (§14). Java's §8 table in
    `DECOMPILE.md` has nothing for this.

| pass | pattern | exactness condition | rewrite |
|---|---|---|---|
| `$default` | §5.3 shape; call sites `f$default(.., mask, null)` with constant masks | each default expression reads only the parameters before it, `this`, and things printable at the declaration (kotlinc evaluates the defaults left to right in the stub, exactly where the declaration's defaults go); the mask is a constant at every rewritten call site; the handler argument is `null` | defaults move into the declaration; calls drop the masked arguments, using named arguments when a later argument is passed; the stub is hidden once no printed body calls it |
| interface defaults | bridges and `$jd`/`DefaultImpls` members of §5.2 | the bridge's body is only the `invoke-super` or `invoke-static` with the parameters in order | hide the bridges, `$jd` accessors and `DefaultImpls`; for `disable` input, the `DefaultImpls` body becomes the interface method's body |

---

## 6. `when` (enum, sealed, string)

**Enums.** `MappedEnumWhenLowering` (`compiler/ir/backend.jvm/lower/`)
extends `EnumWhenLowering` (`compiler/ir/backend.common/.../lower/`). The JVM
lowering *always* goes through a mapping, for incremental compilation, even
when the enum is in the same file: `ControlKt$WhenMappings` exists for a
`Day` enum declared in `Control.kt`.

- The mapping class is `<Container>$WhenMappings`: `public final synthetic`,
  `k = 3`, one per containing class.
- Its fields are `static final synthetic $EnumSwitchMapping$<n>:[I`, one per
  enum.
- `<clinit>` does `new int[E.values().length]`, then for each entry
  `try { map[E.X.ordinal()] = k } catch (NoSuchFieldError) {}`.
- `k` counts from 1 in order of first appearance in the `when` branches,
  accumulating across all `when`s on that enum in the container.
- The use site is `switch (map[e.ordinal()])`. An exhaustive `when`
  expression ends with `throw new NoWhenBranchMatchedException()`.

**Strings.** `SwitchGenerator.StringSwitch` (`compiler/ir/backend.jvm/codegen/`)
emits one `hashCode()` sparse switch. Each bucket's `equals` tests jump
straight to the branch bodies; there is *no* second index switch, unlike
javac. Below three targets it emits an `equals` chain instead, and a `null`
case is tested before the switch.

**Sealed and type `when`.** Below target 21, `instanceof` and `check-cast`
chains. An `object` branch without `is` compiles to
`Intrinsics.areEqual(subject, Obj.INSTANCE)`. At target ≥ 21,
`TypeSwitchLowering` emits `SwitchBootstraps.typeSwitch`, which R8 desugars
(`ir/desugar/typeswitch/`). This is UNVERIFIED: the corpus targets 17.

**R8.** `EnumSwitchMapRewriter` and `SwitchMapCollector` (`R8:.../ir/optimize/`)
inline the map, switch on the raw `ordinal()`, and remove the class. The
pinned fixture does not show this.

**Pitfalls.**

- Case keys are mapping indices, not ordinals.
- After R8's rewrite they are ordinals, which must be read from the enum's
  `<clinit>` order. `DECOMPILE.md` §8's enum-switch row already does this for
  Java, and `FixSwitchOverEnum` does it in jadx (§14).
- Drop the generated `NoWhenBranchMatchedException` default only for an
  exhaustive `when` *expression*. Exhaustiveness follows from every entry, or
  every sealed subclass, being covered: sealed subclasses come from metadata
  `sealedSubclasses`, or from the program's subclass set.
- Two strings can share a hash bucket.
- An `is`-chain becomes `when` only when every test is on the same stable
  subject.

| pass | pattern | exactness condition | rewrite |
|---|---|---|---|
| `when` on enum | `switch (M[e.ordinal()])` through a §6 map, or `switch (e.ordinal())` | the map's `<clinit>` has the guarded shape and maps every case; the map is otherwise unused; for the raw form, each key is one constant's ordinal (the `DECOMPILE.md` enum-switch row) | `when (e) { A, B -> .. }`; drop the `NoWhenBranchMatchedException` default when every constant is covered; hide `$WhenMappings` once no printed body uses it |
| `when` on string | the hash switch with `equals` tests | each `equals` compares the same subject with a constant whose `hashCode` is the case key | `when (s) { "a" -> .. }` |
| `when` on type | an `instanceof` chain, or `areEqual(x, O.INSTANCE)`, on one subject | the subject is a stable `val` and is not reassigned in the chain | `when (x) { is A -> .., O -> .. }`; the `else` is dropped only when the sealed hierarchy is closed (metadata, or a program-wide subclass set) |

---

## 7. String templates

`StringConcatGenerator.kt` (`compiler/backend/src/.../codegen/`) together
with `JvmStringConcatenationLowering`. At target 17 this emits
`makeConcatWithConstants`, with `\u0001` marking arguments and constants
inlined into the recipe.

d8 at min-api 26 desugars it. There are zero `invoke-custom` across the
Kotlin fixtures. The result has a recognisable shape:

- **every operand evaluated before** `new StringBuilder`;
- `append` per recipe chunk, with constants as separate `append(String)`
  calls;
- `Byte` and `Short` operands use `append(I)`.

R8 additionally folds the first constant into `new StringBuilder("User(name=")`
and reuses one builder register (`kotlin-classes.r8.baksmali/.../User.smali`).
d8's CF-level desugaring (`R8:.../ir/desugar/stringconcat/`) is skipped when
R8 lowers concatenation in IR instead. No API gate was found.

Pitfalls:

- A literal `$` must print as `\$` inside a template.
- User-written `StringBuilder`/`buildString` code has the same shape. Fold
  only a builder that does not escape and has no conditional appends.
- `append(I)` on a `Byte` must not gain `.toInt()`.
- The hoisting of operand evaluation matters. Left-to-right evaluation in
  the template equals the hoisted order, so the template is the faithful
  form, while a naive `a + b` Java fold that interleaves `toString` calls is
  not. `DECOMPILE.md`'s Java string-concat row applies, with Kotlin's
  template printing on top.

| pass | pattern | exactness condition | rewrite |
|---|---|---|---|
| string template | the Java string-concat row's chain (operands hoisted before `new StringBuilder` or not) | the Java row's conditions; the hoisted operands are read only by the chain, in order | `"a${x}b"`, with `$` in literal parts escaped; a simple name prints as `$x` when the next literal character cannot continue an identifier |

---

## 8. Lambdas, function references and SAM conversions

### 8.1 What kotlinc emits

`FunctionReferenceLowering`, `IndyLambdaMetafactoryLowering` and
`indy/LambdaMetafactoryArguments.kt`, all in `compiler/ir/backend.jvm/lower/`.

- **Indy lambda.** The body goes into a `private static final <outer>$lambda$<n>`
  method. Names come from `InventNamesForLocalFunctions.suggestLocalName`
  (`backend.common`); a nested lambda gets `$lambda$0$0`.
  - Captures become leading parameters named `$x`, or the lambda method is an
    instance method when it captures `this`.
  - A captured `var` is boxed in `kotlin.jvm.internal.Ref$IntRef` (or
    `ObjectRef` and the rest), read and written through `.element`.
  - Results are boxed, and `Unit` lambdas return `Unit.INSTANCE`.
- **Class lambda** (when indy is impossible, for example when capturing a
  `crossinline` parameter in an inline function). Since 2.0 it **extends
  `Object`, not `kotlin.jvm.internal.Lambda`**; `Lambda`, with its arity, is
  the superclass only under `-Xlambdas=class` or LV < 2.0
  (`kotlin-functions.baksmali/.../FunctionsKt$twice$1.smali`: `.super Ljava/lang/Object;`).
  - Captured fields are `final synthetic $f`, stored *before* the `Object`
    constructor call.
  - It has a typed `invoke` plus a bridge.
  - Inline-site copies are named `..$$inlined$..`
    (`codegen/inline/inlineCodegenUtils.kt`).
  - jadx's `ProcessAnonymous` keys on the `Lambda` superclass by name (§14),
    and so misses these.
- **References that need reflection.** These extend `FunctionReferenceImpl`,
  `AdaptedFunctionReference` or `FunInterfaceConstructorReference`.
  - The constructor arguments are
    `(arity, [bound receiver], owner Class, "name", "jvmSig", flags)`, where
    the flags hold top-level and adapted bits (`getFunctionReferenceFlags`).
  - An unbound reference is a singleton held in `INSTANCE`.
  - These strings survive renaming of the referencing code.
- **SAM conversions** (`-Xsam-conversions=indy`). Java SAMs and Kotlin
  `fun interface` both go through `LambdaMetafactory`. A function *value*
  passed as a SAM gets a delegating lambda `x$lambda$0(f) { f.invoke() }`
  (`indy/SamDelegatingLambdaBlock.kt`). When indy is impossible, a SAM class
  extends `Object`, with `equals`/`hashCode` for a `fun interface`.

### 8.2 What d8 and R8 do

- **d8 9.2.4.** It names its lambda classes `<Holder>$<N>`, not
  `-$$ExternalSyntheticLambdaN`. They are `final synthetic`, carry
  `.source "D8$$SyntheticClass"` and no `InnerClass` or `@Metadata`. In
  `--debug` they carry `@com.android.tools.r8.annotations.LambdaMethod(holder, method, proto)`.
  When this naming started is UNVERIFIED.
- **d8 accessors.** d8 publicises only impl methods whose names end in
  exactly `$lambda$<digits>` (`LambdaDescriptor.delegatesToKotlinLambdaImplMethod`).
  Others, such as `$lambda$0$0`, get a `$r8$lambda$<hash>` accessor.
- **R8.** It merges lambda classes into `$r8$classId` groups, even under
  keep-all (§16), and drops the annotation.

### 8.3 Pitfalls

- Follow `$r8$lambda$` forwarders and class-id switches (`DECOMPILE.md`'s
  lambda-group row).
- A `Ref.*Ref` becomes a captured `var` only when the box escapes into
  nothing but lambdas and its own `.element` accesses.
- Implicit `Unit` returns disappear.
- Choose between the SAM-constructor form `Runnable { }` and a bare lambda by
  the declared parameter type.
- A delegating SAM wrapper over a function value prints as that value.
  Whether the source passed the value or a lambda literal cannot be told
  apart (UNVERIFIED which).
- Prefer the reference's `name` argument over the JVM signature, which may
  be mangled or `@JvmName`'d.

| pass | pattern | exactness condition | rewrite |
|---|---|---|---|
| Kotlin lambda | the `DECOMPILE.md` lambda row's shapes (d8 classes, groups, `$r8$lambda$` forwarders), with an impl method `$lambda$N`; or a class lambda (Object or `Lambda` superclass, captures stored before `super()`, one typed `invoke` plus bridge), created at one site | the Java row's conditions; for a class lambda, `invoke`'s bridge only casts and forwards; each `Ref` box is created just before the lambda and used only through `.element` | `{ a, b -> body }` with `Ref` boxes as `var`s; an implicit `Unit` return dropped; SAM form by parameter type |
| reference | `FunctionReferenceImpl`-family class or `INSTANCE` | the constructor's constants name a method that resolves in the program or the class set | `::f`, `x::f`, `::C` |

---

## 9. Delegated properties

The lowerings, by file name: `PropertyReferenceLowering`,
`PropertyReferenceDelegationLowering`, `SingletonOrConstantDelegationLowering`,
`MakePropertyDelegateMethodsStaticLowering` (`backend.jvm/lower`) and
`DelegatedPropertyOptimizationLowering` (`backend.common`). Fixture:
`kotlin-delegation.baksmali/.../Config.smali`, `Renamed.smali`,
`DelegationKt.smali`.

**The general shape.**

- The delegate lives in `private final <prop>$delegate`, typed as the
  delegate expression.
- `static final synthetic $$delegatedProperties:[KProperty` is filled in
  `<clinit>` with
  `new MutablePropertyReference1Impl(Owner.class, "name", "getName()..", 0)`.
  2.4.21 emits no `Reflection.property1` wrapper.
- The getter calls `getValue(this, $$delegatedProperties[i])` and casts the
  result. The setter calls `setValue`.
- A map delegate calls `MapsKt.getOrImplicitDefaultNullable(map, prop.getName())`.

**The optimised forms**, which have **no KProperty**:

- `by lazy` calls `Lazy.getValue()` directly.
- A delegate that is an existing final `val` gets no `$delegate` field.
- `by this::other` becomes direct access to `other`, with the reflective
  object built in a static `getOldName$delegate(Renamed)`.

**Local delegated properties** use a local `x$delegate` and accessor local
functions. Their file-level array entry uses the signature `"<v#N>"` with
flags 1.

Pitfalls:

- Recognition cannot require the array.
- The field's type may be the erased interface (`ReadWriteProperty`), not
  the delegate's source type.
- `Delegates.observable` arrives inlined as a `$$inlined$observable$1`
  class.
- jadx has nothing for this.

| pass | pattern | exactness condition | rewrite |
|---|---|---|---|
| delegated property | a `$delegate`-typed field (or a local) with accessors forwarding to `getValue`/`setValue(this, ARRAY[i])`, or to `Lazy.getValue()`; the array entry's `PropertyReference*Impl` constants | the delegate field is written once, in the initialiser or constructor; the accessors do nothing else but the cast or unbox; the array index ties the accessor to the property name | `val x by <init expr>`; hide the field, the array entry (and the array once empty) and the `$delegate` helpers |

---

## 10. Inline functions

- **Marker locals.** `FakeLocalVariablesForBytecodeInlinerLowering`
  (`backend.jvm/lower`) adds fake locals named `$i$f$<fun>` and
  `$i$a$-<fun>-<lambdaClass>`
  (`JvmAbi.LOCAL_VARIABLE_NAME_PREFIX_INLINE_FUNCTION`/`_ARGUMENT`). The
  bytecode inliner keeps and renames them (`MethodInliner`,
  `InlineScopesGenerator` in `compiler/backend/src/.../codegen/inline/`).
- **Renamed locals.** Inlined locals get the suffix `$iv`, and receivers
  become `$this$<fun>$iv`.
- **Shape in the DEX.** Each marker is a real `const/4 vN, 0` whose live
  range is the inlined body.
- **The claim that d8 drops them is false for d8 `--debug`.** It keeps them.
  The d8 fixtures have 31 distinct `$i$f$` names, for example
  `.local v1, "$i$a$-let-BasicsKt$scopes$a$1":I` in
  `kotlin-basics.baksmali/.../BasicsKt.smali`. **R8 (and d8 `--release`)
  drop them**, together with the dead stores: there are zero in any
  `.r8.baksmali`.
- **SMAP.** A `dalvik/annotation/SourceDebugExtension` (`SMAPBuilder.kt`)
  maps line numbers past the end of the file to the inlined function's
  source. It survives in the fixtures only through `-keepattributes *`.
- **The inline function itself remains a method.** A reified one is
  `synthetic` and holds `Intrinsics.reifiedOperationMarker(kind, "T")` before
  each placeholder type operation. Its `kind` values are
  `NEW_ARRAY=0, AS=1, SAFE_AS=2, IS=3, JAVA_CLASS=4, ENUM_REIFIED=5, TYPE_OF=6, CATCH=7`
  (`codegen/inline/ReifiedTypeInliner.kt`). The marker survives R8 (3
  occurrences in the fixtures).
- **`InlineMarker.*` calls** are internal to the inliner and never reach a
  DEX.

Pitfalls:

- Never print the marker locals.
- Print the placeholder `instanceof Object`/`Object.class` in a reified body
  as `T`.
- Re-sugaring an inlined body back to `xs.map { }` is a heuristic. Non-local
  returns, `$iv` renames and R8's reordering make it unprovable without the
  markers. With markers and SMAP it is a bounded region to compare against
  the inline function's own body. Correctness first: it stays a heuristic
  name and region source unless the region provably equals an instantiation
  of the callee's body.

---

## 11. Value classes

These come from `JvmInlineClassLowering` (`backend.jvm/lower`),
`InlineClassAbi.mangledNameFor`/`hashSuffix` (`compiler/ir/backend.jvm/src/.../InlineClassAbi.kt`),
`inlineClassManglingUtils.kt` (`compiler/backend/src/.../codegen/state/`) and
`JvmAbi.IMPL_SUFFIX_FOR_INLINE_CLASS_MEMBERS = "-impl"`. Fixture:
`kotlin-special.baksmali/.../Meters.smali`.

**Class members.**

- one private final field, and a private synthetic `<init>`;
- `static constructor-impl(D)D`;
- `box-impl`/`unbox-impl`;
- `equals-impl`/`equals-impl0`, `hashCode-impl`, `toString-impl`;
- virtual `equals`/`hashCode`/`toString` that forward to the `-impl`
  statics;
- members as statics with the unboxed receiver first;
- the class annotation `@JvmInline`.

**Mangling.** A function gets `-<7 chars>` when any non-dispatch parameter is
a value class, or when it is a class member returning one. The hash input is:

- one element per non-dispatch parameter: `L<fq.dotted.name>;` for a value
  class (with `?` before `;` if nullable), `_` for anything else;
- then `:L<fq>;` for a mangled return type;
- the `Continuation` for suspend functions.

The hash is `md5`, first 5 bytes, URL-safe base64 without padding. The
lowerings agent checked it against the fixture names `distance-QCXbPjQ`,
`boxed-yOFYIDM` and `plus-JkkyS9M`; the names themselves are confirmed in
`kotlin-special.baksmali`.

**Recovery and its pitfalls.**

- Recognise the class by the triad of `box-impl`, `unbox-impl` and
  `constructor-impl`, or by their bodies.
- A `D` parameter is really a `Meters`. Without metadata, the type can be
  confirmed by recomputing the hash for a candidate signature. The hash
  survives obfuscation only as long as the name does.
- Remove the `box-impl`/`unbox-impl` calls.
- `constructor-impl` calls are construction.
- A nullable value class over a primitive stays boxed.

| pass | pattern | exactness condition | rewrite |
|---|---|---|---|
| value class | the triad; mangled callers | every parameter retyped to the value class either has its mangling hash confirmed or is typed so by metadata | `@JvmInline value class M(val v: D)`; demangled names; boxing removed; statics as members |

---

## 12. Data classes

These come from `DataClassMembersGenerator` (`compiler/ir/ir.tree/src/.../ir/util/`),
driven for K2 by `fir2ir/.../Fir2IrDataClassMembersGenerator.kt`.

- `componentN()` and `copy(..)`, with `copy$default` whose defaults are the
  fields.
- `toString` is `"User(name=" + name + ", age=" + age + ")"`, with
  `Arrays.toString` for arrays.
- `hashCode` is `h = h*31 + ..`, with `Integer.hashCode`, `Double.hashCode`
  and `x == null ? 0 : x.hashCode()`.
- `equals` is identity, then `instanceof`, then fieldwise `areEqual`, `!=`
  or `Double.compare`.
- A `data object` hashes `fqName.hashCode()` as a constant.

R8 folds the first constant into `new StringBuilder("User(name=")` and may
drop unused members (UNVERIFIED).

The `toString` strings survive member renaming and *name the properties*.
jadx's `ToStringParser` uses exactly that (§14).

Pitfall: hide the generated members only when all of them are present and
generated. That means metadata's `isData` flag, or every member matching
its shape over the same fields in the same order. A user-written `toString`
on a data class must stay.

| pass | pattern | exactness condition | rewrite |
|---|---|---|---|
| data class | the members above over the primary constructor's properties | each present member has exactly the generated shape, over the constructor's properties in order; absent members are absent only because R8 removed them (re-lowering regenerates them; for the verifier that is canonicalisation (b), §18) | `data class C(val a: A, ..)`; hide the generated members; property names from the `toString` strings below metadata, above other sources |

---

## 13. Safe calls, elvis and smart casts

kotlinc emits plain control flow here, with no runtime marker. What follows
is based on the fixtures, `kotlin-basics.baksmali/.../BasicsKt.smali`.

- **Safe-call chains.** In `firstUpper` (`s?.firstOrNull()?.uppercaseChar()`),
  both null tests jump to *one* `null` block. R8 then duplicates the tail
  return into each branch.
- **`s?.length ?: 0`** compiles to `if (s == null) 0 else s.length()`.

**Exactness.**

- `a?.f() ?: d` also yields `d` when `f()` returns `null`. So
  `if (a == null) d else a.f()` folds to `a?.f() ?: d` only when `f`'s
  printed type is non-null. A nullable result needs the second test, on the
  same join.
- Every link of a `?.` chain must share the same null target.
- A `check-cast` after an `instanceof` on the same value may print as a
  smart cast (nothing) only when Kotlin's own rules allow one: a stable
  `val`, or a local not captured in a modifying lambda and not reassigned in
  between. Otherwise it prints `as T`.
- None of these has jadx or Vineflower prior art worth citing. Vineflower's
  output keeps the explicit tests.

| pass | pattern | exactness condition | rewrite |
|---|---|---|---|
| safe call | `if (a == null) r = null else r = a.f(..)`, chained links sharing one null target | the receiver is evaluated once; each link's null branch yields `null`, or flows to the same elvis join | `a?.f()?.g()` |
| elvis | a join of `x` (non-null branch) and `d` (null branch) after a null test of `x` | `x` is the tested value; when `x` is a safe-call result, every null exit of the chain reaches `d`, and the chain's last call is non-null typed or tested too | `x ?: d` (`d` may be `return`, `throw`, `continue`) |
| smart cast | `check-cast T` of `v` dominated by `v instanceof T` | `v` is stable in Kotlin's sense between the test and the cast | omit the cast; otherwise `v as T` |

---

## 14. jadx's other Kotlin features

These are the features, as found in the fork's tree. Upstream has the same,
apart from §1.

**Var names from intrinsics: `ProcessKotlinInternals`** (core,
`jadx/core/dex/visitors/kotlin/ProcessKotlinInternals.java`).

- It finds `kotlin.jvm.internal.Intrinsics` by name, or else by shape
  (`isKotlinIntrinsicsClass`): a class whose name still starts with
  `kotlin.jvm.internal.`, has at least 5 methods, and has more than 2 static
  `(Object, String)V` methods. So after R8 *repackages* the stdlib it does not
  fire.
- Every static `(Object, String)V` or `(Object, String, String)V` method of
  that class is a name source. For a call whose first argument is a register,
  the constant string (the last one for the three-argument form) becomes the
  variable's name, with `$this$` or `$` stripped (`trimName`).
- A string read through a constant `SGET` is turned back into a literal.
- Option `UseKotlinMethodsForVarNames`: `DISABLE`, `APPLY` (default) or
  `APPLY_AND_HIDE`. The last marks the call `DONT_GENERATE` and so drops a
  null check from the output (`JadxArgs.java:179-183`).
- The pass applies to `checkNotNullParameter`,
  `checkNotNullExpressionValue`, `checkParameterIsNotNull` and the other
  methods of that shape. It does not tell them apart.

**The `jadx-kotlin-metadata` plugin**
(`jadx-plugins/jadx-kotlin-metadata/src/main/kotlin/jadx/plugins/kotlin/metadata/`,
using `kotlin.metadata.jvm`). Its options, in `KotlinMetadataOptions.kt`, are
all on by default:

- `class-alias`: a prepare pass before `RenameVisitor`. It renames the class
  and package to `Metadata.d2[0]`. It applies only when the name is a valid
  identifier without `$`, the package depth is the same, the package is not
  `java.*`, and no class has that name (`KotlinMetadataUtils.getClassAlias`).
- `method-args`: value-parameter names from each `KmFunction`, matched by JVM
  signature, when the counts agree (`mapMethodArgs`).
- `fields`: property names, matched by `fieldSignature` (`mapFields`).
- `companion`: the companion field becomes `INSTANCE` and the class
  `Companion`. Both are hidden when the class has only constructors and no
  fields, and the field is used only in `<clinit>` (`mapCompanion`).
- `data-class`: sets or clears a `DATA` access flag from `KmClass.isData`
  (`fixDataClass`).
- `to-string`: no metadata needed (`ToStringParser.kt`). It walks the simple
  path of `toString()` from `new StringBuilder`. The first constant
  `"Name(field="` gives the class name and the first field. Each later
  `", field="` names the field whose `IGET` (or a one-argument static wrapper
  of one, for `Arrays.toString`) is appended next. This reads kotlinc's data
  class `toString` shape (§12), and works on renamed classes because the
  strings survive.
- `getters`: no metadata needed (`KotlinUtils.findGetters`). A method with no
  arguments, returning the field's type, of 3 instructions, reading the field,
  becomes `get<Field>`.
- `KotlinUtils.parseDefaultMethods` (marked "untested & overly complicated",
  and not wired) would name `$default` stubs after the method they call.

**The `jadx-kotlin-source-debug-extension` plugin**
(`jadx-plugins/jadx-kotlin-source-debug-extension/.../KotlinSmapUtils.kt`).
It renames a class after the first file mapping of its SMAP
(`SourceDebugExtension`). Off by default.

**Kotlin lambdas inlined as anonymous classes** (`ProcessAnonymous.java:364`,
option `allowInlineKotlinLambda`, default true). A class whose superclass is
`kotlin.jvm.internal.Lambda`, by name, is inlined as the interface type. The
source comment notes that the `arity` property is lost.

**Enums**
(`EnumVisitor.java:155`, `:319`). It handles the Kotlin 1.9+ `$ENTRIES`
pattern and renames the synthetic `$values` to `values` for the entries
initialiser. `FixSwitchOverEnum` folds `switch (map[e.ordinal()])` through
any *synthetic* static array field. It matches by flag and `ordinal()I`, not
by `$SwitchMap$` or `$WhenMappings` names, so it covers kotlinc's
`$WhenMappings` as well (§6). The holder class is hidden when every synthetic
static final field is consumed.

What jadx does not have: Kotlin output; property folding; `$default`
folding; `when`; elvis or safe calls; string-template recovery beyond Java
concatenation; value-class demangling; any Compose handling.

## 15. Compose compiler-plugin output

The Compose compiler now lives in JetBrains/kotlin, in
`plugins/compose/compiler-hosted/src/main/java/androidx/compose/compiler/plugins/kotlin/`
(abbreviated `compose/` below). The lowerings are in `lower/`:

- `ComposerParamTransformer.kt`
- `ComposableFunctionBodyTransformer.kt`
- `ComposerLambdaMemoization.kt`
- `ComposableDefaultParamLowering.kt`
- `DurableFunctionKeyTransformer.kt`
- `DurableKeyTransformer.kt`
- `ClassStabilityTransformer.kt`
- `AbstractComposeLowering.kt`

The runtime is in androidx, under `compose/runtime/runtime/src/`.

### 15.1 What the plugin emits

**Synthetic parameters**
(`ComposerParamTransformer.mutateWithComposerParam`; names in
`compose/ComposeNames.kt`). They are appended after the real parameters in
this order:

1. `$composer: Composer?`
2. `$changed`, `$changed1`, ...: `ceil((realParams + thisParams) / 10)` of
   them, at least one. Dispatch, extension and context receivers each take a
   slot.
3. Only when the function has defaults: `$default`, `$default1`, ...:
   `ceil(n / 31)` of them.

Open or virtual composables with defaults get no `$default`. Their defaults
move into a static `<name>$composable$default` in a nested `ComposeDefaultImpls`
class (`ComposableDefaultParamLowering.kt`).

**`$changed` encoding** (`ComposableFunctionBodyTransformer.kt`, top of the
file):

- `BITS_PER_SLOT = 3`, `SLOTS_PER_INT = 10`.
- Bit 0 is the force bit. Parameter *i* occupies bits `3i+1..3i+3`.
- `ParamState` values: `Uncertain=000`, `Same=001`, `Different=010`,
  `Static=011`, `Unknown=100`. The third bit is stability
  (`StabilityBits`, `ClassStabilityTransformer.kt`).
- The runtime mirrors this in
  `androidx/compose/runtime/internal/ComposableLambda.kt`.
- In `$default`, bit *i* = 1 means "argument not provided, use the default".

**Restartable body** (`ComposableFunctionBodyTransformer.kt`, around lines
1130-1200):

```
$composer = $composer.startRestartGroup(KEY)
[ComposerKt.sourceInformation($composer, "C(Name)...")]
$dirty = $changed; if (($changed & 0b110) == 0) $dirty |= $composer.changed(x) ? 0b100 : 0b010
[startDefaults() .. endDefaults(), guarded by ($changed & 1) == 0 || getDefaultsInvalid()]
if ($composer.shouldExecute(hasDifferences, $dirty & 1)) {
    if (isTraceInProgress()) traceEventStart(KEY, $dirty, $dirty1 | -1, "pkg.Fn (File.kt:LINE)")
    body
    if (isTraceInProgress()) traceEventEnd()
} else $composer.skipToGroupEnd()
$composer.endRestartGroup()?.updateScope { c, _ -> Fn(args, c, updateChangedFlags($changed | 1), $default) }
```

- **The skip test.** Older binaries use
  `($dirty & M) != V || !$composer.getSkipping()` (the class doc, lines
  294-302). On master, `FeatureFlag` (`compose/ComposePlugin.kt`) holds only
  `OptimizeNonSkippingGroups` and `PausableComposition`, both on by default,
  so the test is `shouldExecute`.
- **Strong skipping** is unconditional on master: the `StrongSkipping` flag is
  gone from the enum. Under it, unstable parameters are compared with
  `changedInstance` instead of making the function non-skippable
  (`AbstractComposeLowering.kt`, about lines 1344-1362).

**Group keys** are not a hash of the source location.

- The function key is `"fun-" + signatureString()` hashed
  (`DurableFunctionKeyTransformer`, `DurableKeyTransformer.kt`). Its fallback
  is the IR mangle's hash (`AbstractComposeLowering.sourceKey`). It is used
  by:
  - `startRestartGroup`;
  - `traceEventStart`;
  - `startReplaceGroup` for bodies that cannot restart;
  - `@FunctionKeyMeta(key, startOffset, endOffset)`.
- Inner groups hash the offsets relative to the function's start.
- Keys are computed from the *original* names, so R8 does not change them.
  A guessed original signature can be checked by hashing it (an idea, not
  tried).

**Other groups.**

- The compiler emits `startReplaceGroup`/`endReplaceGroup`. Older binaries use
  `startReplaceableGroup`/`endReplaceableGroup`, and the runtime declares both
  (androidx `Composer.kt`, lines 267 and 293).
- `startMovableGroup(key, dataKey)` serves `key()` and pivotal calls.
- With `OptimizeNonSkippingGroups`, `remember` carries only
  `sourceInformationMarkerStart/End`.

**`remember`.** `visitRememberCall` emits `Composer.cache(invalid, block)`,
which is inline (androidx `Composer.kt`, line 1045). It reads:

```
v = rememberedValue()
if (invalid || v === Composer.Empty) { v = block(); updateRememberedValue(v) }
```

`invalid` is an OR of `changed(k)`/`changedInstance(k)`, or of bit tests on
`$dirty` when intrinsic remember applies (`irIntrinsicRememberInvalid`). Key
expressions are hoisted into `remember$arg$N` temporaries.

**Composable lambdas** (`ComposerLambdaMemoization.kt`):

- `rememberComposableLambda(key, tracked, block)`, or the older
  `composableLambda($composer, key, tracked, block)`;
- `composableLambdaInstance(key, tracked, block)` for singletons;
- `...N` variants above 22 parameters.

Lambdas that capture nothing move into an internal
`object ComposableSingletons$<FileKt>`, with static fields named
`lambda$<sourceKey>`. The older `lambda-N` name remains only as an alias in
public inline scopes (about line 892). Older compilers used `lambda-N`
throughout.

### 15.2 What R8 does to it

androidx `compose/runtime/runtime/src/androidMain/keepRules/rules.keep`:

- `-assumenosideeffects` on `sourceInformation*`. Release builds therefore
  lose those strings whatever the compiler emitted.
- `-assumenosideeffects` on the `<clinit>`s of `Composer` and `ComposerImpl`,
  to help R8 merge and devirtualise `Composer` into `ComposerImpl`.

No rule covers `isTraceInProgress`/`traceEventStart`/`traceEventEnd`. Their
`"fq.Name (File.kt:LINE)"` strings should survive shrinking and obfuscation,
which makes them the strongest name source for composables. The runtime
check `isTraceInProgress()` normally returns false, but the string is still
in the DEX (UNVERIFIED on a real build; the corpus has no Compose set).

### 15.3 Recognising it after renaming

None of the signals below needs a Composer name.

- **Parameter tail.** Every composable ends its parameters with `[X, int+,
  int*]` for one type X shared across hundreds of methods.
- **The restart pair.** The body starts with `$composer = X.m(intConst)`,
  returning X, and ends with a call on X that returns a nullable object.
  That object is null-checked, then given a `Function2` (`updateScope`).
- **The restart lambda.** A class implementing `Function2` whose `invoke`
  calls the enclosing static method back. It passes:
  - the captured arguments;
  - `(X) arg0`;
  - `f(captured | 1)`, where `f` is a static `int (int)` built from
    `0x24924924`/`0x49249249`-style masks (`updateChangedFlags`,
    `RecomposeScopeImpl.kt`).
- **The skip test.** Its else branch is a single call on X with no
  arguments.
- **The trace triple.** `if (Y.a()) Y.b(KEY, $dirty, -1 | $dirty1, "..(..kt:N)")`
  with the same KEY as the restart group.
- **The remember triple.** A call on X returning Object, an identity
  comparison with a static `Empty` sentinel, then a call on X with one
  argument.

### 15.4 Pitfalls when removing it

- **Default arguments.** The default expressions live inside the defaults
  group, under `($changed & 1) == 0 || defaultsInvalid`. They must become
  Kotlin parameter defaults, in evaluation order and in composable context:
  they may call `remember` or composables. Keeping the assignments and
  dropping the `if` changes semantics.
- **`$dirty` and `changed(x)`.** `changed(x)` records `x` in the slot table,
  and `$dirty` bits flow into the `$changed` argument of child calls, as in
  `(0b110 & $dirty)`. Removing the skip logic is safe only when every use of
  `$dirty` is part of a recognised pattern.
- **`remember(keys) { calc }`.** The keys must be rebuilt from the operands of
  `invalid`. Wrong keys change when `calc` reruns.
- **Composable lambdas.** They have to be unwrapped from
  `ComposableLambdaImpl` and the singleton getters. `key` and `tracked` have
  no source meaning.
- **Early returns.** An early return inside a group goes through
  `endToMarker`/`currentMarker`, and these must be modelled, not deleted as
  dead code.
- **Exactness.** Compose removal cannot be exact against re-lowering, which
  would have to recompute keys and stability inference. For `dexrs-verify` it
  is canonicalisation of type (b), §18, or the methods stay at a lower tier.

### 15.5 Prior art

jadx has nothing for Compose. No decompiler found by this survey removes
Compose boilerplate (§17).

---

## 16. R8 inversions

R8 source is at r8.googlesource.com/r8, branch `main` as of 2026-11-18,
cited as `R8:`. This is not the 9.5.28 tag the fixtures were built with.
`CoroutineStateMachineMergeCandidates.java` is new: its header reads
"Copyright (c) 2026, the R8 project authors". So check which R8 releases
ship it before relying on it for older APKs. The
Kotlin-specific code is in `R8:src/main/java/com/android/tools/r8/kotlin/`.

**Metadata.**

- `KotlinMetadataEnqueuerExtension` clears the Kotlin info of every live
  class whose metadata may be removed.
- `KotlinMetadataRewriter.runForR8` removes `@Metadata` from every class that
  is not pinned. For the rest it re-serialises through the renaming lens.
- `-keepkotlinmetadata` keeps it globally
  (`R8:.../shaking/ProguardConfigurationParser.java`).

In a typical release build only kept classes have metadata, and it names the
obfuscated members. Every metadata-based pass needs a fallback by shape.

**Null-check intrinsics.**

- `R8:.../kotlin/Kotlin.java` (`Intrinsics.isNullCheck`) lists the
  intrinsics R8 treats as null checks: `checkNotNull`,
  `checkNotNullParameter`, `checkNotNullExpressionValue`,
  `checkParameterIsNotNull`, `checkExpressionValueIsNotNull`,
  `checkReturnedValueIsNotNull*` and `checkFieldIsNotNull*`.
- `R8:.../ir/optimize/CheckNotNullConverter.java` rewrites them under
  `-processkotlinnullchecks`. That option's DEFAULT includes "remove message"
  (`ProguardConfiguration.ProcessKotlinNullChecks`).
- The result is a bare `invoke-virtual {p}, Object.getClass()` whose result
  is unused (`BasicBlockInstructionListIterator.replaceCurrentInstructionWithNullCheck`),
  or nothing at all when the value is known not to be null. It is never
  `Objects.requireNonNull`.
- In the fixtures, d8 has 140 `checkNotNullParameter`, 17
  `checkNotNullExpressionValue` and 2 `checkNotNull` across the Kotlin sets,
  and R8 has none of them. The getClass form, for example, is
  `fixtures/ref/kotlin-lambdas.r8.baksmali/fx/kotlin/lambdas/LambdasKt.smali:350`.
- The parameter-name strings, which jadx's `ProcessKotlinInternals` reads,
  are gone.
- `Intrinsics.areEqual`, `reifiedOperationMarker` and
  `throwUninitializedPropertyAccessException` survive.

**Outlining.**

- The classic outliner is `R8:.../ir/optimize/outliner/Outliner.java`, with
  minimum size 3 and threshold 20.
- Outline classes are named `Ctx$$ExternalSyntheticOutline<N>`, with methods
  `m<N>` (`R8:.../synthesis/SyntheticNaming.java`). Old R8 used
  `com.android.tools.r8.GeneratedOutlineSupport.outline<N>`.
- The bottom-up outliner (`R8:.../ir/optimize/outliner/bottomup/`) is on by
  default for DEX release builds. It outlines throw blocks. Kotlin's
  `IllegalStateException("call to 'resume' ...")` default branch is a natural
  candidate (an inference), and that weakens it as a §1.7 anchor.
- No outliner is specific to the Kotlin intrinsics.
- The fixtures show no outlines: the sets are below the threshold.

**Horizontal class merging** (`R8:.../horizontalclassmerging/`). Merged
classes get:

- a `$r8$classId` field (`ClassMerger.CLASS_ID_FIELD_PREFIX`);
- constructors renamed `$r8$init$synthetic`;
- a `<clinit>` renamed `$r8$clinit$synthetic`;
- a `$r8$classId` switch in the merged virtuals.

Two facts matter for this note:

- **Lambdas.** kotlinc 2.x compiles lambdas with invokedynamic (§8). The
  classes d8 and R8 synthesise for them appear after the keep rules are
  matched, so even `-keep class ** {*;}` does not pin them. The `.r8`
  fixtures already hold 9 merged lambda classes, for example
  `fixtures/ref/kotlin-functions.r8.baksmali/fx/kotlin/functions/FunctionsKt$0.smali`:
  - `$r8$classId:B`;
  - `invoke` switches on the class id, and each case calls
    `$r8$lambda$<hash>`.

  `DECOMPILE.md` §8's lambda-group row already covers this shape. The d8
  variant of the same class carries
  `@com.android.tools.r8.annotations.LambdaMethod(holder, method = "useAll$lambda$2", proto)`,
  which R8 drops.
- **Coroutine state machines.**
  `R8:.../horizontalclassmerging/CoroutineStateMachineMergeCandidates.java`
  and `policies/CoroutineStateMachinePolicy.java` merge continuation and
  suspend-lambda classes that are leaves and not abstract, grouped by the
  multiset of their final fields. The policy is skipped when the merger is
  restricted to synthetics (`shouldSkipPolicy`). Both were read for this
  note. So on R8 output a continuation class can serve several functions, and
  its `invokeSuspend` becomes a `$r8$classId` switch over the moved bodies.
  This breaks two assumptions: "C is used only by this method" in §2.6, and
  jadx's naming of "the" continuation after its function (§1.1). The rows in
  §2.6 therefore need two changes:
  - the continuation may be a merged class, and is then hidden only when
    every function that uses it is inverted;
  - each function's case of `invokeSuspend` is matched by its class-id
    constant.

  The fixtures cannot show this, because keep-all pins the classes.

  The older `R8:.../ir/optimize/lambda/` lambda merger
  (`-$$LambdaGroup$<hash>` classes, R8 2.x) is gone in 3.x.

**Enum unboxing** (`R8:.../ir/optimize/enums/`). The encoding:

- An enum value becomes `ordinal + 1`, and 0 is `null` (`EnumUnboxer.ordinalToUnboxedInt`).
- `$EnumUnboxingSharedUtility` holds `checkNotZero`, `objects$equals` and
  `boxedOrdinalOrNull`.
- `<Enum>$EnumUnboxingLocalUtility` holds field getters, `valueOf`,
  `toString` and `stringValueOf`.
- Enum methods become static `_<name>`, and dispatch methods
  `_dispatch_<name>`.
- Kotlin 2.0's `values()` (`Object[].clone`) is explicitly accepted
  (`EnumUnboxer.java`, about lines 1465 and 1714).

The inversion types an `int` in `0..n` as the enum, `== 0` as a null test,
and a switch on `ordinal + 1` as a `when`. The fixtures cannot show this
either (keep-all pins enums).

Draft rows. The R8 inversions are mostly the Java rows of `DECOMPILE.md` §8
plus these:

| pass | pattern | exactness condition | rewrite |
|---|---|---|---|
| R8 null check | an unused `getClass()` on a parameter at entry | as the intrinsics row (§3) | delete it in Kotlin output; the parameter is printed non-null only on other evidence |
| outline | a call to a static method of an `$$ExternalSyntheticOutline` (or `GeneratedOutlineSupport`) class | the callee's body is straight-line and reads only its parameters | inline its body at the call |
| merged continuation | a `$r8$classId` continuation class (§16) | each function's case is selected by a constant class id passed at its single `new` | treat each case as its own continuation for §2.6 |
| enum unboxing | `int` values flowing into `$EnumUnboxingLocalUtility` methods or `ordinal + 1` switches | every value of the variable is a constant in `0..n` or comes from such a flow | retype as the enum; `0` as `null`; utility calls as member calls |

---

## 17. Other decompilers' Kotlin output

- **Vineflower** (github.com/Vineflower/vineflower,
  `plugins/kotlin/src/main/java/org/vineflower/kotlin/`).
  - **What exists.** A real Kotlin printer (`KotlinWriter`), switched on by
    `kt-enable`. It applies only when `kotlin/Metadata` is present
    (`KotlinChooser`), so R8 output without metadata falls back to Java. Its
    passes include `ResugarKotlinMethodsPass` (removes the `Intrinsics`
    checks), `KMergePass` and `CollapseStringConcatPass`, plus Kotlin
    statement and expression nodes. It reads metadata through its own
    protobuf.
  - **Good.** It prints declarations from metadata, `when`, string templates
    and null-check removal.
  - **Bad.** Its test output (`plugins/kotlin/testData/results/pkg/*.dec`)
    still holds Java-isms. `TestAnonymousEverything.dec` prints
    `final class NamelessClass_2 extends Lambda` next to raw `@Metadata`.
    Suspend support is the `suspend` modifier and nothing more:
    - `KFunction.java:115` reads `//TODO suspend function support at large`;
    - `KotlinWriter.java:531` reads "Is this a suspend lambda?";
    - `testData/results/pkg/TestSuspendLambdaKt.dec` shows the raw
      `switch (this.label)` machine.
  - **The handoff's citation does not hold.** There is no
    `org.jetbrains.java.decompiler.modules.suspend.SuspendEx`, or anything
    under `modules/suspend`, in the tree (2113 paths) or in code search. The
    PR text should drop that citation.
- **IntelliJ.**
  - "Decompile to Java"
    (`intellij-community: plugins/kotlin/jvm-decompiler/.../KotlinBytecodeDecompiler.kt`)
    runs Fernflower over the class and its `Name$*` siblings. The output is
    Java, with `<undefinedtype>` for continuations; jadx #2219 quotes it.
  - Opening a Kotlin `.class` renders declarations from metadata with
    `/* compiled code */` bodies
    (`kotlin: analysis/decompiled/decompiler/src/.../psi/text/decompiledTextBuilder.kt`).
    No JetBrains tool prints Kotlin bodies.
  - The stub renderer is a good reference for printing declarations from
    metadata: modifiers, companions, enum entries, `/* platform type */`.
- **JEB.** The vendor changelog through 5.48 (2026-10-07,
  pnfsoftware.com/jeb/changelog) does not mention Kotlin. It does claim
  recovery of desugared lambdas and method handles. Any Kotlin or coroutine
  ability of JEB is UNVERIFIED.
- **CFR** prints no Kotlin. Its `op3rewriters/KotlinSwitchHandler.java`
  recognises kotlinc's string-`when` hash switch. **Procyon** has no Kotlin
  support. **Bytecode Viewer** only wraps other decompilers.
- **Recaf** delegates decompiling to Vineflower, CFR or Procyon. It keeps its
  own metadata model and restores names from metadata
  (`KotlinNameRestorationTransformer`), which is prior art for the name
  sources of §18. It prints no Kotlin.
- **jadx upstream.**
  - #2219 (open): a `suspend fun` with `delay()` fails with "Code decompiled
    incorrectly"; the only replies are +1s.
  - #2536 (open): asks for Kotlin output modelled on Vineflower. skylot
    replied: "basic Kotlin output support is doable, but don't expect more
    than that".

**Summary.**

- No surveyed tool prints suspend functions as linear Kotlin. The user's
  jadx work is the only coroutine inversion found. It is aimed at Java.
- Vineflower is the only working Kotlin printer, and it depends on metadata.
- Nothing handles Compose.

## 18. The verifier and open design points

`dexrs-verify` re-lowers the printed unit and requires it to be isomorphic,
modulo names, to `ir_of` after a shared canonicalisation (`docs/ARCHITECTURE.md`
§4.10). Every Kotlin pass in this note removes code that kotlinc generates,
so every pass needs one of two things on the verifier side:

- **(a) Re-lowering.** The verifier emits kotlinc's shape again from the
  Kotlin construct. This is cheap and exact when the shape is a function of
  the source alone, such as:
  - `checkNotNullParameter(p, "name")` at entry, for each non-null
    parameter of a public function;
  - accessor calls for property reads;
  - the `$default` call with its mask;
  - the `$WhenMappings` lookup;
  - `StringBuilder` chains.
- **(b) Canonicalisation on the original side.** Applied when the shape also
  depends on things the AST does not carry: register allocation, LVT slots,
  or R8's choices.

Coroutines are the hard case. Re-lowering the CPS form exactly would mean
reproducing kotlinc's liveness, its spill-slot order (`L$k` indices follow
JVM local slots, which a DEX does not have), the `nullOutSpilledVariable`
placement, the `throwOnFailure` hoisting rule and R8's switch-to-if-chain
choice. That is not feasible.

The proposal is to canonicalise the original instead. Its steps are the
deletions of §2.4: the dispatch edges, the exit checks, the unreachable
blocks, the spill and label stores, and the result check. Each suspend call is
then compared as a direct call whose continuation argument is a placeholder.

This alone would be circular: the canonicaliser would share the recogniser,
so the verifier would check only the rest of the body. The inversion's own
soundness can be checked independently with two facts that need no Kotlin
knowledge:

1. Every deleted block is unreachable once the dispatch's non-zero edges and
   the exit edges are removed. This is a CFG fact.
2. Every deleted store writes a field whose program-wide readers all lie in
   deleted blocks, or in the continuation class's `invokeSuspend`, which is
   hidden with it.

The verifier should check both and reject the method otherwise. Canonical
forms that both sides need:

- a dispatch as a switch with keys 0..N, or as an equivalent if-chain;
- register-copy shuffles on join edges (d8 inserts them at every `Lcont`,
  §2.1);
- `nullOutSpilledVariable(x)` written as a `null` store;
- a hoisted `throwOnFailure` treated the same as a per-state one;
- a d8- or R8-split try range treated the same as a merged one.

This is the main open design point for Phase 4.

Other open points:

- **A third corpus variant.** The acceptance criterion ("debug and R8
  release") currently means "R8 without obfuscation, stdlib not in the
  program" (header of this note). Recognisers written against that will
  depend on names that real APKs rename, the same failure mode as §1.7. A
  variant that adds kotlin-stdlib as program input with obfuscation on, and
  keeps the source maps for checking, would expose the renamed runtime,
  inlined `getCOROUTINE_SUSPENDED`/`throwOnFailure`/`Intrinsics`, class
  merging and enum unboxing.
- **Java target vs Kotlin target.** For Java, a removed exit check needs a
  marker (jadx's `await`) or must stay. For Kotlin, the check vanishes into a
  plain call. The pass therefore runs per target, or the Java printer renders
  the marked call.
- **Name sources.** Each needs a trust order, in the spirit of `docs/DEOBF.md`:
  - `@DebugMetadata`'s `c`/`m`/`n`/`s`;
  - Kotlin metadata (function, parameter and property names);
  - the intrinsics' parameter-name strings;
  - data-class `toString` strings;
  - SMAP;
  - `$i$f$`/`$i$a$` markers (§10).

  Each survives a different set of R8 settings.
