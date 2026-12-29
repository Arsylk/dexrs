# Deobfuscation

This is the contract for the deobfuscation stage, the port of the jadx plugin
`jadx-string-decrypt` 2.0: the
whole-program facts it reads, the evaluator, the folds and removals it makes, reflection
de-indirection, the JDK emulation boundary and the JVM helper, its options and its oracle.
Read `docs/PLUGINS.md` (the hook it plugs into), `docs/DECOMPILE.md` and `docs/IR.md` first.
The fixed decisions of `docs/ROADMAP.md` ("Plugin phase: decisions") hold: the stage sits
between lift and infer and turns a `MethodIr` into a new, cleaned `MethodIr`; Rust evaluates
the small, exactly specified part of the JDK and an optional JVM helper the rest; a folded
value equals what running the original code produces.

The upstream plugin's code is cited as `Class.method:line` against `jadx-string-decrypt` 2.0. A
behaviour of the plugin that this document does not port is listed in §14 with its reason.

## 1. Place in the pipeline

### 1.1 The stage

```rust
pub trait IrStage: Send + Sync {                       // dexrs-plugin (PLUGINS.md §3)
    fn scan(&self, program: &Program<'_>, class: ClassId, cx: &StageCx<'_>, fuel: &mut Fuel) -> ClassScan;
    fn merge(&self, program: &Program<'_>, scans: Vec<ClassScan>, cx: &StageCx<'_>, fuel: &mut Fuel)
        -> Box<dyn StageFacts>;
    fn clean(&self, program: &Program<'_>, facts: &dyn StageFacts, ir: &MethodIr,
             cx: &StageCx<'_>, fuel: &mut Fuel) -> StageOutcome;
    fn notes(&self, record: &MethodDeobf, opts: &PluginOptions) -> Vec<Box<str>>;
    fn report(&self, program: &Program<'_>, facts: &dyn StageFacts,
              methods: &[(MethodId, StageMethod<'_>)], cx: &StageCx<'_>) -> StageReport;
}
pub enum StageOutcome { Unchanged { record: MethodDeobf }, Cleaned { ir: MethodIr, record: MethodDeobf },
                        Refused { reason: &'static str, record: MethodDeobf }, Fatal(JdkFailure) }
pub struct StageMethod<'a> { pub outcome: MethodOutcome, pub record: &'a MethodDeobf }
pub enum MethodOutcome { Cleaned, Unchanged, Refused(&'static str) }
pub struct ClassScan(pub Box<dyn Any + Send>);
pub trait StageFacts: Any + Send + Sync { fn as_any(&self) -> &dyn Any; }
pub struct StageCx<'a> {
    pub opts: &'a PluginOptions,
    pub jdk: Option<&'a dyn JdkOracle>,
    pub pipelines: Option<&'a dyn PipelineHost>,
    pub lift: &'a (dyn Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync), // a closure; no dexrs-lift dependency
}
```

The facts are computed in two steps so that parallelism stays in the driver
(`docs/ARCHITECTURE.md` §3): the plan runs `scan` over classes in parallel and `merge` once, on
the scans in `ClassId` order. `ClassScan` and `StageFacts` are the stage's own values behind
`Any`; only the stage downcasts them.

`StageCx` carries the stage's options (`PluginOptions`, PLUGINS.md §5), the JVM helper (§3.4),
the pipeline host (`docs/PLUGINS.md` §4.4; `None` unless `script-pipelines` is on and the binary
has one) and a read-only lifter for other methods under the lift budget, which `dexrs-decompile`
builds as a closure. `clean` is a pure function of the program, the facts, the lifted IR, the
options, the helper's identity and the registered pipelines with their versions. It never
changes `ir`; a cleaned IR is a new value that passes `ir::verify_with`. The plan checks this: a
`Cleaned` IR that fails `verify_with` is treated as `Refused { reason: "verify" }`, counted in the
report, and reported with its method, in release builds as in debug ones. `Unchanged`,
`Refused` and an exhausted budget all leave the method with its lifted IR; the stage's
section of `report.json` records the outcome (§12.3), and `MethodReport` gains
`deobf: Option<Box<str>>` with it (`budget`, `verify`, `<reason>`) for callers of
`decompile_unit`; neither goes into
`MethodReport::reasons`, whose entries and totals count tier drops. The stage never fails a
method and never panics on input. `Fatal` carries an infrastructure failure of the JVM helper
(§3.4) or of the pipeline host (a transport error, or a response that does not decode,
`docs/PLUGINS.md` §4.4), the one condition that stops a run. Every other outcome carries the method's `MethodDeobf`. An
`Unchanged` or `Refused` record has no fold records but keeps what §12.3 counts for the method:
its refusals by reason and the sites the assumption modes would fold. A `clean` that runs out
of fuel returns `Refused { reason: "budget" }` with the record built so far, and a `Cleaned` IR
that fails `verify_with` becomes `Refused { reason: "verify" }` with its record, each without
its fold records, since none of those folds reaches the output.

`notes` renders the comment lines of §12.2 from a method's record, and returns nothing when
`comments` is off. The plan calls it when it records a cleaned method (§1.3); `dexrs-decompile`
copies the lines into `MethodAst::notes` and adds nothing of its own, so the comment format and
its option stay in the plugin. `report` returns the stage's section of `report.json` (§12.3) as
a `StageReport`, a `dexrs-plugin` record of JSON values in a fixed key order. The plan calls it
once, after step 3 of §1.3, with the outcome and record of every method the stage ran on, in
`MethodId` order; `export` writes it unchanged.

### 1.2 One IR source

For every method with code, `ir_of(m)` is the stage's cleaned IR when the stage is enabled and
cleaned it, and the lifted IR otherwise, or the lift failure (an error or the lift budget) that
consumers handle as they handle a failed lift today; `dexrs-decompile` defines it
(`docs/PLUGINS.md` §3.3). Every consumer that reasons about the code that prints takes `ir_of`:

| consumer | where |
|---|---|
| a unit's `UnitSignatures` (`builder.add_ir`) | `dexrs-decompile` driver |
| infer, structure, finish's restructure at the statement tier | driver, finish |
| `MethodFacts::ir` and `UnitFacts::lift_other` | `dexrs-idioms` facts |
| the plan's throws summaries | `plan/throws.rs` |
| the inner-class table, enum constant order and names, record component order | `plan/inner.rs`, `enum_order.rs`, `record_order.rs`, `plan/aliases.rs` |

The listing tier (tier 3) prints the lifted IR, as the fixed decision says, and the bytecode
tier prints smali as before. Whole-program facts (§4) are computed from lifted IRs: they
describe what the original program does. This reads the fixed decision's "the lifted IR is
kept for the listing tier and for every other consumer that wants it" as a list in which the
listing tier and the facts scan want the lifted IR and every consumer above wants `ir_of`;
without that, a de-indirected call would print with throws, signatures and inner-class
decisions computed for code that no longer prints.

The Phase 4 re-lowering verifier (`dexrs-verify`) compares a method's AST with `ir_of`, the IR
it was structured from. The stage's correctness rests on §13, not on that verifier.

### 1.3 Order in the plan

When the stage is enabled, `plan()` runs, in this order:

1. the declaration references (`refs::collect`), as today;
2. the stage's facts (§4): `scan` over every class in parallel, each under its own
   `Budgets::deobf_plan`, then `merge` once under another. A class whose scan runs out counts
   as having every method unscanned (§4.1). A merge that runs out leaves no field immutable,
   junk or parity-only and records no table, scalar, pool or singleton; the report says so.
   The constructions of §10.6 use at most half of the merge fuel left when they start; past
   it the candidates not yet built are not frozen and the merge goes on;
3. the stage over every method with code, in parallel, merged in `MethodId` order, each under
   its per-method budget (§1.5, from `Budgets::deobf`) and its own lift budget, and `notes`
   (§1.1) for every cleaned method; the results form the `StageRun` value (`docs/PLUGINS.md`
   §3.3), and `report` (§1.1) runs once over every method's outcome and record;
4. the references the cleaned IRs make that their lifted IRs do not, added to `DeclRefs`
   (§1.4);
5. units, aliases, the name environment, throws (over `ir_of`) and the inner table, as today.
   Aliases (enum constant names) and throws run before `Plan::new` and read `ir_of` through the
   `StageRun` of step 3, which `Plan::new` then takes; the inner table runs after it and reaches
   the same value through `plan.stage()`.

The JVM helper's handshake (§3.4) happens before `plan()`, once per run.

The plan keeps, per method: whether the stage cleaned it, in debug builds the SHA-256 of the
cleaned IR's canonical print (`ir::print`), the references it added, its outcome, its record
(§12.2) and notes and, when the run's memory bound allows (up to
`DecompileOptions::keep_stage_irs` cleaned IRs, in `MethodId` order; 0, the default, keeps
all), the cleaned IR itself. A consumer whose
method's IR the plan did not keep goes through `ir_of` (`docs/PLUGINS.md` §3.3), which runs the
stage again with the run's hooks; purity gives the same IR, and debug builds compare the digest.
Nothing the stage computes depends on the thread count or on which consumer asked first.

### 1.4 References the stage adds

De-indirection (§8) and inlining (§9) add direct references to methods and classes that only
reflection or a wrapper named. The plan adds them to `DeclRefs` before it computes units and
aliases, each under its own key and under the key of the class it names. A call or field access
adds `RefKey::Method(m)` or `RefKey::Field(f)`, and also `RefKey::Class` of that member's class:
`referring_classes` charges a member's instruction sites to its class's key and never reads a
member key for a class query, and `units::memberships` asks only for class keys. An `Extern`
call or an extern field read (§2.1), which has no member id, adds `RefKey::Class` of the class
its entry names. An inlined
wrapper body (§9) adds, from the caller's class, every class, method and field its instructions
name. So rule (2) of `docs/DECOMPILE.md` §2, `UnitFacts::all_refs_in_unit`,
`referring_classes` and every alias decision read the union of instruction references and
stage references. References a fold removes are not subtracted: a class whose only references
the stage removed stays where the original references put it. That is conservative; the
printed code never names a member that is hidden or printed in another unit without a
reference the plan knew about.

### 1.5 Fuel and memo

The stage charges one unit per IR instruction it scans or rewrites, one per instruction the
evaluator executes, and per JDK call the call's own charge (§3.3, §3.4). It also charges each
sweep round by its instructions and blocks, the rebuild by its instructions, values and blocks,
the work of its use walks and path searches as it goes, and, when a replay imports a static
table (§5.3), one unit per element. The facts charge one unit per instruction scanned and per
fixpoint step, the cost of each lift, and in the merge one unit per scan entry read, per step of
each graph search and hierarchy walk, and per array element and string code unit of every value
recorded. A method that runs out keeps its lifted IR. Within a method's budget the stage's
phases have shares, so that a very large method still reaches its sweeps: the knowledge pass
(the evaluations and folds of §5 and §6) uses at most 70% of the fuel the method starts with,
its replays (§5.4) together at most half of it, and de-indirection (§8.2) at most half of what
the knowledge pass left. A phase past its share stops where it is, keeps what it proved and
counts `budget-share` (§12.3); a replay past the replays' share is refused as `size`. The
assumption resolvers of §11.2 and the replacement pipelines together use at most half of what
de-indirection left; past it they stop and the sweeps run. The rebuild that splices inlined
wrapper bodies (§9) is charged per instruction, value and block it copies. The pipelines'
matchers are tried before any operand of a request is built, and an operand of more than
65,536 array elements or string code units, a constant included, is sent as `unknown`
(`docs/PLUGINS.md` §4.4). The evaluator's memo of call results lives for one `clean` call only. A hit charges the fuel the
miss charged, recorded with the entry, so removing the memo changes no result and no fuel
count. No memo, cache or table is shared between methods except the plan's facts, which are
immutable once computed, and the per-run reply caches of the helper (§3.4) and of the
pipeline host (`docs/PLUGINS.md` §4.4), whose hits charge as misses do.

`Budgets::deobf` is the base of the stage's per-method budget: a method whose lifted IR has n
instructions and blocks runs on deobf + deobf·n/5,000 (`Budgets::DEOBF_GROWTH`), at most
20·deobf (`Budgets::DEOBF_CAP`; with the default 50,000,000, 10,000 units per instruction and
block, capped at 1,000,000,000 from n = 95,000). The run's total is at most deobf per method
plus deobf/5,000 per instruction and block, linear in the program's size; the cap bounds any
one method. A rerun of `ir_of` computes the same budget from the plan's base.

Within their budgets the facts bound their own parts, so that one hostile class cannot spend
the rest. One `<clinit>` simulation uses at most 20,000,000 units of its class's scan budget
(`SIM_FUEL`; past it the simulation records what it proved). One class's init-purity decision,
its runs together (at most 8, decisions nested at most 64 deep), uses at most 20,000,000
(`PURITY_FUEL`; past it the class is not init-pure), and the init-purity decisions together use
at most half of the merge fuel left when they start, past which the classes not yet decided are
not init-pure and the merge goes on with what it has recorded. One singleton construction
(§10.6) uses at most 20,000,000 units (`CONSTRUCT_FUEL`), and the constructions together at
most half of the merge fuel left when they start, past which the candidates not yet built are
not frozen. §4.8's dataflow bounds each method it analyses. One class's scan keeps at most
2^24 array elements and string code units of simulated values (`SIM_KEEP`, the evaluator's heap
limit), a value held by several fields counting once per field; past it the values are unknown.
A hierarchy walk past its bound (4,096 superclasses or interface steps, 65,536 subtypes) answers
conservatively: the class's initialisation may run every method, and no instance string is
recorded. §4.2 bounds `during(D)`.

## 2. Representation

### 2.1 Changes to the IR

The cleaned IR needs values the program's tables cannot name: a decrypted string is never in
the DEX string pool, and the finished `Program` interns nothing (`Symbols::intern_string`
takes `&mut self`, and `Symbols::string` is lossy for unpaired surrogates). A de-indirected
call may target a framework method the program names only through a reflection string, which
has no `MethodId` (`Overridden::Framework` in `docs/MODEL.md` §5 is the same case), and a
reflective field read made direct may read a framework static field the program never
references, which has no `FieldId`. `MethodIr` therefore gains three per-method tables
(`docs/IR.md` §1), the third from plugin run P5:

```rust
pub texts: Vec<Box<[u16]>>,          // TextId indexes this: UTF-16 code units, lone surrogates kept
pub externs: Vec<ExternMethod>,      // ExternId indexes this
pub extern_fields: Vec<ExternField>, // ExternFieldId indexes this (plugin run P5)
pub struct ExternMethod { pub class: TypeId, pub name: Box<str>, pub descriptor: Box<str> }
pub struct ExternField  { pub class: TypeId, pub name: Box<str>, pub descriptor: Box<str> }
// ConstValue::Text(TextId)            a string constant from `texts` (ConstValue stays Copy)
// InvokeTarget::Extern(ExternId)      a framework method without a MethodId
// FieldTarget::Extern(ExternFieldId)  a StaticGet of a framework static field without a FieldId
```

The third table serves the reflective static field read the stage makes direct (§8.2's last
paragraph, `stage/fieldread.rs`) when the program never references the field, as
`AliCrackme_1`'s `MathContext.class.getField("DECIMAL64")`: the
entry names the class that declares the field (only when the lookup's result prints against
that class, a public class, so `Declaring.name` names that very field: a class's own field
hides every inherited one, JLS §8.3), the field's name and its type descriptor, whose type
must have a `TypeId`; the field must be listed by §3.1's API-level table at or below
`min-sdk`, as for a field the program references. `StaticGet` names a `FieldTarget`
(`Field(FieldId)` or `Extern(ExternFieldId)`); the other field operations keep a `FieldId`.

Only the stage creates them; a lifted IR has the three tables empty. `ir::verify` checks every
`TextId`, `ExternId` and `ExternFieldId`, and `verify_with` checks an `Extern` call's argument and result
widths against its descriptor. An `ExternMethod`'s class has a `TypeId` (every class of the
class set has one after `finish()`, `docs/DECOMPILE.md` §4), and the method resolves from that
class with that name and descriptor by JVM method resolution over the class set (JVMS
§5.4.3.3: the class, then its superclass chain, then its superinterfaces), the declaration
found being public or accessible under §8.2 (2). `dexrs-types` provides
`resolve_framework_method(program: &Program, ty: TypeId, name: &str, descriptor: &str) ->
Option<(TypeId, MethodDecl)>` (the declaring class and its declaration), which walks
`framework_methods` of each class on that path. `framework_methods` lists only what one class
declares, so `StringBuilder.setLength`, which the release-17 class set declares on
`AbstractStringBuilder`, is found only this way. `ExternMethod::class` stays the class the call
prints against (the re-homed public class of §8.1). A fold whose result needs a class without a
`TypeId`, or a program member (which always has an id) that does not resolve, is refused and
counted as `unrepresentable` in the report.

A string the stage folds is a `Text` constant even when the pool holds the same string; the
pool is not searched. A folded array is a `FilledNewArray` of `Const` and `Text` elements or a
`NewArray` with a new `array_data` entry, allocated at the original site on every execution,
never hoisted or shared; §6.3 says which array results may fold. A folded class is
`ConstValue::Class(TypeId)`. A folded `null` keeps the original value's reference type through
its uses. New instructions carry the `at` of the instruction they replace. The stage never
creates a block: it removes blocks (§7.4) and instructions, and inserts instructions into
existing blocks (§9 states when an inlined body fits that rule).

### 2.2 Consumers

- `dexrs-types` types a `Text` constant `Exact(java.lang.String)` and an `Extern` call from its
  descriptor and the declaration `resolve_framework_method` finds (generic signature included);
  `docs/TYPES.md` §3 states the rule.
- An extern field read (plugin run P5) is typed by its descriptor (`dexrs-types` and
  `java_type`), becomes `ExprKind::ExternField { class, name, descriptor }` in structure,
  printed `Cls.name` like a static field of another class and never renamed, records its
  class in `printed_refs` and the unit's references, declares no exception, counts as an
  effect for the purity and evaluation-order rules (it may initialise its class) and as a
  possible constant variable where constant expressions matter; the evaluator refuses it
  (`unmodelled`; the lifted IR it runs never holds one), and the scans treat it as a
  framework field. `ir::verify_with` checks its kind against its descriptor.
- `dexrs-structure` turns a `Text` constant into `Literal::Str(JString)`, which already holds
  UTF-16 (`dexrs-ast/src/literal.rs`), and an `Extern` call into a new
  `ExprKind::ExternCall { class, name, descriptor, kind, recv, args, type_args }`
  (`docs/STRUCTURE.md` §3), modelled on `ExprKind::SynthCall`. The printer writes it like a
  `Call` whose target the class set declares; the alias table never renames it (a framework
  member's group is never renamed, `docs/DECOMPILE.md` §2).
- `dexrs-idioms`: `java_type` types an `ExternCall` like a `Call` of the declaration
  `resolve_framework_method` finds, its generic return type substituted through the receiver's
  type (JLS §15.12). `check_types` checks its arguments against that declaration. `walk` visits
  its receiver and arguments, and `printed_refs` records its class. Legalise applies to it the
  overload, `null`-argument, `null`-receiver and receiver casts it applies to a `Call`, keyed on
  (class, name, descriptor) instead of a `MethodId`; its overload set is built as for a `Call`
  (`expr/overload.rs` walks the class and its supertypes and calls `framework_methods` on each),
  starting from the class and the name.
- Every reader of a string constant, in the AST or in the IR, treats a `Text` constant as the
  string it holds. AST readers (enum names, string switch, concatenation) see `Literal::Str`
  either way. IR readers go through one helper, `MethodIr::const_string(symbols, v)`
  (`docs/IR.md` §1), which returns the UTF-16 code units of a `String` or a `Text` constant
  alike: `enum_order`'s constant names and order (which `plan/aliases.rs` uses), `record_order`,
  the records pass's `toString` reading, and `dexrs-structure`'s `cannot_throw`. `ArgSource::Str`
  holds that text, not a `StringId`.
- The plan's throws summaries take an `Extern` callee's declared exceptions from the
  declaration `resolve_framework_method` finds. `UnitSignatures::add_ir` adds an `Extern`
  callee's class and its generic declaration under the key (class, name, descriptor), which
  infer reads for that call (today it keeps generic declarations by `MethodId` only and
  matches only `InvokeTarget::Method`).
- The reference profile (§13.5 of `docs/DECOMPILE.md`) compares `Text` by content and an
  `Extern` target as (class, name, descriptor). It is not an acceptance item for runs with the
  stage on (§13).

Strings are UTF-16 code units from the evaluator to the printer. No Rust `String` holds a
folded value. The printer writes them through `JString` with `\uXXXX` escapes for unpaired
surrogates and non-printable code units, as it does for pool strings.

## 3. Reference semantics and the JDK boundary

### 3.1 The reference is ART

A fold claims what the APK computes on Android's runtime. ART here means every Android
runtime the APK can run on: the releases from the option `min-sdk` (§12.1; default 1, since
dexrs reads no manifest in this phase) to the class set's API level, which includes Dalvik
below API 21 and libcore's Harmony-derived classes below API 24. Where the JDK specification,
the host JVM and any of those runtimes can disagree, the call is refused. "Exactly specified"
below means specified by the JDK API for the inputs at hand and implemented the same way by
libcore on both sides of the API 24 change. Each Rust emulation and each helper whitelist entry
cites the libcore files and tags it was checked against on both sides, and lists the inputs it
refuses because of a difference; that the implementation changed only at API 24 in what the
entry folds is a fact each entry confirms (§3.6, P2). For example, Harmony's `Math.round` is
`(long) floor(x + 0.5)` (confirmed from API 4, §3.6, P1): the inputs where that differs from
JDK 7's definition (0.49999999999999994, odd values of magnitude 2^52 and above) are refused
when `min-sdk` is below 24, and every `round` is refused when `min-sdk` is below 4.

A framework member also has an API level. An instruction that names one (invoke, field
access, `new-instance`, `const-class`, `check-cast`, `instance-of`) throws
`NoClassDefFoundError`, `NoSuchMethodError` or `NoSuchFieldError` on a release older than the
member, which the class set does not record, and apps catch those errors on purpose. A fold
replaces uses and keeps that instruction (§6.2). That holds while the error would leave the
evaluated root call; in a frame above the root site (an interpreted callee or a `<clinit>`
prefix) a handler may catch it and the callee complete with another value. So an instruction
such a frame executes that names a framework class or member above `min-sdk`, or of unknown
level, helper members included, refuses (`platform`) when any frame above the root site is in
a try range with a handler that could catch what the member's absence throws there: for an
instruction, a catch-all, a type the program does not resolve, `Throwable`, `Error`,
`LinkageError`, `IncompatibleClassChangeError`, `NoClassDefFoundError`, `NoSuchMethodError` or
`NoSuchFieldError`; for a reflective lookup (§8.1), a catch-all, an unresolved type,
`Throwable`, `Exception`, `ReflectiveOperationException`, `ClassNotFoundException`,
`NoSuchMethodException` or `NoSuchFieldException`. Removing an instruction that names a
framework member, or a call whose evaluated path names one (§7.1 (b)), needs the member in the
curated table of the members §3
evaluates and §7.3 sweeps, each with the API level that added it (helper-whitelist members
included, §3.4, so that a removed call whose body uses `Cipher` or `BigInteger` can pass),
cited like the framework-constructor table of `docs/DECOMPILE.md` §8, at or below `min-sdk`.

No evaluator failure, refusal, budget overrun or helper refusal is ever turned into a modelled
exception: the evaluator never takes a catch edge, never decides an opaque branch from a
thrown exception, and never reads "the original throws" from an input outside a modelled
grammar.

### 3.2 What Rust evaluates

The plugin's handler allow-lists (`jdk/*Handler.registerMethods`: IntegerBox, String,
StringBuilder, Character, Math, Arrays, Objects, Object, Random, Charset, MessageDigest, the
Base64 handlers, Class, Method, Constructor, Field) are the candidate set. `dexrs-deobf` keeps
them as one table, each row naming the plugin handler it comes from, its home, its API level
(§3.1) and its citations. A member's home is Rust when it falls in a category of the fixed
boundary (string and builder operations that need no Unicode table, the six charsets, integer
and floating arithmetic and the exactly specified `Math` operations, radix parsing and
formatting of the boxed types, the two Base64s, `Random`, `Arrays` copies and fills, SHA-2
digests), or when the JDK specification defines its result through members of those categories
(`Objects.equals(a, b)` is `a.equals(b)`; `Objects.hash` is `Arrays.hashCode(Object[])`,
`31 * h + hashCode()` over the elements); this reads the fixed boundary's categories as
including what the specification defines through them. The members of `Class`, `Method`,
`Constructor` and `Field` are reflection, resolved in Rust over the model (§8.1). Every other
member's home is the helper (§3.4). A member whose result is not an evaluator value
(`String.chars`, `codePoints`, `Arrays.asList`, `Arrays.stream`, `Charset.aliases`), or that
fails §3.1, has no home and is listed in §14 with its reason. The table also lists, with no
home (`Home::None` in `jdk::MEMBERS`, citation `sweep`), members no evaluation computes whose
accesses the sweeps remove when nothing reads them: `System.in`, `out` and `err`,
`InvocationTargetException.getTargetException()` and `getCause()`, and `BigDecimal.add` and
`divide` with a `MathContext` (listed for their lookups; §3.4 refuses `MathContext`
operations); and the classes `java.io.InputStream`, `PrintStream`,
`java.lang.reflect.InvocationTargetException` and `java.math.MathContext`. It also lists,
with no home and citation `fieldread`, `MathContext.DECIMAL32`, `DECIMAL64`, `DECIMAL128` and
`UNLIMITED` (API 1), so that a reflective read of one may be made direct (§8.2's last
paragraph); like the other listed framework statics, an access to one that nothing reads goes.

