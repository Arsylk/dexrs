# Type inference

`dexrs-types` assigns a type to every IR value and to every use of a
constant. It is where the output stops being pseudocode. This document is
its contract. Read `docs/IR.md` first; `docs/DECOMPILE.md` §4 and §5 add the
local bindings and the declarations view it reads.

## 1. What Dalvik leaves undetermined

Registers are untyped. The bytecode proves only what `TypeHint` records: a
`const` is 32 bits of something, an `add-int` operates on 32-bit values, an
invoke result has the prototype's declared type, a `new-instance` has an
exact class. Everything else is inference:

- `Int32` values may be `int`, `float`, `boolean`, `byte`, `char`, `short`,
  or `null`. Dalvik has no implicit widening: a `byte`, `char` or `short`
  value feeds `add-int`, `int-to-long` or an `int` parameter directly, and a
  `boolean` feeds `and-int`, `or-int` and `xor-int` (`!a` is `xor-int/lit8 a,
  1`).
- `Wide` values are `long` or `double`. `aget`/`aput` serve `int[]` and
  `float[]`; `aget-wide`/`aput-wide` serve `long[]` and `double[]`.
- `Ref` values have an unknown class until a use or a definition pins it.
- One constant register may feed uses of different types (d8 shares `const/4
  v1, 1` between `append(I)` and `append(Z)`).
- Generic arguments and nullability exist nowhere in the bytecode; they come
  from signatures, Kotlin facts and flow.

## 2. The lattice

```
Type ::= Prim(Z B C S I J F D)               // exact primitive
       | Class(TypeId, args: [TypeArg])      // reference type with generic arguments
       | Array(elem: Type)
       | Null                                // the null literal
       | TypeVar(owner, index)               // a class or method type parameter
       | Hole { candidates: Candidates }     // unresolved; printed as a marked best guess
       | Bottom                              // conflicting constraints after repair (§4)
TypeArg ::= Type | Wildcard { bound: Option<(Variance, Type)> }
Nullability ::= NotNull | Nullable | Unknown // tracked per value for Kotlin output
```

**Primitive widening.** For the 32-bit family: `byte ≤ short ≤ int`, `char ≤
int`; `boolean` is comparable only to itself; `float`, `long` and `double`
only to themselves (Java's widening to `float`/`long`/`double` is a Dalvik
conversion instruction, never implicit). `x ≤ T` reads "a value of type x can
be used where T is required without a conversion instruction".

**Reference order.** `dexrs-model`'s hierarchy, which with a class set loaded
covers framework types (`docs/DECOMPILE.md` §3). The least upper bound of two
class types is the model's `lub`; when it widens through an unknown type to
`java.lang.Object` the value is marked `widened`. Two parameterizations of
one class join in their least containing arguments (JLS 4.10.4, simplified):
an argument both sides give stays, otherwise it becomes `? extends lub(a,
b)`, or `?` when that lub is `Object`, widened, more than 8 levels deep or
involves a lower bound; an argument holding a hole stays a hole.

**Bounds.** No type this crate builds nests deeper than `MAX_TYPE_DEPTH`
(320 levels, array dimensions included) or holds more than `MAX_TYPE_NODES`
(1024 nodes). A signature whose type would exceed them is ignored
(`IgnoreReason::TooDeep`) and the member is used by its erasure; an inferred
type deeper than 32 levels is replaced by its erasure. Every hierarchy walk,
substitution and unification step is charged to the method's fuel.

`Candidates` is a small bit set over the primitives and `AnyRef`.

## 3. Constraints

Every value has a type variable, and so does every use of a `Const` (§3.1).
Instructions emit constraints in one pass. `WidensTo(v, T)` is `type(v) ≤ T`
under the primitive widening order or `SubtypeOf` for references;
`Exact(v, T)` pins a type.

