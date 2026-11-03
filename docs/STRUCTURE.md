# Structuring and the AST

`dexrs-structure` turns a typed SSA method into a tree of statements and
expressions; `dexrs-ast` holds that tree and prints it as Java or Kotlin.
This is the contract for both. Read `docs/IR.md` and `docs/TYPES.md` first.

## 1. Principles

- **Pattern independent.** No "if the blocks look like this, emit that".
  Structuring is driven by the dominator tree, the loop forest and the
  conditions under which each block executes. Any reducible or irreducible
  graph structures; the result may contain labeled breaks and continues and,
  as a last resort, a `goto`-free state machine, but it is never wrong.
- **Expression oriented.** A phi at a join point whose arguments are the
  results of the two arms becomes a conditional expression (`?:` in Java,
  `if`/`when` expressions in Kotlin). Switches with phi results become
  `when` expressions. Try blocks with a phi result become `try` expressions
  in Kotlin.
- **Effect order is explicit.** Single-use values are inlined into their use
  only when no instruction with an effect (call, store, monitor, throw, or a
  division that can trap) lies between the definition and the use on the
  block's instruction list. Otherwise they become local variables. This is
  the rule, there is no heuristic.
- **Exceptions first.** Try regions are placed before loops and
  conditionals, from the original try ranges, so that `catch` clause order
  and nesting match the bytecode.

## 2. Algorithm

1. **Regions from exceptions.** Group blocks by the innermost try range that
   covers them (ranges nest or are disjoint after the lifter's splitting).
   Each try range becomes a region with its handler blocks as children.
   `finally` is recognised as a handler for catch-all whose body is
   duplicated on every exit of the try (the duplicates are matched by
   provenance and the structure of their instruction sequence), and the
   duplicates are removed from the normal exits.
2. **Loops.** From the loop forest (back edges on the dominator tree). Each
   loop is a region with a header; exits are refined: a single exit that
   post-dominates the body becomes the loop condition (`while`), a condition
   at the end becomes `do-while`, multiple exits become `break`s with labels
   only when nesting requires them. Loop-carried phis become variables
   assigned before the loop and at the latch.
3. **Acyclic regions.** For every remaining region, compute for each block
   the reaching condition (the boolean expression of branch outcomes under
   which it executes, over the region's entry). Blocks with the same
   condition are sequenced; blocks whose conditions are complementary form
   `if`/`else`; nested conditions nest. Conditions are simplified
   structurally (shared prefixes factor out, `a && b` / `a || b` recovered
   from short-circuit diamonds). Blocks reachable under several conditions
   are duplicated when small (R8 merges shared tails; tail duplication puts
   them back) and otherwise emitted once after the conditional with the
   remaining control expressed as early `return`/`continue`/`break`.
4. **Switches.** `Switch` terminators become `switch`/`when` with case
   grouping for shared targets and fallthrough detection. String switches
   (hash-then-equals chains) and enum switches (ordinal through a synthetic
   switch-map array) are recovered here as `when` over the original values.
5. **Expressions.** With the region tree fixed, SSA values are turned into
   expressions: constants, operators with precedence recorded in the AST,
   casts, calls, field and array accesses, `new`, `instanceof`. Values used
   more than once, or whose inlining would reorder an effect, become local
   variables declared at the lowest common ancestor of their uses that is
   dominated by the definition, named from debug info when present.
6. **Variables.** Phis that did not become expressions become variables with
   assignments on the incoming edges, placed at the end of the predecessor's
   statement list (or in a synthesised block for critical edges).

Every step is pure over the IR and produces or refines the same `Region`
tree; the tree is printable at every step for debugging.

## 3. The AST

Language neutral, printed by two printers. A statement list is a `Body` and a catch clause a
`CatchClause`, so that no AST type shares a name with an IR type (`Block`,
`Catch`).

```
Class   { ty, access, superclass, interfaces, type_params, fields, methods, inner, annotations, kotlin: Option<KotlinClassInfo> }
Method  { id, access, type_params, params: [Param { name, ty, annotations }], ret, throws, body: Option<Body>, kotlin: Option<KotlinFunInfo> }
Stmt    ::= Expr(Expr) | Local { name, ty, init } | If { cond, then, else_ } | While { cond, body, label } | DoWhile
          | For { init, cond, update, body } | ForEach { var, iter, body } | Switch { subject, cases: [Case { labels, body, falls_through }] }
          | Try { body, catches: [CatchClause { types, name, body }], finally }  | Synchronized { lock, body }
          | Return(Option<Expr>) | Throw(Expr) | Break(label) | Continue(label) | Block([Stmt]) | Labeled { label, stmt }
          | Comment(String)  // only for markers the printers must show (fallback tiers, holes)
Expr    ::= Lit(Literal) | Var(Name) | This | Field { obj, field } | StaticField(field) | ArrayIndex { arr, idx } | ArrayLength(arr)
          | Call { recv: Option<Expr>, method, args, kind } | New { ty, args } | NewArray { ty, dims, init } | ArrayLit
          | Unary { op, e } | Binary { op, l, r } | Assign { target, op: Option<BinOp>, value } | Cond { c, t, e }
          | Cast { ty, e } | InstanceOf { e, ty } | Lambda { params, body } | MethodRef | ClassLit(ty)
          | Kotlin-only: SafeCall, Elvis, NotNull(!!), StringTemplate, When { subject, branches }, IfExpr, TryExpr, Range, In, Is
```

Every node carries `Provenance` (the code unit of the instruction it came
from, or none for synthesised nodes) so a source map from printed text to
bytecode and back is produced by the printer without a separate pass.

Names, imports, precedence, parenthesisation, keyword escaping and
formatting belong to the printers. The structurer never produces text.

## 4. Fallback tiers

Per method, in order, each taken when the previous one fails or is rejected
by the verifier:

1. expression tier: the full structuring above;
2. statement tier: every SSA value becomes a local, no expression inlining,
   control flow as in tier 1;
3. listing tier: the IR printed as a comment, with the method signature;
4. bytecode tier: the disassembly as a comment.

The tier is recorded per method and reported by the driver. Tiers 2 to 4 are
visible in the output as a marker comment, never silent.

## 5. Tests

- Unit tests over hand-built IR for each structuring rule, including
  irreducible graphs, shared tails, nested finally, loops with multiple
  exits and switch fallthrough.
- Golden tests on fixture methods (`fixtures/ast/...`), regenerated with
  `UPDATE_GOLDEN=1`.
- Recompilation: the Java fixtures decompile to Java that `javac` accepts
  (Phase 3 acceptance in `docs/ROADMAP.md`), and the Kotlin fixtures to
  Kotlin that `kotlinc` accepts (Phase 4).