The bullets below state the rules of the members that need one. Every other Rust member is
evaluated as its specification says, for instance `Integer.rotateLeft`, `bitCount`, `reverse`,
`highestOneBit`, `numberOfLeadingZeros`, `compare`, `compareUnsigned`, `divideUnsigned`,
`remainderUnsigned`, `parseUnsignedInt`, `toUnsignedString`, `String.isEmpty`, `contains`,
`replace(CharSequence, CharSequence)`, `contentEquals`, `regionMatches` without case folding,
`subSequence`, `join`, `repeat`, `codePointAt`, `codePointCount`, `offsetByCodePoints`,
`StringBuilder.delete`, `replace`, `indexOf`, `substring`, `appendCodePoint`,
`Character.toChars`, `charCount`, `toCodePoint`, `forDigit`, `Math.multiplyHigh`,
`multiplyFull`, `negateExact`, `IEEEremainder`, `Random.setSeed`, `Charset.name`, `canEncode`,
`displayName` (the canonical name, read at the tags of its `charset` citation).

- **Calls the evaluator always models.** `java.lang.Object.<init>` is a no-op. A constructor
  of any other framework class refuses unless it is modelled: `StringBuilder` and
  `StringBuffer` `()`, `(int)`, `(String)`, `(CharSequence)`; `Random(long)`; `String()`,
  `String(String)`, `String(char[] [, int, int])`, `String(byte[] [, int, int] [, Charset |
  String])`, `String(StringBuilder)`; and the helper objects of §3.4, held as descriptions. So a
  scratch object or singleton (§5.1, §10.6) is built only when every superclass up to `Object`
  is a program class. A call declared on `CharSequence`, `Comparable`, `Number` or
  `Appendable`, and `Object.toString`, `equals`, `hashCode` and `getClass`, dispatch on the run-
  time class of the evaluator value (the plugin's `JdkInterpreter.DISPATCH_BY_RECEIVER` and
  `ObjectHandler`): `CharSequence c = "hello"; c.length()` is `String.length` (overhaul
  `charSequenceLen`). On a scratch object such a call goes to the program class's override,
  and `Object`'s own `toString` and `hashCode` refuse (identity-based, §3.3). `getClass` gives
  a `Class` only for a value whose run-time class every release gives: it refuses on a
  `MessageDigest`, a `Charset`, a `ByteBuffer`, a `CharBuffer` and a helper object (§3.4) held
  as an abstract class or interface, whose implementation classes differ. The helper is not
  asked: a helper object is held with its class.
- **Integer arithmetic.** The width comes from the IR (`NumKind::Int` or `Long`, which the
  opcode fixes). Int arithmetic wraps at 32 bits: overflow wraps, `/` and `%` see the wrapped
  operands, shift counts mask to 5 bits (6 for long), `-Integer.MIN_VALUE` is
  `Integer.MIN_VALUE`, `>>>` zero-fills from the operand's top bit (the plugin's `arith32`,
  `PureFold.java:504`; AGENT.md "Int-width arithmetic"). Integer `/` and `%` by zero refuse
  the evaluation.
- **Floating arithmetic.** `Binary` over `Float` and `Double` in IEEE 754 binary32/binary64
  with round-to-nearest, each operation rounded to its own width (Dalvik and ART have no
  extended precision on any ABI; confirmed, §3.6, P5). Conversions follow JLS §5.1.3
  (NaN to 0, saturation), `cmpl`/`cmpg` their NaN bias. Float and double values are kept as
  bits. Every NaN an evaluator operation produces is
  canonicalised to 0x7fc00000 (float) or 0x7ff8000000000000 (double), since the JLS leaves the
  bits of a computed NaN open and ARM and x86 devices differ; a fold whose value depends on the
  bits of a computed NaN (`floatToRawIntBits`, `doubleToRawLongBits`, a store and reload
  through a `ByteBuffer`) is refused.