| source | constraint |
|---|---|
| `Const I32` | its value variable: `OneOf{int, float, boolean, byte, char, short, null}`; each use: see §3.1 |
| `Const I64` | `OneOf{long, double}` |
| `Binary` Add, Sub, Mul, Div, Rem of kind Int | operands `WidensTo(int)`; result `int` |
| `Binary` Shl, Shr, Ushr of kind Int or Long | left `WidensTo(kind)`; right `WidensTo(int)`; result `kind` |
| `Binary` And, Or, Xor of kind Int | either all three `boolean` (printed `&`, `|`, `^`; `x ^ 1` on a boolean prints `!x`) or operands `WidensTo(int)` with result `int` |
| `Binary` of kind Long, Float, Double | operands and result exactly `kind` (shifts as above) |
| `Unary` NegInt, NotInt | operand `WidensTo(int)`; result `int` |
| `Unary` NegLong, NotLong, NegFloat, NegDouble | operand and result exactly the kind |
| `Unary` conversions | source `WidensTo(conversion's source kind)`; result exactly its result kind |
| `Compare` | operands exactly the comparison's kind; result `int` |
| `If` with `rhs` | both operands `WidensTo(int)`, both `boolean` (`==`/`!=` only), or both references (`==`/`!=` only) |
| `If` with `rhs: None` | operand `WidensTo(int)`, `boolean` (`eqz` prints `!x`, `nez` prints `x`), or a reference (`== null`, `!= null`) |
| `Switch` key | `WidensTo(int)` |
| `ArrayGet`/`ArrayPut` | the array operand is a use that requires an array (§4, repair 2); ElemKind Int: array `Array(e)` with `e ∈ {int, float}`; Wide: `e ∈ {long, double}`; Object: `e` a reference; Boolean, Byte, Char, Short: exactly that; the value equals `e` for gets and `WidensTo(e)` for primitive puts (repair 5 for a narrow element); an object put is covariant: ART checks the stored value against the array's run-time component and throws `ArrayStoreException`, so the value is never narrowed by a cast that can fail (repair 2 casts the array to `Object[]` instead); the index `WidensTo(int)` |
| field put, invoke argument, return | `WidensTo(declared)`, the declared type taken generically (§3.2); an int-family operand that fails it for a byte, char or short slot takes repair 5 (§4) instead of conflicting |
| invoke result, field get | `Exact(declared)`, taken generically (§3.2) |
| `NewInstance`, `NewArray`, `FilledNewArray`, `Const Class/String/MethodHandle/MethodType` | `Exact` |
| `Const Text` (plugin phase) | `Exact(java.lang.String)` |
| `Extern` invoke (plugin phase) | arguments `WidensTo` and result `Exact` of the declaration `dexrs_types::resolve_framework_method` finds for the entry's class, name and descriptor, generic signature included (`docs/DEOBF.md` §2.2) |
| extern field get (plugin phase, `StaticGet` of a `FieldTarget::Extern`) | `Exact` of the entry's type descriptor, not generically (`docs/DEOBF.md` §2.2) |
| `CheckCast` | result `Exact(target)`, except erasure casts (§3.2) |
| `InstanceOf`, `ArrayLength` | result `boolean` / `int`; operand a reference, for `ArrayLength` (and `fill-array-data`) an array (§4, repair 2) |
| `Phi` | `Join(dst, args…)` |
| `MonitorEnter/Exit`, `Throw` | a reference / `SubtypeOf(Throwable)` |
| `Exception` | as `docs/IR.md` §2 hints it |
| local binding (`docs/DECOMPILE.md` §4) | `Declared(value, type)` from the value's owning local (below): strong but not infallible; a declared type that conflicts with an `Exact` loses and the method is marked; a stale parameter range's declared type gives way to a proper subtype that the value's own definition gives (§3.1b) |

### 3.1 Constants

A `Const` does not unify its uses. Each use of a constant has its own type
variable, constrained by that use alone, so one `const/4 1` prints `1` at an
`int` use and `true` at a `boolean` use.
A constant that is a phi operand is a use like any other: each operand position
has its own type variable, which joins that phi; no type variable links two
phis through a shared constant. The `TypeTable` records the type of each
constant use.

