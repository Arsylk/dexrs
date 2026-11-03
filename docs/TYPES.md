# Type inference

`dexrs-types` assigns a type to every IR value. It is the pass every other
attempt at a fast decompiler skipped or faked, and it is where the output
stops being pseudocode. This document is its contract. Read `docs/IR.md`
first.

## 1. What Dalvik leaves undetermined

Registers are untyped. The bytecode proves only what `TypeHint` records: a
`const` is 32 bits of something, an `add-int` operates on ints, an invoke
result has the proto's declared type, a `new-instance` has an exact class.
Everything else is inference:

- `Int32` values may be `int`, `float`, `boolean`, `byte`, `char`, `short`,
  or `null`. The distinction between `boolean`/`byte`/`char`/`short` and
  `int` comes only from uses (a field put, an invoke argument, an array
  access with a typed width, a return) and from declared debug info.
- `Wide` values are `long` or `double`.
- `Ref` values have an unknown class until a use or a definition pins it.
- Generic arguments and nullability exist nowhere in the bytecode; they come
  from `Signature` annotations, from Kotlin `Metadata`, and from flow.

## 2. The lattice

```
Type ::= Prim(Z B C S I J F D)               // exact primitive
       | Class(TypeId, args: [TypeArg])      // reference type with generic arguments
       | Array(elem: Type)
       | Null                                // the null literal
       | TypeVar(id)                         // a method or class type parameter
       | Hole { candidates: Candidates }     // unresolved; printed as a marked best guess
       | Bottom                              // conflicting constraints (an error of the input or of a pass)
Nullability ::= NotNull | Nullable | Unknown // tracked per value for Kotlin output
```

`Candidates` is a small bit set for primitives (`int|float|boolean|...`) or
`AnyRef`. The join of two class types asks `dexrs-model` for the least upper
bound; when either side is external and no library is loaded the join is
`java.lang.Object` and the value is marked `widened`.

## 3. Constraints

Every value has a type variable. Instructions emit constraints in one pass:

| source | constraint |
|---|---|
| `Const I32` | `IntLike(v)` (int, float, boolean, byte, char, short, or null) |
| `Const I64` | `WideLike(v)` |
| `Binary` with `NumKind` | `Eq(dst, lhs, rhs, Prim(kind))` |
| `Unary` conversion | source and destination exact primitives |
| `Compare` | operands exact, result `int` |
| `If` with `rhs: None` on a `Ref`/unknown | `IsRefOrInt(lhs)`; on `Int32` with a null use elsewhere, `Null` |
| `ArrayGet/Put` with `ElemKind` | array is `Array(elem)` with `elem` from the kind; value `Eq(elem)` |
| field get/put, invoke args, return | `SubtypeOf(value, declared)` for references, `Eq` for primitives |
| `Invoke` result, `InstanceGet` | `Exact(declared)` |
| `NewInstance`, `CheckCast`, `Const Class/String` | `Exact` |
| `Phi` | `Join(dst, args...)` |
| `MonitorEnter/Exit`, `Throw` | `SubtypeOf(obj, Object)` / `SubtypeOf(v, Throwable)` |
| `InstanceOf`, `ArrayLength` | result `boolean` / `int` |
| debug-info local with a type at a position | `Declared(value, type)` (strong but not infallible: R8 can leave stale entries; a declared type that conflicts with an `Exact` loses, and the method is marked) |

Generic arguments: `Signature` annotations on the declaring class, fields and
methods give the declared generic shape; Kotlin `Metadata` gives it with
nullability. The solver propagates arguments through `SubtypeOf` edges by
substitution and leaves holes where a raw type is all it can see.

## 4. Solving

Union-find over type variables for `Eq`; a worklist that applies `Exact`,
`SubtypeOf` (meet with the declared type), `IntLike`/`WideLike` candidate
narrowing, and `Join` (least upper bound of the current solutions, recomputed
when an input changes) until nothing changes. Because the lattice is finite
in height for primitives and the class hierarchy is finite, termination is
guaranteed; the solver also caps iterations and reports a `Bottom` rather
than looping on a malformed program.

After the fixpoint:

- a variable with a single primitive candidate becomes that `Prim`;
- `IntLike` with no narrowing use becomes `int`, marked `defaulted` so the
  printer can show it as such in debug output;
- `Null` with no other use stays `Null` and prints as `null`;
- a `Ref` with no class becomes `java.lang.Object` marked `widened`;
- anything else that is unresolved is a `Hole` with its candidates.

Marks (`defaulted`, `widened`, `hole`, `conflict`) are kept per value and
surface in the decompiler's per-method report. The verifier treats `conflict`
as a rejection.

## 5. Output

```rust
pub struct TypeTable { /* ValueId -> Type, nullability, marks */ }
pub fn infer(ir: &MethodIr, program: &Program, decl: &DeclaredTypes) -> TypeTable;
```

`DeclaredTypes` carries the method's own proto, the `Signature` of its class
and members, Kotlin metadata for the class when present, and the debug-info
local table. The pass is pure and deterministic; running it twice on the same
input gives the same table, and the tests check that.

## 6. Tests

- Unit tests over hand-built IR for every constraint rule and every lattice
  operation, including conflicts and holes.
- Fixture tests: for every method in the Java and Kotlin fixture corpora with
  debug info, inference run **without** the debug-info locals must agree with
  the declared local types for at least 95% of values that have a debug
  entry, and the disagreements are listed by the test. This is the
  measurement that keeps the solver honest: debug info is the oracle, not an
  input.
- Real applications: no `Bottom`, hole and widened rates reported per
  application.