- **Strings and builders.** `String` and `StringBuilder` operations over UTF-16 code units
  that need no Unicode table: `length`, `charAt`, `substring`, `concat`, `indexOf`/`lastIndexOf`
  of a code unit or string, `equals`, `hashCode`, `compareTo`, `startsWith`, `endsWith`,
  `replace(char, char)`, `toCharArray`, `intern` (its result is the canonical string of equal
  content, which a literal is), `valueOf` of integral, boolean and char values and of `char[]`,
  `copyValueOf`, `StringBuilder` `append` of strings, chars, integral values, booleans and
  char arrays, `insert`, `reverse` (with surrogate-pair handling as specified), `setLength`,
  `setCharAt`, `deleteCharAt`, `toString`, and the `String` constructors above. `split` with a
  pattern of one literal character, or of a backslash and a metacharacter, is evaluated here
  (Android's `split` agrees with the JDK there; confirmed from API 9, §3.6, P9); every other regex
  call follows §3.4. `trim` and `strip` differ: `trim` is code-unit based and
  evaluated, `strip` and `isBlank` need `Character.isWhitespace` and go to the helper. Case
  conversion of a string whose code units are all ASCII needs no table (its mapping is the same
  in every Unicode version) and is evaluated in Rust under the locale rule of §3.5; any other
  case conversion goes to the helper.
- **Charsets.** UTF-8, UTF-16 (with its BOM rules), UTF-16BE, UTF-16LE, ISO-8859-1 and US-ASCII,
  by name (any case; the canonical names only, since that `Charset.forName` accepts the same
  aliases on every release is not confirmed, §3.6, P4) and through `StandardCharsets`. Only
  well-formed input folds: a decode of malformed bytes, or an encode of a string with an
  unpaired surrogate or with a code unit the charset cannot
  represent (above U+007F for US-ASCII, above U+00FF for ISO-8859-1), is refused, because the
  JDK leaves the replacement behaviour of `String(byte[], ..)` and `getBytes` unspecified. The
  default charset is UTF-8 (fixed on Android; confirmed from API 9, §3.6, P3), so
  `getBytes()` and `String(byte[])` fold as UTF-8.
- **Parsing and formatting of the boxed types.** `Integer`, `Long`, `Short`, `Byte`
  `parseX`/`valueOf`/`decode`/`toString`/`toHexString`/`toOctalString`/`toBinaryString` with
  any radix, the unsigned forms, `Boolean.parseBoolean`, `Character` code-unit methods that
  need no table. Parsing implements the JDK grammar exactly for ASCII input; input with a
  non-ASCII character goes to the helper (`Character.digit` accepts other Unicode digits) or is
  refused without one; an input the grammar rejects is refused, never read as "the original
  throws `NumberFormatException`". `Float.parseFloat` and `Double.parseDouble` implement Java's
  grammar (`FloatingDecimal`'s: leading and trailing whitespace, optional sign, `Infinity`,
  `NaN`, hex floats, `f`/`F`/`d`/`D` suffixes, correct rounding); Rust's `str::parse::<f64>`
  is not that grammar (it accepts `inf` and `nan` in any case and rejects `1d`) and is not
  used. Floating-point to decimal conversion (`Float.toString`, `Double.toString`, string
  concatenation of a float or double) is not folded: OpenJDK changed its algorithm in JDK 19
  and ART's libcore does not follow either version exactly (a reason for refusing, §3.6, P14).
  Neither is any member defined through it: `String.valueOf(Object)`,
  `StringBuilder.append(Object)` and `Objects.toString` given a boxed `Float` or `Double`, and
  `Arrays.toString` and `deepToString` of `float[]` or `double[]`.
- **`Math` and `StrictMath`.** `abs`, `min`, `max`, `floor`, `ceil`, `rint`, `round` (under
  §3.1's two-sided check), `sqrt`, `signum`, `copySign`, `floorDiv`, `floorMod`, `addExact` and
  the other `*Exact` methods (whose overflow refuses), `toIntExact`, `multiplyHigh`, `scalb`,
  `getExponent`, `ulp`, `nextUp`, `nextDown`, `nextAfter`, `fma`, `IEEEremainder`, and `pow`
  only for integral arguments whose exact result is representable. `hypot` and the
  transcendental methods are §3.4.
- **Base64.** `java.util.Base64` (basic, URL and MIME encoders and decoders, padding options)
  and `android.util.Base64` as a port of AOSP's `Base64.java` state machine (the plugin's
  `AndroidBase64Handler`), with every flag (`DEFAULT`, `NO_PADDING`, `NO_WRAP`, `CRLF`,
  `URL_SAFE`, `NO_CLOSE`). A decode the original rejects (`IllegalArgumentException`) is
  refused. `java.util.Base64`, read at libcore android-8.0.0_r1 to android-16.0.0_r1, folds
  from API 1: below API 26 the class is missing and the kept call throws as the original does
  (§3.1, §6.2); a MIME decode that skips a byte of 0x80 or more after the data is refused below
  API 34, where libcore indexed its table with the signed byte.
- **`java.util.Random`.** The seeded linear congruential generator exactly as specified:
  `nextInt`, `nextInt(bound)`, `nextInt(origin, bound)`, `nextLong`, `nextBoolean`,
  `nextFloat`, `nextDouble`, `nextBytes`, `setSeed`. `nextGaussian` needs `StrictMath.log` and
  `StrictMath.sqrt` and goes to the helper, whose whitelist refuses it (§3.4, §14); that
  refines the fixed boundary, which already sends `StrictMath`'s transcendental functions
  there. An unseeded `Random` is never evaluated.
- **`Arrays` and `System.arraycopy`.** `copyOf`, `copyOfRange`, `fill`, `equals`, `hashCode`,
  `deepEquals`, `deepHashCode`, `binarySearch`, `toString` and `deepToString` (not of float or
  double elements, above) of primitive and `String` arrays, `System.arraycopy` between
  evaluator arrays.
- **`MessageDigest`** for SHA-224, SHA-256, SHA-384, SHA-512, SHA-512/224 and SHA-512/256
  through `sha2`, with `update`, `digest` and `reset`.
- **`java.util.Objects`** `equals`, `hash`, `hashCode` of evaluator values with a defined hash,
  `isNull`, `nonNull`, `requireNonNull` and `requireNonNullElse` of a proven non-null value,
  `checkIndex`, `checkFromToIndex` and `checkFromIndexSize` in range (out of range refuses),
  `toString` of a string.
- **`android.*`** members emulated as exact ports of AOSP code, each citing the AOSP file and
  tag it was read from, and only for the inputs that fix the result (every member of the
  plugin's `AndroidApiHandler` that is not in its `RANGES` table, among them
  `Color.argb`/`rgb`/`red`/`green`/`blue`/`alpha`, `TextUtils.isEmpty`/`getTrimmedLength` and
  `indexOf`/`lastIndexOf` on a `String`, `View.MeasureSpec` arithmetic,
  `KeyEvent.getModifierMetaStateMask`, `ExpandableListView.getPackedPosition*`,
  `TextUtils.getCapsMode` only on its no-scan early exit, `PixelFormat.getBitsPerPixel` only for
  `UNKNOWN`, `AndroidCharacter.getMirror` only for ASCII, and the ports §10.2 lists; a member
  this design does not port is listed in §14 with its reason). An entry without a citation is
  not implemented. Device and clock getters are §11.

### 3.3 Bounds

Every JDK call, Rust or helper, is bounded by work, never by time:

- Size-driving arguments (`repeat`, `setLength`, `new byte[n]`, `pow`, `nCopies`, array copies)
  and results longer than 2^22 elements are refused (`MAX_SIZE_ARG` and `MAX_RESULT_LEN` of
  `ReflectiveJdkHandler.java:55`); the helper itself, which sandbox sessions share, stops at
  2^24. No array or string the evaluator builds exceeds
  `string-decrypt.max-table-size` elements.
- Regex calls fold only under §3.4's subset rule, and run under its read budget.
- An `Object` argument to a stringifying or hashing method (`append(Object)`,
  `String.valueOf(Object)`, `hashCode`) is refused when its class does not define `toString` or
  `hashCode` (identity-based output). Boxed values keep their wrapper type, so
  `append((Object) 'a')` is `"a"`; a boxed `Float` or `Double` is refused there (§3.2).
- Each call charges fuel: one unit plus one per element of every array or string argument and
  of the result, and, for each JDK object of the helper among them (§3.4), one per recipe step
  and per argument of each step. A call that Rust starts and hands to the helper (a non-ASCII
  parse, a case conversion outside ASCII) pays both charges, the Rust attempt's and the
  helper's. The charge is a function of the call alone, so a memo hit charges what the miss
  did and removing the memo changes no fuel count (§1.5).

### 3.4 The JVM helper

`tools/jdkhelper` is a few Java source files over `java.base` only, built by its own
`build.sh` with the `javac` on `PATH` (`--release 17 -Xlint:all -Werror`) like
`tools/javacheck`, and run as one persistent child process per run. Unlike `javacheck`, which
reads one JSON document per process, the helper reads and writes length-prefixed JSON frames,
each request carrying an id. Every request is self-contained: no handle survives from one
request to the next.

**What crosses.** A request names one whitelisted JDK member (class, name, descriptor), an
optional receiver and the arguments, all as values: primitives, strings (UTF-16 code units, in
the value form of `dexrs_plugin::json`, `docs/PLUGINS.md` §2), byte, char, int and long arrays,
and the JDK objects the member needs, described by the calls that build them (a `SecretKeySpec`
as its key bytes and algorithm, a `Cipher` as its transformation, mode, key and parameter spec,
a `BigInteger` as its two's-complement bytes). No class, object, bytecode or class name from the
APK crosses, and the helper never calls `Class.forName` on anything but its own whitelist. A
reply is a value of the same kinds, a refusal with its reason, or the JDK exception's class
(which the stage treats as a refusal, §3.1). A reply is a pure function of the request, of the
run's API range, which every call frame carries (see Protocol), and of the helper's identity
(JDK vendor and version). Every NaN the helper computes in a reply is canonical (0x7fc00000,
0x7ff8000000000000), as §3.2 asks of evaluator values. In the evaluator such a JDK object is
its description: it never becomes a fold value (§6.3), and a reference comparison of two of
them refuses (`identity`: `BigInteger.valueOf` caches, `RoundingMode` constants are shared).

**The whitelist** is a table in `tools/jdkhelper`. It is derived from the plugin's handlers but
holds only members that meet §3.1, each row citing the libcore files it was checked against,
and the helper enforces it itself, not only its caller: public members of public types only (a
public method declared by a non-public class, such as `AbstractStringBuilder`, is re-homed on
its public subtype), never `setAccessible`. Plugin entries that do not meet §3.1 are refused:
`hashCode` of `BigInteger` and `BigDecimal` (the API leaves the formula open, and libcore's
`java.math` is not OpenJDK's below API 31, a reason for refusing, §3.6, P14; the refusal is kept
from API 31 on, where libcore's is OpenJDK's); every member whose result is defined through
`Float.toString` or `Double.toString` (`BigDecimal.valueOf(double)`, and the members §3.2
lists); and `BigDecimal.doubleValue` and `floatValue` unless both implementations are shown to
round correctly. Four members whose home in §3.2's table is the helper are not in its
whitelist and are refused there (`helper-refused`), for the reasons §14 gives:
`Charset.contains`, `Random.nextGaussian`, `Cipher.getBlockSize` and `Cipher.update(byte[])`.

- `javax.crypto.Cipher` with symmetric transformations only, `init` in `DECRYPT_MODE` or
  `UNWRAP_MODE` only (encryption may draw a random IV), `SecretKeySpec`, `IvParameterSpec`,
  `GCMParameterSpec`, `Mac` and the digest algorithms other than SHA-2. A transformation, a
  `Mac` algorithm or a `MessageDigest` algorithm folds only when the helper's SunJCE accepts it
  and the tables of Android's `Cipher`, `Mac` and `MessageDigest` documentation list its
  algorithm, mode and padding at every API level from `min-sdk` to the class set's level. The
  helper carries those tables, citing their source and date. Availability on one side is not
  enough: the plugin's `CipherHandler` also lists `RC2`, `RC5`, `CAST5`, `BLOWFISH`, `CHACHA20`,
  `IDEA`, `SEED`, `ARIA`, `CAMELLIA` and `SM4`, SunJCE accepts modes such as `PCBC` and `CFB8`,
  and where the device lacks one the original throws `NoSuchAlgorithmException` there. The
  helper takes `Cipher` and `Mac` from the SunJCE provider and `MessageDigest` from SUN by name,
  so an extra provider on the host JDK changes nothing. An algorithm-only name folds only
  when it means the same transformation on both: `AES`, `DES` and `DESede` mean
  `/ECB/PKCS5Padding` on SunJCE and, from API 14, on Android's providers (§3.6, P10), so they
  fold as that transformation when `min-sdk` is 14 or more; every other algorithm-only name,
  and these below API 14, is refused.
- `BigInteger`, `BigDecimal` (exact operations without a `MathContext`, whose members are
  refused where releases differ, §3.6, P2; an operation whose default rounding differs between
  ART and OpenJDK is refused), less the refusals above.
- `StrictMath` transcendental methods. A `java.lang.Math` transcendental method (`sin`, `cos`,
  `tan`, `asin`, `acos`, `atan`, `atan2`, `exp`, `log`, `log10`, `cbrt`, `sinh`, `cosh`, `tanh`,
  `expm1`, `log1p`, `hypot`, `pow` with non-integral arguments) may differ from `StrictMath` by
  one ulp on the host JVM, and by no more on ART if §3.6, P15 holds; P15 is not confirmed, so
  such a call is refused (the row's fallback). Once it is confirmed, the call folds only when
  every constant it feeds is the same for `StrictMath`'s result s and for `Math.nextDown(s)`
  and `Math.nextUp(s)` (not `s ± Math.ulp(s)`, which skips the neighbour below a power of two);
  the stage evaluates the consumer three times, in a root call's evaluation only: a replay, a
  simulation, and an evaluation with more than one such result (whose neighbours could
  combine) refuse.
- Unicode-table methods of `Character` and `String` (`isLetter`, `isDigit`, `digit`,
  `getNumericValue`, `getType`, `getDirectionality`, `isAlphabetic`, `isUpperCase`,
  `isLowerCase`, `isIdeographic`, `isWhitespace`, `toUpperCase`/`toLowerCase` of code points and
  strings, `strip`, `isBlank`, `Normalizer`), only when every release from `min-sdk` on
  implements Unicode 6.0 or later (the helper carries each release's ICU and Unicode version,
  citing AOSP's `external/icu` tags; below that, every table method is refused; the first such
  API level is 14 (Android 4.0), and each release's version is cited, §3.6, P8), and only for
  code points whose answer is the same in every Unicode version from 6.0 to the helper JDK's.
  For each method the helper carries the code points for which a property the method reads
  changed in that span: general category; simple and full case mappings; numeric type and value
  (`digit`, `getNumericValue`); bidi class (`getDirectionality`); `White_Space`; `Alphabetic`
  (`isAlphabetic`); `Other_Uppercase` and `Other_Lowercase` (`isUpperCase` and `isLowerCase` read
  them since JDK 7); `Ideographic`. It refuses those and every code point unassigned in 6.0, all
  derived from the Unicode Character Database. A method whose ART implementation reads a
  different property from OpenJDK's, checked against libcore's `Character.java` and its ICU
  natives, is refused (`isUpperCase`, `isLowerCase`, `getNumericValue`).
- Regex methods (`matches`, `replaceAll`, `replaceFirst`, `split`, `Pattern`, `Matcher`) fold
  only in a subset both engines agree on: Android implements `java.util.regex` over ICU4C, the
  helper is OpenJDK, and the two differ on `\w`, `\d`, `\s` and `\b` (Unicode-aware in ICU), on
  POSIX and property classes, on the line terminators `.`, `^` and `$` respect, on set syntax
  and on `CANON_EQ`. A call folds only when (1) the input, the pattern and the replacement are
  printable ASCII (U+0020 to U+007E); (2) the pattern uses only literal characters, a backslash
  before a printable character that is neither a letter nor a digit, bracket classes of literal
  characters, quoted characters and ranges (no negation, no nested brackets, no `&&`, and no
  unquoted space, quote, `:` or `-` outside a range: ICU reads `[:digit:]` as a POSIX class),
  greedy and reluctant quantifiers, capturing and non-capturing groups nested at most 16 deep,
  alternation, and `^` and `$` without flags, with no `.`, no predefined, POSIX or property class
  (`\w`, `\d`, `\s`, `\b`, `\p{..}`), no back reference, no inline flag and no flag argument; a
  quantifier applies only to an atom that cannot match the empty string, and at most one
  alternative of an alternation can match it, so that every loop iteration reads the input;
  (3) the replacement uses only `$d`, one digit naming a group of the pattern and not followed
  by a digit, and backslash escapes, and every group it names stands outside every quantifier
  and takes part in every match (libcore reads one digit where OpenJDK reads as many as name a
  group, and below API 30 appends `"null"` for a group without a match); and (4) for `split`,
  `replaceAll` and `replaceFirst`, the pattern cannot match the empty string. The two engines
  agree on this subset, `$d` parsing and `split` included, from API 14 on (§3.6, P9). Such calls
  run in the helper over a character sequence that counts
  reads and refuses after 2,000,000 (`jdk/BoundedRegex`), so a catastrophic pattern is refused,
  not timed out. The other bounds are static, functions of the pattern's shape and the input's
  length only, so that no refusal depends on the machine: a pattern of at most 8192 characters
  and 1024 engine nodes; an input of at most 65,536 characters; (input length + 2) × nodes at
  most 2^20 (OpenJDK's recursion depth, on the helper's 512 MiB serve stack); and (input
  length + 2) × (quantifiers + alternatives + 1) × (2 + 3 × capture groups + 2 × quantifiers) at
  most 2^20 slots (ICU's backtrack stack, whose overflow past its default 2,000,000 libcore
  turns into a failed match). `Regex.java` in `tools/jdkhelper` states the grammar exactly.
  Rust's `split` case is §3.2. Every other regex call is refused.
- `KeyGenerator`, `SecureRandom`, unseeded `Random`, and every member that touches files, the
  network, time, the environment, system properties or the default locale are refused.

**Work bounds.** Beyond §3.3 and the regex bounds above, the helper refuses, as deterministic
refusals, `BigInteger` operands of more than 2^16 bits or results of more than 2^17 (`pow` and
shifts estimated before the call), `modPow` over more than 8192 bits, `BigDecimal` scales and
scale changes beyond 20,000, requests of more than 4096 recipe steps, and key material of more
than 4096 bytes. The evaluator refuses (`size`) before it sends a request past 4096 recipe
steps, and never appends a step to a recipe already at that bound.

**Availability** is decided once per run, before `plan()`, and only when `string-decrypt` is
enabled; otherwise the binary starts no helper, and `report.json` and the cache key record none.
`--jdk` names the JDK by its home directory or by its `java`, with the `javac` beside it (after
symbolic links are resolved); without it the binary takes `$JAVACHECK_JAVA_HOME/bin/java` when
that variable is set and not empty, else the `java` on `PATH`. `JAVA_HOME` is not consulted.
Both flags, or either twice, is a usage error (`docs/DECOMPILE.md` §12); a path that names no
JDK, given by `--jdk` or by the variable, is not: the run has no helper, and the reason goes to
standard error. The `dexrs` binary embeds the helper's sources (`include_str!`), compiles them
with the `javac` beside the chosen `java` into `$XDG_CACHE_HOME/dexrs/jdkhelper/<digest of the
sources and the JDK identity>/` unless that directory exists, starts the helper, checks its
version and runs its self-test (the `hello` and `self-test` frames, sent again at every
restart). When there is no JDK 17 or newer, the build fails, or the handshake fails, the run has
no helper and every helper call is not folded, as the fixed decision says. The helper JVM runs
with a fixed `-Xmx2g` and `-XX:+ExitOnOutOfMemoryError`, and without `JAVA_TOOL_OPTIONS`,
`JDK_JAVA_OPTIONS` and `_JAVA_OPTIONS` in its environment, so that no reply depends on the
machine's memory or the user's JVM options; it serves on a thread with a 512 MiB stack, and a
`VirtualMachineError` ends it (status 70), an infrastructure failure for the client. The result
(absent, or the JDK vendor and version) is written to `report.json` and is part of the cache key
(`docs/ARCHITECTURE.md` §4.10).

**Failures after the handshake.** Two classes, kept apart:

- A *deterministic refusal* is a reply: an exception thrown by the member (bad padding, wrong
  key, `NumberFormatException`), a budget or size cap, a transformation outside the whitelist.
  The call is not folded, the same way on every run, and the report counts it.
- An *infrastructure failure* is anything that is not a reply: a crash, a closed pipe, a
  malformed frame, a reply that misses the per-request deadline (60 s, see Protocol, so that
  only a hung helper reaches it; work is bounded by §3.3, not by the deadline). The client
  sends the request once and, after such a failure, at most three times more, each time to a
  newly started helper that has passed the handshake (a restart that fails counts as an
  attempt); if the last attempt fails too, the call returns `JdkFailure` and the stage returns
  `Fatal`. `plan` keeps the first such failure in `MethodId`
  order as the plan's fatal error (`StagePlan::fatal`, `docs/PLUGINS.md` §3.3), and
  `decompile_unit`, `decompile_units` and `export` return it before writing any output. The
  reply cache keeps every reply for the run, so a recomputation (§1.3) repeats only answered
  requests and cannot meet a new failure; `ir_of` still returns the error rather than assume
  it. An infrastructure failure never turns into "not folded", which would make the output
  depend on machine load.

**Protocol.** A frame is a 4-byte big-endian byte count followed by that many bytes of UTF-8
JSON; a count above 256 MiB is a malformed frame. A client frame is one JSON object with an
`id` and an `op`: `hello` or `self-test` (the handshake), or `call`, whose frame also holds the
`JdkRequest`'s members (class, name, descriptor, receiver, arguments) and `api` `{min, max}`,
the run's API range from `string-decrypt.min-sdk` to the class set's level (37, also under
`--framework <file>` and `--no-framework`, which record no level: the widest range is the
conservative one); the rules of this section that depend on the API level read it. A reply is
the `JdkReply`'s members with the request's `id`. `tools/jdkhelper/README.md` gives every field.
The helper refuses a frame of more than 2^24 JSON values or 2^20 objects and arrays while it
reads it, replying with the id the frame starts with, so that no frame runs its heap out. Since
the helper reads a frame whole before its own caps apply, the client refuses before sending a
request of more than 4096 recipe steps (`MAX_RECIPE_STEPS`), one holding a value of more than
2^22 elements (`MAX_VALUE_ELEMENTS`), and one of more than 2^23 elements
(`MAX_REQUEST_ELEMENTS`) or 2^18 values (`MAX_REQUEST_VALUES`) in all; a request within them
makes a frame inside the reader's budget. The client drains the helper's standard error
continuously into the run's log (the binary's standard error, each line as
`dexrs: jdkhelper: <line>`), so a full pipe never blocks the helper. Writing a frame has a
deadline of 60 s, and its reply one of 60 s from the moment the write completes; neither runs
while the request waits for the lock.

The client answers a call in this order. A request that fails `JdkRequest::check`, exceeds a
client cap or does not fit in a frame is refused without the helper, whatever the client's
state; the refusal is recomputed on every call, not cached. Otherwise a cached reply is served,
after a failure too. Otherwise, once one request has failed after its retries, the client
answers with that `JdkFailure` without contacting the helper; the plan's error is still the
first failing request in `MethodId` order among those that failed.

Replies are cached for the run by request. A hit charges the fuel the request's charge rule
gives (§3.3), so the cache changes no result. The process, its framing, its restart policy and
the cache live in the `dexrs` crate (the CLI), behind the `&dyn JdkOracle` trait of
`dexrs-plugin` (`docs/PLUGINS.md` §3.5); no library crate holds a process handle or a lock.

### 3.5 Locale

On Android, `toUpperCase()` and `toLowerCase()` without an argument use the device's default
locale (the plugin used `Locale.ROOT`, `jdk/StringHandler.intercept`, which a Turkish device
contradicts: `"title".toUpperCase()` is `"TİTLE"` there). They fold only when every code unit
is ASCII and none is U+0049 or U+0069; the result is then the same under every locale ART
tailors (`tr` and `az` map the dotted and dotless i, `lt` changes only letters followed by a
combining mark, and `el`, through ICU's `el-Upper` transliterator in libcore's `CaseMapper`,
drops Greek accents; these tailorings, and that no other locale changes an ASCII letter, are
confirmed from API 4, §3.6, P6). A no-argument case conversion
of any other string is refused. With a
constant `Locale` argument (`Locale.ROOT`, `Locale.US`, `Locale.ENGLISH`, ...) they fold under
that locale: in Rust for an ASCII string (only `tr` and `az` change an ASCII letter, U+0049 and
U+0069), otherwise in the helper with that locale; a Greek one is refused, since OpenJDK does
not drop accents. `String.format`, `toUpperCase` of a `char` (locale-independent, a table
method, §3.4) and every other locale-sensitive member without a constant locale are refused.

### 3.6 Platform facts to confirm

Some rules of this section and of §4.3, §6.4, §7.1, §7.3, §8.1 and §8.2 rest on facts about Android's releases
that this design states from documentation and memory, not from reading the sources named
below. Each row is to be confirmed against its source before the stage in its last column
relies on it; that confirmation, with the files and tags read recorded where the rule's
entries cite their sources, is part of that stage's acceptance (`docs/ROADMAP.md`, "Plugin
phase: stages and acceptance"). A row confirmed only from some API level on holds when
`min-sdk` is at or above that level. Until a row is confirmed, and wherever it does not hold,
its rule takes the fallback of the fifth column. A row marked *refusal only* justifies a
refusal: if it does not hold, no fold is wrong and only the stated reason changes. The
assumptions that no source can confirm are §4.1's, not this table's.

| # | fact | to be confirmed against | rule | fallback | stage |
|---|---|---|---|---|---|
| P1 | Below API 24, `Math.round(double)` is `(long) floor(x + 0.5)` and `Math.round(float)` is `(int) floor(x + 0.5f)` | libcore `luni/src/main/java/java/lang/Math.java` at the tags below API 24 | §3.1, §3.2 `Math` | every `round` refused when `min-sdk` is below 24 | 3 |
| P2 | For the members and inputs an entry folds, no release from `min-sdk` on computes another result than the versions the entry cites (for `java.*`, the Harmony-derived libcore below API 24 and the OpenJDK-derived one from API 24; for `android.*`, the AOSP tag it was read from) | the history of the entry's file (libcore, `frameworks/base`) across the release tags | §3.1, §3.2, §3.4 | the entry also cites each other version and refuses the inputs where the versions differ | 3 (Rust entries), 4a (helper whitelist) |
| P3 | The default charset is UTF-8 on every release | libcore's `Charset.defaultCharset` and `file.encoding` default at each tag | §3.2 `getBytes()`, `String(byte[])`; §13.3 | the forms without a charset are refused | 3 |
| P4 | `Charset.forName` accepts the same canonical names and aliases of the six charsets on every release | libcore's `Charset.forName` and the providers and ICU alias table it consults, at each tag | §3.2 charset names | only the names accepted on every release fold | 3 |
| P5 | Dalvik and ART round every `float` and `double` operation to its own width, round-to-nearest, with no extended precision, on every ABI | the Dalvik bytecode specification (source.android.com, "Dalvik bytecode") | §3.2 floating arithmetic | floating arithmetic and conversions are not folded | 3 |
| P6 | Of the locales ART tailors for case mapping, only `tr` and `az` change an ASCII letter (U+0049, U+0069); `lt` changes only letters followed by a combining mark; `el` drops accents through ICU's `el-Upper` | libcore's `CaseMapper.java` (and its form below API 24) and ICU's casing data, at each tag | §3.5 | ASCII case conversion folds only with a constant `Locale.ROOT`, `US` or `ENGLISH` argument | 3 (Rust), 4a (helper) |
| P7 | `Short.valueOf` and `Long.valueOf` return cached boxes for −128 to 127 on every release (the JDK 8 specification requires it; it does not bind the libcore below API 24) | libcore's `Short.java` and `Long.java` below API 24 | §6.4 cached ranges | those two types have no cached range: every such box is fresh | 3 |
| P8 | The first API level whose `Character` and `String` table methods implement Unicode 6.0 or later is 14 (Android 4.0), and each later release implements the Unicode version of its ICU | `external/icu` at each release tag, and libcore's `Character.java` for the methods that do not go through ICU | §3.4 Unicode floor; §14 | the floor is the first API level the sources confirm | 4a |
| P9 | ICU4C under libcore's `java.util.regex` and OpenJDK's engine agree on §3.4's subset, libcore's own `$n` replacement parsing included; Android's `String.split` agrees with the JDK for one literal character or an escaped metacharacter | libcore's `java/util/regex/` and `String.split` at each tag; ICU's regular expression documentation | §3.2 `split`; §3.4 regex | the subset shrinks to what is confirmed; `split` goes to §3.4 | 3 (`split`), 4a (subset) |
| P10 | On Android's providers `AES`, `DES` and `DESede` alone mean `/ECB/PKCS5Padding` on every release | the Conscrypt and Bouncy Castle sources in AOSP (`external/conscrypt`, `external/bouncycastle`) at each tag | §3.4 algorithm-only names | algorithm-only names are refused | 4a |
| P11 | ART's reflective access check (`VerifyAccess`, `art/runtime/reflection.cc`) and Dalvik's (below API 21) grant every access §8.2 (2) grants, grant a private member only to its declaring class (no nest access), and let `setAccessible(true)` succeed on a program member | those sources at each tag | §8.1 (1), `Field.get*`, `Constructor.newInstance` | for the access rule, §8.1 refuses unless `setAccessible(true)` ran on every path; for `setAccessible`, an evaluation that runs it refuses | 4b |
| P12 | `Method.invoke` with a `null` receiver for an instance method throws an unwrapped `NullPointerException` before it invokes the target, on ART and on Dalvik | `art/runtime/reflection.cc` (`InvokeMethod`) and Dalvik's `Method.invoke`, at each tag | §8.2 (3) | de-indirection requires a receiver proven non-null | 4b |
| P13 | *Refusal only.* ART checks finality in `Field.set` only for a field that is not accessible | `art/runtime/native/java_lang_reflect_Field.cc` (`VerifyFieldAccess`) at each tag | §4.3 | none: §4.3 already counts final fields as writable | 3 |
| P14 | *Refusal only.* ART's `Float.toString` and `Double.toString` match neither OpenJDK algorithm; libcore's `BigInteger` and `BigDecimal` `hashCode` are not OpenJDK's | libcore's `java/lang/` floating-point formatting and `java/math/` at each tag | §3.2, §3.4, §14 | none | 3, 4a |
| P15 | On every release from `min-sdk` on, each `java.lang.Math` transcendental method returns `StrictMath`'s result or one of its two neighbours | libcore's `Math.java` and its natives (bionic's `libm`), and the intrinsics ART's compilers emit for them, at each tag | §3.4 `Math` transcendentals | `java.lang.Math` transcendental calls are refused; `StrictMath` calls still fold | 4a |
| P16 | ART's and Dalvik's verifiers soft-fail an instruction that names a framework class, method or field missing on the device: it throws its linkage error when executed, and the rest of the class loads and runs | `art/runtime/verifier/method_verifier.cc` and Dalvik's `vm/analysis/CodeVerify.cpp` at each tag | §7.1 (the kept lookup guards the direct call), §8.2 | §8.2 de-indirects to a framework target only when the target and its class are in §3.1's API-level table at or below `min-sdk` | 4b |
| P17 | ART's and Dalvik's `Method.invoke` and `Constructor.newInstance` accept an argument exactly when the JDK's unboxing-and-widening rule does, and wrap every throwable of the target in `InvocationTargetException` | `art/runtime/reflection.cc` (`InvokeMethod`, `UnboxPrimitiveForArgument`) and Dalvik's `java_lang_reflect_Method.cpp` at each tag | §8.1 (3), (4); §8.2 (4), (6) | a primitive parameter accepts only its own wrapper type; §8.2 (6) uses only its first case | 4b |
| P18 | `sun.misc.Unsafe` has no member that yields a static field's offset or base, and its `objectFieldOffset` throws for a static field; `Atomic{Integer,Long,Reference}FieldUpdater.newUpdater` accepts only a `volatile` instance field of its kind; a `VarHandle` of a `final` field supports no write access mode. (Read 2026-11-12 for `objectFieldOffset`: libcore `libart` and `libdvm` at android-4.4_r1, `ojluni` at android-10.0.0_r1 and android-16.0.0_r1; `jdk.internal.misc.Unsafe` at android-16 has `@hide` `staticFieldOffset` and `staticFieldBase`.) | libcore `sun/misc/Unsafe.java` (`libart`, `libdvm`, `ojluni`), `java/util/concurrent/atomic/*FieldUpdater.java` and `java/lang/invoke/VarHandle.java` at each tag | §4.3 narrowed `Unsafe`, updater and `VarHandle` writes | such a write is an untrusted write of every field of the classes its object operand may denote, static ones included | 4b |
| P19 | ART's and Dalvik's `Class.getMethod`, `getDeclaredMethod`, `getField`, `getDeclaredField`, `getConstructor` and `getDeclaredConstructor` throw nothing for a member of the public SDK the class has on the device, given a non-null name and parameter types; `AccessibleObject.setAccessible(true)` sets the handle's flag and nothing else on every member but a constructor of `Class`, `Method` or `Field` | libcore `Class.java` and `AccessibleObject.java` (`luni`, `libdvm`, `libart`, `ojluni`) and art `hidden_api` at each tag | §7.1 framework lookups, §7.3 reflective scaffolding, §8.1 `setAccessible`, §8.2 (6) | a framework lookup is never removed and `setAccessible(true)` on a framework member refuses | 4b (P4c) |

**Status (2026-11-12).** Stage 3 read the AOSP tags android-1.6_r1 to android-9.0.0_r1 and
API 37's SDK sources, recorded with the files in `dexrs-deobf`'s `platform::ROWS` and
`jdk::CITATIONS`; stage 4a read the tags android-4.0.1_r1 to android-17.0.0_r1, the same SDK
sources and `api-versions.xml`, recorded in `tools/jdkhelper`'s `Whitelist.CITES` and `TAGS` and
in the comments of its `Unicode`, `Regex` and `Crypto` classes.

Confirmed: P1, P6 (Rust) and P7 from API 4; P3 and P9 (`split`) from API 9; P5; P8, with the
floor at API 14 (API 11 to 13 have no tag, and API 9 and 10 implement Unicode 5.2); P9 (the
subset, as narrowed in §3.4) from API 14, against libcore's wrappers at every tag and the ICU
User Guide, and differentially against ICU4C 78.3 (API 37) only, so that older ICU versions rest
on the documentation; P6 (helper) at every tag, `CaseMapper` tailoring `tr`, `az`, `lt` and `el`
only, which the helper refuses; P13 (refusal only) for ART at android-4.4, 5.0, 7.0 and 9.0,
without Dalvik's file, on which nothing depends; P14 (refusal only), `java.math` being OpenJDK's
from API 31 on, where the refusal is kept. P2 is confirmed in part: the Rust entries per group
at sampled tags (1.6, 2.2, 2.3, 4.0, 4.4, 6.0, 7.0, 9.0 and API 37), not at every release, each
group from the lowest tag read, below which `jdk::call` refuses with `Reason::Platform` (with
the default `min-sdk` 1, every group confirmed from a later level refuses); the helper whitelist
per family, with refusals where releases differ (the `isWhitespace` and `isSpaceChar` lists,
`isUpperCase`, `isLowerCase` and `getNumericValue`, the `hashCode` of `BigInteger` and
`BigDecimal` below API 31, `stripTrailingZeros` of zero, the `MathContext` members).

P10 is confirmed from API 14 (repair of plugin run P4, 2026-11-13), at the 22 tags of
`tools/jdkhelper`'s `TAGS` (android-4.0.1_r1 to android-17.0.0_r1): libcore's
`security.properties` and `javax/crypto/Cipher.java` (an algorithm-only name is looked up
alone and neither `engineSetMode` nor `engineSetPadding` runs), Conscrypt's
`OpenSSLProvider.java` (no `Cipher.AES`, `Cipher.DES` or `Cipher.DESEDE` at any tag), Bouncy
Castle's `AES`, `DES` and `DESede` mappings (an `ECB` class over the bare engine) with
`JCEBlockCipher`, `BaseBlockCipher` and `PaddedBufferedBlockCipher` (PKCS #7, which is PKCS #5
for 8- and 16-byte blocks), and `AndroidKeyStoreBCWorkaroundProvider.java` (no algorithm-only
name); the files and tags are in `Crypto`'s class comment. Below API 14 no tag was read and
algorithm-only names stay refused.

Stage 4b (plugin run P4) read its rows at sampled tags from android-1.6_r1 to
android-16.0.0_r1, not at every release, recorded with the files in `platform::ROWS`. Confirmed:
P11 from API 9 (below it an app could install a `SecurityManager` that refuses
`setAccessible`); P12, P17 and P18 from API 4; P16 from API 19 (Dalvik soft-fails a missing
method or field from API 8, and its missing-class case was read at android-4.4_r1 only).
Reading P12 found that ART's `InvokeMethod` initialises the target's declaring class before it
checks the receiver, which §8.2 (3) takes into account.

Plugin run P4c read P19 at android-2.3.7_r1, 4.0.1_r1, 4.4_r1 (`libdvm` and `libart`),
5.0.0_r1, 6.0.1_r1, 7.0.0_r1, 9.0.0_r1, 12.0.0_r1 and 16.0.0_r1 (libcore `Class.java`,
`AccessibleObject.java`), with art `runtime/hidden_api.h` at 9.0.0_r1 and 16.0.0_r1,
`hidden_api.cc` and `native/java_lang_Class.cc` at 16.0.0_r1 (and 9.0.0_r1 for the latter),
recorded in `platform::ROWS`: confirmed from API 9 (android-2.3.7_r1 consults a
`SecurityManager`, which no app can install from API 9, P11's reading); `setAccessible(true)`
refuses `Class`'s constructor from 5.0.0_r1 and `Method`'s and `Field`'s from 7.0.0_r1; the
hidden-API checks of API 28 on never deny a member flagged public SDK (`kAccPublicApi`,
whitelisted at 9.0).

On their fallbacks: P4 (only the six canonical charset names fold) and P15 (`java.lang.Math`
transcendentals are refused; `StrictMath` folds, Android's `external/fdlibm` being the same
source at every tag read, and API 23's Java
translations differing only for `atan2` of a NaN, refused when the range holds API 23).

## 4. Whole-program facts

The stage's `scan` and `merge` compute, once per program, from the lifted IR of every method
with code and from `dexrs-model` (xrefs, hierarchy, declarations view), the facts the
evaluator reads. Work runs in parallel over classes and is merged in `ClassId` order. Facts are
keyed by a field's resolved declaration (`resolve_field`) and a method's `MethodId`. The facts
never call the JVM helper: a `<clinit>` simulation or singleton construction that reaches a
helper member leaves that value unknown. The facts are therefore the same with and without a
JDK, and only `clean` can meet a helper failure.

### 4.1 Completeness

A method that cannot be scanned (its lift fails, a code item it could not decode included, or
its class's scan runs out of budget) is *unscanned*. The scan reads the lifted IR of every
method of every class, never the reverse-reference index, so no `MAX_SITES` truncation hides a
write. If any method is unscanned, no field of the program counts as immutable, junk or
parity-only, and no table, scalar, pool, singleton or instance string is recorded: the method
may write any field by reflection, so what Java access lets it reach does not bound what it
writes. The report lists the unscanned methods and counts the fields and classes
they disabled, so the cost of one unscanned method is visible.

The stage rests on four assumptions that no scan can check, and on a fifth unless the option
`trust-statics` is off. The report header states those that hold for the run:

- Native code and JNI write no field the facts treat as immutable, and create no instance of a
  program class without running one of its constructors (`AllocObject`), which §4.7 relies on.
- Code loaded at run time (`DexClassLoader`, `PathClassLoader`, `InMemoryDexClassLoader`,
  `DexFile.loadDex`) writes none either and calls nothing the facts do not see. The report
  lists the methods that construct such loaders or call `loadDex`, since a packed APK's payload
  can write any field the facts treat as immutable.
- The program does not observe the identity of a string the stage folded outside the method
  that folds it (§6.4).
- The program observes no effect of a framework class's initialisation other than its
  linkage errors, so running or skipping it changes nothing: the application cannot order or
  observe framework class initialisation in practice. A framework class's initialisation
  therefore counts as init-pure (§4.2). What depends on this: every removal under §7.1 of an
  instruction that starts a framework class's initialisation not already guaranteed at the
  site, or whose evaluated path starts one, for which (c) then rests on this assumption (a
  dead-pure `sget` of `StandardCharsets.UTF_8`, a box `valueOf`, a dead builder's
  `new-instance`, a framework query, and the folded-calls sweep of §7.3 removing a call whose
  path first touches `Cipher`, `SecretKeySpec` or `StandardCharsets`, which the crypto and
  StringFog `does-not-contain` rows need); and every program class whose
  init-purity rests on a run that initialises a framework
  class, with the scratch objects (§5.2), singletons (§10.6) and removals that init-purity
  allows. Folds that replace uses and keep the instruction (§6.2) do not otherwise depend on it.
  The report counts the removals and init-purity decisions that rest on it (§12.3).
- With `trust-statics` (on by default): the program does not tamper with its own statics
  through code the facts cannot resolve. Precisely, three rules that the strict facts apply
  are not applied: (a) a reflective, method-handle, `VarHandle`, `Unsafe` or field-updater write
  whose target field does not resolve (§4.3, after its sound narrowings) writes no static field
  of the program; (b) a reflective lookup whose field does not resolve obtains no static array of
  the program (§4.4); (c) a framework call that §4.2's first bullet treats as a possible callback,
  when it runs during a class's initialisation, calls back into no program code that reads that
  class's statics, so its callback edges are not followed when computing `during(D)` (§4.2) or
  §4.6 rule 3's search; they still decide init-purity and §7.1. A write or lookup resolves
  when it reaches exactly one program field or none, through holders (§4.3) too; one narrowed
  to a set of fields by name does not.
  Each rule is the jadx plugin's own, which ignored reflection and initialisation order; the
  design measured why it is needed (`docs/notes/trust-statics-2026-11-12.md`): with the
  strict rules, one gson `Field.set` on a field of an unknown class, one protobuf `Unsafe`
  write or one `Cipher.init` in a `<clinit>` disables every table, pool and scalar of the
  program, which held for 1,694 of 1,809 packer samples and for both applications of the apk
  test, while no sample read violated the assumption. A program violates it only on purpose:
  rewriting or leaking its own static tables through reflection whose names it computes at run
  time, or reading a half-initialised table from a framework callback during initialisation.
  Then folds that rest on it are wrong; `trust-statics=false` gives the strict rules. Instance
  fields (§4.7) are outside it. The report counts the static values recorded and the reads
  admitted only because of it (§12.3).

### 4.2 Class initialisation

The *init graph* has an edge from each method to every method it may call
(`possible_targets`, which over-approximates virtual and interface calls) and from every
instruction that can initialise a class (`new-instance`, `sget`, `sput`, `invoke-static`,
`Class.forName` with initialisation, a resolved reflective static access) to that class's
`<clinit>` and to the `<clinit>`s of the superclasses and the superinterfaces with default
methods that its initialisation initialises (JLS §12.4.1). It also has these edges:

- From every call to a framework member that receives, as its receiver or an argument, a
  reference of a type §3 does not model as an evaluator value, or of a type some program class
  extends or implements (strings, builders, boxes, arrays of primitives or strings, `Class`
  values and the JDK objects of §3.2 and §3.4 are modelled; a program class, `Object`, a
  collection, a map and an array whose element type is not modelled are not): to every program method that overrides a framework method, since the framework may
  reach a program object through it (`Collections.sort(list)` calls the elements' `compareTo`,
  `TreeMap.put` the map's comparator); and to the constructors and `<clinit>` of every program
  class, since the framework may also instantiate a program class by name from data the facts
  do not see (`ServiceLoader` providers, the views `LayoutInflater` builds from layout
  resources, `Parcelable` creators). The second case covers program subclasses of modelled
  classes that are not final (`Random`, whose `nextInt` calls the override of `next`;
  `BigInteger`; `MessageDigest`) and program implementations of `CharSequence` or
  `Comparable`. A reference that may be a `Class` also counts as an unresolved reflective
  invocation (next bullet) on the classes it may denote (`ServiceLoader.load`, `Enum.valueOf`).
  A member §3 models as making no callback (`java.lang.Object.<init>`, the modelled framework
  constructors of §3.2, `Object.getClass`, and `Class.getName`, `getSimpleName`,
  `getCanonicalName`, `getTypeName`, `isInstance`, `isAssignableFrom`, `getModifiers`,
  `isArray`, `isInterface`, `getComponentType`, `getSuperclass` and `getInterfaces`, which run
  no program code and initialise no class) adds no edge and, for a `Class` reference, counts as
  no reflective invocation. A modelled constructor counts so only when every parameter it
  declares has a type no program class can extend; otherwise this bullet's rule decides from
  its arguments' types (`new StringBuilder(cs)` with a program `CharSequence` may call
  `cs.length()`). Every `invoke-custom` has an edge to its implementation method,
  since the framework may call it back.
- From a reflective or method-handle invocation whose target the facts cannot resolve from
  `const-string` names and `const-class` values (`Method.invoke`, `Constructor.newInstance`,
  `Class.newInstance`, `MethodHandle.invoke`, `invokeExact`, `invokeWithArguments`, and
  `invoke-polymorphic` on a handle that is not a `const-method-handle`) to every method of every
  class its `Class` value may denote, and to their `<clinit>`s. A `const-class` denotes one
  class, `getClass()` on a value of static type T denotes T and its subclasses, and anything
  else denotes every class, as for writes in §4.3. A `Class.forName` with initialisation whose
  name is not a `const-string` has an edge to every `<clinit>`. The facts run on lifted IR
  before anything folds (§1.3), so in obfuscated code most lookups are unresolved here; the
  report counts the classes whose `during(D)` such an edge enlarges and names the instruction.
- From an unresolved reflective field access (`Field.get*` and `Field.set*`, not `setAccessible`
  or `getName`) and from `Unsafe.allocateInstance`, which initialise the class they reach: to
  the `<clinit>`s of the initialisation of every class the `Field` or the `Class` argument may
  denote (every `<clinit>` for an unknown one), whatever the receiver. The report counts these
  enlargements with those of unresolved reflection.

The *initialisation* of a class D runs the `<clinit>` of every superclass and every
superinterface with default methods not yet initialised (JLS §12.4.2 step 7), then D's own, and
D is in progress throughout. `during(D)` is the set of methods reachable in the init graph from
all of those `<clinit>`s. The graph and the sets are computed once, in `ClassId` order. A set
is computed only for a class with a recorded static (§4.6 rule 2 is its only reader) and holds
at most 4,096 methods; past that, when the search reaches an unscanned or native method or an
edge to every class, and for every other class, D's initialisation counts as possibly running
every method. With `trust-statics` (§4.1, rule (c)) the search does not follow the first
bullet's callback edges (`Edge::Callback` and the maybe-callback edges of open modelled types);
the reflective-invocation and reflective-field-access edges of the other two bullets are
followed as before. Init-purity, below, never uses `during(D)` and keeps every edge.

A class's initialisation is *init-pure* when the evaluator runs each `<clinit>` it starts, in
the order of JLS §12.4.2 step 7 (a missing one counts as pure), to normal completion with no
refusal, and the only effects of those runs are: stores into the initialised classes' own
statics and into objects and arrays the run allocated; `new-instance` of a class whose
initialisation is init-pure or already guaranteed, its constructor run by the evaluator; and
`java.lang.Object.<init>`. Every framework member the runs name must be in §3.1's API-level
table at or below `min-sdk`, since an older device would throw a linkage error there. A run that
would read a static outside the facts (§5.2) or reach a helper member is a refusal, so
init-purity is the same with and without a JDK. A framework class's initialisation counts as
init-pure: the class set holds no code to run, the stage assumes the program observes no effect
of it (§4.1), and §3.1's API-level table covers the linkage error. By this rule
`StringFog` (`IMPL = new StringFogImpl()`), `obf.Api` (`IMPL = new Unfog()`), `op.Sbox`
(`INSTANCE = new Sbox(new int[2], false)`, whose constructor stores `this.t`) and `pool.Fog`
(`POOL = {"..."}`) are init-pure. Inside a run, the classes it is initialising count as already
guaranteed (JLS §12.4.2 step 3). Init-purity is decided once per class, in `ClassId` order, and
memoised; a class whose init-purity is being decided when another run reaches its
initialisation counts as not init-pure.

### 4.3 Writes and trusted writers

A field's *trusted writers* are: the declaring class's `<clinit>`, within its straight-line
prefix (§4.5); its class-init helpers (§10.4); and, for an instance field, the declaring
class's constructors writing to their own `this`. The facts record every field with a write
(`sput`, `iput`, or a reflective or method-handle write) outside its trusted writers, starting
from `Program::field_writes` and confirmed on the lifted IR.

- A field named by a method handle (`handle_refs_to_field`) has an untrusted write.
- A resolvable reflective write (`Field.set*`, §8.1) is an untrusted write of its target. An
  unresolvable one is an untrusted write of every field, static or instance, final or not, of
  every class its receiver's `Class` value may denote (a `const-class` names one class;
  `getClass()` on a value of static type T names T and its subclasses; anything else names every
  class). ART checks finality in `Field.set` only for a field that is not accessible
  (`java_lang_reflect_Field.cc`, `VerifyFieldAccess`; refusal only, confirmed for ART, §3.6,
  P13), so a final field can be written after `setAccessible(true)`. The report counts the
  fields each unresolvable write poisoned, as it does for unscanned methods (§4.1), each field
  once per write however many of the write's sets reach it.
- A `Field` whose lookup (§8.1) resolves the class but not the member is narrowed by its name:
  `getDeclaredField` with a `const-string` name denotes only the fields of that name of the
  classes its `Class` value may denote, and `getField` those of these classes and their
  supertypes (of every class for a `getClass()` value, since a subclass's superinterface may
  declare it). `getFields` and `getDeclaredFields` denote every field of the classes. A
  denoted field of a framework class is no field of the program.
- A value read from a *holder* denotes what the lookups stored into it denote. A holder is a
  static of type `Field`, `VarHandle`, `Atomic*FieldUpdater` or `long` (an offset) whose every
  store in the program is an `sput` in its own class's `<clinit>` straight-line prefix (§4.5),
  evaluated exactly or not, with no store by a class-init helper, no method handle naming it
  and no unscanned method in the program. The holders the facts use are the greatest set of
  such statics that no write reaches when every write is resolved through that set: before its
  `<clinit>` store a holder holds no lookup's result (a `null` handle, through which a write
  throws, or an offset no `objectFieldOffset` gave, for which `Unsafe` defines nothing), and the
  first write that could give a holder of the set another value would have had its target
  computed while every holder of the set held a stored value, so it is resolved through the
  set, which says it reaches none of them.
- An `Unsafe` write (`sun.misc.Unsafe` `put*`, `putOrdered*`, `putVolatile*`, `compareAndSwap*`,
  `getAndSet*`, `getAndAdd*`) whose offset is `objectFieldOffset(f)` for a `Field` f that
  resolves, directly or through a holder, is an untrusted write of f. One whose offset does not
  resolve is an untrusted write of every *instance* field of the method's value width (32 bits:
  `boolean`, `byte`, `char`, `short`, `int`, `float`; 64 bits: `long`, `double`; a reference for
  the `Object` members; any for `copyMemory` and `setMemory`) declared by a class its object
  operand may be an instance of (the operand's static type T, T's superclasses and T's
  subclasses; every class when T is `Object` or an interface). A raw-address member (its first
  parameter a `long` address, no object) writes no field. An unresolved write writes no static
  field: Android's `sun.misc.Unsafe` gives no offset of a static field and `objectFieldOffset`
  throws for one (§3.6, P18), and `Unsafe` defines no result for an offset not obtained from
  `objectFieldOffset` or `arrayBaseOffset` of the object's own class, which the stage does not
  preserve. If the program names `staticFieldOffset` or `staticFieldBase` (an invoke of either
  on any `Unsafe` class, a method handle to one, or a `const-string` equal to either name), the
  rule also covers every static field. Writes into array contents are §4.4's.
- An `Atomic*FieldUpdater` write (`set`, `lazySet`, `compareAndSet`, `weakCompareAndSet`,
  `getAndSet`, `getAndAdd`, `addAndGet`, `getAndIncrement` and the other updating members)
  through an updater whose `newUpdater` resolves (`const-class` and `const-string` arguments,
  directly or through a holder) is an untrusted write of that field; otherwise of every
  `volatile` instance field of the updater's kind (`int`, `long`, a reference) declared by the
  classes its `Class` argument may denote, narrowed by a `const-string` name. `newUpdater`
  accepts no static and no non-`volatile` field (§3.6, P18).
- A `VarHandle` write access mode through a handle whose lookup resolves is an untrusted write
  of its field; otherwise, for a handle from `findVarHandle`, of every non-`final` instance
  field, and for one from `findStaticVarHandle`, of every non-`final` static field, of the
  denoted classes, narrowed by a `const-string` name; a handle of unknown origin, of every
  non-`final` field of the program (§3.6, P18). Array-element and byte-view handles write
  array contents (§4.4).
- `MethodHandles.Lookup.findSetter`, `findStaticSetter`, `findVarHandle`, `findStaticVarHandle`,
  `unreflectSetter` and `unreflectVarHandle` are untrusted writes of every field of every class
  their `Class` argument, or their unreflected `Field`, may denote, recorded at the lookup site
  so that invoking a handle that is not a `const-method-handle` need not poison every field.
  `findGetter`, `findStaticGetter`, `unreflectGetter` and the `VarHandle` lookups are
  reflective lookups of those classes (§4.4). A `find*` with a `const-string` name resolves as
  Android's `Lookup.findFieldOfType` does (the class, then its superclasses, at any access, no
  interfaces); one that does not resolve denotes the fields of that name of the class and its
  supertypes (of every class for a `getClass()` value). A `find*` whose name is not a
  `const-string` takes a computed name (§4.7).

At stage 3, before §8.1's resolution and the narrowings above, a single `Unsafe`, `VarHandle`
or `Atomic*FieldUpdater` write, or an unresolvable `Field.set*` whose `Class` value is unknown,
poisoned every field, and both applications of the apk test recorded no static value. The
narrowings keep library `Unsafe` and updater writes (protobuf-lite, kryo, kotlinx, guava,
`androidx.concurrent`) off static fields soundly; a `Field.set*` on a field of a class the facts
cannot name (gson's reflective adapters, `getDeclaredFields()` of a computed class) still denotes
every static field, which only `trust-statics` (§4.1, rule (a)) sets aside. Init-purity does not
depend on these writes.

### 4.4 Static arrays

A static array field's reconstructed contents (§4.5) may be folded only if, in every method of
the program, every value read from the field reaches only: an `aget` of a primitive or `String`
element; `array-length`; an `aget-object`, traced in turn for a nested array; or an argument of
a JDK member on the read-only list (`isReadOnlyArrayConsumer`, `Eval.java:568`:
`Arrays.copyOf*`, `Arrays.equals`, `Arrays.hashCode`, `Arrays.toString`, `deepToString`,
`binarySearch`, `String(char[], ..)`, `String(byte[], ..)`, `String.valueOf(char[])`,
`String.copyValueOf`, `BigInteger(byte[])`, `System.arraycopy` as its source,
`MessageDigest.update`, `Cipher.doFinal` as input, `Base64` encoders and decoders). Values are
traced through phis and check-casts. Any other use makes the field mutable: `aput`, a return, a
store into a field or array, an argument of any other call (program methods included, which the
plugin's `fill(KEY)` case shows can write it from `<clinit>` itself), `filled-new-array`,
`throw`, `monitor-enter`, a reference comparison. So does any access by method handle or by a
resolvable or unresolvable reflective lookup of the field (§4.3), an unresolvable one narrowed
by class and `const-string` name as §4.3 narrows writes; with `trust-statics` (§4.1, rule (b))
a lookup whose field does not resolve makes no static array mutable.

The rule applies to the array, not to one field. When several fields hold the same array (the
simulation records which do, §4.5), a use that makes one of them mutable makes all of them
mutable, and so does a disallowed use, anywhere in `<clinit>` or its init helpers, of a value
that holds the array; the writes of the prefix that §4.5 evaluates exactly are allowed there,
a program method call never is.

### 4.5 Tables, scalars and pools from `<clinit>`

Each class's `<clinit>` is simulated over its *straight-line prefix*: the instructions before
the first branch, switch, return, throw or backward-branch target (`Eval.straightLineEnd:1736`,
which scans the raw instruction list and ignores try ranges). On the IR, the prefix starts at
the entry block and follows normal edges only. It continues through a block's single normal
successor while that successor has no other normal predecessor and is not a loop header, and
stops at the first `If`, `Switch`, `Return` or `Throw`. An instruction with a catch edge ends
the prefix, before it, unless one of these holds:

- The simulator evaluates it exactly: a modelled operation over known values, which on the
  simulated path does not throw. This case applies to the prefixes the simulation runs (of a
  `<clinit>`, a class-init helper and a singleton `<clinit>`), not to a constructor's (§4.7),
  which nothing simulates. An unmodelled call never meets it. A call to a class-init helper
  (§10.4) meets it only when the helper's own prefix runs to the helper's return and every
  instruction of that prefix that can throw is evaluated exactly (a modelled operation over
  known values), whether or not it has a catch edge of its own. Otherwise an exception the
  helper throws before a store it is credited with reaches the call's handler, and when that
  handler completes normally the class is initialised without the store.
- No handler it reaches can complete normally: every path from each of them ends in a `throw`.
  In a `<clinit>`, a class-init helper (whose call in `<clinit>` is in the prefix only by this
  case or by the first case's rule for helper calls) or a singleton `<clinit>`, a throw there
  fails the class's initialisation, every later access to the class throws
  `NoClassDefFoundError`, that access stays (§6.2), and no fold is observed. In a constructor, a throw there fails the
  construction, and the instance whose field §4.7 folds is never returned to anyone: §4.7
  keeps `this` from escaping before the store and excludes classes with a finaliser. An
  instruction of a constructor's prefix before the store whose catch handlers can reach a use
  of `this` other than as the object of a `check-cast` (a handler that reads the field, or
  publishes `this`, before it rethrows) makes the constructor establish no field, as an escape
  of `this` does.

Handler blocks are never in the prefix. The same definition gives the prefixes of class-init
helpers (§10.4), constructors (§4.7) and singleton `<clinit>`s (§10.6). `op.Guarded.init$0`
does all its work inside a `try` whose handler rethrows; its prefix runs to its return. In
`static { try { init(); Y = "b"; } catch (Throwable t) { log(t); } }` the unmodelled `init()`
has a handler that completes normally, so the prefix ends before it and `Y` is not recorded.
Nor does `static { try { init$0(); } catch (Throwable t) { } }` with
`init$0() { foo(); Y = "b"; }` record `Y`: the call meets neither case.

The simulation follows `const`, `new-array`, `fill-array-data`, `aput` with resolved index and
value, `filled-new-array` of `String`, `sput`, moves (already gone in the IR), the char-pool
idiom (`"..".getBytes(cs)` then `ByteBuffer.wrap(..).asCharBuffer().get(char[], off, len)`,
big-endian), class-init helpers in place (§10.4), and the pure calls the Rust side of §3.2
evaluates. A value is forgotten when anything redefines it. An array is tainted, with every
field holding it, when it is passed to a call other than a member of the read-only list (§4.4)
or an exact framework writer (below), written at an unresolved index or with an unresolved
value, stored into another array or object, or written through a value that an unmodelled call
returned. A framework call the simulation evaluates exactly may take a tracked array only at a
parameter the member writes without keeping it, with a result that cannot alias it, and only
before the prefix's first inexact write (below): the destination of `CharBuffer.get(char[], ..)`,
`ByteBuffer.get(byte[], ..)`, `String.getChars` and `System.arraycopy`, and the array of
`Arrays.fill`. That is the char-pool idiom's `get`; its `ByteBuffer.wrap` wraps the bytes
`getBytes` returned. A view that keeps the array (`ByteBuffer.wrap`, `CharBuffer.wrap`) taints
it, and a program method never writes a tracked array without tainting it (§4.4's `fill(KEY)`).

A simulated value must not be stale. The first prefix instruction the simulation does not
evaluate exactly and that may write memory (an invoke, `sput`, `aput`, `iput` or
`fill-array-data`) starts a stale region: every value computed from a memory read after it
(`aget`, `array-length`, `iget`, `sget`, an invoke) is unknown, an array written there with such
a value is tainted, and a static whose last store was not evaluated exactly is unknown, since
its simulated value is an earlier one. Once the simulation may have read an own static that has
an untrusted write (§4.3), such as a store by a superclass's `<clinit>` the simulation did not
see, every value that settles at or after that read is dropped; a value settles at its last
store, an array also at the last instruction that may write an array, and a read counts where
the prefix, an entered helper or a method of the class the simulation evaluated makes it, or at
the first point from which code of another program class may read the static. The rule is
conservative: in `A = 5; Log.d(..); B = A + 1;` `B` is unknown although `A` is trusted.

Beyond the prefix the simulation records nothing, but it still visits every instruction of
`<clinit>` and of the init helpers it entered, handler blocks included. An `sput` makes its
field mutable (`poisonField`). An `aput` or `fill-array-data` on an array the simulation
tracks, or any use of a value holding it that §4.4 does not allow, taints the array together
with every field holding it (the plugin's `uncertain` flag). The result per field is a constant
scalar, string or one-dimensional array of primitives or strings; arrays longer than
`max-table-size` are not recorded.

A static field that no instruction stores to keeps its `static_values` entry (§10.5).

### 4.6 Constant static reads

A read of static `D.f` at site S folds to D's reconstructed value only if all of the following
hold:

1. `D.f` has no untrusted write (§4.3), and an array's contents pass §4.4.
2. S cannot run while D is being initialised: S is not in `D.<clinit>` and S's method is not in
   `during(D)` (§4.2). This excludes a read before the store in `<clinit>`, a read in a method
   `<clinit>` calls, and a read reached through a circular initialisation (D's `<clinit>`
   initialises E, whose `<clinit>` calls back into code that reads `D.f`).
3. For a `String` field, the store lies in the straight-line prefix, and no call in the prefix
   before the store can reach code that reads the field (the same rule as tables; the plugin
   scanned the whole `<clinit>` in offset order, `Eval.buildStaticStringFields:1540`, so
   `if (c) S = "a";` recorded `"a"`).

Inside `D.<clinit>`, values that its own SSA def-use chains prove fold, as in any other
method, and so does a read of one of D's own statics (`sget`, an `aget` of an array it holds,
or an `aget` through a local `new-array`/`filled-new-array` already stored into one of D's own
statics and not escaped elsewhere before the read) at an instruction of the straight-line prefix
that the simulation of §4.5 evaluated
exactly: it folds to the value the simulation held at that instruction, provided the field has
no untrusted write (§4.3, or §4.1's fifth assumption) and the read lies before the first point
from which §4.5's stale-region rule drops simulated values. A call that the simulation did not
evaluate (a decryptor needing the JVM helper, which the facts never call, or a framework call)
does not end that exact region for D's statics when the facts prove it cannot write them: it is
not a trusted writer, the fields have no untrusted write, and no array D's statics hold reaches
it (§4.4), so a callback that wrote them would be an untrusted write or a §4.4 violation. Past
the prefix's first inexact memory write, a read counts only when its value and its index are
computed from constants, arithmetic, casts and reads of D's own statics and their arrays, and
it then folds as the reads before that write do. An `sget` of an array static is recorded only
where no later prefix instruction can write that array (an `aput` or `fill-array-data` on it
or on an array the simulation does not know, a call taking it or an unknown argument, a
class-init helper's call), and the stage reads an element from it only where nothing between
the two, in one block, may write memory; an element read the facts record folds from its own
value. Reads are recorded at `<clinit>`'s own instructions, not inside the class-init helpers
it enters. This is how `com.mistral.jon`'s classes read their own key table while their
`<clinit>` builds their other statics
(`static { a = new long[132]; ...; b = z.bdh.a(new byte[]{(byte) (a[3] ^ 0x..), ..}); }`):
measured, 2,208 of the 2,224 `^` operators left in its package with the three rules of §4.1
relaxed are such reads. The facts record these values per instruction for the stage
(`EvalFacts`, the `clinit_reads` of stage 4b).

Such reads inside the class-init helpers a `<clinit>` enters (§10.4) are not recorded; this is
open. Recording them needs the simulation to keep each entered helper's frame and the
instructions it executed (it interprets a helper inside the evaluator and keeps only
`<clinit>`'s frame); the reads recorded per helper and instruction under the same exactness
and staleness rules (the helper's prefix evaluated exactly, the helper called exactly once
from `<clinit>`'s prefix and run again nowhere, that call before the prefix's first inexact
memory write, and §4.4's conditions on the arrays its reads go through); and the stage to read
them in the helper as it does in `<clinit>`. Measured at plugin run P4c's gate, with the plugin,
the JVM helper and `min-sdk` 21: the package `com/mistral/jon` keeps 836 `^` operators (836 at
P4, and at plugin run P5's gate).

### 4.7 Instance `String` fields

A read `x.f` of an instance `String` field folds to a constant only if: `f` is final; `f` has
no untrusted write (§4.3); nothing outside the declaring class's constructors stores it; every
constructor of the class stores the same constant into its own `this.f` within its
straight-line prefix (§4.5), before any call that can receive `this` and before any read of
`f`, or delegates through `this(..)` to one that does. The superclass constructor call is such
a call unless every constructor of the chain it runs, up to `java.lang.Object.<init>`, is a
program constructor that uses `this` only as the object of reads and stores of its own class's
fields and as the receiver of the next constructor's call, or `java.lang.Object.<init>`
itself; then `this` escapes nowhere before the store, and a construction that throws before
it leaves no instance anyone can read (§4.5). The read site cannot run before that store (it
is not in a constructor of the class before the store, and its method is not reachable in the
init graph, unresolved reflection included (§4.2), from any superclass constructor). The class
and its supertypes do not implement `java.io.Serializable`; no class an instance can have (the
class, its superclasses and its program subclasses) declares a `finalize()` other than
`Object`'s, since a finaliser can read the field of an instance whose construction threw
before the store; no `const-class` instruction names the class or a subclass; no `Class.forName`,
`ClassLoader.loadClass` or reflective lookup in the program takes a name that is not a
`const-string` (the facts are computed before `clean` folds anything, §1.3, so a computed name
may denote this class, and `Unsafe.allocateInstance`, Gson and similar libraries create
instances from such a `Class` without a constructor); and no `const-string`
(`xrefs_to_string` has a site) equals the dotted binary name (`a.b.C$D`) of the class or of a
program subclass. Pool names
that only `field_id`, `method_id` and `type_id` entries reference do not count. Otherwise
instance-field reads are not folded. The plugin's own check
(`Eval.buildInstanceStringFields:1408`) scanned each constructor in offset order and checked
none of the path, delegation, early-read or serialization conditions.

### 4.8 Junk and parity-only statics

The plugin's `JunkStaticScan` is ported: a forward may-taint dataflow over each method's CFG
(normal and exception edges, states recorded only once converged) tracks which statics a value
may come from and its parity as a small set of GF(2) forms. A value reaching anything but
arithmetic, a store into a static, or a parity test (`if-eqz`/`if-nez` on `x % 2` or `x & 1`
with known forms) observes its statics.

Whole-program, the candidates are the private statics of primary classes that some `sput` of
the program stores, that no reflective, method-handle, `Unsafe`, `VarHandle` or
`Atomic*FieldUpdater` write may reach (§4.3's bullets, resolvable or not, including the fields
an unresolvable `Field.set*` may denote; such a write stores a value of unknown parity), that no
method handle names, and that no reflective lookup may obtain (§4.4: one resolved to the
static, or an unresolved one whose set reaches it; the lookup's `Field.get*` observes the
static where the dataflow cannot see it). With `trust-statics` (§4.1), rule (a) applies (an
unresolved write reaches no static) and rule (b) extends to these statics (an unresolved lookup
obtains none of them); `EvalFacts::kind_trust` records the rule a classification rests on. If
any method is unscanned there is no candidate (§4.1). A *parity-only* static is a candidate
never observed whose values flow only into other parity-only statics; a *junk* static is
parity-only, never parity-tested, and its values flow only into other junk statics. The parity
invariant is the greatest fixpoint, over the parity-only statics of an integral type, of
"initial parity joined with the parity of every stored form". The initial parity is that of
the static's encoded value (§10.5), even without one; when the class's `<clinit>`
straight-line prefix stores an integral constant into the static as its first store there,
evaluated exactly, before any read of the static and any code that may read the class's
statics in that prefix (§4.5's read positions), and no method that may run during the class's
initialisation other than `<clinit>` reads the static (`during(D)` with every edge of §4.2
followed), the constant's parity replaces it: no read can see the value before the store. (The
plugin scanned only methods with a static read, so it never saw a `<clinit>` that only stores:
`private static int $11 = 1;` compiled to a `<clinit>` store kept the default's even parity
there, and recording that store with the default would leave no invariant.) A static whose
value the facts record (§4.6) keeps that value and takes no kind; it stays in the fixpoint, so
the statics its values flow into keep their proofs. The facts record the kinds after
init-purity is decided (§4.2), so no init-purity run reads one. §4.1's first assumption
(native code and JNI) covers junk and parity statics too.

The evaluator reads a parity-proven static as `Par` of its parity and an integral junk static
as `Par` of unknown parity (§5.1), and skips its own stores into either while it evaluates. On
a `Par` it applies the plugin's transfer (`PureFold.Par.arith`): `add`, `sub` and `xor` give the
sum of the parities, `mul` and `and` their product (`x & 1` is exactly the parity bit), `or`
their disjunction; `x % k` of a `Par` by an even non-zero constant `k` keeps its parity, and is
exactly 0 for an even `x` when `k` is 2 or -2; `x << s` by a constant is `x` when `s` masks to 0
and even otherwise; negation and the integral conversions keep the parity and `not` flips it. A
value of unknown parity stays unknown through integral arithmetic and is never a divisor.
`if-eqz` and `if-nez` (and `==`, `!=` with the constant 0) are decided on an odd `Par`, which is
never zero. Every other use of a `Par` refuses (division, shifts right, `cmp`, the floating
kinds, any other branch, a return, a store outside the skipped statics, a JDK argument), so
the unknown rest of the value reaches no result. The cleaned IR keeps every store (§7.2).
Negative sites: `observedCounter`, `brokenParity` (opaque fixture).

The dataflow runs on SSA values: a phi joins its arguments (values that flow along exception
edges reach the handler's phis), an argument not yet computed over a back edge is the join's
identity, and only the converged values are recorded. A value keeps at most 8 parity forms
(`JunkStaticScan.MAX_FORMS`), and a form adds at most 64 statics; past either, or through an
operation that does not keep the low bit (division, shifts right, a shift left by a
non-constant, a product or bitwise operation of two non-constant forms), its parity is
unknown. It observes the divisor of an integer division or remainder (it decides whether the
instruction throws); a store into a field that is no program static observes the value;
integral negations, widenings and narrowings keep the parity, `not` flips it, a float or
double operation or conversion keeps the taint and no parity. A method of more than 60,000
instructions, whose fixpoint takes more than 2,000,000 instruction visits
(`JunkStaticScan.MAX_INSNS`, `MAX_STEPS`), or one of whose values may come from more than 64
statics (a chain of sums over many statics would make the fixpoint quadratic) is not
analysed: every static it reads is observed and every store it makes has an unknown parity.
The scan charges one unit per instruction and terminator visited in every round of the
fixpoint (§1.5).

## 5. The evaluator

The evaluator interprets IR bodies over constant inputs. It runs inside `clean` for one method,
and inside the facts for `<clinit>` simulation, init-purity (§4.2) and singleton construction.

### 5.1 Values

Evaluator values are: 32- and 64-bit integers; float and double bits; `null`; strings as UTF-16
code units; arrays with an element kind and a length, held by reference within one evaluation;
*scratch objects*, instances of a program class the evaluator allocated itself, with their
fields; boxed primitives, which keep their wrapper type; the JDK objects of §3 (builders,
`ByteBuffer` views, seeded `Random`, digests, cipher descriptions); `Class` values (a
`TypeId`); resolved reflective members (§8.1); `Par`, a parity-only value, of a known or an
unknown parity (§4.8); and *opaque* values.

A `Par` never leaves the evaluator: a return, an `aput` into an `Object[]`, an object
`filled-new-array` and a JDK argument refuse it.

An opaque value stands for an argument or receiver that the caller's IR does not prove constant
(a parameter, a non-constant expression) or for a framework static the evaluator does not model
(§5.2); it has the static type of what it stands for. It may be passed to a callee, stored into
a scratch object's field or into an evaluator array of a component type it may be cast to by
the rule below, read back, and returned as itself; an `aput-object` of it into any other
evaluator array refuses, since the original may throw `ArrayStoreException` there. Evaluator
arrays of references keep the component type their `new-array` or `filled-new-array` names.
Every other use refuses: arithmetic, comparison, branching on it, `check-cast`,
`instance-of`, `instance-get` and `instance-put` on it, `monitor-enter`, a JDK argument, an
`aput` into it, a call dispatched on it; except a `check-cast` that cannot fail whatever the
value: to `java.lang.Object`, or to a supertype of the static type the opaque value stands for
when the verifier enforces that type, that is a class the program or the class set declares
that is no interface, an array of primitives, or an array of such a class. ART's verifier
(`RegType::AssignableFrom`) and the JVM's (JVMS §4.10.1.2) let any reference be passed, stored
or returned where an interface, or an array of one, is declared, so an opaque value of such a
static type may be any object, and a cast of it may throw `ClassCastException`: it refuses, as
does a cast to a type the program and the class set do not declare. The cast gives the same
opaque value. `Method.invoke`'s conversion of an opaque argument to a reference parameter
(§8.1 (3)) and an `aput-object` or `filled-new-array` element of one follow the same rule. An
instance call whose receiver is opaque is interpreted only when dispatch does not depend on
the receiver (§5.3). A folded value is never opaque (§6.3). This is
the plugin's `TypeMap.UNRESOLVED` (`PureFold.java:288`, `:649`; `ObjectEvaluator.java:697`): it
lets overhaul `viaFinal`'s `f.code()` fold with `f` a parameter, and the crackme's decoders
fold although each takes `System.out` or `System.err` as an argument it ignores. The evaluator
records each opaque value that an interpreted instance call used as its receiver (§5.3), at any
depth, together with the argument or receiver of the evaluated root call it stands for; the
original throws `NullPointerException` there when the value is `null`
(`static String s(Key k, int i) { return k.d(i); }` with `Key` final completes normally in the
evaluator for any `k`).

A null literal reaching a reference parameter is `null`; a primitive reaching a reference
parameter from the caller's IR is boxed by its own type (`Character`, not `Integer`).

### 5.2 Operations

Each IR operation evaluates as its JVM counterpart under §3.2. An operation that would throw on
the original (array index out of bounds, `null` dereference, failing `check-cast`, an
`aput-object` the array's component type rejects, integer division by zero, negative array
size, an exception from a JDK call) refuses the evaluation.
`instance-get` and `instance-put` refuse any receiver that is not a scratch object or a frozen
singleton (§10.6; reads only). A frozen singleton is held as an opaque value of its exact
class (§10.6). `static-get` reads the facts under §4.6, a junk or parity static
under §4.8, the static of a frozen singleton under §10.6, or a `public static final` field of a framework class §3 models
(`StandardCharsets.*`, the primitive `TYPE` fields, `Locale.ROOT`/`US`/`ENGLISH`), whose value
it reads (`JdkInterpreter.resolveStaticFinal`), and, with a helper, the `RoundingMode`
constants and `BigInteger` and `BigDecimal` `ONE`, `TEN` and `ZERO`, which it reads as helper
objects (§3.4); any other framework static reads as opaque
(§5.1), and any other program static refuses. `static-put` refuses, except the skipped stores
of §4.8 and the stores of a `<clinit>` simulation or init-purity run. `new-instance` of a
program class makes a scratch object only when its class's initialisation is already guaranteed
at that point or is init-pure (§4.2). `monitor-enter` and `monitor-exit` on a scratch object
are no-ops; on anything else they refuse. `throw` refuses.

### 5.3 Calls

- A JDK member evaluates under §3, the constructors and receiver dispatch of §3.2 included.
- A program method with code is interpreted when it is static, private, final, a constructor,
  declared by a final class, or called on a scratch object whose exact class selects it. An
  instance call on an opaque receiver is interpreted only under the same rule minus the last
  case (the method is private, final or a constructor, or its class is final); the receiver
  stays opaque inside the body, so any read of its fields refuses. An overridable instance
  method on a receiver the evaluator did not allocate is refused (the plugin's
  `MethodBody.exactReceiverRequired`; `Eval.requiresExactReceiver:793`, gated at
  `PureFold.java:291` and `:900`). Negative site: overhaul `viaBase` keeps `.code()`; positive:
  `viaFinal` folds to `7` (the call stays as a statement, since `f` may be null, §7.1).
- Within one evaluation, arrays pass to callees by reference. An array of the caller's IR
  enters as a copy of the contents §5.5 knows, and a callee may write that copy only under
  §5.5's condition. A caller array passed in two argument positions is passed once and
  repeated with `CallArg::same_as` (the later position names the earlier one's slot), so the
  callee sees one array; a call whose argument values hold one array nested in two of them is
  not evaluated, since the value form cannot express the sharing. A static table (§4.5) never
  enters as a copy, since the callee's own `sget` of the field would return another array
  (`a == TABLE` would fold to `false`): a call with a table argument is replayed (§5.4), the
  table entering the evaluation once, shared with what `static-get` reads, and only when its
  result is used and is a primitive, a `String`, a `Class` or a box.
- A callee that would perform a static store outside §4.8, an instance store into anything but
  a scratch object, or an array store into an array that existed before the evaluation (a
  static table, a frozen singleton's field, an opaque value, a caller's array outside §5.5's
  condition) refuses.
- There is no body-size limit (the plugin refused helpers over 512 instructions,
  `SNAPSHOT_MAX_INSNS`, `Eval.java:666`, raised to 10,000 for its inline-XOR path at `:668`);
  fuel per executed instruction bounds the work, so a loop whose trip count comes from decoded
  data runs until it ends or the fuel does.
- The call depth is at most 16 (`MAX_DEPTH`, `PureFold.java:53`); reflective calls under way
  (`Method.invoke`, `Constructor.newInstance`, §8.1) count with the call stack.

### 5.4 Replay

When the caller's IR observes a builder (`sb.toString()`, `sb.length()`), the evaluator folds the
observation by replaying the builder's construction and its mutators on a copy. That is
faithful only when each mutator runs exactly once on every path to the observer: the
construction and every mutator dominate the observer (in the sense of §7.1) and lie in the same
loops as the observer (`ObjectEvaluator.replayMutableStringBuilderObserver:763`). A builder that
is passed as a value, stored, or returned is never read as its construction. Negative sites:
`builderCond`, `builderLoop`, `builderTwice`, `builderAsArg`; positive: `builderLinear`.

The same rule, applied to every object of the replay and not only to builders, folds a value
computed from any other object the method builds (`new Random(42).nextInt(..)`, a
`MessageDigest` and the `byte[]` of its `digest`, `new String(chars)`), which has no value form
to pass to a root call (§5.3). The value's *slice* is the instructions it depends on, together
with every use of every object of the slice that can execute on a path from that object's
creation to the fold site that does not run the creation again (the creation dominates the
fold site in the same loops; a use after the fold site in a loop's body, or before the
creation in its block, reads an earlier object, never the one the fold site reads); one
evaluation runs it in dominance order. Every instruction that
takes an object of the slice, whether the scan of the object's uses or a chain of definitions
brought it in, must be replayable, dominate the fold site through its normal completion and lie
in the same loops as the site, and so must each object's creation (`k = r.nextInt(..)` in a loop
body is refused: it runs once per iteration, the replay once). A phi or terminator that takes
an object of the slice on such a path refuses the fold, and so does a slice of more than 4,096
instructions (`size`). Instructions that take no object of the slice and only compute values
need no such condition: in SSA form they give the same value on every execution. When such a
non-object feeder instruction (one that neither allocates/mutates an object, takes or defines
any mutable slice object, nor feeds an array or field store in the slice) refuses during replay
for a reason other than `budget` or `helper-failure`, its result degrades to an opaque value
(matching §5.1's opaque arguments) and the instruction is kept out of the slice's completed
steps so it is never removed. The object of
a `String` constructor folds after its `<init>`, which keeps its receiver, when every other use
is dominated by it. Builder observers keep the rule of the paragraph above, falling back to the
object-slice replay only when the builder comes from another call (such as a pure decryptor
returning a `StringBuilder`). Every call and cast
of a slice the replay ran to normal completion completes normally on every execution, with the
values it has there: the removal rule reads it so (§7.1 (b), (d)).

### 5.5 Local arrays

The contents of an array value V at an instruction P of the method being cleaned (an argument
of a call the stage evaluates, the array of an `aget` it folds, the argument array of §8.1 and
§8.2 (4)) are known only when all of these hold; they are then the stores below, applied in
dominance order:

1. V, traced through phis and `check-cast`, has exactly one definition A that dominates P: a
   `new-array` with a constant non-negative length, or a `filled-new-array` whose elements are
   known.
2. Every `fill-array-data` and `aput` on V that can execute on a path from A to P has a constant
   in-bounds index and a known value, and dominates P (in the sense of §7.1).
3. On every path from A to P, V reaches nothing but those stores, `aget`, `array-length` and the
   read-only JDK members of §4.4: no call to a program method, no other JDK call, no store of V
   into a field, array or object, and no return or throw.

A store after P does not count. A store that does not dominate P, or whose index or value is
not known, makes the contents unknown, and nothing that reads them folds. When P can execute
again without A executing in between (P in a loop that A is outside of), P's own earlier
executions lie on a path from A to P, so condition 3 requires P itself to be one of those reads:
a call at P to a program method (`next(state)` in a loop over a `state` built before it) makes
the contents unknown even when the callee only reads. An evaluated call
receives a copy of the known contents. A program callee the evaluator interprets may write that
copy in place only when the method does not use V after the call except through the call's
result; otherwise the evaluation refuses at the store. So `StringFog.decrypt(new byte[]{..},
new byte[]{..})` folds although its callee `StringFogImpl.xor` writes the first array in place:
nothing reads either array after the call. The plugin's rule (`Evaluator.reconstructLocalArray`:
every `aput` on the variable in program order, unresolved ones skipped) is not ported (§14).

## 6. Folds

### 6.1 What a fold is based on

Every replacement value is produced by evaluating the original code: the program's own bodies
in the Rust evaluator and the JDK through §3. A method's name, descriptor, body shape or a
configured cipher scheme may nominate a call site for evaluation; it never decides a value.
The plugin's shortcuts that decided values without running the callee are not ported (§14):
the RC4 decoder keyed on a method named `b` (`StringDecryptPass.tryDecodePrefixedRc4String:1090`,
`Eval.buildInstanceStringFields:1455`), the Base64-helper detector
(`Eval.isBase64StringHelper:1607`), the inline-XOR table (`Eval.buildInlineXorStringTable:963`,
consulted before the body at `PureFold.foldCall:274`), and the appended-key decryptor
(`Eval.isDecryptorMethod:1384` with `Eval.tryDecrypt:73`) except as the opt-in assumption mode of
§11.2. Their helpers fold through the evaluator, which runs the body: RC4 through scratch
objects, Base64 through §3.2, the XOR ladder through its branches, a JCE decryptor through the
helper.

A printable-result check is never evidence. A proven value folds whether it is printable or
not, and prints exactly through `JString` escapes. Only `suppress-decoy-lookups` (§12.1) keeps
the original expression when a proven string that contains a non-printable code unit flows
only into reflective name lookups (`Class.forName`, `get[Declared]Method`, `get[Declared]Field`,
`get[Declared]Constructor`; `StringDecryptPass.isConsumedByReflectiveNameLookup:1194`).

### 6.2 Fold sites

A fold replaces the uses of a value with a constant. The instruction that computed the value
stays unless §7 removes it: the folded-calls sweep of §7.3 removes a call the evaluator proved
has no effect, and a folded call whose removal would skip a class initialisation, an exception
or a store keeps running for its effect. The stage folds a value of the method's IR when the
evaluator proves it constant: arithmetic and conversions over constants (`fold-consts`);
constant static and instance reads (§4.6, §4.7); element reads of immutable tables and of local
arrays (§5.5); calls of program methods whose arguments are constant or opaque (§5.1;
`fold-helper-calls`); JDK calls; reflective chains whose every link resolves (§8.1,
`fold-reflective-bridges`); out-param element reads (§10.1); builder observers (§5.4);
conditions (§7.4). Calls declared to return `Object` or `CharSequence` fold only with
`fold-object-invokes`, and only to a value whose type is assignable to every use (a `check-cast`
that follows stays and must succeed). A call whose value is discarded (`dst: None`) is never
replaced by its value; the stage evaluates it only to decide whether the folded-calls sweep of
§7.3 may remove it. A call declared to return any other reference type than `String`, `Class`,
a box, an array, `Object` or `CharSequence` does not fold (`unrepresentable`; a value that is
a box is refused too, §6.3). A value folds only where a use of it stays in the cleaned IR. A phi is constant only when every argument is
the same constant (an argument over a back edge counting as unknown); it is not folded at the
start of a block with catch edges, whose entry state those edges carry, nor in a block that
holds no code (`unrepresentable`), and what is computed from it still folds.

A *plain* value is never a replacement: an `sget` of a static, an `iget` of an instance `String`
field (§4.7), a constant, or a phi, move or `check-cast` whose inputs are all plain. Its uses
keep the field read or the constant as written (`this.a.c(vf1.a.Z1)` stays; `R` fields, `TAG`
fields and opaque blobs keep their names). A plain value is still known to the evaluator, and
every value computed from it by an evaluated operation (arithmetic, a conversion, an `aget` of a
table, a call, a builder, a condition) folds as above: `((int) a[1]) ^ 0x358049D7` and
`dec(KEY, 3)` fold, `KEY` alone does not. This deliberately differs from the plugin, which
replaced bare `SGET`s; the design measured that on applications without encrypted tables nearly
every fold a static value enables is such a bare read (`docs/notes/trust-statics-2026-11-12.md`),
which makes the output worse. A plain read that the folds leave without uses is removed or kept
by §7 like any other instruction.

For a non-synchronized static `String`-returning method (other than `<clinit>` or `<init>`)
containing at least one loop whose return value the per-instruction knowledge pass did not prove
constant, with `fold-helper-calls` on, the stage also attempts whole-method evaluation from entry
with opaque parameter values under a bounded share (at most one quarter) of the remaining method
budget. If that evaluation completes normally with a representable `String`, zero stores, zero
written argument arrays, zero opaque receiver dereferences, API levels within `min-sdk`, and
every class initialisation either guaranteed (the method's own class or its superclasses),
`init-pure`, or a framework class (§4.1), the method body folds to a single block returning that
string constant.

### 6.3 Representable values

A folded value must be representable (§2.1): a primitive, typed by the original value's type
(a boolean prints as `true`/`false`); a string; a one-dimensional array of primitives or
strings, or a nested array of those; a `Class` with a `TypeId`; a typed `null`. A boxed value
folds as its box (`Integer.valueOf(7)`), subject to §6.4; an evaluator object of any other kind,
or an opaque value, does not fold. A value not assignable to the original result type is
refused, and so is a value that fails `WireValue::check` (`docs/PLUGINS.md` §4.4): it is
unrepresentable. The stage records `FoldRoot::Other` for a fold root that fails
`FoldRoot::check`, and sends the JVM helper only `JdkRequest`s that pass `JdkRequest::check`.

The box fold is not built; this is open. A value that is a box is refused (`unrepresentable`:
the evaluator holds a box as an object with no constant form), and a §8.1 evaluation whose
value is a box leaves the reflective call to de-indirection (§8.2), which makes the call
direct. Building it needs the rebuild to emit the fold as a static call, `Box.valueOf(<the
primitive>)`, rather than a constant: an invoke, so only at an anchor whose block has no catch
edges (`docs/IR.md` §2, as for arrays below), with §6.4's identity rule for a box outside the
cached range (a `new Integer(..)` or an uncached `valueOf` that reaches an identity comparison
refuses). The direct call and such a fold print alike but for the argument
(`Integer.valueOf("7")` direct, `Integer.valueOf(7)` folded).

A folded array must be fresh: an array the evaluation itself allocated, or a local array of
§5.5 that the method does not use after the evaluated call. An array result that is, or may be,
a static table's array, a frozen singleton's field, an argument array still used after the call,
or any other array the program holds is not folded, because a literal allocated at the site
would no longer alias it (`byte[] x = id(arr); x[0] = 5;` writes `arr` in the original). Nor is
an array folded in a block with catch edges: the literal can throw, and the block already holds
its one throwing instruction (`docs/IR.md` §2). A folded array materialised into the cleaned IR
holds at most 4,096 total elements (summing nested arrays, matching §10.1's out-param bound); a
larger array refuses as `size`, while `EvalFacts` and the evaluator continue to hold larger
static tables up to `max-table-size` so reads from them still fold.

### 6.4 Object identity

A folded string prints as a literal, which the runtime interns, while the original may have
built a fresh `String` (`new String(..)`, `StringBuilder.toString()`, `substring`). The stage
refuses the fold when the method itself can tell the two apart: the value, traced through phis
and casts, reaches a reference `if-eq`/`if-ne` whose other operand is not a `null` constant, a
`monitor-enter`, `System.identityHashCode`, or a member of `IdentityHashMap`, `WeakHashMap` or
`java.lang.ref`. Past the method (a return, a store, an argument of another call) the stage
assumes that the program does not observe the identity of a string it folded; the report
header states this with the other assumptions (§4.1).

A box the original obtains from a constructor (`new Integer(..)`), or from `valueOf` outside
the cached range (−128 to 127 for `Short`, `Integer` and `Long`, for `Short` and `Long` below
API 24 confirmed from API 4, §3.6, P7; 0 to 127 for `Character`; `Byte` and `Boolean` always
cached), is a fresh object. Its fold to a `valueOf` call falls under the same in-method rule
and the same assumption. A folded array is fresh by §6.3.
`String.intern()` results and string literals are canonical in the original too and fold
freely.

## 7. Removals

### 7.1 The removal rule

An instruction leaves the cleaned IR only if:

- (a) its result has no remaining use;
- (b) it cannot throw on any execution, given facts proven at that point: `aget` and `aput` have
  an array proven non-null and an index proven in `[0, length)`; `array-length` a non-null
  operand; `check-cast` provably succeeds; integer `div`/`rem` a divisor proven non-zero;
  `new-array` a length proven non-negative; an instruction that names a framework class, method
  or field has it in §3.1's API-level table at or below `min-sdk`; an invoke calls a member the
  evaluator proved completes normally with no effect for these arguments. *No effect* means
  that on the path the evaluator ran there is no store outside objects and arrays the
  evaluation allocated (junk and parity statics included, §7.2), no `monitor-enter` on another
  object, and no framework member outside the pure list (the members §3 evaluates, Rust table
  and helper whitelist, which refuse every member that touches state, plus the pure-query list
  of §7.3) or missing from §3.1's API-level table at or below `min-sdk` (an older device throws
  a linkage error there, which the removal would skip); and that every class initialisation
  the path starts (an `sget`, `sput`, `invoke-static` or `new-instance` executed in a callee, a
  `Class.forName` with initialisation, a reflective static access) satisfies (c) at the removed
  call's site. An instance call with an opaque receiver, or a call with an opaque argument that
  the evaluated path used as a receiver (§5.1), may throw `NullPointerException` and satisfies
  (b) only when that value is proven non-null at the call; any other opaque argument does not
  block removal, and its producer is judged on its own. A replayed call (§5.4) satisfies (b)
  only when no object of its slice is used after it. Each other call of a replayed slice
  satisfies (b) by the replay's run of it (no effect, every class initialisation it starts
  satisfying (c)) when no object of the slice that exists when it runs is used after it on a
  path that does not create that object again: every object the slice created before the call,
  not only those the call takes, since the call may change an object through another name of
  it (a cast) or through an object that holds it, and the slice holds all of them (§5.4). In
  both rules a value folded to an immutable constant (a primitive, a string, a class, `null`,
  a box) does not count, since its reads take the constant from the fold on; a value folded to
  an array does, since its reads take the fold's fresh copy, which the call would have
  changed. Each cast of the slice provably succeeds. An `sget` of a field that does not resolve
  to a static field, of the program or the framework, never satisfies (b): its resolution
  throws a linkage error (`IncompatibleClassChangeError` when it finds an instance field);
- (c) it starts no class initialisation that is not already guaranteed. The class C an
  instruction initialises is the declaring class of the resolved field or method for `sget`,
  `sput` and `invoke-static` (JLS §12.4.1), and the instantiated class for `new-instance`. The
  instruction is removable only when C is the method's own class or a superclass of it; or an
  instruction of the lifted IR that initialises C or a subclass of C dominates the site, whether
  or not the stage removes it too (its own removal rests on a reason that covers the later site
  as well); or C's initialisation is init-pure (§4.2);
- (d) it is not a store (`sput`, `iput`, an `aput` or `fill-array-data` into an array that
  outlives the method), a `monitor-enter`/`monitor-exit` or a `throw`, and it is not a
  `new-instance`, or the constructor call on it, of a class that declares or inherits a
  `finalize()` other than `Object`'s. The stage removes a `new-instance` and its constructor
  call only for a folded `String` construction (§5.4), a dead builder (§7.3), and an object of
  a replayed slice (§5.4) of a framework class of §3.1's table at or below `min-sdk` without a
  `finalize()` other than `Object`'s (a `BigInteger` a decoded name is divided from) that
  nothing but its constructor reads any more.

Here and in §5.4, §5.5, §8.2 (4), §9 and §10.1, an instruction A dominates a site B only
through its normal completion: B is reachable and is no longer reachable once the normal
out-edges of A's block are removed (equivalently, dominance in the graph that splits each block
into its start, which its catch edges leave, and its normal completion, which its normal edges
leave). Neither a handler entered from A's block nor a join that such a handler also reaches is
dominated by A. (IR.md §2 splits blocks before every throwing instruction inside a try range,
so a block dominates its own handler.)

A local binding (`MethodIr::local_bindings`) is not a use. Removing an instruction drops the
bindings of its value. A fold that replaces every use of a value with a new constant moves that
value's bindings to the constant's value when its width matches the local's declared type, and
drops them otherwise; `locals_ended` keeps its count. `ir::verify_with` on the cleaned IR checks
invariant 8.

When an instruction leaves a block inside a try range, the block's catch edges are recomputed
from the instructions that remain: a handler that no remaining throwing instruction reaches is
removed with the blocks only it reached, and phis are updated (`docs/IR.md` §2, handler
reachability). A block that lost no instruction keeps the lifter's edges, apart from those the
next paragraph drops, and a handler left with only some of its edges takes the `Exception`
hint of `docs/IR.md` §2.

A handler's catch edges go when every edge into it catches a checked exception type T (a
subclass of `Exception` that is no `RuntimeException`, and not `Exception` itself; a type whose
hierarchy is not known keeps the handler) that the block it leaves cannot throw: a block ending
in `throw` can; an instruction other than an invoke cannot (the VM raises only unchecked
exceptions, and a class initialisation an instruction starts throws
`ExceptionInInitializerError` for anything its initialiser throws that is not an `Error`, JLS
§12.4.2 step 11, ART's class linker alike); a call of a program method can (the JVM does not
enforce `throws` clauses), and so can `invoke-polymorphic`, `invoke-custom`, a framework member
the JDK table does not list, and a member that runs code it is given (`Method.invoke`,
`Constructor.newInstance`, `Class.newInstance`, which propagates its constructor's exceptions
undeclared); a listed framework member whose receiver and reference arguments all have types
no program class can extend (`String`, the builders, the boxes, `Class`, the reflective
members, arrays of primitives or of those, §4.2's first bullet; `null` constants) throws only
the unchecked exceptions its specification allows and the checked ones it declares, trusted as
§8.2 (6) trusts them, so it can throw T only when it declares T, a subtype or a supertype of
it; a call a de-indirection made direct keeps its edges to the rule of §8.2 (6). Exact: no
execution of such a block can deliver a T to the handler, so the edges are dead. A handler is
judged whole (all its edges or none), so that the try statements of code whose ranges still
throw keep their extent; the handler and the blocks only it reached then go as §7.1's previous
paragraph says. `Thread.stop` (asynchronous exceptions) throws `UnsupportedOperationException`
on Android and delivers nothing. The rule is applied after each round of §7.3's fixpoint, to
every reachable block with catch edges.

A reflective lookup (`getMethod`, `getField`, `getConstructor` and their `Declared` forms)
satisfies (b) only when it resolves (§8.1) on a class the stage knows (a class literal, or a
value folded to a `Class`) to a program member, or, when §3.6 P19 holds, to a framework member
that §3.1's API-level table lists, with the class the lookup is made on, at or below
`min-sdk`, and that is no constructor of `Class`, `Method` or `Field`. Any other framework
member may be missing at the device's API level, which the class set does not record, and the
lookup then throws `NoSuchMethodException` into the original's handler; such a lookup is never
removed, so the direct call it dominates (§8.2) is not reached on that device (the direct call
fails only when executed, not its whole class: confirmed from API 19, §3.6, P16).

### 7.2 Stores are kept

The cleaned IR never drops an `sput`, an `iput`, an `aput` or `fill-array-data` into an array
that outlives the method, or a call whose callee may perform one, even when no program code
reads the stored value. `docs/DECOMPILE.md` §13.3 observes the static fields of the declaring
class and its nested classes after each call, and reflection can read any field. The evaluator
may treat junk and parity statics as unknowns while it evaluates (§4.8); their stores stay. So
an out-param decoder call that updates a counter stays in the output after its result folds
(§10.1).

### 7.3 The sweeps

The plugin's post-fold sweeps run under §7.1 and §7.2, each with its own condition:

| sweep | plugin | condition beyond §7.1 |
|---|---|---|
| folded calls | `tryReplace` with `BlockUtils.replaceInsn` in `StringDecryptPass.visit`, `isPureValueInsn` | a call whose result has no remaining use after its folds, or whose result is discarded (`dst: None`), when the evaluator ran it with these arguments to normal completion with no effect (§7.1 (b)); it writes no array the caller's IR reads afterwards (§5.5) |
| dead pure instructions | `removeDeadPureInsns:382` | table reads, folded arithmetic, conversions, `check-cast`; repeated to a fixpoint so a chain (xor, conversion, `aget`, `sget`) collapses; also unused constants and phis (no plugin counterpart; the seedpool rows need it) |
| dead builders | `removeDeadBuilders:523` | a `StringBuilder` whose every observer folded or is a `toString()` or `length()` whose result is unread (neither can throw on a builder), whose every mutator dominates an observer, and whose mutator arguments have no effect; an observer that did not fold and may throw (`charAt`, `substring`, `indexOf`, `lastIndexOf`) keeps the builder |
| dead array builds | `removeDeadArrayBuilds:653`, `cleanup-orphan-arrays` | every write targets the array itself with effect-free index and value, and the array never escapes (opaque `escapingSlot` is the negative) |
| consumed blob builds | `cleanupArrayBuild:1405` | the array build that fed a folded call, once nothing else reads it |
| reflective scaffolding | `removeDeadReflectiveScaffold:724`, `cleanup-reflection` | with `deindirect-reflection` on: a lookup (`getMethod`, `getField`, `getConstructor` or a `Declared` form) that satisfies (b) by §7.1's last paragraph (a program member, or under P19 a listed framework member), on a class the stage knows, and that nothing reads but `setAccessible` calls and casts of it to its own reflective class (direct, or reflective calls de-indirection made direct; an invoke de-indirection made direct no longer reads it); those calls go with it when P11 (a program member) or P19 (a framework member) holds (§3.6); an unread `Class.forName` of a constant name of a framework class in §3.1's table at or below `min-sdk` (its initialisation rests on §4.1's assumption and is counted), or of an array class whose element is primitive or such a class (an array class has no initialisation). An unread `Class.forName(name)` of a constant naming a program class goes when §7.1 (c) guarantees that class's initialisation at the call: it is the calling method's own class or a superclass of it, an instruction of the lifted IR that initialises it or a subclass dominates the call, or its initialisation is init-pure. Such a call cannot throw: §8.1 resolves the name only to a class of a loadable entry that the class set does not also list, so the caller's loader finds it, and the class is then initialised, or its initialisation is in progress on the current thread (JLS §12.4.2 step 3: the request returns at once), or it is init-pure (it observes nothing and cannot fail). In a static method of C, C's initialisation started before the method ran (an `invoke-static` initialises C first, JLS §12.4.1); in an instance method of C, the receiver is an instance of C or a subclass, whose `new-instance` initialised C; inside C's `<clinit>`, C's initialisation is in progress on this thread. This is the reading §7.1 (c) gives every instruction that initialises the method's own class, with that reading's one caveat: an instance created during C's `<clinit>` and published to another thread, where `forName` would block until C's initialisation completes. Such a call in a block with a catch-all edge (a monitor's or a `finally`'s region) stays (`forname-try`): its removal strips the block of that edge, and the structurer, which reads the region's shape from exactly the blocks it covers, can then lose the Java form the original had (a tier drop, §13); a call under typed handlers only goes (`AliCrackme_1`'s `InvocationTargetException` handlers). Any other `Class.forName` of a program class stays, since it initialises the class; the lookup made on its result goes by the lookup's own rule. The report counts these removals (§12.3, `rewrites.forname`) |
| framework queries | `isUnusedFrameworkQuery` | only members on the pure-query list (`isPureQuery`; `View.generateViewId()` has an effect and is not on it) whose API level (§3.1) is at or below `min-sdk`; a call whose evaluation refused because the original throws there is no pure query; the device-range getters of §11.1 marked pure (no arguments) go unread at or below `min-sdk`, their class's initialisation resting on §4.1's assumption |
| box `valueOf` | `isPureBoxValueOf` | `Integer.valueOf` and the other box factories |
| out-param calls | `removeDeadOutParamCalls:419` | §10.1; never when the callee performs a store §7.2 keeps |

The folded-calls sweep runs first, in one fixpoint with the dead-pure, dead-array and
consumed-blob sweeps, so the arrays a removed call frees are swept in the same pass. The
fixpoint runs at most 16 rounds; what a further round would remove stays. After each round a
block's catch edges are recomputed and the dead-handler rule applied (§7.1), and reachability
is recomputed from the entry.

### 7.4 Opaque branches

An `If` whose condition the evaluator proves constant becomes a `Goto` to the taken successor,
and a `Switch` with a constant key a `Goto` to its case; blocks no longer reachable are removed
and phis lose the corresponding operands. The `Goto` takes the branch's position, and a phi
left with one operand is replaced by that value. The branch's record holds the deciding
constant: a `boolean` for an `If`, the `int` key for a `Switch`, also when it selects the
default. A condition proven only under an assumption of §11 does this only in that mode.

## 8. Reflection

### 8.1 Resolution and evaluation

Reflective resolution is done in Rust, over `dexrs-model` and the class set, with the JDK's
lookup rules; it does not execute anything and needs no helper:

- `getMethod`, `getField`, `getConstructor` find public members, inherited ones included
  (superclasses, then superinterfaces breadth first; an interface's chain is the interface
  alone, without `Object`'s methods, as on ART); `getDeclared*` search only the class itself,
  at any access. Parameter lists match exactly; a `(Class[]) null` or empty array means no
  parameters. Resolution is refused wherever ART and the JDK may choose differently:
  candidates that differ only in return type, javac's covariant bridges included (ART prefers
  the non-synthetic method, the JDK the most specific return type, and Dalvik took the last
  match in declaration order); a field name one class declares twice; a public field both a
  superclass and a superinterface declare; a member several superinterfaces declare; a static
  interface method found through a superinterface (the JDK does not inherit it).
- On a framework class, `getDeclared*` resolves only a constructor or member that the class
  set lists on that very class and the JDK table (§3.2) names there: releases differ in where
  they declare inherited members.
- A public method declared by a non-public class (`AbstractStringBuilder`) resolves on its
  public subtype (the plugin's re-homing).
- `setAccessible(true)` produces no value. The evaluator records on the handle that it ran,
  for the access check below (`AccessibleObjectHandler`); on a framework member it records the
  same when §3.6 P19 holds and the member is no constructor of `Class`, `Method` or `Field` (on
  which it throws `SecurityException`); otherwise it refuses.
- `Integer.TYPE` and the other primitive `TYPE` fields, class literals, and
  `Class.forName(name)` (the one-argument form) with a constant name resolve to the `TypeId` of
  that class, an array binary name (`[C`, `[Ljava.lang.String;`) to that array type. `forName`
  of a program class runs its initialiser, so it stays unless §7.3's row lets an unread one go
  (its class's initialisation guaranteed at the call); a lookup made on its
  result goes by the lookup's own rule (§7.1's last paragraph). A class that both a DEX entry
  defines and the class set lists is refused (on a
  device the boot class path's wins), and so is a class of an entry ART does not load; a
  lookup whose search would go through such a supertype is refused, while a `getDeclared*`
  lookup and one that finds its member below that supertype still resolve.
- A member that does not resolve, or that the class set does not list (a hidden or private
  framework member), refuses the fold; it is never read as `NoSuchMethodException`.
- `Class.isLocalClass()`, `Class.isAnonymousClass()`, and `Class.isMemberClass()` evaluate on
  primitives and arrays (`false`), on program and framework classes whose nesting kind is
  unambiguously recorded in `ClassDecl` (top-level, `EnclosingMethod` local/anonymous, or
  confirmed member class — requiring `MemberClasses` confirmation for DEX `EnclosingClass`), and
  on known top-level framework classes in the JDK table when no class set is loaded; ambiguous or
  unknown classes refuse as `reflection`.

Evaluating `Method.invoke(recv, args)` on a resolved member refuses wherever the original
throws. It makes these checks; their order does not matter, since every failing check refuses:

1. Unless `setAccessible(true)` ran on this handle on every path to the call, the member is
   accessible from the class containing the `invoke` by the rule of §8.2 (2); otherwise
   `IllegalAccessException`. JLS §6.6 is not the test: it opens a private member to the other
   classes of its nest, and ART's `VerifyAccess` (`art/runtime/reflection.cc`) does not; ART
   and Dalvik grant at least what §8.2 (2) grants (confirmed from API 9, §3.6, P11).
2. For an instance member, `recv` is proven non-null and an instance of the declaring class
   (otherwise `NullPointerException` or `IllegalArgumentException`), and the body is chosen
   under §5.3 (exact receiver for an overridable method); an opaque receiver refuses. For a
   static member, `recv` is ignored and the declaring class's initialisation follows §5.2. For
   an instance member the declaring class's initialisation is one the evaluated path starts
   (§7.1 (b)): `Method.invoke` runs it before it checks the receiver (§8.2 (3)), so a folded
   reflective call whose removal would skip it stays for its effect unless §7.1 (c) holds for
   that class at the site.
3. The argument array is `(Object[]) null`, empty, or known (§5.5), its length equals the
   parameter count, and each element converts by unboxing and widening, with no `null` for a
   primitive parameter; otherwise `IllegalArgumentException`.
4. A throw from the target refuses, since the original wraps it in
   `InvocationTargetException`.

A framework member then follows §3, and a program method is interpreted under §5.3.
`Constructor.newInstance` applies (1) and (3), refuses an abstract class, and builds a scratch
object under §5.2 or a modelled framework object under §3.2 (the crackme's
`String.class.getConstructor(char[].class).newInstance(c)` is `new String(c)`). `Field.get*`
applies (1) and (2), reads a static field as `static-get` does (§5.2), and reads an instance
field only of a scratch object (on a frozen singleton, an opaque receiver, it refuses).
`Field.set*` refuses. The plugin's
app-method path (`ObjectEvaluator.symbolicMethodInvoke`, which ignores the receiver and access)
is not ported (§14).

These are the rules for evaluating a reflective call to a value. De-indirection (§8.2) executes
nothing and has its own conditions: an instance target's de-indirected call needs the
initialisation of the target's declaring class guaranteed at the site, unless the program or
the class set declares that class as a class, not an interface, and the receiver is proven
non-null (§8.2 (3)).

### 8.2 De-indirection

`handle.invoke(receiver, args)` becomes a direct call only when all of the following hold:

1. The handle resolves (§8.1) to exactly one method under the lookup's own rules.
2. The target is accessible from the referring class under JLS §6.6 by a rule that does not
   depend on how classes print: a private target only from its own declaring class; a
   package-private one from the same package; a protected one from the same package, or from a
   subclass, an instance one when the receiver's static type is that subclass or below (JLS
   §6.6.2) and a static one when the class the call names is the referring class, in its
   package, or public with every class enclosing it (JLS §6.6.1); a public one when it is in the
   same package, or when its class is public and so is every class that the `InnerClass` and
   `EnclosingClass` annotations nest it in, "public" read from the `InnerClass` annotation's
   access flags for a member class (its class_def is `ACC_PUBLIC` when it is declared public or
   protected, whatever encloses it) and from the class_def for the outermost class. Units and
   inner placement are decided after the stage (§1.3), so nesting adds no access. Two classes
   share a package when they have the same package name and both are defined by DEX entries or
   both listed by the class set (ART compares class loaders); a class both define shares none.
   An obfuscator's `setAccessible(true)` on a private member does not make the direct call legal
   Java.
3. For an instance target, the receiver's static type is the declaring class or a subclass, so
   no cast is inserted (the plugin inserted one, `DeindirectionResolver.coerceToType:131`, which
   turns `IllegalArgumentException` into `ClassCastException`). And either the receiver is
   proven non-null and the declaring class is a class the program or the class set declares,
   not an interface (a non-null receiver is an instance of a subclass, whose initialisation
   initialised it; an unknown declaration counts as an interface), or the declaring class's
   initialisation is guaranteed at the site under §7.1 (c) (the method's own class or a
   superclass, a dominating instruction that initialises it, init-pure, or a framework class
   under §4.1, which §12.3 does not count: a de-indirection is no removal). ART's
   `InvokeMethod` (`art/runtime/reflection.cc`, android-5.0.0_r1 to android-16.0.0_r1) runs
   `EnsureInitialized` on the target's declaring class before it checks the receiver, and
   Dalvik does so for an interface's method; a direct call on a `null`
   receiver initialises nothing, and a direct `invoke-interface` or `invoke-virtual` does not
   initialise an interface that declares the target. Once the class is initialised, a `null`
   receiver throws `NullPointerException` in both forms, unwrapped, before any argument
   conversion (confirmed from API 4, §3.6, P12); the two NPEs differ only in the VM's
   helpful-message text, which the oracle disables for all decompiled code. A call that fails
   (3) stays reflective (`deindirect-receiver`). The receiver's static type is its value's type
   in the IR, a phi's being the one reference type all its operands have when they agree (`null`
   constants aside, at most 64 values visited through nested phis), since every value it can
   take is then of that type; a receiver whose static type is not known fails (3). For a static
   target the receiver operand is ignored, as `Method.invoke` ignores it; the instruction that
   computed it stays unless §7 removes it.
4. The argument array is `(Object[]) null`, empty, or an array of references whose contents
   §5.5 knows at the call (`CHAIN_DEINDIRECTION_PLAN.md` §3.2), its elements being the values
   stored under §5.5's conditions, constant or not (the direct call passes them; nothing is
   evaluated); each peeled layer's argument array (below) meets the same condition. Each
   element converts to its parameter under `Method.invoke`'s unboxing and widening rules
   (ART's and Dalvik's, confirmed from API 4, §3.6, P17); an argument mapped to a primitive
   parameter is proven non-null.
5. The invoke kind (static, direct, virtual, interface) comes from the target's declaration
   (the plugin always used `VIRTUAL`, `DeindirectionResolver.java:135`).
6. Exceptions: `Method.invoke` wraps every throwable of the target in
   `InvocationTargetException`, the direct call does not. Either the target provably cannot
   throw for these arguments (a framework member on the no-throw list with its argument
   preconditions proven, such as `StringBuilder.setLength(0)` on a `StringBuilder`; or a program
   method the evaluator ran to normal completion for constant arguments, on a path that names
   no framework class or member above `min-sdk` (§3.1) and starts no class initialisation that
   §7.1 (c) does not guarantee at the site, a static target's own class aside, which
   `Method.invoke` and `invoke-static` both initialise first and whose failure both throw
   unwrapped; or a target whose reflective call the knowledge pass ran itself to normal
   completion with the values it has on every execution (a root call, or a call of a replayed
   slice, §5.4) on a path with no effect, every framework member at or below `min-sdk`, its
   opaque receivers proven non-null and every class initialisation it starts guaranteed at
   the site (the target's declaring class aside, which (3) settles): `Method.invoke` completes
   normally only when its target does; or, when §3.6 P19 holds, a lookup on a known class
   with known name and parameter classes that resolves to a member whose lookup §7.1 lets go,
   and `setAccessible` on a `Method` or `Field`), or the call's handlers have this shape:
   exactly one handler of the call catches `InvocationTargetException` or a supertype of it,
   it is a catch of `InvocationTargetException` itself whose body only throws `e.getCause()`
   or `e.getTargetException()`, no other handler of the call's try range catches a type the
   target can throw (for a program target every type: the JVM does not enforce `throws`
   clauses, and Kotlin declares none; a framework member's declared exceptions are trusted),
   and the target does not declare `InvocationTargetException` or a supertype. Besides its
   unwrapping, the handler may hold instructions that can neither throw nor have an effect
   anything observes after the rethrow, the reflective scaffolding obfuscators put before
   `getTargetException()`: constants and arithmetic; an array the handler allocates, of a
   constant length no larger than §3.3's bound on a size-driving argument (2^22 elements and
   `max-table-size`) or of constant elements, and casts of it; a store of a constant in-bounds
   index or a `fill-array-data` into such an array, and into no other (an array allocated
   before the handler may be one the method stored or passed elsewhere, and a store into it is
   observable after the method throws, §7.2); a read of a constant in-bounds index of an array
   of known length; a cast proven to succeed; a read of a framework static §3.1's table lists;
   a `new-instance` of a public, concrete framework class the table lists at or below
   `min-sdk` that declares and inherits no `finalize()` but `Object`'s (one of an abstract
   class or an interface throws `InstantiationError`); a call the knowledge pass ran to normal
   completion with no effect (a decoded name's `BigInteger` chain); `Class.forName` of a
   listed framework class or an array of one; a lookup §7.1 lets go and `setAccessible` on a
   `Method` or `Field` under P19, direct or made direct; and the unwrapping itself may be a
   reflective `getTargetException()` made direct, followed by a cast to `Throwable`. A
   framework class's initialisation these start rests on §4.1's assumption (it can neither
   throw nor be observed) and is not counted in §12.3. A handler-local array leaves the
   handler only through an instruction this list excludes or a call it admits, and a call it
   admits writes at most copies of its arguments or objects of its replay, none of which the
   method let escape (§5.4), so the handler and its arrays go together. The handlers'
   reflective calls are decided before the call's, one level deeper in the resolution (the
   bound of 64 levels below): a call past it stays undecided there, and the call whose
   handler holds it stays reflective. Through peeled layers (below), each layer's handler has
   that shape, each rethrow but the last is caught first by the next such handler, and the
   last one's handlers catch nothing the target can throw. In the first case the call's block
   loses all its catch edges when nothing else in it can throw and, for an instance target,
   the receiver is proven non-null or, for a static one, §7.1 (c) holds for its class at the
   site; when the receiver may be `null` or another instruction of the block may throw, the
   block still loses its edges to handlers of checked exceptions nothing else in it can throw
   (the dead-handler rule of §7.1, the direct call throwing nothing checked). In the second
   case it loses its catch edge to that handler. A de-indirection that needs unboxing or
   re-boxing calls beside the direct call in a block that keeps catch edges is refused
   (`deindirect-try`): the block would hold more than one throwing instruction
   (`docs/IR.md` §2).

Otherwise the reflective call stays. The result is boxed back when the target returns a
primitive and the original's result is used as `Object` (`valueOf`), and the
`Boxed.valueOf(x).xxxValue()` pairs this leaves (and any others) of one wrapper and its own
primitive collapse to `x` (`UnboxValueOfResolver`), which is exact; another primitive's member
(`Integer.valueOf(x).longValue()`) is a conversion and stays. A `Method.invoke` whose handle is
itself `Method.invoke` peels one layer, at most four (`MAX_PEEL`). Arguments are resolved
recursively, so the result does not depend on the order sites are visited
(`CHAIN_DEINDIRECTION_PLAN.md` §3.3). One site starts at most 64 levels of nested resolution
(its handle, receiver and arguments when they are results of reflective calls, and the
reflective calls of its handlers, condition 6, each one level deeper); a site past that depth
is left as it is while the site that reached it is decided (a handler that holds such a site
keeps the call reflective, condition 6), and the stage's own walk still decides it as a site
of its own; staying reflective is always allowed. Overhaul `clearVia` becomes
`sb.setLength(0)` by condition
6's first case.

`Field.set`, an instance field's `Field.get` and `Constructor.newInstance` are not
de-indirected. A `Field.get(obj)` or a typed getter (`getBoolean` to `getDouble`) of a static
field becomes the field's read (plugin run P5, `stage/fieldread.rs`); the getter may be one of
the lifted IR or one a de-indirection made direct (the crackme's `Method.invoke` of
`Field.get`), whose emitted call the read then replaces in place. The conditions: (a) the
handle is a `getField` or `getDeclaredField` (of the lifted IR or made direct) on a class the
stage knows, with a name it knows, neither resting on a device range (§11.1), and §8.1
resolves it to one static field (`deindirect-unresolved`, `deindirect-field-instance`);
(b) the handle, through casts to `Field`, `AccessibleObject` or `Object`, is used for nothing
but `setAccessible` calls and getters (`deindirect-field-escapes`); (c) the field is
accessible from the referring class by §8.2 (2), and `Field.get`'s access check passes:
either a `setAccessible(true)` on the handle with a constant flag dominates the getter and no
`setAccessible` on the handle passes a flag not proven `true`, or §3.6 P11 (a program field)
or P19 (a framework field) holds at `min-sdk` (`deindirect-access`); (d) a field that is a
compile-time constant in the printed source (`final`, a primitive or `String`) is read only
when it is a program field whose value at the site the facts record (§4.6, §10.5), because
javac inlines the printed or stub constant where `Field.get` reads the field
(`deindirect-constant`); (e) a framework field is listed with its class by §3.1's table at or
below `min-sdk`, and P19 holds (`api-level`); (f) the read names the home class's field when
field resolution from the home class (JVMS §5.4.3.2) lands on the field the lookup found,
otherwise the declaring class's own when §8.2 (2) lets the read name that class, otherwise it
stays (`deindirect-access`: a field of the same name in between shadows it); a framework field
the program never references has no `FieldId` and is read as an extern field of its declaring
class (§2.1) when the lookup's result prints against that class and the field's type has a
`TypeId`, and is `unrepresentable` otherwise; (g) `get` of a primitive field is boxed by its
box class's `valueOf`, as ART's `BoxPrimitive` boxes and as this section re-boxes results
(§6.4's identity rule is unchanged); a typed getter widens by JLS §5.1.2 as `Field.getInt` and
the others do, and one that throws `IllegalArgumentException` (a reference field, a narrowing)
stays (`deindirect-field-type`); a typed getter that a de-indirection made direct is read only
for a field of its own type; (h) in a block that keeps catch edges, a read that needs boxing
stays (`deindirect-try`, `docs/IR.md` §2). Both forms initialise the field's declaring class
first (ART's `Field::Get` runs `EnsureInitialized`; `sget` by JLS §12.4.1) and read its
current value. A static field ignores `Field.get`'s object argument on both runtimes, so once
the lookup has succeeded, the read throws what the getter throws. The read throws nothing
checked, so the dead-handler rule (§7.1) may drop handlers of `IllegalAccessException` that
only the getter reached. The lookup and its `setAccessible` calls go by §7.3's
reflective-scaffolding row, a field lookup made direct included. The rewrite is recorded as a
de-indirection, and the report counts it (`rewrites.field_read`). `AliCrackme_1`'s
`MathContext.class.getField("DECIMAL64")`, `setAccessible(true)` and `get(null)` print
`MathContext.DECIMAL64`.

## 9. Forwarding wrappers

The plugin marks obfuscator forwarding wrappers for jadx's inliner
(`Eval.markForwardingWrappers:731`): a static method that passes its own parameters unchanged to
an interpretable callee, so that the constants at its call sites become foldable
(`wrap(a, b, sb, s)` is `sb.append(dec(a, b)).append(s)`). dexrs has no general inliner, so the
stage inlines a call to such a wrapper into the caller's new IR when all of these hold:

- the wrapper is static and not `synchronized` (inlining would drop its class's monitor), has
  one block with no handlers and one return, at most 32 instructions, is not recursive, and is
  declared by a synthetic class or is synthetic itself;
- every parameter is used exactly once, as an argument;
- every class, method and field the wrapper's body names is accessible from the caller's class
  by the rule of §8.2 (2);
- no method reachable from the wrapper's body in the init graph's call edges
  (`possible_targets`, with unresolved reflection as in §4.2) calls a member that observes its
  caller: `Throwable.getStackTrace`, `Thread.getStackTrace`, `Thread.getAllStackTraces`,
  `MethodHandles.lookup`, or any member of `dalvik.system.VMStack`. Inlining removes the
  wrapper's frame, so a decryptor keyed on its caller's class or method name would compute a
  different string. This is a call-graph condition, not an evaluation, because inlining also
  applies at sites whose arguments are not constant;
- the call site's block has no catch edges (so no block needs splitting, §2.1);
- inlining skips no class initialisation the call started: §7.1 (c) holds for the wrapper's
  class at the call site (it is the method's own class or a superclass of it, an access that
  initialises it dominates the call, or its initialisation is init-pure, §4.2, which covers its
  superclasses and its superinterfaces with default methods).

The stage inlines before it cleans. The calls are chosen over the lifted IR (with §7.1 (c)
decided at the call site of the lifted IR, where an earlier call of the same wrapper class
counts as a dominating initialiser), and the wrapper's body is spliced into a new IR in place
of each call: its parameters read as the call's operands, its return value stands for the
call's result, and its local bindings are dropped. The stage then cleans that IR as if lifted;
a method whose only change is an inlining is cleaned. Inlining is one level deep: an inlined
body is not searched again. "At most 32 instructions" does not count the return.
Accessibility is §8.2 (2) without a receiver type, so a protected instance member is
accessible only from the same package. The caller-observing condition is decided by a search
of at most 256 methods over the call edges (`possible_targets`, with callee bodies through the
stage's lifter) and over the init edges of §4.2 (the `<clinit>`s of the program classes, and of
their program supertypes, that an instruction may initialise, `Class.forName` of a constant
name included, which run with the wrapper's frame on the stack; each class looked at once per
search). The search counts each of these as reaching an observer: a call named `getStackTrace`
or `getAllStackTraces` of any class; `MethodHandles.lookup`; any member of
`dalvik.system.VMStack`; an unresolved reflective or method-handle invocation; a
`Class.forName` whose name is not a constant; a reflective field access (`Field.get*`,
`Field.set*`, which check access against the calling class and initialise the class they
reach); `Unsafe.allocateInstance`; `invoke-polymorphic` and `invoke-custom`; a program method
without a liftable body; a framework call whose receiver or a reference argument has a type a
program class could extend (§4.2's first bullet), other than §4.2's members that make no
callback and the receiver of a constructor fresh from a `new-instance` of a framework class;
and the search's bound. The instructions an inlined body brings do not read the
in-`<clinit>` facts of §4.6, which are keyed by code unit. A body with an `invoke-super` is
refused (`inline-access`): the call resolves against the superclass of the class that holds
it, so from another class it names another method, or none (Kotlin's `access$m$jd` bridges to
an interface's default method are of this kind). A body with a `monitor-enter` or
`monitor-exit` has no wrapper's shape. The bodies inlined into one method add at most
max(8 × its lifted instructions, 4,096) instructions; the calls past that bound, in
instruction order, stay calls (`inline-size`). Refusals: `inline-synchronized`,
`inline-recursive`, `inline-access`, `inline-observer`, `inline-try`, `inline-clinit`,
`inline-size`; a call that is no wrapper's is not counted. The report counts each inlined call
as a fold of the inlined-wrapper category (§12.3).

The parameter rule reads the bytecode, not the source: d8 `--release` and R8 know that
`StringBuilder.append` returns its receiver and compile the plugin's own example,
`return sb.append(dec(a, b)).append(s)`, to two calls on `sb` and `return sb`, which uses `sb`
three times, so that wrapper is inlined in a d8 `--debug` build only (§13.1, `forward`).

The inlined instructions take the call's `at`. The wrapper stays printed; finish hides nothing
for it. Option `inline-forwarders`, on by default.

## 10. Commercial-protector features

Each feature is a separate proof, never a recognition of a product (AGENT.md "Invariants").
The negative fixture sites are in `opaque-src` (`op.Guarded`, `op.Leaky`).

### 10.1 Out-param decoders

`aget(out, k)` folds to what the single writer call stores into `out[k]`, only for the shape
`ObjectEvaluator.outParamWriter:351` checks: `out` is a fresh `new T[n]` of a reference type;
every use of it is that one static call or an `aget`; the call precedes the read on every path
(same block and earlier, or dominating). The writer is interpreted on a fresh array; the result
needs no printable check (an out-param value is often an intermediate or binary). The call
itself is removed with its `new T[n]` only when every other argument has no effect, no array
argument outlives the call (the method does not use it afterwards, §5.5), and the evaluator
proved the callee performs no store other than into `out` (§7.2); a decoder that updates a
counter static stays as a call.

`n` is a constant in [0, 4,096] (`MAX_OUT_LEN`), and the call runs at most once per execution
of its `new T[n]`: every path from the call back to itself passes through the allocation
(otherwise a second run sees what the first stored). The writer is evaluated once per `clean`
call as a root call, with `out` passed as a writable array of `n` nulls and read back after
the call (`Evaluator::call_out_param`): each element in the value form, an element array only
when the evaluation allocated it and shares it with nothing the caller holds (another slot,
`out` itself, another argument or the returned value; the read-back walks these once, charged
per object and reference). The fold's root is the writer call, with the `out` argument recorded
as `unknown` of the array type. An array value folds only at the one `aget` of its slot (every
`aget` of `out` with a constant index, no other on that slot) and only when that `aget` runs
once per allocation: a literal folded at two reads would be two objects where the original has
one (§6.3). Otherwise the read is refused (`unrepresentable`) and not handed to the replay; a
writer the evaluator refuses leaves its reads to §5.4's replay, as before. The out-param-calls
sweep of §7.3 removes the call and its `new T[n]` only when all of these hold: the evaluation
proved the call completes and stores nothing but into `out` (no skipped junk or parity store,
no other argument array written; every other store refuses during evaluation, §5.3); the
call's result is unread and no read of `out` remains; no other array argument is used after
the call; and §7.1 (b) and (c) hold for the evaluated path (API levels, opaque receivers proven
non-null, every class initialisation it starts guaranteed at the call). A writer goes by no
other sweep. A writer whose evaluation uses a `java.lang.Math` transcendental is refused
(`platform`) rather than run three times (§3.4). The report counts these removals
(`rewrites.out_param_call`); the six corpora have no writer of this shape that completes.

### 10.2 Framework queries in arguments

Call-site arguments hidden behind framework queries fold through §3.2's exact ports, and through
device ranges only in the assumption mode (§11.1). Reflective
`Class.forName("<modelled class>").getMethod(..).invoke(null, ..)` chains into those members fold
through §8.1 and §3.2. `cmp-long` and `cmpl`/`cmpg` over floats and doubles evaluate as in §3.2.
Negative site: `notOpaque`.

The ports this adds to §3.2's `android.*` members, read at android-1.6_r1 to android-16.0.0_r1
and cited in `jdk::CITATIONS` (`android-textutils`, `android-drawable`, `android-typedvalue`,
`android-cdma`, `android-deadchar`, `android-keynames`, `android-mirror`):
`TextUtils.getOffsetBefore` and `getOffsetAfter` on a `String` (no `Spanned`), the end-bounded
`TextUtils.indexOf(CharSequence, char, int, int)`, `indexOf(CharSequence, CharSequence, int,
int)` and `lastIndexOf(CharSequence, char, int, int)` on `String`s, as they run (segments of
500 code units through `getChars`, whose range check throws: refused as throwing),
`Drawable.resolveOpacity`, `TypedValue.complexToFloat` and `complexToFraction`,
`CdmaCellLocation.convertQuartSecToDecDegrees` (API 17, its tags from 4.4.4_r1; outside
±2,592,000 it throws), `KeyEvent.getDeadChar` with accent 0 (0 for every character from API 19;
below it, 0 only for a character whose high 16 bits are zero, since `KeyCharacterMap` looked up
`(accent << 16) | c`, and refused otherwise), `KeyEvent.normalizeMetaState(0)`,
`KeyEvent.keyCodeFromString("")` and `MotionEvent.axisFromString("")` (from API 14, the first
tag that has them), and `AndroidCharacter.getMirror` of an ASCII character (ICU's
`u_charMirror` from android-2.3_r1 and Unicode's BidiMirroring.txt, 6.0.0 and 16.0.0). A
device-range getter met inside such an evaluation, or reached through a reflective
`Class.forName(..).getMethod(..).invoke(null, ..)` chain, is not read as a range (§11.1).

### 10.3 Junk and parity counters

§4.8.

### 10.4 Class-init helpers

An argument-less static method of the same class called from the straight-line prefix of
`<clinit>` (`static { init$0(); }`) is simulated in place, over its own prefix (§4.5). Its
stores are trusted only when every call to it (an `invoke-static` or a method handle naming it)
comes from that `<clinit>` or from another such helper (`KeyData.resolveInitHelperWrites`),
among the instructions the simulation evaluated exactly, and no unresolved reflective invocation
(§4.2) may denote it: a helper that `<clinit>` or a helper also calls outside those
instructions may run again and store other values. A helper whose stores are not trusted makes
every own static array it writes mutable, even where its simulated prefix wrote it exactly.

### 10.5 Dex static values

A static field that no instruction stores to keeps its `static_values` entry
(`recordStaticInitialValues:618`), or its type's default when it has none, folded through §4.6
rules 1 and 2. Rule 2 applies because ART appears to apply static values only after the
superclass's initialisation (`class_linker.cc`, `InitializeClass`; not confirmed), so a read
during a circular initialisation through a superclass could see the default; the stricter rule
is sound either way. A field that is stored to never falls back to its initial value.

### 10.6 Singletons

`static final T X = new T(<constants>)` in the straight-line prefix of `<clinit>` (§4.5) is a
candidate when the `new-instance` value has exactly two uses, the receiver of one `T.<init>`
call and one `sput` into X, an own `static final` field whose last store in the prefix
(directly or by a class-init helper) this is; when every argument after the receiver is known
to the simulation and not stale (§4.5): a primitive, a string, `null`, a class literal, or a
one-dimensional array of primitives or strings that the prefix allocated, filled there only
before the call by stores the simulation evaluated exactly (a fill after the prefix's first
inexact write stores an index and a value that exact instructions computed and that are not
stale), and that nothing else uses but reads (so no later write changes what the object may
hold and no other holder makes the array's identity observable), its contents taken just
before the call; and when the call's prefix position lies before the first read the
simulation may have made of an own static with an untrusted write (§4.5). X's only untrusted
store may be that `sput` (a prefix store §4.3 trusts as a writer even when the simulation
could not evaluate its value, since the value here is the construction's); no class-init
helper stores X, no method handle names it and no reflective write may reach it. The merge
builds the object after init-purity and the kinds are decided, over the facts recorded so far,
by interpreting `new T` and `T.<init>` from a site in D's `<clinit>` (`PureFold.construct`),
under the bounds of §1.5; interpretation refuses every store outside the new object and the
arrays the construction allocated, so nothing it holds escaped while being built, and a
construction that names a framework member above `min-sdk` or outside §3.1's table builds
nothing (the original's class initialisation would fail there).

A field holding a value the value form cannot carry, an array the construction did not
allocate (a static table), an array reachable from two fields, or an array nested deeper than
the field's declared type has dimensions (an array in an `Object`, `Cloneable` or
`Serializable` field, an `int[]` in an `Object[]`) is not readable. Reads through the frozen
object require the field to have no untrusted write (§4.3) and no `iput` outside a constructor
on its own `this` and, for an array field, no write or leak of its contents outside a
construction-only method on its own `this`, and no reflective lookup that may obtain it
(`Field.get` leaks it). A *construction-only* method (`KeyData.resolveConstructionOnly`) is an
instance method of a primary class, not a constructor, that every call which may dispatch to it
(`possible_targets`) makes on the caller's own `this` from a constructor of its class or from
another such method, that no method handle or `invoke-custom` reaches, that overrides no
framework method, and whose class no reflective invocation may denote (§4.2); its write of an
array it read from another object's field counts as anywhere else's (the plugin let it write
any object's array). A method in which one value may hold more than 64 array fields
(`MAX_HOLDS`) is not traced, and every array field it reads counts as leaked. A read of X
obeys §4.6 rule 2 (`during(D)` is computed for a class with a candidate).

In the evaluator the frozen object is an opaque value of its exact class (§5.1), one per static
and evaluation: a call on it is interpreted only when dispatch does not depend on the
receiver, and everything else §5.1 refuses on an opaque value refuses on it, a reflective
`Field.get` on it included (§8.1); an `iget` on it reads a copy of the facts' value, one per
field and evaluation (an array as `Origin::Foreign`, never written and never folded, §6.3), so
that two reads of one field are one array as in the original; an array field that two frozen
objects share (one declaration) is readable in neither. A frozen object is never written.
§4.1's first assumption covers the contents of a frozen object's arrays. The facts record no
`trust-statics` rule per singleton, so §12.3's counts of what rests on `trust-statics` leave
out the folds made through a frozen object (under the strict rules no corpus singleton
freezes). Negative site: `op.Leaky` (`leakySingleton`).

### 10.7 Pools

`String[]` pools built in the straight-line prefix (`const-string` and `aput-object`, or
`filled-new-array`) and char pools from the `ByteBuffer` idiom are tables under §4.4 and §4.5.
Negative site: `loopPool` (filled in a loop, beyond the prefix).

## 11. Assumption folds

Two plugin capabilities rest on assumptions no execution of the program can confirm. They share
one pattern: an option, off by default; every fold that depends on the assumption prints a
method comment naming it (§12.2); the report counts such folds in their own category; the oracle
checks them separately and they are outside the soundness claim of §13. Replacement pipelines
(`docs/PLUGINS.md` §4.4) follow the same pattern, except that the opt-in is registering a
pipeline (`script-pipelines` is on by default and does nothing without one): a `replace` is the
pipeline's assertion, not an evaluation, and its record names the pipeline and version as its
assumption.

### 11.1 Device ranges

`device-ranges`. Device- and clock-dependent getters (`ViewConfiguration` sizes and timeouts,
`getMaximumDrawingCacheSize`, `SystemClock.uptimeMillis`, `Process.myPid`, the plugin's
`AndroidApiHandler.RANGES:74-107`) are read as closed ranges: `jdk::ranges::RANGES` in
`dexrs-deobf`, 25 rows, each with the AOSP files and tags its bounds were read from
(frameworks/base `ViewConfiguration.java`, `KeyEvent.java`, `SystemClock.java`, `Process.java`
at android-1.6_r1, 2.3_r1, 4.0.1_r1, 4.4.4_r1, 5.0.0_r1, 7.0.0_r1, 9.0.0_r1, 12.0.0_r1,
14.0.0_r1 and 16.0.0_r1, `core/res/res/values/config.xml` at 16.0.0_r1 for the getters that
read a resource there, and kernel/common `include/linux/threads.h` for `myPid` and `myTid`),
and the API level that added it, as the curated framework-constructor table of
`docs/DECOMPILE.md` §8 cites its sources. An entry without a citation is removed
(`jdk::ranges::REMOVED`): `ViewConfiguration.getLongPressTimeout`, `getKeyRepeatTimeout` and
`getKeyRepeatDelay` read a `Settings.Secure` user setting (`getLongPressTimeout` from
android-4.0.1_r1, the other two at android-16.0.0_r1) that no AOSP source bounds;
`Process.getElapsedCpuTime` is read from 0, not the plugin's 1 (its sources document elapsed
time and nothing more). OEM configuration, user settings and clocks can leave these ranges,
which is why the mode is off by default.

Only a root call of a getter has a range: the evaluator reports it (`CallOutcome::range`) in
every mode, and an evaluation that meets a getter anywhere else (an interpreted body, a
`<clinit>` simulation, a replay, a reflective call) is refused (`device-range`), so that no
evaluator value, fact or memo entry rests on the assumption. The stage carries ranges through
the caller's IR by the plugin's interval rules (`Evaluator.evalRange`, `rangeOfProducer`,
`arithRange`, `compareRanges`; `jdk::ranges::RangeValue`): `add` and `sub` (refused where an
`int` result leaves 32 bits or a `long` overflows), `shr` and `ushr` by a constant (`ushr` only
of a non-negative range), `and` with a non-negative constant mask of a non-negative range,
`mul` by the constant 0, `div` of a non-negative range by a positive constant, negation and
`not`, `int-to-long`, a narrowing conversion only when both ends survive it, and `cmp-long`;
any other operation gives no range. Every result over-approximates the set of values. A value
folds only when its interval is one point (`Evaluator.singleton`), and a branch or `switch` is
decided only when every value takes the same edge (a decided `switch` records the case's key,
or the range's low end for the default). In the mode, such a value is a known value resting on
its ranges: each fold computed from it, as an operand, a root call's argument, an out-param
writer's argument or a replay's leaf, is an assumption fold naming them (§12.2), and so is a
branch it decides. A builder replay, a pipeline request, a reflective lookup (rewrite 2's
included, §8.2) and §11.2's blob take such a value as unknown, and so do a local array (§5.5),
an array length and every removal proof of §7.1 (b) (a divisor, an index, a length, a stored
value): no removal rests on a range. Out of the mode nothing changes, and the
report counts one site per instruction where a range of more than one value first collapses
to a point and one per branch the ranges decide, so a user sees what enabling it would give.
A getter reached through `Method.invoke` or inside a callee is not read as a range (§14).

### 11.2 Appended-key decryptor

`appended-key-cipher` (with `decryptor-class`, `decryptor-desc`, `cipher`, `key-tail-len`). A
candidate method is read as "decrypt the blob with the configured transformation and the last
`key-tail-len` bytes as the key", without interpreting its body (`Eval.isDecryptorMethod:1384`,
`Eval.tryDecrypt:73`). Candidates are the static methods with descriptor `decryptor-desc` that
call `Cipher.doFinal`; when `decryptor-class` is set, every method of that class with that
descriptor is a candidate too, without the `doFinal` test (`StringDecryptPass.isDecryptCall`).
It goes through the helper. It is one request of whitelisted members (`Cipher.doFinal` on the
recipe `Cipher.getInstance(<cipher>)`, `init(DECRYPT_MODE, new SecretKeySpec(<the last
key-tail-len bytes>, <the transformation's algorithm>))`, with the bytes before the key), under
§3.4's algorithm tables and the run's API range; a blob no longer than `key-tail-len` is not
sent. The plaintext is decoded as UTF-8 under §3.2's rule: malformed bytes are a discard (the
plugin's `new String(.., UTF_8)` replaced them with U+FFFD, which its printable test accepted).
A result is discarded unless it is printable (`Eval.isPrintable`, ported); in this mode the
printable test is part of the assumption, not evidence (§6.1), and the report counts the
discards by kind: the decryption threw, the blob holds no ciphertext, malformed UTF-8, not
printable. A candidate's call is read when its callee returns `String`, its first declared
parameter is a `byte[]` and that argument is one the stage knows (a constant, a static table
or a §5.5 local array) that the built-ins did not fold; `decryptor-class` names the class by
its dotted binary name or its descriptor. In the mode, a printable result folds as an
assumption fold and the call goes, as the plugin replaced it (under the assumption the call is
that decryption and nothing more); its removal names the assumption. With the mode off, each
such call is counted as a site the mode would fold, without decrypting it (some would be
discards). A decryptor that does anything more (a post-XOR, another charset, an IV) gives a
wrong string, which is why the mode is off by default; self-contained JCE decryptors fold
through the evaluator without it (AGENT.md). An unavailable `cipher` (the run has no helper,
or the helper refuses `Cipher.getInstance` of it) is reported once on standard error, when the
helper starts.

## 12. Options and output

### 12.1 Options

Options are `-P string-decrypt.<name>=<value>` (`docs/PLUGINS.md` §5); the plugin is enabled with
`--plugins string-decrypt`.

| option | default | dexrs meaning |
|---|---|---|
| `fold-consts` | `true` | §6.2 arithmetic and conversions |
| `fold-helper-calls` | `true` | §6.2 program method calls |
| `fold-reflective-bridges` | `true` | §8.1 chains; off removes reflective resolution from evaluation |
| `fold-object-invokes` | `true` | §6.2 |
| `suppress-decoy-lookups` | `true` | §6.1 |
| `deindirect-reflection` | `true` | §8.2 |
| `cleanup-reflection` | `true` | §7.3; requires `deindirect-reflection` |
| `cleanup` | `true` | §7.3 except the reflective and orphan-array sweeps |
| `cleanup-orphan-arrays` | `true` | §7.3 |
| `comments` | `true` | §12.2 |
| `inline-forwarders` | `true` | §9 (new) |
| `max-table-size` | `4000000` | §3.3, §4.5 |
| `min-sdk` | `1` | §3.1 (new): the oldest API level the APK runs on; dexrs reads no manifest in this phase, so a user or test sets it |
| `device-ranges` | `false` | §11.1 (new; the plugin always used ranges) |
| `appended-key-cipher` | `false` | §11.2 (new; replaces `decrypt-strings`, which was on) |
| `decryptor-class`, `decryptor-desc`, `cipher`, `key-tail-len` | `""`, `([B)Ljava/lang/String;`, `AES/ECB/PKCS5Padding`, `16` | §11.2 only |
| `script-pipelines` | `true` | `docs/PLUGINS.md` §4.4 |
| `trust-statics` | `true` | §4.1's fifth assumption (new); `false` gives the strict rules of §4.2, §4.3 and §4.4 |

The plugin's `enabled` is `--plugins`. `decrypt-strings` is not an option: decryption is
evaluation, governed by `fold-helper-calls`, and the shape-based path is §11.2. The JVM helper
is not a plugin option: the CLI's `--jdk <path>` names the JDK that runs it (§3.4) and
`--no-jdk-helper` disables it for the run (`docs/DECOMPILE.md` §12). Nor is the number of
cleaned IRs the plan keeps, which is `DecompileOptions::keep_stage_irs` (§1.3), since
`dexrs-decompile` never names a plugin's option.

### 12.2 Comments and records

Each fold, removal and de-indirection is a record `{ at, kind, value, root, assumption }` in the
method's `MethodDeobf`, in the order the stage made them, which is `at` order within one sweep.
Only folds that reach the cleaned IR are recorded, and the constants and phis the dead-pure
sweep removes have no removal record.
`root` is one of: `Call { class, name, descriptor, receiver, args }`, the outermost call whose
evaluation produced the value, with its receiver and arguments as values (an opaque one as
`unknown` with its type, and `receiver: true` when the evaluation used it as a receiver, §5.1);
`StaticElement { field, indices }`; `SingletonField { holder, field }`; or `Other`. A call whose
receiver or argument is a scratch object, a frozen singleton or another evaluator object without
a value form is recorded as `Other`. Values are written in the value form of
`dexrs_plugin::json` (`docs/PLUGINS.md` §2, §4.4).

With `comments`, a method printed at tier 1 or 2 from its cleaned IR gets one method comment
before its declaration, rendered by `IrStage::notes` (§1.1), when its records include a string,
a `byte[]` listed as UTF-8, an assumption or a pipeline note. A method whose folds are all
numeric gets none, as in the plugin (`if (!decrypted.isEmpty())` in `StringDecryptPass.visit`);
the report still counts its folds. A method at tier 3 or 4 prints its lifted IR or smali and gets
none. The comment is `/* dex-rs deobf: <n> folds; strings: "..", ".." */`, `<n>` counting every
record but removals (branch folds included), the strings in record order, each truncated to 80
code units with `..`, at most 20 listed, followed by one line per
assumption the method relies on (`assumes ViewConfiguration.getTouchSlop() in [0, 255] (AOSP
frameworks/base core/java/android/view/ViewConfiguration.java, android-1.6_r1 to
android-16.0.0_r1)`, one line per range when a fold rests on several, whose record joins
them with `; `; `assumes an appended-key decryptor: <cipher>, the key the blob's last <n>
bytes`; or `pipeline <name> <version> replaced <raw class>.<name><descriptor>`; a removal's
assumption is its fold's and prints no line of its own) and one per pipeline note,
`<pipeline>: <text>` (never truncated, `docs/PLUGINS.md` §4.4). A record of a method the
stage leaves otherwise unchanged keeps its pipeline notes, which the report shows; the method
prints from its lifted IR and so without them. A
folded `byte[]` whose bytes are well-formed UTF-8 text is listed as `bytes as UTF-8: ".."`. The
text follows the comment rule of `docs/DECOMPILE.md` §7 (backslashes doubled, `*/` written
`* /`); newlines are written `\n` and a lone surrogate `\uXXXX`. `MethodAst` gains
`notes: Vec<Box<str>>` for it (`docs/DECOMPILE.md` §4, §7).

### 12.3 Report

When the stage runs, `report.json` gains the stage's section: the `StageReport` that
`IrStage::report` returns (§1.1), which `export` writes unchanged. It holds the assumptions of
§4.1, with the number of removals and of init-purity decisions that rest on the
framework-initialisation assumption (a reachable removal counts once per framework class whose
initialisation it may skip, unless an access to that class that stays in the cleaned IR
dominates it), and, with `trust-statics`, the static values recorded and the static reads
§4.6 admitted only because of it (each counted under the rule, (a), (b) or (c), that the strict
facts would have applied: the strict rules are applied in that order, each added to the ones
before, and the first that drops it names it; the facts count the values and in-`<clinit>`
reads they record, and the stage the reads it admits, from `EvalFacts::read_trust` and
`clinit_read_trust`); per category (constant, helper call, JDK call, reflective chain,
out-param, builder, branch, de-indirection, inlined wrapper, assumption, pipeline) the fold
count; the rewrites plugin run P5 added past the jadx plugin, apart from the fold categories
they share (`rewrites`: `forname` of §7.3, `field_read` of §8.2, `out_param_call` of §10.1);
refusals by reason (`budget`, `budget-share` of §1.5, `verify`, `unrepresentable`,
`helper-refused`, `helper-absent`, `locale`, `identity`, `decoy`, `clinit-order`, `mutable`,
`api-level`, `device-range` of §11.1, `deindirect-<condition>` for the §8.2 condition a
reflective call or field read failed, `inline-<condition>` of §9, `forname-try` of §7.3,
`pipeline-fail`, ...; `helper-failure` is never counted, §3.4, and the assumption counters are
no refusals); the
unscanned methods; the fields each unresolvable write poisoned, with the write's kind
(`field-set`, `unsafe`, `updater`, `var-handle`, `method-handle`), each field once per write
however many of the write's sets reach it (§4.3); the classes whose `during(D)`
unresolved reflection or a framework-callback edge (§4.2, first bullet) enlarged, with the
instruction or call and the number of methods it added; the methods that construct class
loaders or call `loadDex`; the sites the assumption modes would fold, and §11.2's discards
(`would_fold`); per
method the stage did not leave unchanged, its outcome and its `MethodDeobf` counts, refusals
totalled per method. The facts' junk, parity-only and singleton statics (§4.8, §10.6) are
not in the section. The helper's identity or absence (§3.4) and
the plugin's options, `min-sdk` among them, are not in the section: `export` writes them at the top level, with the
enabled plugins and their versions (`docs/DECOMPILE.md` §12). Everything in the report is
deterministic.

## 13. Oracle

The fixed decision: a folded value must equal what running the original code produces, checked
on a fixture set built from the plugin's test samples with d8 and R8 by an exec-style oracle.

### 13.1 Fixtures

`fixtures/src/deobf/<set>/` holds the Java sources of the plugin's samples: `overhaul`
(`overhaul-src`), `opaque` (`opaque-src`), `seedpool` (`seed-pool-src`), `scratch`
(`scratch-object-src`), `stringfog` (`stringfog-src`) and `crypto` (`crypto-decryptor-src`).
Each is compiled with the fixture command of `docs/TESTING.md` (`javac --release 17`; the plugin
used `--release 11`, which changes no shape the samples rely on) and dexed three ways, d8
`--debug`, d8 `--release` and R8 keep-all, at `--min-api 21` as the samples' READMEs say; the
tests run the stage with `min-sdk` 21 (`-P string-decrypt.min-sdk=21`, `DEOBF_MIN_SDK`, added to
the options of every manifest mode that enables the plugin; with the default 1, every §3.2
group §3.6 confirms only from a later level refuses). Each set's `stubs/` holds oracle-only
classes that compile and run the originals and are never dexed: the plugin's
`opaque-src/stubs/android/**`,
and an AOSP-exact port of `android.util.Base64` for `crypto` (its `Dec.java` imports it and the
plugin ships no stub). Each stub is AOSP's implementation, cited by file and tag, or returns a
constant; the Rust emulation of the same member is checked against the same stub.
`stubs-low/` and `stubs-high/` hold only the range classes (§13.4) and are layered over
`stubs/`. `SystemClock`'s stub returns `System.nanoTime()/1e6+1`; values that depend on it are
nondeterministic and excluded from comparison explicitly: the subjects whose values depend on
it (`DeobfSet::clock_subjects()`) are `exec`'s `nondeterministic` list (`docs/TESTING.md`), run
on every side with none of their components compared, since two runs cannot always tell such a
value apart (`(char) (uptimeMillis() % 7)` repeats one run in seven, and O1 and O2 often fall in
one millisecond).

R8 under keep-all can still inline or fold a decoder on its own. A manifest row whose site R8
folded tests nothing in that variant and is marked so; the test checks that the decoders and
their call sites survive in the other variants.

`ali-crackme-1.apk` has no sources and is checked by properties (§13.4).

Stage 4b (plugin run P4) adds a set `trust` whose sources exercise §4.1's fifth assumption
from both sides: tables blocked only by the strict rules (a gson-style `Field.set` on
`getDeclaredFields()` of a computed class; a protobuf-style message whose fields are looked up
by names read from data and written through `Unsafe` offsets; an
`AtomicReferenceFieldUpdater` held in a static, over a field found through
`getDeclaredFields()`; a decryptor that calls `Cipher.init` from every class's `<clinit>`),
each of which folds with `trust-statics` and is refused with `trust-statics=false`. The
`Unsafe` and updater writes themselves are narrowed to instance fields (§4.3, §3.6 P18), so
what blocks those two tables under the strict rules is the lookup by a name the facts cannot
read (§4.4, rule (b)), and a table written only through `Unsafe` offsets and never looked up
folds in both modes. One deliberate violation (`Tamper`: a class whose `<clinit>` fills a
decoy key table that a computed-name `Field.set` later replaces) has folds that are wrong by
design with the option on and refused with it off. Execution equivalence runs the set with
the option off, where no class may differ, and with it on, where the pinned violation
(`tp.Tamper.installed()I` returning 5678 on the original and 1234 recompiled) must show in
every locale and variant and every other difference, `Tamper`'s included, is judged as in
§13.2.

Plugin run P4c adds to the trust set a package `ri` with no static table and no manifest row:
the shapes of §8.2 (3)'s class-initialisation condition (`ri.Use`, whose classes' static
initialisers log what they run) and of the rules the crackme needed (`ri.Shapes`: dead checked
handlers, the objects of a replay and the calls of its slice, objects built afresh in a loop,
P19 lookups, the listed standard streams, array `forName`, a phi receiver, and the negatives
that write what the stage must keep into statics), each with its negative.
`dexrs-deobf`'s `tests/deindirect_init.rs` and `tests/crackme_rules.rs` pin the stage's
decisions on them, and execution equivalence runs them with the rest of the set
(`fixtures/src/deobf/README.md`). The JVM cannot show §8.2 (3)'s class case: from JDK 18 its
`Method.invoke` checks a `null` receiver before it initialises the declaring class (measured on
JDK 25), unlike ART, so `ri.Use.maybeNull` behaves alike in both forms there and only the test
pins it; the interface case shows.

Plugin run P5 adds two sets. `forward` (§9) holds the forwarding wrappers of
`Eval.markForwardingWrappers:731` in classes the obfuscators mark synthetic. javac cannot write
the flag, so the set's `synthetic` file lists `fw.W` and `fw.Late` and
`scripts/build-fixtures.sh` sets `ACC_SYNTHETIC` in their class files before d8 and R8 run; the
oracles run the classes as javac wrote them, which behave alike. Its positives are `W.wrap`
(called by `fw.Use.inlined`: one `append` of the decryptor's result), `W.join` (`joined`: every
parameter a plain argument) and `Late.join` after `Late.touch()` (`afterTouch`: a class whose
initialisation is observable, guaranteed by a call that dominates the wrapper's). The plugin's
own chained example, `sb.append(dec(a, b)).append(s)`, is `W.chain` (`fw.Use.chained`). It is
not a manifest row, because d8 `--release` and R8 reuse `sb` for `append`'s result, so its
parameter is used three times there; `dexrs-deobf`'s `tests/manifest.rs` pins it per variant
(inlined in d8 `--debug`, kept in d8 `--release` and R8). `fw.Neg` has one negative for each of
four conditions of §9: a `synchronized` wrapper (`synced`), a wrapper whose callee observes its
caller through `Thread.getStackTrace` (`stack`), a call inside a `try` (`guarded`), and a call
of `Late.join` with nothing before it that initialises `Late`, whose static initialiser writes
`Neg.log` (`uninit`). Execution equivalence would observe two of them if the call were
inlined, the stack-keyed text (`stack`) and `Neg.log` (`uninit`); the manifest's `keeps` rows
pin all four. The other conditions of §9 have no negative in this set: `dexrs-deobf`'s stage
tests on smali cover the 32-instruction bound, accessibility (a hidden member,
`invoke-super`), a parameter used twice, a monitor, recursion and further caller observers.
`appkey` (§11.2) holds appended-key decryptors (`Eval.isDecryptorMethod:1384`,
`Eval.tryDecrypt:73`) that take their `Cipher` from a cache in a static map, which the
evaluator does not run. `ak.Dec.a`, exactly the mode's default scheme, folds in the mode and is
kept without it. `ak.Dec.b`, the scheme followed by a post-XOR of every byte, is discarded in
the mode as not printable and counted. `ak.Pipe` holds the targets of the pipeline tests of
`docs/PLUGINS.md` §7.

Real obfuscated applications that no fixture reproduces are read from outside the repository
by env-gated tests (`DEXRS_DEOBF_SAMPLES`, `docs/TESTING.md`): `com.mistral.jon`'s
`classes.dex` (the plugin's `comparison/` benchmark: per-class non-`final` `long[]` XOR key
tables and an AES decryptor called from every `<clinit>`), `CrackMe_OLLVM.apk` (StringFog-style
decryptor over 13 `static final` key arrays, reflective names encrypted, gson bundled),
`AliCrackme_1.apk` (§13.4) and the Gemalto SDK DEX of `jadx/samples` (`heavy-obfuscate6.dex`).
They run at the APK's `minSdkVersion` (21 for `CrackMe_OLLVM.apk`) and at 21 for the two DEX
files, which have no manifest (the research runs' level). A decryptor call's argument counts
as constant when the lifted IR builds it from constants and static reads: a literal, or an
array whose every element store that can reach the call dominates it and that nothing else
receives. A call with such an argument that is left, and that no fold record has as its root
(a folded call kept for its effect), must lie in a method that records a refusal or was
refused; the assumption counters (§12.3) are no refusals.
`MutableStringBuilderFoldTest` reads `../../samples/classes.dex`, outside the plugin; it is out of
scope unless copied into the fixtures.

### 13.2 Checks

- **Probes.** For every fold record whose `root` is not `Other` (§12.2), `javacheck probe` (a
  new command, `docs/TESTING.md`) invokes that call reflectively (`setAccessible`), reads that
  static field element, or reads the singleton's field from its static field, after
  `Class.forName(name, true, loader)` in a fresh loader over the original classes and the set's
  stubs, and compares the result with the folded value through the §13.3 projection of
  `docs/DECOMPILE.md`. The test reads the records through `stage_records`
  (`docs/PLUGINS.md` §3.3). An `unknown` argument that the evaluation never used as a receiver
  is passed as `null` or zero, since the value does not depend on it. A fold whose root call has
  an opaque receiver, or an `unknown` argument with `receiver: true`, is covered by execution
  equivalence only; so is a fold whose root is `Other`, which includes a call with a scratch
  object or a frozen singleton as an operand (§12.2), and a fold whose root is a call to a `void`
  method other than a constructor: the root of an out-param fold (§10.1) is the writer call,
  which returns nothing, and the record does not name the slot it filled. This is the fixed
  decision's comparison of each folded constant with the original's result.
- **Execution equivalence.** `docs/DECOMPILE.md` §13.3, run on each deobf set with the stage on:
  the original against the recompiled deobfuscated output. No difference is allowed, except one
  that the same export with the stage off shows with the same content (the differing
  components with their original and recompiled values, or the same missing one): that is a
  Phase 3 defect, listed with its method (`docs/ROADMAP.md`, stage 3). This also covers folds
  with other roots, removed branches and removals.
- **Manifest.** Each assertion of the plugin's fixture tests (`OverhaulFixtureTest`,
  `OpaqueFixtureTest`, `SeedPoolFoldTest`, `ScratchObjectFoldTest`, `StringFogTest`,
  `CryptoDecryptorTest`) is a row `(set, class, method, kind, text)` with kind `folds-to`,
  `keeps` or `does-not-contain`, checked on dexrs output for every variant. Rows are written
  against dexrs's printer, not jadx's. A row whose text names a local or a parameter uses a
  pattern that accepts both the debug-info name and the type-derived one (`unbox`:
  `return Integer\.parseInt\((s|str)\);`; `builderAsArg`: the inner builder by either name, since
  dexrs prints the outer one as `"tag:" + inner`). A row the plugin asserted on a whole class has
  method `*`. Matching ignores comment lines. Each row has a `stage` (the ROADMAP stage whose
  features it needs; for a `keeps` or `does-not-contain` row, the first stage at which it must
  hold) and a `mode` (`default`, `device-ranges`, `appended-key-cipher`, `disabled` or
  `<option>=<value>`, `docs/TESTING.md`). Rows that need the helper (crypto, `regexOk`,
  BigInteger and BigDecimal sites, Unicode-table and non-SHA-2 digest sites) are required only
  when a JDK is present; every other row is required without one. The manifest records these
  changes from the plugin's expectations, each row with the plugin's text and the reason:
  overhaul `upper` (`"title".toUpperCase()`) is `keeps`, by §3.5; the decoder `a` of `use1` to
  `use3` updates the counters `$10` and `$11`, so its call stays (§7.2, §10.1) and `use1`'s
  `does-not-contain " a("` and `does-not-contain "new Object[1]"` rows become `keeps` rows;
  `use1`, `use3` and `escapingSlot` read `ViewConfiguration.getTouchSlop()` or
  `getDoubleTapTimeout()`, which are ranges (§11.1), so with the default options their fold rows
  are `keeps` rows, and in the mode `device-ranges` they are `folds-to` rows on the read, checked
  under §13.4; `use2` and `use4` fold with the default options; `pool.Use.joined` becomes
  `folds-to "vbox86/goldfish"`, because the plugin's `"vbox86"` row passed only through its
  summary comment; crypto `Use` keeps `Dec.b(`, which reads `java.util.Base64` (API 26, above
  `min-sdk` 21), so §7.1 (b) keeps the call while its value folds. A row whose fold rests on a
  §3.6 row names it. If the stage that confirms
  that row finds it does not hold at API 21, the manifest row becomes a `keeps` row with the
  finding and the sources read as its reason; a §3.6 row left unconfirmed leaves its manifest
  rows required, so the stage's acceptance fails until it is read.
- **Unit tests.** `HandlerUnitTest` and `EvalUnitTest` assertions become unit tests of
  `dexrs-deobf`, except those that contradict §3 (the `Locale.ROOT` and `Math`-as-`StrictMath`
  cases), which are listed with the rule that replaces them.
- **Robustness.** `dexrs-deobf/tests/mutation.rs` mutates the code items of every deobf fixture,
  as `dexrs-lift/tests/mutation.rs` does, and runs `scan`, `merge` and `clean` over them: no
  panic, and every `Cleaned` IR passes `verify_with`.
- **Not checked.** The reference profile of `docs/DECOMPILE.md` §13.5 is not an acceptance item
  for runs with the stage on: folds change the profile by design. Phase 3's profile acceptance
  runs without plugins. Nor is the identity assumption of §6.4: the execution oracle compares
  strings by content under a constant identity hash (`docs/DECOMPILE.md` §13.3).
- **Neutrality.** By the procedure of `docs/PLUGINS.md` §7: with the plugin crate compiled in and
  not enabled, every Phase 3 export is byte-identical to a build without it. With the stage
  enabled and the helper off, only helper rows change.
- **Determinism.** `docs/DECOMPILE.md` §13.7 with the stage on (helper off, and helper on).

### 13.3 Environment

The originals run with `-Dfile.encoding=UTF-8 -Dsun.jnu.encoding=UTF-8` (Android's fixed default
charset), the set's stubs in every loader of both sides, the originals and the recompiled output
(`javacheck`'s `stubs`, `docs/TESTING.md`), and every probe and execution twice, under
`-Duser.language=en -Duser.country=US` and under `-Duser.language=tr -Duser.country=TR`. A folded
constant must equal both results. A difference fails the fold rule that produced it; it is not
excluded as nondeterministic.

### 13.4 Assumption folds and the crackme

Folds under §11.1 run against two stub sets, one returning the low end of every modelled range
and one the high end, and must equal both. They are reported in their own category and are not
part of the "no difference" assertion. A set's `stubs-low/` and `stubs-high/` hold the classes
of the range getters its DEX calls, each getter returning that end of its row of the stage's
table (`jdk::ranges::RANGES`). They are layered over `stubs/`, so a loader gets the range set
first. A test checks every member against the table: each is a row, the two sets define the
same members, every row the DEX calls is defined, the AOSP stub's constant lies in the range,
and each compiled member returns its end when run. The opaque set's range folds are out-param
folds whose root is the `void` writer, so the check runs both probes and execution
equivalence: every fold record is probed, and the recompiled `device-ranges` export runs
against the originals under each set in both locales; each method a `device-ranges`
`folds-to` row names must show a fold resting on a range (its assumption one or more of the
table's lines, §12.2) in every variant, and a unit javac rejects in that export but not in the
stage-off export is a failure. The clock is a constant under both sets, so no subject is
declared nondeterministic there. §11.2 folds and pipeline replacements are reported only.

The crackme is checked by properties, which require the JVM helper: its class and member names
are decoded through `BigInteger` (`new String(new BigInteger(b).divide(..).toByteArray(),
"UTF-8")`, §3.4), and its decoders `access$_T11306` and `access$_T15566` take `System.out` or
`System.err` as an argument they ignore (an opaque value, §5.1). With a JDK, and with the
`min-sdk` the test states (the APK's `minSdkVersion` when its manifest declares one;
`AliCrackme_1.apk` declares none, and the test states 21, as the sample tests of §13.1 do and
as a user who knows the devices sets it, §14), in `k2015.a1.Check`'s exported source with
comments and the contents of literals left out: no `.invoke(`; outside the bodies of the two
decoders, no call of either decoder and no key-table arithmetic (no compound assignment of one
array element from another, no `new BigInteger(`); the `BigDecimal` chain called directly
(`BigDecimal.valueOf(` present outside the decoders); and the unit recompiles under §13.2 of
`docs/DECOMPILE.md`. The test also checks the five rewrites of plugin run P5 there
(`docs/ROADMAP.md`): no `Class.forName("k2015.a1.Check")`, no `getField(` or
`getDeclaredField(`, no remainder by 1 or -1, no mask comparison with a constant result and no
`(Object)` cast, the class printing at most the 98 lines it printed before them. Without a
manifest's level Android's default is
API 1, at which every §3.6 row and §3.2 group is on its fallback (no AOSP tag below API 4
exists), so these properties cannot hold there; the test also reports the counts at `min-sdk`
1 and asserts nothing on them. Without a JDK the test reports how many `.invoke(` calls and
decoder calls are left and asserts nothing else.

## 14. Not ported

| plugin behaviour | reason |
|---|---|
| RC4 by method name `b`, Base64-helper detector, inline-XOR table | they decide values without running the callee and can print a wrong printable string (§6.1); the evaluator folds the same helpers by running them |
| appended-key decryptor as a default | an assumption about the scheme (§11.2); kept opt-in |
| device ranges as a default | an assumption about devices (§11.1); kept opt-in |
| printable check as acceptance | evidence of nothing (§6.1) |
| dropping stores into never-read or junk statics, and decoder calls that make them | observable (§7.2) |
| `Locale.ROOT` case mapping, `StrictMath` for `Math` | not what ART computes (§3.4, §3.5) |
| `Double.toString`/`Float.toString` folding, and every member defined through it (`BigDecimal.valueOf(double)`, `Arrays.toString` of `float[]`/`double[]`, `append(Object)` of a boxed `Float` or `Double`) | ART, the spec and JDK 19+ differ (§3.2) |
| `hashCode` of `BigInteger` and `BigDecimal`; `BigDecimal.doubleValue`/`floatValue` until both roundings are shown correct | the API leaves the formula open and libcore's `java.math` is not OpenJDK's (§3.4) |
| regex calls outside the subset both engines agree on | Android's regex is ICU4C, the helper's is OpenJDK's (§3.4) |
| with the default `min-sdk` 1: removal of framework accesses added after API 1 (`StandardCharsets` reads, `Objects.requireNonNull`, both API 19), Unicode-table folds, and the inputs where libcore below API 24 differs (§3.1) | an older device throws a linkage error or computes another value (§3.1, §3.4, §3.6 P8); a user who knows the APK's minimum sets `min-sdk` |
| cipher, `Mac` and digest algorithms SunJCE offers but Android's tables do not list from `min-sdk` on (`RC2`, `RC5`, `CAST5`, `BLOWFISH`, `CHACHA20`, `IDEA`, `SEED`, `ARIA`, `CAMELLIA`, `SM4`, `PCBC`, `CFB8`, ...) | the original throws `NoSuchAlgorithmException` on such a device (§3.4) |
| allow-listed members whose result is not an evaluator value (`String.chars`, `codePoints`, `Arrays.asList`, `Arrays.stream`, `Charset.aliases`) | no representable value and no consumer the evaluator models (§3.2) |
| local array reconstruction from every `aput` on the variable in program order, unresolved ones skipped (`Evaluator.reconstructLocalArray`, `reconstructFilled`, `ObjectEvaluator.resolveVarargsAllowingNull`) | applies stores after the use and stores on other paths (§5.5) |
| the app-method path of `Method.invoke` (`ObjectEvaluator.symbolicMethodInvoke`), which drops the receiver and checks no access | folds a value where the original throws (§8.1) |
| forwarder inlining of `synchronized` wrappers and of wrappers whose callees inspect the stack | inlining drops the monitor or the frame (§9) |
| the inline `as string:` comment on a folded `byte[]` | the AST has no expression comments; the method comment lists it (§12.2) |
| `replaceInsn` pipeline results | no IR crosses the JSON boundary (`docs/PLUGINS.md` §4.4) |
| jadx-gui "Copy as string-decrypt pipeline", `ScriptBridge` classloader bridge, `deobfDump`, `printTestClasspath`, METHOD_DETAILS and unload attribute handling, MOVE replacement shapes, the `(intExpr) == true ? :` non-fold | jadx mechanics with no dexrs counterpart |
| `Charset.contains` (refused by the helper, §3.4) | Android delegates it to ICU's native `NativeConverter.contains` over converter sets (libcore `CharsetICU` at android-4.4_r1, `external/icu` `libcore_bridge` at android-16.0.0_r1), which OpenJDK's per-charset `contains` does not reproduce; the native side was not read |
| `Random.nextGaussian` (refused by the helper, §3.2, §3.4) | it needs `StrictMath.log`, fdlibm, which Rust does not carry, and the helper would need a seeded `Random` as a recipe of its seed and every call made on it since, a recipe kind it does not have |
| `Cipher.getBlockSize` (refused by the helper, §3.4) | provider-specific; Conscrypt's and Bouncy Castle's engines were not read for it |
| `Cipher.update(byte[])` (refused by the helper, §3.4) | how much output an update returns, and what a decrypting cipher with padding holds back, differs between SunJCE, Conscrypt and Bouncy Castle |
| `ViewConfiguration.getLongPressTimeout`, `getKeyRepeatTimeout`, `getKeyRepeatDelay` as device ranges | user settings (`Settings.Secure`) that no AOSP source bounds (§11.1) |
| device-range getters inside a callee, a `<clinit>` simulation or through `Method.invoke` | ranges are read only at a root call of the method being cleaned, so that no evaluator value rests on an assumption (§11.1) |
| `ViewConfiguration.getScrollFriction` | a resource (`config_scrollFriction`, overlaid by OEMs) at android-16.0.0_r1; a float no range table carries |
| `PointF.length` | `Math.hypot`, a transcendental refused while §3.6 P15 is on its fallback |
| `Process.getGidForName` | native `getgrnam` over bionic's group tables, not read |
| inputs of `KeyEvent.getDeadChar`, `normalizeMetaState`, `keyCodeFromString`, `MotionEvent.axisFromString` beyond the ones §10.2 lists | dead-key tables, `Normalizer` and native label tables, not read |