A phi whose operands are all the constant 0, or such phis, is a constant too:
`fold_zero_phis` turns it into a `const 0` in place before inference. d8 and R8
write the 0 on every path into a block and read the register behind the join as
`null` for several classes, as `false` and as `0`. The verifier's reference IR
keeps the phi.

### 3.1a Values bound by several locals

Moves are renamed away, so one value can be bound by several debug locals
(`Object k = h;` binds h's value to `k` too). The value belongs to the local
that acquires it first (the smallest binding `at`, `docs/DECOMPILE.md` §4;
ties: the lowest local index), which gives the `Declared` constraint; every
other such local becomes a copy of the value at its binding's `at`, typed by
that local's declared type (`docs/STRUCTURE.md` §2, step 6).

### 3.1b Stale parameter ranges

A parameter's range is the local that owns a parameter value from code unit 0
(a local that binds a parameter value later, `Object k = o;`, is not one).
When every local of the method that declares a type is a parameter's range
(d8 `--release` and R8 keep only those; javac leaves synthetic bridges and
lambda bodies so), the ranges are stale: they span the method and bind
whatever reuses a parameter's register (`int[] ints = (int[]) q;` binds the
cast to `Object q`). Such a range's declared type does not apply to a value
it binds, other than the parameter itself, whose own type (what its
definition gives: a cast, call, field read, allocation, array read, phi join
or string, class or method constant; not widened, not `null`) is a proper
subtype of the declared type: the value keeps the range as its owner, so its
name, and takes its own type. A type with the declared type's erasure (a type
variable, a parameterization: `Class<?> c = (Class) o;`) does not stand
against it. Where other locals are declared (a d8 `--debug` build) the ranges
are accurate, a value a parameter's range binds is the parameter reassigned
in the source (`o = (String) o;`), and the declared type applies as usual.

### 3.2 Generics

Signatures come through the declarations view and are parsed by
`dexrs_types::signature` (JVMS §4.7.9.1).

- An invoke result or field read takes the member's generic type with the
  receiver's type arguments substituted. A wildcard argument at a type
  position becomes its upper bound, which for `?` and `? super X` is the
  variable's declared bound (its erasure); a wildcard that is itself a type
  argument stays (`Collection<?>`). A type argument that the substitution
  made inexact becomes `? extends` itself, so the result is a supertype of
  the capture (JLS 5.1.10) and a local of that type compiles. A raw receiver
  gives the erasure of the member's type, method type parameters included
  (JLS 4.8). A substitution whose result would exceed the bounds of §2 is
  not made: the member is used by its erasure.
- A method type parameter of a call is inferred from the arguments when they
  determine it (the least upper bound of what each gives; it stays unbound
  when that lub widened). Otherwise its bound's erasure is used where it is
  the result or the result's element type, and inside a type argument it is
  a hole, which prints raw (`collect(Collectors.toList())` gives a raw
  `List`).
- Type variables in scope: the method's own always; the enclosing class's
  unless the method is static; a static nested class ends the chain at
  itself; a local or anonymous class sees its enclosing method's variables,
  and that method's class's only when the method is not static. Inference
  never leaves a variable out of scope in a value's type. `this` keeps its
  class's generic type even where its local declares only the erasure
  (kotlinc writes no signature for `this`).
- A `CheckCast` whose target is the erasure of its operand's generic type,
  or of a type variable that its result must satisfy, is an erasure cast: its
  result takes the generic type. The cast is not printed when the operand's
  own generic type already is that type (`List<T>.get` gives `T`); otherwise
  it prints as the unchecked cast `(T) expr`. javac rejects `T best =
  (Comparable) xs.get(0)`; the cast to `Comparable` here is the erasure of
  `T`.
- A local whose value reaches a position typed with a type variable takes
  that type variable.
- Generic arguments propagate through `WidensTo` edges by substitution;
  where only a raw type is visible the argument stays a hole and prints raw.

## 4. Solving

A worklist over the type variables: `Exact` pins, `OneOf` narrows candidate
sets, `WidensTo` meets with the set of types that widen to the bound, `Join`
recomputes the least upper bound of its inputs when one changes. The
lattice has finite height for primitives and the hierarchy is finite, so
the fixpoint is reached; the solver also stops when its fuel runs out and
records reason `budget` in the `TypeTable` (`docs/DECOMPILE.md` §11) rather
than loop on hostile input.

**Repair before conflict.** A constraint that cannot be met is repaired when
a cast or a split expresses it, and the repair is recorded in the
`TypeTable` for the printer:

1. an erasure cast is retyped to the type variable and printed as §3.2 says;
2. a reference value that is not a subtype of a use's declared type gets an
   explicit cast at that use (R8 drops checkcasts its analysis proves); when
   the erasure fits and only the type arguments are not contained in the
   slot's (JLS 4.5.1, 4.10.2), the cast is to the slot's raw type, an
   unchecked conversion javac accepts where a cast to the parameterized type
   is inconvertible (Kotlin passes `Continuation<? super Unit>` where
   `Continuation<Object>` is declared). At an array access (`array-length`,
   `aget`, `aput`, `fill-array-data`), an operand typed as a non-array
   reference is cast to the array type its definition proves (its `Exact`
   hint), else, for a `boolean`, `byte`, `char` or `short` access, to that
   primitive's array, which the verifier proves (`((int[]) obj).length`); an
   operand typed as some array is not cast. At an `aput-object`, the stored
   value is cast only where the cast cannot fail at run time (the value's
   erasure is a subtype of the cast's: a raw type, or a type variable whose
   erasure it meets, `a[i] = (T) o` for an unbounded `T`); a value that does
   not provably fit the array's component is stored as it is and the array
   operand is cast to `Object[]` instead (`((Object[]) arr)[i] = v;`), so the
   store keeps ART's `ArrayStoreException` where `(C) v` would throw
   `ClassCastException`;
3. a boolean used where an `int` is required prints `(x ? 1 : 0)`, where a
   byte, short or char is required `(byte) (x ? 1 : 0)` (and so on), and an
   int-family value used where a `boolean` is required prints `x != 0`;
4. phi operands that conflict are split into separate variables with a cast
   at the merge;
5. an int-family value used where a byte, short or char is required gets a
   narrowing cast at that use (Dalvik accepts any integral value in a narrow
   slot, for example where R8 dropped a conversion).

Only what remains is `Bottom`, which drops the method to a fallback tier.

**Defaults after the fixpoint.** A single primitive candidate becomes that
primitive; an int-family value with no narrowing use becomes `int`, marked
`defaulted`; `Null` with no other use stays `Null`; a reference with no
class becomes `java.lang.Object`, marked `widened`; anything else is a
`Hole` with its candidates. The marks (`defaulted`, `widened`, `hole`,
`repaired`) are kept per value and appear in the method report.

## 5. Output

```rust
pub struct TypeTable { /* ValueId -> Type, nullability, marks; constant use -> Type; repairs */ }
pub fn infer(ir: &MethodIr, program: &Program<'_>, decl: &DeclaredTypes, sigs: &UnitSignatures, fuel: &mut Fuel) -> TypeTable;
```

`DeclaredTypes` holds only facts of the method itself, in `dexrs-types`
vocabulary: its own prototype taken generically, the local bindings with their declared types, and, in Phase 4,
`kotlin: Option<KotlinDecl { params, ret, receiver, fields }>` of
`KotlinSlot { ty: Option<Type>, nullability: Nullability, flexible: bool }`
(`params` aligned with `DeclaredTypes::params`, `this` first; a synthetic
slot is `KotlinSlot::default()`; `fields` the property backing fields the
method reads; `flexible` marks a platform type in metadata), which
`dexrs-kotlin` fills (this crate never names a `dexrs-kotlin` type,
`docs/KOTLIN.md` §2.3). Callee, field and enclosing-class signatures come from
`UnitSignatures`, built once per unit through the declarations view before
the unit's methods are inferred and read-only afterwards. In Phase 4 the
builder also takes the Kotlin facts of callees and fields
(`SignaturesBuilder::kotlin_methods`, `kotlin_fields`, closures over the
Kotlin plan) and `null_checks: Vec<MethodId>`, the members the runtime map
resolved to a null-check role. For a method whose `DeclaredTypes::kotlin` is
set, `infer` extends `TypeTable::nullability` into the forward dataflow of
`docs/KOTLIN.md` §2.3 after the type fixpoint, without changing a type
constraint; every other method keeps the current nullability rules exactly.
`TypeTable::nullability_at(site, v)` returns the flow fact of operand `v` at a
specific use site (`TypeTable::nullability_sites()` lists the sites whose fact
differs from `nullability(v)`), and `TypeTable::nullability_exhausted()`
reports when the nullability dataflow ran out of remaining fuel (dropping flow
facts while keeping definition facts, never setting `budget_exhausted`). The
pass is pure and deterministic;
running it twice on the same input gives the same table, and the tests check
that. Building `UnitSignatures` is charged too
(`SignaturesBuilder::finish_charged(&mut Fuel)`; `budget_exhausted()` says
when signature declarations stopped short, while `UnitSignatures::kotlin_exhausted()`
tracks the Kotlin facts budget separately so Kotlin facts never perturb Java or
Kotlin types and tiers). The table's counts include `const_holes`, the
constant uses typed as holes; a use site's operand slot is a `u32`.

## 6. Tests and the oracle

- Unit tests over hand-built IR for every constraint rule, every repair and
  every lattice operation, including the fixture shapes that motivated them:
  byte, short, char and boolean arithmetic (`Types.byteOps`, `shortOps`,
  `charOps`, `boolOps`, `implicit`, `unsigned`, `compoundNarrow`;
  `Conditions.eager`; `Strings.digitSum`; `DebugInfo.manyLocals`), `float[]`
  and `double[]` through `aget`/`aget-wide` (`Arrays.scaleFloat`,
  `accumulateDouble`, `negateShort`), a shared constant used as `int` and
  `boolean` (`Strings.builder`), `if-eqz`/`if-nez` on a boolean and
  `if-eq`/`if-ne` on two booleans (`Conditions.viaLocal`,
  `Conditions.compareCompares`), long shifts by an `int`, erasure casts
  (`Generics.max`, `Annotations.Subject.generic`).
- **The oracle.** Corpus: the d8 `--debug` builds only (`java-<set>.dex`,
  `kotlin-<set>.dex`); release and R8 builds are reported, not measured, because
  d8 `--release` keeps only parameter entries and R8 can leave stale ones.
  Measured values: those bound to a local range that starts after code unit
  0, so parameters are excluded. They split into *determined* (a value not
  defined by a phi whose hint is `Exact` or `Prim`) and *inferred* (every
  other measured value).
  Inference runs with the local bindings withheld. Primitives agree when the
  kind matches exactly. References agree when the inferred erasure equals the
  declared erasure or is a subtype of it and is neither widened nor a hole;
  `Null` agrees with any reference. A value with several entries is compared
  with its most specific declared type. A measured value defined by a
  `Const` that feeds no phi is compared through its uses: it agrees when every
  use's type (the constant-use entries of the `TypeTable`) agrees with the
  declared type; a `Const` with no use is excluded and counted. Generic
  arguments are reported separately. **Thresholds:** determined 100% (any miss is a bug), inferred
  at least 95%. The test also prints the agreement of a hint-only baseline
  solver, so the margin the real solver earns is visible.
- Real applications: the `Bottom`, hole, widened and repaired counts are
  reported per application.
