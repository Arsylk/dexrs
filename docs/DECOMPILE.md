# Decompilation

This is the contract for turning the program model into Java source: the
program-wide plan, the per-unit pipeline, framework knowledge, the idiom
passes, class assembly, fallback, and the oracles that decide whether the
output is right. Read `docs/ARCHITECTURE.md`, `docs/IR.md`, `docs/MODEL.md`,
`docs/TYPES.md` and `docs/STRUCTURE.md` first. Kotlin output (Phase 4) reuses
everything here, adds the passes of `dexrs-kotlin` and a second printer, and
re-lowers whole units for its verifier.

The rules below were written against the d8 and javac that build the fixture
corpus (d8 9.2.4, R8 9.5.28, javac 25 at `--release 17`) and checked against
them: every d8 and R8 shape named here occurs in `fixtures/dex` unless it is
marked *(no fixture)*, which means it comes from another compiler, version or
setting, and every javac rule cited was confirmed with that javac.

## 1. Pipeline

```
plan                once per program      dexrs-decompile   units, aliases, name environment, throws (§2)
per unit, in parallel over units:
  lift              each method with code dexrs-lift        code item -> MethodIr (SSA, local bindings)
  deobf             when a stage is on    plugin stage      ir_of: the cleaned MethodIr the plan computed (docs/DEOBF.md)
  signatures        once per unit         dexrs-types       UnitSignatures from the unit's IRs (callees, fields, classes)
  for each method with code, in parallel:
    infer                                 dexrs-types       MethodIr -> TypeTable
    structure                             dexrs-structure   MethodIr + TypeTable -> Body (typed AST), completeness check
  skeleton                                dexrs-decompile   UnitAst: every class of the unit, declarations, bodies (§9)
  idioms            fixpoint              dexrs-idioms      UnitAst -> UnitAst (§8)
  legalise          after each fixpoint   dexrs-idioms      casts, copies and qualification javac needs (§8)
  finish                                  dexrs-decompile   verify, tier drops, derived hiding, class placement (§10)
  print                                   dexrs-ast         Java text + source map (§7)
```

Every step is a pure function of its inputs, the finished `Program` and the
`Plan`. The plan is the only state shared across units; it is computed once,
deterministically in `ClassId` order, and never changes afterwards. A step
that fails for one method drops that method to a fallback tier (§11); it
never fails the unit. Every stage of a method (lift, infer, structure,
idioms) runs under a deterministic fuel budget (`dexrs_ir::Fuel`, counted in
work units, not time). `structure` takes the output target (Java or Kotlin),
and so will Phase 5's cache keys.

With an IR stage enabled (`docs/PLUGINS.md` §4.1), the plan computes the
stage's whole-program facts and runs it over every method with code before
it decides units and aliases (`docs/DEOBF.md` §1.3). `ir_of(m)` is then the
stage's cleaned IR, or the lifted IR where the stage left the method alone,
and every step that reasons about the code that prints (signatures, infer,
structure, restructure, `MethodFacts::ir`, `lift_other`, the throws
summaries, the inner table, enum and record order) reads `ir_of`; the listing
tier prints the lifted IR (`docs/DEOBF.md` §1.2). Without a stage `ir_of` is
the lifted IR and nothing changes. Plugins attach only through the hooks of
`docs/PLUGINS.md`.

## 2. The plan

`Plan` is a `dexrs-idioms` type: the passes read it, and it holds the alias
table (`dexrs_ast::AliasTable`) and the name environment
(`dexrs_ast::NameEnv`) that the printer reads. `dexrs-decompile` computes it
with `plan(program: &Program<'_>, opts: &DecompileOptions, hooks: &Hooks<'_>)
-> Plan` (§12; `Hooks::none()` without plugins), which
requires a finished program with its reverse-reference index built
(`program.build_xrefs()`). With hooks, the plan is a pure function of the
program, the options, the enabled plugins with their versions, the registered
replacement pipelines with their versions and the JVM helper's identity, and
it records all of these (`docs/PLUGINS.md` §3.2).

- **References.** "Every reference to X lies in unit U" counts instruction
  sites from the index (with the method-handle targets of §4), method
  prototypes, field types, superclasses and interfaces that name X, and the
  annotation references (annotation types, `Class` and enum element values)
  that the plan collects itself from every annotation set. With an IR stage,
  it also counts the references the cleaned IRs make that the lifted IRs do
  not, added as declaration references from the referring class, each member
  reference also under its class's key; references a fold removed are not
  subtracted (`docs/DEOBF.md` §1.4).
- **Units.** A unit is one top-level class and everything printed inside it.
  (1) A class whose `dalvik/annotation/EnclosingClass` or `EnclosingMethod`
  annotation names a defined class joins that class's unit, transitively.
  (2) A synthetic class with no enclosing annotation joins a unit when every
  reference to it lies in that unit; this is how d8's lambda classes
  `Outer$N` (synthetic, final, source file `D8$$SyntheticClass`), its
  constructor tag classes `Outer-IA` (referenced only from prototypes) and
  `$$ExternalSyntheticLambdaN` classes *(no fixture)* find their unit. Rule (2) is applied
  repeatedly in `ClassId` order until no class moves; a supertype of the unit's
  top-level class never joins, since no class can extend its own member. A class without
  enclosing annotations whose superclass is an `ACC_ENUM` program class joins
  its superclass's unit when it is `ACC_ENUM` itself or when every call of
  its constructors, other than its own `this(..)`, lies in a method of that
  enum (kotlinc's enum entry classes lack the flag, and only their enum's
  `<clinit>` creates them); any other subclass is its own unit. (3) Every
  other class, including a class with no reference at all, is its own unit
  and prints as a top-level class under its binary name. A pass may fold or
  hide a class or member only when every reference to it lies in the pass's
  unit.
- **Aliases.** One program-wide table gives the printed name of every class,
  field and method; the printer takes every name from it. It renames names
  that are not Java identifiers or are keywords (JLS §3.8, §3.9); two fields
  of one class with one name; two methods of one class with one parameter
  list, unless one is a bridge of the other that javac regenerates (§9), in
  which case the pair is one source method; methods Java would confuse with an
  inherited one or with the bridge that calls them (§9, headers and overrides); a nested class named like an
  enclosing class; the unnamed package (mapped to `defpackage` when classes
  in named packages refer to it); fields named like a root package used in
  the same scope (a field is renamed when any class of its scope, the
  subtypes of its declaring class and the classes nested in them, refers by
  instruction, method handle or declaration to a class or member under that
  root; a private field counts its subclasses too); class names that are
  restricted identifiers (`var`, `yield`, `record`, `sealed`, `permits`;
  type-parameter names keep theirs); classes whose renamed qualified names
  would collide (`a-b/X` and `a_b/X`); and, always, fields named `$assertionsDisabled` or
  `val$<name>` and methods named `$deserializeLambda$` or starting with
  `lambda$` (javac rejects a declared field that collides with the
  `$assertionsDisabled` or `val$x` it synthesises, and for the methods it
  writes a duplicate the JVM rejects; it renames its own `this$N` and
  `$VALUES` on a collision, so those keep their names). An enum constant is
  named after the name its `<clinit>` passes: an `ACC_ENUM` static field that
  `<clinit>` assigns `new E("NAME", ordinal, ..)` (directly, or through Redex's
  creating method, a static method of the class whose code only creates an
  instance through a constructor of the class with its parameters in order and
  returns it) with a literal `NAME` that is
  a legal identifier gets `NAME` as its alias (R8 renames the field but keeps
  the string, which `name()`, `toString()` and `valueOf` return; collisions
  resolve like any other alias collision). An enum constant (a static
  `ACC_ENUM` field of an `ACC_ENUM` class), under its claimed name or its
  own, is exempt from the root-package field rule: `name()`, `toString()` and
  `valueOf` return that name. Its name obscures the root package in its unit
  for §7, whose aliases rename the program types under the root that could
  not be imported; only when a framework type under it would need a new name
  is the constant renamed after all (`f<id>`), and its `name()` then differs
  from what prints. Keys: classes by `TypeId`; fields by their resolved
  declaration (`resolve_field`); methods by override group: the connected
  components, built with union-find, of the `overridden_by` relation over
  every declared method, plus a link, for every class C, between each
  interface method C must implement and the method of the same name and
  descriptor C inherits from its superclass chain. A group that contains a
  framework method (with or without a `MethodId`, §4) is never renamed. A new
  name derives from its key (`C`, `f` or `m` followed by the class,
  declaration or group representative number), so every unit and every
  reference agrees; its declaration prints `/* renamed from: <escaped
  original> */`. A pass that folds a renamed member hides it under its alias.
  Export writes a renamed class under its new name. In a Java run a field is
  also renamed when it is named like a member class of its own class (declared
  or inherited) that a place taking only a name may name (a method reference's
  qualifier, an enum constant in an annotation, the interface of a static
  call; §7), and when it hides a protected field that code of another package
  reads from below it (JLS §6.6.2.1 leaves that code no cast). A class, field
  or method the program only refers to (a library's `toPx-0680j_4`, `-Buffer`,
  package `auth-api`) whose name Java cannot write prints with `_` for every
  character it cannot, a name that depends on the original alone and that no
  other name of the program has, so all uses agree; a method of the program
  that may override one of a class outside it takes the same name instead of
  `m<id>`. No declaration shows the original, so every use prints `/* renamed
  from: <original> */` before the name, an imported class after its import.
- **Proposed names and short names.** A name provider (`docs/PLUGINS.md`
  §4.3) may propose the base name of a class, field or method to which this
  table would give a derived name (never an enum constant), subject to every rule
  of this table as if it were the original name: a proposal one of them would
  rename is ignored. The table checks it against every name already decided
  and every original name of the rule's scope, in key order, and resolves a
  collision with the base followed by the key's number, then the derived
  name. The provider is also asked about the class aliases of the
  obscured-package rule (§7), decided in `TypeId` order: a proposal that is
  no valid type name, that the short-name rule renames or whose qualified
  name is a package is ignored, and the base, then the base followed by the
  class's number, is taken only when it is as unique as the derived name
  (no printed simple name of any class, no root package and no original
  simple name of any program class); otherwise the class keeps `C<id>`. A
  field proposal is checked against the fields of the declaring
  class, its supertypes, its subtypes and every supertype of those subtypes
  (framework included); with `rename_short`, a proposal the short-name rule
  would rename is ignored like any other. A method name is refused when it
  equals the printed name of any method in the group's classes, their
  supertypes, their subtypes, and every supertype of those subtypes
  (framework included in each), when that method
  has the same parameter count or is a variable-arity method with no more
  fixed parameters than that count (JLS §15.12.2 tries fixed arity first). The
  option `rename_short` (`--rename-short`, off by default) also renames
  classes, fields and methods whose names are shorter than 3 or longer than
  64 code units, with the exclusions of `docs/PLUGINS.md` §6.2 (framework
  groups, constructors, enum constants, native methods and their classes,
  fields of serializable classes, names equal to a string some `const-string`
  loads or the stage folded). With
  the smart-naming plugin the plan then names verified accessors
  `get<Field>`/`set<Field>` (`docs/PLUGINS.md` §6.4).
- **Name environment.** For every class: the classes of its package, the
  member types of the class and of all its supertypes (framework ones
  included), and the simple names they hide (§7). The plan holds the
  program-wide part (the top-level types of every package that defines a
  class, those of `java.lang`, and each class's own member types); each
  unit completes it before printing with what that unit needs (the types of
  its package that shadow a `java.lang` type, that it prints, that it
  defines, or that are named like the first segment of the package of a type
  it prints, and the outer classes of the member types it prints), since a
  single-type import shadows a same-package type in its file (JLS §6.4.1). A
  query about a class sees the names recorded for it and for every supertype
  its walk reaches (`NameEnv::add_supertypes`; each type once, at most
  `MAX_SUPERTYPE_WALK` = 4096), so the plan may record inherited names on
  each class or once on the declaring type. The environment also records
  which types are interfaces (`NameEnv::add_interface`): every interface the
  unit names or declares.
- **Throws.** The plan lifts every method with code once, in parallel, with
  hints only, and keeps a per-method summary: the checked types each `throw`
  can raise and the handlers that cover it. A program-wide fixpoint over the
  call graph then computes the checked exceptions each body can raise
  uncaught: a `throw` of a checked type; a throw of a handler's own exception
  value that is not reassigned (a catch parameter, or the catch-all rethrow of
  finally, synchronized and try-with-resources) contributes only the checked
  exceptions its protected range can raise that this handler catches and no
  earlier handler of the range catches (precise rethrow, JLS §11.2.2); plus
  each callee's declared exceptions (from `Throws` or the class set) or, for a
  callee in the program without `Throws`, its computed set; minus what an
  enclosing handler catches. The type a `throw` raises comes from its value:
  an exact type is that type; `throw null` (a constant) raises nothing
  checked; an element of an array of known type its component type; a phi
  the least common superclass of its leaves (a handler value counting as the
  types it catches, `Throwable` when the chains do not tell); any other
  reference `Throwable`. Precise rethrow applies to a handler's own value
  read directly or through a phi that reaches exactly that one handler
  value. `Object.clone()` on an array declares nothing. Everything a static
  initialiser raises is undeclarable (legalise wraps it). The summaries and
  each fixpoint evaluation run under per-method fuel; exhaustion counts as a
  failed lift. A method with a `Throws` annotation prints that
  list; any other method prints its computed set reduced to its maximal
  elements; both without the checked exceptions a method it overrides does
  not declare (a program method declares what its annotation says), which
  legalise rethrows (§8). A method overrides what javac says it does (JLS
  §8.4.8.3): the methods of its name and descriptor in its supertypes, those
  a bridge that forwards to it overrides (a generic or covariant override),
  and those of an interface a subclass implements with the inherited method.
  When that inherited method is a framework one, whose clause is fixed, the
  interface's method, whose `Throws` a shrinker removed, prints its
  exceptions instead. Callers count what is printed. `--class` pays the cost
  of the summaries too. With an IR stage the summaries read `ir_of` instead
  of a fresh lift, so a de-indirected call contributes its target's
  exceptions (`docs/DEOBF.md` §1.2).
- **Framework.** Whether a class set is loaded, and which; the report shows
  it.

## 3. Framework knowledge

Application code calls the platform. Without the platform's declarations the
decompiler cannot compute least upper bounds across framework types, resolve
overloads, know which checked exceptions a call throws, read generic
signatures such as `List<E>.get` returning `E`, or print `Map.Entry` instead
of `Map$Entry`. jadx ships a compact set of framework declarations for the
same reason.

- **`dexrs-classfile`** reads the declarations of one JVM class file from its
  bytes: constant pool (every tag), access flags, this, super and interfaces,
  fields (name, descriptor, access, `Signature`, `ConstantValue`), methods
  (name, descriptor, access, `Signature`, `Exceptions`, `MethodParameters`,
  `AnnotationDefault`), runtime-visible and invisible annotations and
  parameter annotations, and the class attributes `Signature`,
  `InnerClasses`, `EnclosingMethod`, `NestHost`, `NestMembers`, `Record` and
  `PermittedSubclasses`. `Code` and other attributes are length-checked and
  skipped. It is a leaf crate with the rules of `dexrs-format`: zero copy, no
  external crates, every offset checked, errors with positions. JARs,
  `.jmod` files (after their 4-byte `JM` header) and the JDK's `lib/ct.sym`
  are ZIP archives: the `dexrs classset` command and the tests open them with
  `dexrs-container`'s ZIP reader and pass each `.class` or `.sig` entry to
  `dexrs-classfile`. Oracle: `javap -p -s -v` declarations on every class of
  `android.jar` and of the JDK's `java.base`.
- **The class set** (`dexrs_model::classset`) is a compact binary file of
  declarations: one string table; per class its descriptor, access, its
  `InnerClasses` entry (outer class, simple name, inner access flags), its
  member classes, superclass, interfaces and generic signature; per member
  its name, descriptor, access, generic signature, declared exceptions, and
  for methods the parameter names and flags and the annotation default, for
  fields the constant value. `ClassSet` owns its bytes. `dexrs classset
  <jar|jmod|ct.sym>... -o <file>` builds one (`--release N` selects a release
  of `ct.sym`; a package an earlier `ct.sym` or `.jmod` input defines is not
  taken from a later input, as a platform module hides it; between JARs the
  class path merges and the first class of a name wins). The repository carries `assets/framework/android-37.dxcs`, built from
  the local SDK's `android-37.0/android.jar`, compressed, under 4 MB.
  `dexrs_decompile::embedded_framework() -> Result<ClassSet>` inflates it.
  Whoever builds the `Program` (the CLI, the tests) owns the set, calls
  `program.set_framework(&set)` before `finish()` and `build_xrefs()` after.
- **Platform of the oracles.** javac `--release 17` takes `java.*`, `javax.*`
  and the other JDK packages from its release-17 platform, not from
  `android.jar`. The tests therefore decompile with a class set built from
  the release-17 declarations of the running JDK's `lib/ct.sym` followed by
  the same `android-37.0/android.jar`, so overload and cast decisions match
  the javac that judges them. Real applications use the embedded set.

Budget: loading the embedded set and joining it to the hierarchy takes under
50 ms.

## 4. Changes to the earlier layers

Phase 3 extends the Phase 2 contracts of the IR and lifter, the model and
the smali printer. Each change is folded into `docs/IR.md`, `docs/MODEL.md`
or `docs/ARCHITECTURE.md` §4.4 by the unit that implements it.

- **IR: ids and fuel.** `CallSiteId` and `MethodHandleId` move from
  `dexrs-ir` to `dexrs_model::ids`; `dexrs-ir` re-exports them, as it does
  `InvokeKind`. `dexrs_ir::Fuel` is a work-unit budget; `lift`, `lift_method`,
  `infer`, `structure` and the idiom driver take `&mut Fuel`. `lift` and
  `lift_method` fail with reason `budget` when it runs out; `infer` records
  the reason in its `TypeTable` (`docs/TYPES.md` §4); `structure` and the
  idiom driver report it.
- **IR and lifter: local bindings.** `MethodIr` gains `local_bindings:
  Vec<LocalBinding { local: LocalRangeId, value: ValueId, at: CodeUnit }>`,
  where `LocalRangeId` is a new `dexrs-ir` id indexing `meta.locals` and `at`
  is where the local acquires the value. The lifter records the candidate
  writes while building SSA and decides the bindings after phi pruning, when
  phi hints and `Null` hints are final. It binds each debug local range
  `(reg, start, end)`:
  - to the value current in `reg` at `start` (what `read_variable` returns
    there, after the instruction that ends at `start`, or the phi at a block
    start), with `at = start`, when that value has the local's width and its
    hint does not contradict the declared type;
  - to every value that an instruction at `p` of `n` code units writes to
    exactly `reg` (the whole pair for a wide local) with `start < p + n <
    end` (`at = p + n`), and every phi placed for `reg` at a block start `b`
    with `start < b < end` (`at = b`), under the same width and hint
    condition. A value written by the instruction that ends a range belongs to
    the range that opens there.
  A hint contradicts the declared type when it is `Prim` or `Exact` of
  another primitive kind or of a class that is provably not a subtype of the
  declared one (`Program::is_subtype` answers `No`), `Wide` for a reference,
  `Int32` for a reference unless the value is a `Const` 0 (`docs/IR.md` gives
  a null `Null` only at a direct reference use), or `Ref` for a primitive. Any other write to `reg`, or to a
  register overlapping it, ends the binding for the rest of the range, except
  three writes that are passed over: a copy of a pruned phi, a primitive Java
  widens without a conversion (byte, short or char into an int local, byte
  into a short local), and a reference the next instruction check-casts in
  place. Overlapping ranges of one register (a wrapping `DBG_ADVANCE_PC`) are
  bound once. The method report counts ranges ended early. Bindings are remapped through
  compaction and pruning and sorted by `(local, at)`. A new invariant:
  every binding names a live value whose width matches the local's type.
  Lifter tests cover locals over moves, phis, wide pairs and register reuse
  (`TryCatch.sharedHandlers`, `DebugInfo`).
- **Model: framework classes.** `Program::set_framework(&mut self, set: &'a
  ClassSet)` before `finish()`. At `finish()` every set class whose
  descriptor no DEX entry defines, whatever the entry's role, gets a `TypeId`
  and a node in the hierarchy. Every walker (`superclass`,
  `superclass_chain`, `is_subtype`, `lub`, `resolve_*`, `overridden_by`,
  `possible_targets`) runs over one internal node index covering defined and
  framework classes; `subclasses` and `implementers` keep returning defined
  `ClassId`s. A member found in a framework class resolves to `External {
  kind: Framework }`. `overridden_by(&self, m: MethodId) -> Vec<Overridden>`
  with `Overridden::{Method(MethodId), Framework { ty: TypeId, name:
  Box<str>, descriptor: Box<str> }}` also reports framework methods that have
  no `MethodId`.
  Without a set, the node space equals the `ClassId`s and every existing
  result is unchanged.
- **Model: declarations view.** One view answers identically for DEX-defined
  and framework classes: `Program::class_decl(ty) -> Option<ClassDecl>`
  (access with the `InnerClass` flags, superclass, interfaces, signature
  text, `Enclosing::{None, Class(TypeId), Method(MethodId)}`, simple name,
  member classes), `method_decl(m)` (access, signature text, throws,
  parameter names and flags, annotation default), `field_decl(f)` (access,
  signature text, constant value), and `framework_methods(ty, name)`, which
  returns an overload set with descriptors as text and interns nothing; and
  `dexrs_types::resolve_framework_method(program, ty, name, descriptor)`
  (plugin phase, `docs/DEOBF.md` §2.1), which finds the declaration by JVM
  method resolution over the class set.
- **Model: call sites and method handles.** `Program::call_site(CallSiteId)
  -> Result<CallSiteSym>` (bootstrap handle, name, `ProtoId`, extra arguments
  as program values) and `method_handle(MethodHandleId) ->
  Result<MethodHandleSym { kind, target: Method(MethodId) | Field(FieldId)
  }>`, decoded on demand through `DexMap`. The reverse-reference index also
  files method-handle targets under the method or field they name.
- **Plugin phase.** `MethodIr` gains `texts` (UTF-16 strings, referenced
  by `ConstValue::Text`) and `externs` (framework methods without a
  `MethodId`, referenced by `InvokeTarget::Extern`), which only the
  deobfuscation stage creates (`docs/IR.md` §1, `docs/DEOBF.md` §2). The AST
  gains `ExprKind::ExternCall { class, name, descriptor, kind, recv, args,
  type_args }`, printed like a call of a class-set method and never renamed,
  and `MethodAst::notes`, comment lines printed before the declaration.
  `InvokeTarget::Extern` never reaches the AST: structure turns it into
  `ExternCall`, and `dexrs_ast::verify` rejects a `Call` whose target is
  `Extern` (the AST has no table to resolve it against). Every consumer of
  the new variants, and every reader of a string constant, is listed in
  `docs/DEOBF.md` §2.2. Plugin run P5 adds `extern_fields` (framework static
  fields without a `FieldId`, read by a `StaticGet` whose target is
  `FieldTarget::Extern`) and `ExprKind::ExternField { class, name,
  descriptor }`, printed `Cls.name`, for the stage's reflective field reads
  (`docs/DEOBF.md` §2.1).
  `LocalDecl::name_hint` becomes `Option<NameHint>` with
  `NameHint::{Dex(StringId), Proposed(Box<str>)}` (§7), and `LocalDecl` gains
  `origin: Option<MethodId>`, the method whose IR a moved local's values index
  (`docs/PLUGINS.md` §4.3).
- **Smali: one method.** `dexrs-smali` gains `Printer::write_method(&mut
  self, class: ClassDefIdx, method: MethodIdx, out: &mut dyn fmt::Write) ->
  Result<()>` (the first definition of `method` in the class data), used by
  the bytecode tier.

## 5. Types

`docs/TYPES.md` holds. Declared types come from, strongest first: the
method's prototype and field types; generic signatures, read through the
declarations view into a `UnitSignatures` built once per unit before its
methods run and read-only afterwards, parsed by `dexrs_types::signature`
(JVMS §4.7.9.1, complete, malformed input rejected with a position); Kotlin
facts in `dexrs-types` vocabulary (Phase 4); and debug-info locals through
the lifter's local bindings. `UnitSignatures` applies a method `Signature`
to the descriptor's parameters after removing those that `MethodParameters`
marks synthetic or mandated, aligned from the end; the skeleton re-applies
the alignment for printing after the passes, also removing the parameters a
pass hid (enum name and ordinal, outer instance, captures). If the counts
still differ, or a parsed type's erasure differs from the descriptor type,
the signature is ignored for that member and the report says so. Field and class signatures
are validated the same way, a class signature part by part: its type parameters stand on
their own, a supertype that does not match the declaration prints raw by itself, and one
naming a class the program does not have prints raw too. Type arguments on a class that
does not declare as many type parameters (R8 drops a class's signature and keeps those
naming it) are dropped. What the hierarchy table (§9, headers and overrides) decides goes
before a signature.

## 6. The AST

`docs/STRUCTURE.md` §3 defines the AST: typed expressions (`JType`, with the
operators `JUnOp` and `JBinOp`, defined in `dexrs-ast`), locals by
`LocalId`, member references by id, provenance `(MethodId, CodeUnit)`, raw
nodes for operations with no Java form, and the structural checks
`dexrs_ast::verify(&Body, MethodKind)`, `verify_method(&ClassAst,
&MethodAst)` (the body, and a compact constructor against its record) and
`verify_enum_constant` (`docs/STRUCTURE.md` §3). `dexrs-ast` also defines
`AliasTable`, `NameEnv`, `Tier` and `PrintOptions`. A `UnitAst` holds every
class of a unit with its declarations and members; each class, field and
method carries `hidden: Option<HiddenReason>`.

## 7. The Java printer

- **Language level.** Output is Java 17 (`javac --release 17`) construct by
  construct, with one exception: a constructor whose code does work before its
  `super(..)`/`this(..)` call that no exact Java 17 rewrite of the
  constructor-prologue row (§8) removes prints that work before the call, a
  Java 25 flexible constructor body (JEP 513, JLS §8.8.7.1), exactly as the
  bytecode runs it. Only such constructors use the form, and a unit holding one
  compiles with `--release 25` (`report.json` lists it under `java25`); every
  other unit is unchanged Java 17. `dexrs_ast::verify_method` accepts the form
  only in a constructor of an ordinary class (no enum, record or interface),
  conservatively: the call is a single top-level explicit `super(..)` or
  `this(..)` after statements that can complete normally; those statements
  hold no `return` (outside lambdas), no local class and no anonymous class,
  name no `this`, `super` or `T.super` (only an enclosing instance, `Outer.this`,
  so no read of a field, no call on `this`, no lambda capturing it), and assign
  a field only as `this.f = v` (plain assignment, outside lambdas) of a field
  the class declares without an initialiser (before `super(..)` or `this(..)`:
  javac 25 compiles both to the store before the call, as the bytecode has it),
  a `final` one only as a top-level statement, once, and not again
  after the call (a field stored otherwise prints without `final`, §9).
  Anything else keeps
  its tier drop (`verify`). A constructor that verifies only in this form at the
  expression tier drops to the statement tier first (reason `verify`), where the
  constructor-prologue row may still give it a Java 17 form; it keeps the flexible
  body at the statement tier only when that tier needs it too.
- **Names.** Classes, fields and methods print through the alias table
  (§2). A local or lambda parameter name is unique among all locals and
  parameters whose scopes enclose it or that it encloses in the method,
  lambda bodies inlined into it included (JLS §6.4); a declared local or
  try-with-resources variable also avoids the names of the locals and
  parameters the lambdas in its initialiser declare, since its scope
  includes its initialiser (JLS §6.3), so the outer name is the one that
  changes (`runnable2` around a lambda's `runnable`); it may shadow a field
  only when that field is not referenced by its simple name in the local's
  scope, and it avoids the simple names of types and root packages used in
  its scope. Locals are named from debug info when bound, otherwise from
  their type (`str`, `list`, `i`, `obj`, `arr`). A name a local name
  provider proposed (`NameHint::Proposed`, `docs/PLUGINS.md` §4.3) comes
  before the type, and is ignored when it is not a Java identifier or is a
  restricted identifier; the rules above apply to it as to any base.
  Numbering, asked for by `PrintOptions::number_duplicates` or by a plugin
  (`Hooks::number_duplicates`, `docs/PLUGINS.md` §4.3), numbers a base that
  several locals of the method take from 1 (`str1`, `str2`) instead of
  leaving the first plain
  (`str`, `str2`); either way each local takes the next number whose name is
  free.
- **Imports.** A simple name is imported only if no type declared in the
  compilation unit, no member type of any of its classes or their
  supertypes, and no type of the same package has that name (name
  environment, §2). Otherwise the type prints fully qualified; a hidden
  `java.lang` name prints as `java.lang.X`. A nested type prints as
  `Outer.Inner` from the `InnerClasses` relation, framework types included.
  `PrintOptions::qualify_all: BTreeSet<ClassId>` prints every type of the
  listed units (named by their top-level class) fully qualified and without
  imports, except where a qualified name cannot mean its type (obscured
  packages, below). Such a type is still imported, and the unit's own
  top-level class prints by its simple name. The oracle uses it to retry a
  unit whose imports fail.
- **`instanceof`.** A class without type parameters that is inner to a generic
  class, or local in an instance method of one, has no raw name where its
  simple name is in scope (`Outer<T>.C`, JLS §4.7), and javac rejects the
  test as unchecked: `C.class.isInstance(x)` prints, the same test.
- **Obscured packages (JLS §6.4.2).** A qualified name whose first segment is
  the simple name of a variable or a type in scope where it prints resolves to
  that variable or type, so it is never printed: such a type is imported
  (single-type import) and printed by its simple name. The plan guarantees
  that this is possible: a type referenced from a unit in which its root
  package is obscured, and whose simple name is also that of another type in
  the unit's scope or of another such type of the unit, gets an alias (§2),
  in `TypeId` order, unique program-wide, which a name provider may propose
  (§2, "Proposed names"). A referenced type of the unit's
  own package counts too when a member type in scope shadows its simple name
  (it must print qualified); an enum constant of the unit named like a root
  package obscures that root like a type (§2). Obfuscated applications hit
  this constantly (a class `k` beside a root package `k`). Where a field
  obscures a class's simple name in an expression, the qualifier of a static
  member prints as a cast, `((X) null).f`, except for a static method of an
  interface, which only the type name may qualify (JLS §15.12.3). The printer
  knows the unit's own interfaces and asks the name environment about the
  others. Wherever no name reaches a class, the printer writes a marker javac
  rejects, `/* dex-rs: class <name> is obscured .. */ dexrs$obscured`, never
  a name javac would read as another type or variable, and lists the class in
  `JavaOutput::obscured` (when `PrintOptions::nav` is enabled, the
  `dexrs$obscured` marker emits a navigation span for the obscured target).
  That covers a missing alias, a method reference or
  annotation value naming a class a field obscures, and an interface's static
  method. The plan's field renames (§2) prevent the field cases it can
  foresee. An imported type whose simple name obscures the package of a type
  that cannot be imported prints qualified instead, when it can. Finish reports
  a unit that lists one.
- **Inner classes of generic classes.** In a static context the simple name of
  an inner (non-static) class of a generic class would mean a type of an
  instance that is not there (JLS §8.1.3), so it prints `Outer.Inner`, raw.
- **Literals.** Exact values: Java escapes for chars and strings (printable
  non-ASCII characters as they are; the file is UTF-8 and javac is given
  `-encoding UTF-8`), `L`, `f` and `d` suffixes, `Float.NaN` and
  `Double.POSITIVE_INFINITY` style for non-finite values, `Integer.MIN_VALUE`
  style for extremes, a cast where the literal alone would change the type,
  char literals for char-typed values. A char literal spells a printable
  character as itself (as in a string), `\n`, `\r`, `\'`, `\\`, `\b`, `\t`
  and `\f` by name, and every other value as `\uXXXX` with lowercase hex
  digits, a lone surrogate included; it never uses a `\u` escape for a line
  terminator, a quote or a backslash, which javac translates before lexing
  (JLS §3.3). With tidy on, the `int` literals that §8.1's char literals row
  turns into `char` literals print so too.
- **Forms javac requires.** An `invoke-super` of an interface method prints
  as `Iface.super.m(..)`. An enum switch label prints the constant's simple
  name. A case group that declares a local prints as a braced block. A `for`
  initialiser variable read after the loop is declared before the `for`. No
  statement follows one that cannot complete normally (JLS §14.22). A
  record's canonical constructor declares its parameters with the components'
  names, types and variable arity (JLS §8.10.4.1). One marked compact prints
  in compact form only when each parameter annotation is also on its
  component.
- **Precedence.** Parentheses exactly where Java's precedence and
  associativity require them, plus around mixed `&&`/`||` and around shifts
  inside arithmetic.
- **Comments.** All comment text the printer emits has every backslash
  doubled, so that no `\u` in it is eligible as a Unicode escape (JLS §3.3),
  and every `*/` written as `* /`. A method's `notes` (the deobfuscation
  record, `docs/DEOBF.md` §12.2) print as one block comment before its
  declaration, under the same rule, with newlines written `\n`.
- **Layout.** Four spaces, braces on the same line, one statement per line, a
  blank line between members.
- **Source map.** For every printed declaration and every expression with
  provenance, its range in UTF-16 code units of the file (javac's diagnostic
  positions) and its id: `ClassId`, `FieldId`, `MethodId`, or provenance
  `(MethodId, CodeUnit)`. A hidden member's range attributes to the member
  that absorbed it. A member dex-rs synthesised that the input lacks (the
  constructor of §9's classes R8 left without one, whose range carries its
  class's id) is also marked synthesised, a `synthesised` record repeating its
  span (`dexrs_ast::SourceMap`); a map without one has no such record. Export
  writes it as `<Unit>.java.map` beside the source.
- **Navigation spans (Java and Kotlin printers).** `PrintOptions::nav: bool`
  (default `false`) enables opt-in exact identifier navigation spans in both
  the Java and Kotlin printers (`dexrs_ast::nav`, re-exported at
  `dexrs_ast::*`). When `false`, the printers allocate zero navigation state
  and preserve byte-identical text and `SourceMap` output. When `true`, they
  record canonical sorted half-open UTF-16 code-unit ranges `[start, end)` on
  every printed symbol identifier (including `dexrs$obscured` markers when a
  class name is obscured) using:
  - `NavKind` (14 variants, `as_str()` wire tags): `Call` (`"call"`),
    `FieldRead` (`"field_read"`), `FieldWrite` (`"field_write"`), `New`
    (`"new"`), `Cast` (`"cast"`), `InstanceOf` (`"instanceof"`), `ClassLit`
    (`"class_lit"`), `Catch` (`"catch"`), `Type` (`"type"`), `Import`
    (`"import"`), `TypeArg` (`"type_arg"`), `DeclClass` (`"decl_class"`),
    `DeclField` (`"decl_field"`), and `DeclMethod` (`"decl_method"`).
  - `NavTarget` (`tag()` / `raw_id()`): `Type(TypeId)` (`"t"`),
    `Class(ClassId)` (`"c"`), `Field(FieldId)` (`"f"`), and
    `Method(MethodId)` (`"m"`).
  - `NavSpan { start: u32, end: u32, kind: NavKind, target: NavTarget }`
    (`contains(pos)`) and `NavSpans { spans: Vec<NavSpan> }` (`new`,
    `is_empty`, `len`, `normalize`, `shift`, `shifted`, `at`), normalized by
    `(start, end, kind.as_str(), target.tag(), target.raw_id())` and
    deduplicated.
  - `JavaOutput::nav: Option<NavSpans>` (relative to `text`, `None` when
    `nav` is `false`); `KotlinOutput::nav: Option<NavSpans>` (relative to
    `body`, mirroring `source_map`; `None` when `false`),
    `KotlinOutput::import_targets: Vec<(String, NavTarget)>` (sorted by import
    path; empty when `false`), and `KotlinOutput::file_nav(&self) ->
    Option<NavSpans>` (combining header `NavKind::Import` spans via
    `kotlin_import_ident_range(&str) -> (u32, u32)` with `self.nav` shifted
    past `self.header()`, normalized; `kotlin_import_ident_range` handles
    packages, backtick-quoted segments, `as` aliases and non-BMP Unicode).
  - Supporting `dexrs-ast` helpers: `AliasTable::{class_rename, field_rename,
    method_rename, is_empty}` for O(log N) rename provenance extraction
    (`Option<(&str, &str)>` of `(printed, original)` when `renamed_from` is
    `Some`), and `NameEnv::{add_kotlin_property_members,
    kotlin_property_members}` for resolving cross-unit `PropRef::Kotlin`
    navigation targets to their backing field, getter, or setter.

## 8. Idiom passes

`dexrs-idioms` turns what javac, d8 and R8 generate back into the source
constructs they came from. Every pass is a rewrite of the `UnitAst` with a
pattern and a safety condition; a pass that cannot prove its condition leaves
the code alone. Patterns key on flags, attributes and body shapes. The names
the JLS or javac fixes for a construct (`values`, `valueOf`, `$VALUES`,
`$values`, `$assertionsDisabled`, `$deserializeLambda$`) may be part of a
pattern together with its flags; other names (`access$NNN`, `-$$Nest$`,
`$r8$lambda$`, `Outer$N`, `-IA`) are hints at most.

```rust
pub struct UnitFacts<'p> {
    pub program: &'p Program<'p>,
    pub plan: &'p Plan,
    pub sigs: &'p UnitSignatures,
    pub methods: &'p [MethodFacts],   // per unit method: MethodIr, TypeTable, Tier
    pub lift_other: &'p (dyn Fn(MethodId) -> Option<MethodIr> + Sync), // outside the unit, uncached
}
pub trait Pass: Send + Sync {
    fn name(&self) -> &'static str;
    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool;  // true when it changed something
    fn targets(&self) -> &'static [IdiomTarget] { &[IdiomTarget::Java] }
}
pub struct Scope<'a> { /* facts, the enclosing class and method, the locals in scope */ }
pub fn java_type(expr: &Expr, scope: &Scope<'_>) -> JType;    // JLS typing of a printed expression
pub fn check_types(body: &Body, scope: &Scope<'_>) -> Result<(), TypeError>;
```

`java_type` applies JLS typing to printed forms: member lookup with type
argument substitution through the receiver's type (§15.12), conditional
expressions (§15.25), binary numeric promotion, boxing and unboxing, string
concatenation. Boxing, generic casts, string concatenation and legalise
decide by it, never by the SSA `TypeTable`, which no longer describes the
code once passes rewrite it. `check_types` checks assignment and argument
compatibility under `java_type`; finish runs it (§10).

The pass list is `COMMON` (every row below except the last two) followed by
the target's own list (`IdiomTarget::Java` adds records; `IdiomTarget::Kotlin`
uses the Kotlin pass list of `docs/KOTLIN.md` §3.2, assembled per unit target
by `dexrs-decompile`'s `PassSets`). The `COMMON` passes `inner.rs`,
`field_init.rs`, `enums.rs` and `lambdas.rs` also populate `ClassAst::folds`
(`JavaFold::{CtorParams, FieldInit, EnumConstant}`) and
`ExprKind::Lambda::origin` for the re-lowering verifier (`docs/VERIFY.md` §2.1)
without changing Java output. The driver runs the list in order, repeating it
until no pass changes anything, at most 8 rounds. Legalise is not in the list:
it runs after each fixpoint, before finish, and again on every body finish
rebuilds (§10), via `run_legalise` for Java units and
`run_legalise_with(unit, facts, pass, fuel)` (with `dexrs_kotlin::legalise()`)
for Kotlin units.

| pass | pattern | safety condition |
|---|---|---|
| inner and local classes | a constructor parameter that the constructor stores, before `super(..)`/`this(..)`, into a synthetic instance field of its class (javac's `this$N` typed as an enclosing class and `val$x`; recognised by the synthetic flag and that use, never by the name, since R8 renames them and kotlinc names captures `$x`: of such fields, the one typed as the immediately enclosing class is the outer instance, the others are captures), or passes unchanged as the corresponding argument of a `this(..)` call to a constructor that does (javac compiles `In() { this(1); }` in an inner class to `In(Outer o) { this(o, 1); }`, which stores nothing itself); `MethodParameters` flags 0x8000/0x1000 confirm it when present but are not required | drop those parameters, fields and stores; read the fields as `Outer.this` and the captured variable; creation sites become `new In(..)`, or `expr.new In(..)` absorbing the `Objects.requireNonNull(expr)` d8 puts before it; every `CtorCall` to such a constructor (`this(..)`, or `super(..)` in a subclass) drops the same arguments, printing `expr.super(..)` when the outer argument is not the caller's own outer instance (a `null` one, as a stub's or a synthesised constructor's call of §11 passes, cast to the enclosing class: javac rejects `null.super(..)`, as it does `null.new In(..)`, whose `null` is cast likewise); the decision that a class is inner (which parameters and fields drop) is made once in the plan from the class's own constructors, so units that create or extend a class printed in another unit apply it too (`outer.new In(..)`, `o.super(..)`, absorbing the `Objects.requireNonNull(o)` d8 or javac puts right before either; a `null` qualifier prints cast to the enclosing class), unconditionally (a creation whose arguments before the outer one have effects is the only one left alone), and the class's own unit applies the decision whatever unit its creations lie in, outside the type check that guards the pass's other rewrites when other units create or extend the class (they apply it unconditionally; a body that then fails the check drops a tier at finish with the arity every unit agrees on); a local class is declared in the innermost block enclosing every reference to it (creation sites and uses of its type), before the first such reference and after the definitions of what it captures; the class's own unit drops a null check of the outer parameter before the call (`Objects.requireNonNull(o)`, `o.getClass()`) with the store; a store of such a parameter right after the constructor call counts as one before it when the lifted code makes it before the call (the constructor-prologue row moved it); (L1) in a class nested in `C`, a read of `C`'s outer-instance field through `this.g`, or through a local that only ever holds `this.g` (declared once with that initialiser and never assigned), counts as a read through `C.this` (`this.this$1.this$0` is `Outer.this`, javac's and d8's chains), when `g` is proved to hold that class's enclosing instance: the class is nested in `C` outside static code, `g` is a synthetic instance field of type `C`, every constructor is structured and stores `g` exactly once from a parameter before its constructor call (or right after it, as above), nothing else writes `g`, every creation passes `this` of `C` or `C.this` there (or, inside the class itself, `this.g`), no subclass calls its constructors, and every reference to them and to `g` lies in the unit; the class then prints inside `C` wherever it goes, and its enclosing instance is what `g` holds; (L2) a captured local that is not effectively final, at the class's one creation site outside a constructor, is read through a fresh local declared right before the statement creating the class with the captured value as its initialiser, when that statement evaluates its own expressions once (an expression statement, a declaration, `return`, `throw`, an `if` condition or a `switch` selector; never a loop's condition or update) and assigns the local nowhere: a local read cannot throw and only that statement could change the local between the copy and the creation; (L3) a capture whose argument at every creation outside the class is the same enclosing instance `T.this`, every such creation lying in the code of the class `O` the class is nested in and `T` being `O` or a class enclosing it (javac's `val$this$0`, Kotlin's captured outer `this`), reads as `T.this`, which inside the class names the same instance; a capture of `this` itself stays a captured variable. Neither the store after the call nor L1 to L3 applies to Kotlin coroutine machinery (the anonymous-classes row), as the class or as the reading class |
| access constructors | a synthetic constructor whose extra last parameter has the type of an empty synthetic tag class (d8 `Outer-IA`; javac 8 `Outer$1` *(no fixture)*) or of an anonymous class of the unit (javac 8 takes the outer class's first one), or is a primitive nothing reads (R8 replaces the tag class by a trailing `int`), whose body only delegates to another constructor of its class with the other parameters in order | callers pass `null` for the tag, or a constant for R8's primitive; `new C(args, null)` becomes `new C(args)` and `super(args, null)`/`this(args, null)` become `super(args)`/`this(args)` (likewise with the constant); the constructor and the tag class are hidden |
| accessors | a static synthetic method whose body is one field read, one field write, or one call and return (`-$$Nest$[s]f{get,put}…`, `-$$Nest$[s]m…`, `$r8$lambda$…` forwarders; javac 8 and Kotlin `access$NNN`) | a call is rewritten only when caller and target print in the same unit; the accessor is hidden once no printed body calls it; an `invoke-super` whose receiver is another object than `this` (a parameter of a static method: R8 staticizes methods, kotlinc compiles `$suspendImpl` as static methods taking `$this`; or any value of the class, once R8 inlined a method into another) prints through a synthesised private instance helper of that class, `private R dexrs$super$m(P.. p) { return super.m(p..); }`, called as `p0.dexrs$super$m(..)`: invoke-super resolves from the class's superclass with `p0` as receiver, exactly what `super.m(..)` inside an instance method of the class does; legalise adds the helper after the fixpoint (the accessors pass first folds every accessor call it can into `super.m(..)` at its call sites), one per called method, named `dexrs$super$<printed name>` (`$2`.. on a clash with another helper or a printed method name, at most 64 per class), only when the receiver's type is the class or a subclass of it and the method is declared by a proper superclass or a directly implemented interface (printed `I.super.m(..)`); its parameter and result types are the called method's as the class sees them through its supertype when they name no type variable, else the descriptor's erasure, the `super` call's argument then cast (unchecked) to the seen type when that names only the class's own type variables; a static synthetic method an IR stage cleaned (`docs/DEOBF.md` §6.2, §7.1) to at most one call statement followed by nothing, `return;` or the return of a value that reads no variable is an accessor whose calls are never folded (its body no longer says what it forwarded) and that is only hidden, on the same conditions; a method a method handle names is none |
| enums | a class extending `java.lang.Enum` whose `<clinit>` builds its constants (`new E(name, ordinal, ..)` stored into static final `ACC_ENUM` fields, ordinals 0, 1, .. in order) and the array of them into one static field (javac's `$VALUES`, assigned directly or from a private static synthetic `$values()`, also through a local `E[] a = $values(); $VALUES = a;`, or kotlinc's before 1.9: `E[] a = new E[n];` first, its length a literal, each constant stored into its element right after its field, `E l = new E(..); A = l; a[0] = l;`, then `$VALUES = a;`; or Redex's, `E[] a = new E[n];` filled by `System.arraycopy(new E[]{..}, 0, a, at, len);` runs that copy the constants in order and cover it; R8 renames it, may inline `$values()` and may rename or remove `values()` and `valueOf()`); kotlinc's (1.9 and later) `$ENTRIES = EnumEntriesKt.enumEntries($VALUES)` after it (R8: `d = b(); e = wq.b.a(d)`), a store into a static synthetic field of the class of a static call, or of a creation R8 inlined it to (`e = new f6e(d)`), whose one argument is the array (its local or its field), or that call with its result discarded (R8 removes an unread `$ENTRIES`) or kept in a local; the name and ordinal constructor parameters (first, or wherever the constructor's `Enum(String, int)` call takes them from: Redex reorders parameters, `E(int ordinal, int x, String name)`); constant bodies in anonymous subclasses, and in any other subclass of the enum that only the constant's creation names (R8's bodies stripped of their annotations, kotlinc's named entry classes without `ACC_ENUM`: its type only by that `new-instance` in `<clinit>`, its constructors only from there, its other members only from its own code, no declaration elsewhere but the constant's own field, whose type R8 narrows to it); constants built through access constructors, or through a static creating method of the enum whose body is `return new E(p0, p1, ..);` with its parameters in order (Redex's; hidden, and refused when anything but `<clinit>` calls it), and through a delegating constructor whose arguments compute from its parameters (Kotlin's `$default` constructor, `(mask & 1) == 0 ? z : false`, a static field `z` too) when every argument of the creation is pure, or does no more than initialise classes the folded arguments initialise first and in that order, and the computation over them is a constant choice (`int` and `boolean` operators on literals: the constant passes the chosen value, and the enum's synthetic constructor that only `<clinit>` calls is hidden); a constructor passing its one constant's own name or ordinal, or both, to `Enum(String, int)` as literals in place of its parameters (R8's propagation: each constant reaching it must pass the same name and ordinal); a constant created through a constructor R8 did not inline: `Enum(String, int)` itself when the enum declares no constructor, or the enum's own constructor on `new Sub` for a constant body without one; a constant whose field R8 or Redex removed (`<clinit>` creates it into a local, `E l = new E("B", 1, ..);`, which the constants' array reads at the constant's ordinal; a read of `l` after the array, `map.put(1, l)`, becomes `valueOf("B")`, the same instance; built through `<clinit>`'s own array, not `$values()`) prints as a constant under the name `<clinit>` passes (`ClassAst::named_enum_constants`), when that name (a literal, or a static field of a class whose static initialiser only stores literals into its own fields: string constants an obfuscator moved) is a Java identifier and no reserved word, no field of the enum prints under it, no other constant takes it, and it is no root package of the program (a field named so would obscure qualified names, JLS §6.4.2): Java declares a field for it that the DEX lacks, while `name()`, `ordinal()`, `values()` and `valueOf` behave the same; before and between the constants, declarations of values their arguments read (`Label l = a.j(R.x); Tag t = Tag.A; F = new E("F", 0, l, t);`): each goes where the next constant reads it, when evaluating the arguments then does the same things in the same order (`class/enum_args.rs` compares the two traces of calls, creations, accesses and first initialisations of classes that have a static initialiser); a value whose evaluation only initialises classes (a literal, a class literal, a boxing call of a literal, a static field that is final or that nothing writes) may be read by any number of constants and by the static block after them, any other exactly once; and a constant reaching its field through copies (`E l = new E(..); E l2 = l; F = l2;`). Recognised by that shape, never by member names | the class is `ACC_ENUM` and `<clinit>` has that shape; when an IR stage cleaned `<clinit>` (`docs/DEOBF.md` §6.2, §7.1) and folded the `$values()` call into the array, stored directly, the one static method of the class without parameters returning that array, which only `<clinit>`'s original code calls (by the program's references) and no printed code calls, is still its method; constants print in ordinal order; the array field and the methods that only return its clone or call `Enum.valueOf` are hidden, and a renamed one that another class calls prints as an ordinary member calling `values()` or `valueOf(..)`; a `$ENTRIES` store stays in the static block passing `values()` (a copy of the same constants) for the array, only when its callee, read on its lifted IR (bounded, charged to the fuel), passes its parameter only to one constructor called on a new instance that only stores it into a final field of its own class, private or read and written by no other class, both besides null tests, `getClass()`, reads of its length and elements, and calls of static methods and constructors that do no more, such as Kotlin's `Intrinsics.checkNotNullParameter`, renamed or not (any other callee refuses, except `kotlin.enums.EnumEntriesKt.enumEntries` outside the program); the constructors' `Enum` superclass calls are kept and marked implicit (Java forbids writing them, JLS §8.9.2); an array field read where `values()` cannot stand for it (R8 made it accessible and inlined `values()` into another class) stays, assigned `values()` first in the static block, when no other code writes it and none changes the array it reads (`JavaFold::EnumArray`), under a printed name other than `$VALUES`; on failure the class-level fallback of §11 prints it, and the reason goes to the report |
| anonymous classes | `new Outer$K(captures)` where `Outer$K` has an `InnerClass` annotation without a name (its access flags may include `static`: kotlinc marks lambda classes created in static code so) or an `EnclosingMethod` annotation, and one creation site; captures are recognised as in the inner-classes row, whatever their names | the class is not `ACC_ENUM` and its superclass is not an enum; it has one supertype Java can write after `new`, a superclass or `Object` and one interface (a class that extends another class and implements an interface has no anonymous form and stays a local class: a Kotlin lambda class extending `Lambda` and implementing `FunctionN`, whose creation, typed as `Lambda`, would not convert where a `FunctionN` is needed, and which a Java lambda would give another runtime class); it is created at one site, and every reference to it lies in the unit; its one constructor is structured and is its superclass call, with the constructor's parameters as the arguments in order (constants may stand among them, so a Kotlin lambda class implementing no interface prints as `new Super(arity..) { .. }` at its creation site), followed by nothing or by field stores (L6): each `this.f = e;` into a different instance field the class declares, not hidden, when no instance field of the class has an initialiser yet and `e` reads no variable (the constructor's parameters and locals have no name in the body; `this`, `Outer.this`, fields, constants and calls stay), holds no lambda and assigns or increments nothing; the stores become the fields' initialisers, the fields printing in the order of the stores at the place of the first (§9): JLS §12.5 runs instance initialisers right after the superclass constructor, in textual order, so every value is computed at the same point, in the same order, with the same exceptions (an anonymous class's initialisers may throw anything, JLS §11.2.3), and reads of the class's fields print `this.f`, so no forward reference arises (JLS §8.3.3); an anonymous class created in a moved value is placed inside the initialiser; a store into a `final` field whose value may be a constant expression (it holds only literals, operators, casts, conditionals and static field reads) leaves the class alone, since as an initialiser it would make a constant variable (JLS §4.12.4), which a read during the superclass constructor would see instead of the default; (L7) a constructor parameter that is neither passed to the superclass nor read goes, with the creation's argument for it, when that argument is pure (a variable, a literal, `this`, or operations over those that run no code and cannot throw; R8 keeps the parameter of an unread `this$0` field it removed), and the site is left alone otherwise; nothing else names the class: no declaration of this unit (a supertype, a field that prints, a method's return type or parameter) or of another (the plan's declaration references), and every expression naming it outside its own code is its creation, a read of or a plain assignment to a local (not a parameter) typed as the class without type arguments, which takes the written type (L4), a member access through such a local whose lookup from the written type finds the same member (a method the class does not declare, or one overriding a public instance method of the written type or its supertypes, so that dispatch reaches the class's code; a field the class does not declare), or any member access through the creation itself (L5: `new Object() { int twice(int x) { .. } }.twice(21)` searches the anonymous class first, JLS §15.12.1); in an enum constant's arguments only its creation; a variable of the class's type can hold only the one creation, and the written type has the class's supertypes but the class itself, so overload resolution, conditionals and inference choose as before; its own code names it only through `this`, and no class nested in it reads its instance as `C.this` or `C.super`, which no Java expression in an anonymous body names; the inner-classes pass has dropped the outer instance and the captures, which map to effectively final locals, to enclosing instances or to fresh copies (that row's L1 to L3). Kotlin coroutine machinery, a class whose superclass chain (at most 64 classes) reaches a class of the package `kotlin.coroutines.jvm.internal` or, renamed, a program class shaped as `BaseContinuationImpl` (abstract, implementing `java.io.Serializable` and an interface its one constructor parameter has, declaring an abstract `Object m(Object)`), is left for Phase 4 (`docs/KOTLIN.md`) under narrower conditions: its constructor is the superclass call alone and passes every parameter, no expression outside its own code names it but its creation, no declaration has its type, and none of L1 to L7 applies |
| lambdas | `invoke-custom` through `LambdaMetafactory.metafactory` or `altMetafactory` (serializable and marker flags print as an intersection cast such as `(Comparator<String> & Serializable)`); d8 lambda classes: synthetic, final, no `InnerClass`, one constructor that only stores its parameters into synthetic fields, one interface method that (after boxing, unboxing and casts) calls one method, directly or through a static synthetic forwarder of its holder (a forwarder is not followed when it is the implementation method itself: the `LambdaMethod` target, javac's `lambda$…` as a hint, or a method whose one call cannot print as a method reference, which is then inlined as the lambda's body), or allocates one instance through one constructor (`C::new`), created at one site; a `com.android.tools.r8.annotations.LambdaMethod` annotation, when present, names the target; R8 lambda groups (R8's merging of lambda classes of one interface): a class of that shape whose constructor also stores a class id (an `int`, `short`, `char` or `byte` parameter; `$r8$classId` unless renamed, a hint only) into a synthetic field, and whose interface method is one `switch` on that field, each case of which (the `default` one included) returns, or for a `void` method makes, one such call or creation, the other fields being the captures; each `new G(.., k, ..)` becomes the lambda or method reference of the case the constant `k` selects | a synthetic `lambda$…` implementation method has no other caller (`$deserializeLambda$` does not count, and is always hidden); a method reference needs no condition on its target's callers; a bound method reference `x::m` over a captured value (which throws `NullPointerException` when it is evaluated if `x` is null, JLS §15.13.3) prints only when `x` is known not to be null at the creation (javac's `Objects.requireNonNull(x)` precedes it, or `x` is `this`, a `new`, a constant or a value already dereferenced); otherwise it prints as the lambda that makes the call; where the interface has no type arguments at the site (it is not generic, or the slot or a raw receiver erases it), a parameter narrower than the erased one is a fresh variable of the erased type that the body's first statement casts, and a method reference that does not take the erased parameters prints as the lambda that casts them and makes the call (Java output only); captured values are effectively final; the lambda class, its forwarder and the annotation class are hidden once nothing printed refers to them; a lambda group has no `LambdaMethod` annotation, every creation of it lies in the unit and passes a constant id (kept by any cast around it) that a case handles, a case whose implementation method is inlined is chosen by one creation only, and the group is hidden once every creation is folded; a d8 lambda class whose method an IR stage cleaned (`docs/DEOBF.md` §6.2, §7.1) to nothing, `return;` or the return of a value that reads no variable, field, `this`, call or creation becomes the lambda with that body (`r -> {}`, `(i) -> false`) on the same conditions, its implementation method (the one synthetic method of the unit that the method's original code called, by the program's references, and that nothing else calls or names through a handle) hidden with it; the lambda drops the creation's arguments, so each must be pure (a variable, a literal, `this`, or operations over those that run no code and cannot throw), else the site is left alone |
| string concat | `new StringBuilder(..).append(..)…toString()`, and `invoke-custom` to `StringConcatFactory.makeConcatWithConstants` with its recipe *(no fixture: d8 desugars it at these settings)* | operands keep `String.valueOf` semantics: no `char[]` operand, the chain is not used otherwise, and the leftmost operand's `java_type` is `String` or a `""` is added |
| string switch | `switch (s.hashCode())` with `equals` tests assigning an index, then `switch (index)` | both switches in one region, the index variable used nowhere else; a null `s` behaves the same (the original also calls `hashCode()`) |
| enum switch | d8's `switch (e.ordinal())`, and `switch ($SwitchMap$…[e.ordinal()])` through a synthetic map class *(no fixture)* | for the ordinal form, every case key is the ordinal of exactly one constant, read from the enum's `<clinit>` (the `new E("NAME", k)` arguments, through `lift_other` when the enum is outside the unit), and a framework enum is left alone unless the class set records its constants in declaration order; for the map form, the map class's `<clinit>` maps every case to one constant and the map class is otherwise unused |
| boxing | `Integer.valueOf(x)`, `x.intValue()` and the like | `java_type` shows Java inserts exactly that conversion at that position, and removing it does not retype an enclosing conditional expression |
| compound assignment | `x = x op y`, `x = x + 1` | the implicit narrowing of `op=` and `++` gives the same value for the variable's type |
| array initialisers | `new-array` followed by `fill-array-data`, `filled-new-array`, or consecutive constant-index stores | the array does not escape before the last store |
| class literals | `Integer.TYPE` and the like | always |
| assert | `$assertionsDisabled` tests guarding `throw new AssertionError(..)`: `if (!$assertionsDisabled && !c) throw new AssertionError(m);` in any of its structured forms becomes `Stmt::Assert { cond: c, message: m }`, printed `assert c : m;`: `if (!F) { if (c') { throw .. } }` with any further conjuncts or nested `if`s without `else` (the assertion is the negation of their conjunction, comparisons flipped and De Morgan through `&&` and `||`); the loop form `L: { loop; throw new AssertionError(m); }` whose loop completes only through `break` and whose one `break` of itself ends such a guard (it becomes `L: loop` with the guard an assertion); d8's copy of the field in a variable assigned once (`boolean z = F;`), whose declaration goes once unread; a message d8 built in a variable named nowhere else (`StringBuilder sb = new StringBuilder(..); sb.append(x);`), folded back into the `append` chain | the field is the class's synthetic static `boolean` (recognised by flag and its value, the `<clinit>` store or folded initialiser `!X.class.desiredAssertionStatus()` with `X` the top-level class, whatever its name), written nowhere else, and the guard lies in that class's code; the `AssertionError` constructor called is the one javac picks for the printed message's type (`Object`, `boolean`, `char`, `int` for `byte`, `short` and `int`, `long`, `float`, `double`, none without a message); the field is hidden once no printed body reads it, every reference to it lies in the unit and its value is its initialiser (a store left in `<clinit>` keeps it printed, under its alias, so that a rebuilt body still reads its value) |
| try-with-resources | javac's expansion with `addSuppressed` | the resource variable is used only as the expansion uses it |
| for loops | an init, a condition at the head, an update at the end of the body | the update is the last statement on every path to the back edge |
| for-each | array index loops over a local copy of the array and its length; `iterator()`, `hasNext()`, `next()` with a cast | the index or iterator is used only by the loop; the loop variable takes the leading declaration's type only when the iterable's element type (`java_type`) converts to it, otherwise the declaration stays, reading a variable of the element type cast to the declaration's erasure when that is a downcast (`for (Object o : c) { T x = (T) o; .. }`), and the loop is left alone when it is not |
| outer access | `this.this$0.x` that the inner-classes pass did not reach | `Outer.this.x`, or `x` when nothing in scope hides it |
| field initialisers | static: the leading `<clinit>` stores, a declaration `T x = e;` directly followed by `F = x;` counting as the store `F = e`; instance: the shared prefix, after `super(..)`, of every constructor that calls `super(..)` | only the first store of a field becomes its initialiser; its right-hand side reads only constants, static fields, fields that already have initialisers, and calls whose arguments are such, never a parameter, a local or `this` outside a field access, and not the field itself or anything a skipped store writes; a local of `<clinit>` written once, by a declaration whose value an earlier folded store put into a static field F of the class that nothing writes again (that store is the only one the program has), reads as F (d8 keeps the value in a register instead of reading the field back), in the stores tested after it and in what stays in the static block; a static store whose right-hand side calls a method or constructor declaring a checked exception `<clinit>` raises (equal, a subtype or a supertype) stays in the static block, which legalise wraps, since an initialiser cannot be (JLS §11.2.3); in an interface every `<clinit>` statement must become an initialiser, otherwise `<clinit>` falls back as a whole; an interface `<clinit>` that is not all initialisers (R8 keeps calls whose results it discards between the stores) prints each field's initialiser as a call of a synthesised `private static` helper of the interface (Java 9+) that runs the statements before that field's store and returns its value, the statements after the last store going into the last helper, only when the pass proves nothing in those statements reads a field of the interface; otherwise the interface keeps its fallback. The helpers are named `dexrs$clinit`, `dexrs$clinit$2`, .. (at most 64 per interface; finish's own fallback helper is `dexrs$clinitFailed`), are caused by `<clinit>` and pass through legalise; a field whose group has no statement before its store (and, for the last group, none after) keeps a plain initialiser when the rules above allow one; the register rule above applies to the helper path too; an annotation type gets no helper; the helper path is refused when `<clinit>` raises a checked exception (an initialiser may throw none), when a moved statement holds a `return`, a local class, a constructor call, `this` or an anonymous class capturing variables, or when a variable is used in two groups |
| constructors | `super()` with no arguments, a default constructor | the `CtorCall` is kept and marked implicit, never removed; a default constructor is hidden only when javac regenerates it |
| constructor prologue | statements left before the `CtorCall` after the inner-classes and anonymous-classes passes (Java 17 allows none): (a) stores of the constructor's parameters or of constants into instance fields the class declares (R8's merged classes and lambda groups, Kotlin captures the other passes could not fold, Kotlin continuation and suspend-lambda classes); (b) statements that do not use `this` (null checks R8 moved before the call, argument computations) | three conditions on the constructors the call runs, read on their lifted IR (bounded, charged to the fuel): (i) every one up to `java.lang.Object`, `this(..)` delegations included, is program code (or `java.lang.Enum(String, int)`, which in every class library only stores its parameters into its own `name` and `ordinal` and calls `Object()`, and so ends the chain as `Object`'s constructor does: Kotlin's parameter null checks before an enum constructor's implicit call) that only stores its parameters or constants into fields its own class declares and calls the next constructor with parameters or constants (a new object counts as a constant when creating it has no effect either: through a listed framework constructor, `new HashMap()`, or a program constructor that satisfies (i) itself, of a class that neither runs a static initialiser of the program, on itself or a supertype, nor declares `finalize()`: a view model's `new ViewModelImpl()`), without branching (no other call, no read, no computation, `this` passed nowhere); (ii) neither the class nor any program subclass declares a method that overrides a method of a supertype, every supertype of those classes (interfaces included) is defined or a framework class, the program constructors of the chain the `super(..)` call runs use `this` only as the object of reads and stores of their own class's fields, as the receiver of the next constructor's call, and as the receiver of calls of a private method of their class or of a virtual method that no class between the class and its declaration redeclares, whose body uses `this` only so (with no call on `this`), a framework constructor may end that chain, and no class an instance of the class can have (the class, its superclasses and its program subclasses) declares `finalize()`; (iii) for a `super(..)` call: the program constructors of the chain, up to `java.lang.Object` with no framework constructor other than one the table below lists (which counts as a program constructor that uses `this` only so and ends the chain as `Object`'s does), use `this` only as the object of reads and stores of their own class's fields and as the receiver of the next constructor's call, whatever else they compute, call or branch on, and no class an instance of the class can have declares `finalize()` (nothing but the chain can then reach the object before the call returns, and if the chain throws the object is unreachable, so the stores are unobservable until then whatever the class overrides: the Kotlin coroutine family, whose `ContinuationImpl`-style constructors branch on their parameter and call it). (a) moves after the `CtorCall` when the call's arguments (and qualifier) do not use `this` and (i), (ii) or (iii) holds, no moved parameter being assigned before the call; a `this(..)` call needs (i) for its delegate chain, a chain that stores none of the moved fields, and no moved field `final` (after `this(..)` Java takes every blank final as assigned, JLS §16.9). (b) moves after the call only under (i), when the call's arguments and qualifier are free of effects (no string concatenation of an object other than a `String`, no implicit unboxing) and read no variable the statements write; after a qualified `o.super(..)` only when the first statement is the null check javac compiles the qualifier to (`Objects.requireNonNull(o)` or `o.getClass()`). Otherwise a single check of one parameter `x` (a call whose receiver and arguments are `x` and constants: `Objects.requireNonNull(x)`, `x.getClass()`, Kotlin's `Intrinsics.checkNotNullParameter(x, "x")`, renamed or not) before an unqualified `super(..)`/`this(..)` that passes `x` prints in exact order as that call with its argument `x` wrapped, `super(.., dexrs$pre(x), ..)`, through a synthesised `private static <T> T dexrs$pre(T x)` that performs the same check and returns `x`, when every argument before it is free of effects (otherwise the check would run late); `T` is bounded by the erasure `D` of `x`'s declared class type, `<T extends D>`, when the check takes `x` other than where an `Object` goes, and a check needing the type of an array or type-variable parameter keeps its tier drop; identical helpers are shared, and a class gets at most 64 (`dexrs$pre`, `dexrs$pre$2`, .., names the alias table never assigns). A this-free prologue whose statements, in order, only compute the value of one argument of the call (the first argument with an effect, every argument before it being free of effects) moves into a synthesised `private static` helper of the class that takes the constructor parameters it reads, runs the statements and returns that value, called in that argument's place (`dexrs$arg`, `dexrs$arg$2`, .., within the same limit of 64 helpers). A this-free prologue that splits, in order, into consecutive groups each computing one argument (statements join a group when one reads what another writes; a group computes the argument that reads what it writes, and statements no argument reads join the group before them), the groups in argument order, every argument without a group and the argument of every group but the last free of effects, moves each group into its own helper called in its argument's place (Kotlin's `$default` constructors, defaulting one parameter after another): the left-to-right evaluation runs the groups in their order. A constructor with no `CtorCall` on any path (it holds none and no `return` and cannot complete normally: R8's `throw null` body of a constructor it proved is never called) whose body does not use `this` gets an implicit `super()` first when the superclass has an accessible constructor without parameters whose chain satisfies (i) (or is `java.lang.Object`'s) and no class an instance can have declares `finalize()`: running that chain first is unobservable, so `private l() { super(); throw null; }` behaves as the original. The framework constructors that keep `this` to themselves are a curated table in `dexrs-idioms` (android.jar is a stub jar, so the class set cannot tell): only constructors whose source in the platform the class set describes (AOSP for `android.*`, OpenJDK for `java.*`; the few of kotlin-stdlib's coroutine classes and `Lambda`, and `androidx.lifecycle.ViewModel()`, which count when the program extends them without holding them, in the DEX code of an app that does) was read and found to use `this` only to store its own fields and call such a constructor, each entry citing the source and version it was checked against; anything not certain stays out. A framework constructor the table marks pure (its whole chain, field initialisers included, only stores parameters or constants into its own fields and calls the next constructor without branching: `AnimatorListenerAdapter()`, `InputStream()`, `FilterInputStream(InputStream)`, `AbstractList()`, ...) ends a chain that satisfies (i) as `java.lang.Object()` does, read only after the conditions without it failed. A constructor whose calls sit in branches (Redex's merged classes: `switch (k) { case 0: super(); this.a = o; return; default: this.a = o; super(); }`) gets one call first instead, the others removed, when every call is the same unqualified `super(..)` whose arguments are literals or parameters the body never assigns, its chain satisfies (i) (a pure listed framework constructor ending it), the body assigns none of the fields that chain writes, and every path makes exactly one call before it returns or completes (a path that throws may make none), the calls sitting only in blocks, `if`s and `switch`es: the chain has no effect the body could observe and cannot throw, so running it first is unobservable. Otherwise, when every path, throwing ones included, makes exactly one call of the same constructor behind tests of parameters nothing writes and stores that (i), (ii) or (iii) let move, the calls become one whose arguments choose by the same tests (R8's merged classes: `super(k == 1 ? "a" : "b", 6); this.g = k; switch (k) { .. }`): on each path the arguments its call had are evaluated, in their order, none naming a variable of the body or `this`. A prologue that only declares locals, one of them creating an anonymous class that reads neither the instance around it nor such a local, puts each value where the call's arguments read it, when they then do the same things in the same order (`super(C.class, new M[]{new M(A.class) { .. }})`). A constructor is rewritten only when its whole prologue goes; anything else prints as a Java 25 flexible constructor body when §7's conditions hold, and keeps its tier drop otherwise. A constructor whose body R8 replaced with `throw null` (it proved the constructor never called, and dropped its `super(..)`) prints at tier 1 as `super(<cast defaults>); throw null;` through the accessible superclass constructor the §11 stub rule chooses (it must have a `MethodId`), when no constructor without parameters is accessible, each default cast to the parameter type as the class sees it through its generic superclass (§11): the superclass constructor now runs before the exception, which the original program never observes since it never calls the constructor; a prologue that is one declaration of a value reading an enclosing instance (`Outer.this`) and not `this` otherwise, read once as a whole argument of the call after arguments free of effects, puts the value in that argument (JLS §8.8.7.1); a store into a field the plan's inner-class table drops, of a class other units create or extend, stays before the call for the inner-classes pass; a declaration of a value that reads the same anywhere (a literal, a static final field) joins no `dexrs$arg` group: it is copied into every group that reads it, or its value goes into the arguments that read it, when its first read stays where it ran and nothing after the call reads it |
| generic casts | a cast whose target is the erasure of the generic type `java_type` already gives the expression | the declared type comes from a signature; the receiver's printed type carries the type arguments |
| records (`JAVA`) | a class in one of d8's three record shapes: a `com.android.tools.r8.RecordTag` superclass (the default below min-api 35); a `java.lang.Record` superclass with generated `equals`, `hashCode` and `toString` and no annotation (the default from min-api 35); a `java.lang.Record` superclass with a `dalvik.annotation.Record` annotation and `ObjectMethods` call sites (only with d8's internal `emitRecordAnnotationsInDex` property) | components, canonical constructor and accessors have the generated shape, and the generated `equals`, `hashCode` and `toString` are hidden; the `Record` superclass call is kept and marked implicit (JLS §8.10.4); a canonical constructor javac compiled from a compact one (`MethodParameters` marks every parameter mandated, 0x8000) loses the component stores javac appended (`this.c = c;` in component order, reading the parameter, which the body may reassign) and is marked compact, kept only when `dexrs_ast::verify_method` accepts it (otherwise it stays explicit); on failure the class-level fallback of §11 prints it |
| legalise (after the fixpoint) | javac compatibility (in method bodies and in the bodies of the helpers that hold code of another body: the `dexrs$clinit` helpers of the field-initialisers row, the `dexrs$arg` helpers of the constructor-prologue row, and the `dexrs$super$` helpers of the accessors row, those legalise adds included; the other synthesised helpers, `dexrs$pre`, `dexrs$sneaky` and finish's, are built typed): casts that make overload resolution pick the called method (`java_type` of every argument against the overload set from the declarations view); casts on `null` arguments, and on a `null` literal used as the receiver of a method call or a field access or as the array of an array access, to the receiver's own erased type when it names the member's class or a subclass, else to the class the reference names (`((Map) null).size()`; javac rejects `null.size()`); a narrowing cast wherever an int-typed value reaches a byte, char or short slot, and `x != 0` wherever an int-family value reaches a boolean slot (`docs/TYPES.md` §4); an unchecked cast to the declared type wherever a reference value (an assignment, an initialiser, an argument or a return) surely does not convert to a slot typed by a type variable, a parameterised type or an array of them in scope there, and does convert to the slot's erasure (Dalvik records only erasures, and Kotlin's declaration-site variance stores a `p<? super A, ? extends B>` parameter into a `p<A, B>` field): `(K) comparable`, `(T[]) arr`, and through the raw type when the value's type has type arguments, `(p<A, B>) (p) x`, which javac accepts whatever the two parameterisations are; likewise a value that surely does not convert to a slot typed by the capture of `? super X` and does convert to X's erasure is cast to X (`a.f((T) closeable)`, `list.add((T) obj)`), and a call whose receiver's type (or the bound of a type-variable receiver) is parameterised with a wildcard and one of whose arguments surely does not convert to a non-denotable parameter (a captured wildcard, a type containing one, or `? super X` where an unchecked cast to `X` cannot apply), while it converts to that parameter's erasure casts its receiver to its raw type (`((t2) t).j(t.i(x))`, `((Function1) fn).invoke(x)`, accepted with an unchecked warning: each evaluation of a wildcard-typed receiver captures anew, or erases a contravariant parameter whose runtime call takes `Object`); a generic method call whose arguments give one of its type parameters types that contradict each other (JLS §18.3: `scalarXMap(obj, function)` for an `Object` and a `Function<? super T, ..>`) passes the arguments whose type arguments do so raw, and one whose arguments contradict only its slot is cast to it through its raw type (`(Schema<T>) (Schema) schemaFor(t.getClass())`); a call made raw either way, or by a raw argument, has its erased result, and where a reader (a slot, a receiver, an operand that is unboxed) does not take that but takes the type inference gave the call, the call is cast to what the reader takes, the cast javac inserted for the generic result; a reference cast or an `instanceof` javac rejects as inconvertible (two classes, neither an interface nor a subclass of the other; a final class and an interface it does not implement; a generic class seen with provably distinct arguments, JLS §5.5) goes through the operand's raw type, `(C) (Continuation) c`, or else through `Object`, `(Number) (Object) x`, the same `check-cast` (a Kotlin method declared to return `Void` that never returns, cast to what its caller needs); `==` and `!=` between two references neither of which javac casts to the other compare the left one as an `Object`; a field access that name lookup from the receiver's static type would bind to another field or to none (a private field is no member of a subclass or a type variable) prints as `((Declaring) recv).f`, or as `super.f` for a protected field of another package read on `this`, which the cast may not reach (JLS §6.6.2.1), and a hidden static field is named through its declaring class; a method call that member lookup from the receiver's static type would bind to another method (a private method called through a subclass-typed receiver, or a method of the same descriptor in between that does not override the called one) casts its receiver to the class the reference names, `((Declaring) recv).m(..)`; the overload set of a call is the one the printed call searches (JLS §15.12.1: the receiver's static type's methods as well as the reference's class's), the program's own synthetic methods, which print, included, and a parameter typed by the called method's own type variables is compared with and cast to its erasure; a hidden static field prints qualified; a read in a field initialiser or an initializer block of a field declared after it prints qualified (`Cls.f`, `this.f`, JLS §8.3.3); a value captured by a lambda, anonymous or local class is read through a variable assigned once, and a fresh `final` copy is declared before the capture when the original is assigned elsewhere; a catch clause for a checked exception class its try body cannot throw (JLS §11.2.3) keeps its type and the try body gains a first statement `if (false) { throw (E) null; }`, which javac compiles to nothing, unless the body holds a bare `throw null` outside nested `try` statements, lambdas and local classes: its first one becomes `throw (E) null`, which throws the same `NullPointerException` and which javac counts as a throw of `E` (JLS §11.2.2); a bare `throw null` counts as throwing no checked exception, as it does for javac, and `throw (T) null` as a throw of `T`; a conditional expression of a reference type that is no box, whose branches are boxes of two different numeric types (`Integer` and `Long`, which JLS §15.25 would make a numeric conditional that unboxes the branch taken and boxes the result again), casts its first branch to its own type (`z ? (Number) obj : num`), so that it stays a reference conditional, as the two-way phi it was built from is; a checked exception that the printed body of a method (an override, or any method whose code throws in javac's eyes more than the plan's `throws` clause says), of a static initialiser (its block wrapped after the field initialisers took their stores) or of a lambda throws and that its clause, nothing, or its interface's method does not declare, as javac's flow analysis sees the printed code (a call throws what the member of the receiver's static type declares; a catch parameter that is never assigned rethrows precisely; `Throwable` is caught when the rules do not decide the class), is rethrown by wrapping that body in `try { .. } catch (E e) { throw dexrs$sneaky(e); }` with a generic helper `static <X extends Throwable> RuntimeException dexrs$sneaky(Throwable t) throws X { throw (X) t; }` added to the class, which keeps the exception's class (a synthesised member has no id: the `UnitAst` carries its printed name, which the alias table never assigns); a method reference to a class's method, to one of `this` or to one of a variable that the statement before checks for null (or that is the first thing its statement evaluates, which then gets `x.getClass();` before it, JLS §15.13.3) that declares more than the interface's method becomes the lambda making the call, wrapped so; a class of a catch clause that an earlier clause of the statement catches (JLS §11.2.3) goes, its handler never running; the type variables of lexically enclosing classes (of an inner class printed without `static`) and of the enclosing method of a local or anonymous class declared in its body count as in scope outside static code; a value whose type is a proper supertype of its class slot takes a cast to the slot's class when the instruction it stands for has its result check-cast to that class on every path to the slot in the bytecode (type inference dropped the check as redundant while the declaration printed raw); a cast the bytecode does not apply on some path to the slot is never added | always; it only adds what javac needs |

`synchronized`, `finally` and the try regions are recovered by the
structurer (`docs/STRUCTURE.md` §2, step 1), where the monitor and exception
edges are. The idioms never recover monitor operations: those the structurer
could not place reach them only as raw `Stmt::Monitor` nodes, which they
leave for finish.

**Passes from plugins.** `PassSets` builds the driver's list per unit target
(`Java` vs `Kotlin`), merging `Hooks::passes` (`docs/PLUGINS.md` §4.2) filtered
by `Pass::targets` (default `&[IdiomTarget::Java]`), in name order, in the
whole-unit fixpoint and, for `Body`-scoped passes, in finish's incremental
rebuild. A `Class`-scoped plugin pass counts as a class pass for finish's
choice between incremental and whole-unit rounds. A plugin pass may not take
the name of a row of the table or `legalise`, and meets the same checks as
every pass (§10).

**Legalise and printed names.** Legalise's overload sets and its field-hiding
check look members up by their printed names (`AliasTable::method_name`,
`field_name`), not by their DEX names: a method renamed by the alias table is
checked against every method of the same printed name and parameter count in
its class, its supertypes, its subtypes and their supertypes, variable-arity
methods included, framework classes included, and a field against the
fields its printed name hides. With the derived names of §2
(`m<id>`, `f<id>`) the two lookups agree; with proposed names (§2, "Proposed
names and short names") only the printed one is right.

### 8.1 Tidy passes

The idioms recover constructs javac generated; the tidy passes make the
recovered code read like source without changing what it does. They are part
of the decompiler, not a plugin: on by default, off only with
`DecompileOptions::tidy = false` (CLI `--no-tidy`), which exists to compare
outputs and isolate a bug. Each is a rewrite with an exactness condition, like
an idiom: the rewritten code has the same evaluation order, the same
exceptions at the same points, the same values for every type including NaN,
`-0.0`, `null` and overflow, and resolves to the same members; a pass that
cannot prove its condition leaves the code alone. They run in the idiom
fixpoint after the passes of §8 and the plugins' passes in each round, and in
finish's incremental rebuild (§10) (a loop condition a tidy pass exposes is
then seen by the `for` loops row), each rewrite strictly reduces a measure
(labels, jumps, negations, nodes), and legalise runs after them. They rewrite
method bodies, the control-flow passes also the bodies of synthesised
helpers, and the expression passes also field initialisers and enum constant
arguments; boolean values, negations, arithmetic signs, literal casts,
constant locals and char literals also rewrite the bodies of the helpers
legalise rewrites (`dexrs$arg`, `dexrs$clinit`, `dexrs$super$..`). Hex
literals and `this` qualifiers are printing forms of the same switch
(`PrintOptions::tidy`), not passes. The measurements behind the list (labeled
blocks and the rest, counted over hink, mobywatel and the obfuscated samples
on 2026-11-12) are in `docs/notes/readability-2026-11-12.md`.

| pass | rewrites | exact when |
|---|---|---|
| multi-catch | `try { .. } catch (A e) { v = e; } catch (B e) { v = e; } T(v)` where `try` cannot complete normally and the contiguous fall-through catches each store only their parameter into `v` (read only in `T`) becomes `try { .. } catch (A | B e) { T(e) }` (or `V v = e; T` when `v`'s declared type is wider than `LUB(A, B)`) | no `finally` or try-with-resources; merged catches are contiguous so handler dispatch order is unchanged; all merged catch types are pairwise unrelated classes (JLS §14.20); `v` is a non-final local variable, not captured by a lambda or a Kotlin local delegate; `param` name does not collide in `T` |
| labeled blocks | `L: { .. break L; .. }`, the shape javac's and d8's tail merging leaves (hink 2,921 blocks, mobywatel 18,538): (a) a `break L` that ends the then-branch of an `if` at the top level of the block moves the statements after that `if` into its `else`; (b) `if (A) { if (B) { X } }` with no `else` and nothing between becomes `if (A && B) { X }`; (c) a block whose remaining breaks are nested gets its tail (the statements after the last nested construct) copied to every point from which control falls through to it (the `else` branches, created where missing, and the ends of the branches that complete normally on the paths that do not break), after which every `break L` is the end of its branch and is removed, when the tail is at most two statements and 48 nodes, copied to at most 8 places, with no loop, `try`, `switch`, `synchronized`, label, block, local or anonymous class or lambda; (d) a labeled `break` or `continue` whose target is the innermost loop or switch at that point loses its label; a label no jump names is dropped; (e) for `L: { P; LOOP; T }` where every `break L` lies in `LOOP` (`while`/`do-while`, no unlabeled `break`/`continue` targeting it) and `T` cannot complete normally and is copyable, rewrites `LOOP; T` to `while (true) { .. if (¬c) { T } .. }` with `break L` retargeted to `break`. A block is rewritten whole or not at all. A `break L` inside a `try` with neither `finally` nor resources takes the statements that follow (its continuation) into the try body and catch clauses when they are *quiet* (they can neither throw nor do anything but assign locals, return without boxing/unboxing, or jump via a labeled `break`/`continue` to an enclosing label, with no store into a `final` local); when the `try` body cannot complete normally and at most one catch clause completes normally, a non-quiet continuation moves once into that catch clause without duplication. An inner labeled block, a loop that ends only by a jump, or a `switch` with a `default` arm (for a single exit or a pure control-flow exit) takes the continuation before each of its exits, a `break L` in it becoming a jump out of it | (a) and (b) always (each path runs the same statements in the same order); (c) each path still runs the tail exactly once, and a local the tail declares is scoped to the block anyway; never for a tail inside a `try` whose handlers or `finally` a copy would change; a quiet continuation moved into a `try` is one no handler can tell from the original, while a `try` with resources (whose `close()` runs after the body like a `finally`) and a `synchronized` body take none; the result nests no deeper than a body may |
| jump to return | a `break L` (or unlabeled loop `break`) whose continuation is a quiet `return`, a plain `throw local;`, or the end of a `void` body (`return;`), becomes a copy of that exit; a `break L` leaving a labeled block that is the last statement of a loop body becomes `continue;` | no `finally`, try-with-resources or Compose `key` lies between the jump and a `return`/`throw` continuation; crossing a `try` or `synchronized` body requires the continuation to be *quiet* (`throw` never crosses); `return`/`throw` copies are bounded by the labeled-blocks tail bounds; loop-end `continue;` requires no intervening inner loop and evaluates no expression |
| nested conditions | `if (A) { if (B) { X } }` everywhere (no `else` on either, nothing else in the outer `then`) becomes `if (A && B) { X }` | `&&` evaluates `B` only when `A` is true, preserving evaluation order, exceptions and Kotlin smart casts; merged conditions are capped at 8 `&&`/`||` leaves |
| return sinking | `S; return v;` where `S` is an `if`/`else`, `try`/`catch`, `switch` (with `default`), labeled block, `synchronized`, or plain `v = e;` whose every normal-completing path ends with `v = e_i;` replaces each terminal `v = e_i;` with `return e_i;` and drops `return v;` (and any now-dead bare `T v;`) | `v` is not captured by a lambda or a Kotlin local delegate; `return v;` performs no implicit boxing or unboxing; no `finally` or try-with-resources is entered; switches require a `default` arm and no other escaping `break` |
| guard clauses | `if (c) { A } else { B }` where `B` cannot complete normally (ends in `return`, `throw`, `break`, `continue`) and `A` is longer (in statements and expressions) becomes `if (¬c) { B } A`; `if (c) { ..; return x; } else { B }` becomes `if (c) { ..; return x; } B`; implicit-else `if (c) { A } S` at the end of a list where both `A` (longer, ≥ 2 statements) and short `S` (1–2 copyable statements, ≤ 32 nodes) cannot complete normally becomes `if (¬c) { S } A` | the branch that cannot complete normally is the only way past the `if`, so the following statements run under the same condition; no local of `A` is declared in a way that collides after the move (names re-checked); nothing moves out of a `switch` case group, whose declarations' scope runs on into the next groups |
| loop conditions | `while (true) { if (c) break; S }` becomes `while (!c) { S }`; `while (true) { S; if (c) break; }` becomes `do { S } while (!c);`; statements before the `break` (`if (c) { X; break; }`) move after the loop, and so does an arm that ends in another jump out of the loop (`return`, `throw`, a labeled `break` or `continue` of an enclosing statement) | the `if` has no `else` and its `break` targets this loop; for the `do` form, no `continue` targets the loop (a `continue` would test the condition in a `do`, not in a `while (true)`) and `c` reads no local the body declares; when statements move after the loop, no other `break` leaves it, they hold no jump that targets it, and their declarations may take the rest of the list as their scope |
| narrow declarations | a bare `T v;` whose unique uses all lie in a following child body (loop, `if`, `try`, block) or later in the same list, with its first mention being `v = rhs;` (`rhs` not mentioning `v`), moves to `T v = rhs;`; a quiet `for` initialiser separated from `while (c) { ..; update; }` by up to 8 quiet non-interfering statements moves into `for (init; c; update)` | scope only for narrowing (`v` is uniquely declared, non-final, not captured or delegated, never mentioned before `v = rhs;`); for widened `for` init, both the initialiser RHS and every crossed statement are pure and non-throwing, the bridge neither reads nor writes the loop variable, and the initialiser reads nothing the bridge writes |
| boolean values | `c ? true : false` becomes `c`, `c ? false : true` becomes `!c`; `if (c) { return true; } return false;` (and with `else`) becomes `return c;`; `if (c) { x = true; } else { x = false; }` becomes `x = c;`; `x == true` and `x != false` become `x`, `x == false` and `x != true` become `!x` (the literal on either side); `!!x` becomes `x` | `c` and `x` have the primitive type `boolean` (a `Boolean` operand unboxes, which may throw: left alone); the parts of the target `x` have no effect and cannot throw (a local, `this`, a static field, a field or array element of such), since Java evaluates them before `c` in `x = c` and after it in the original |
| negations | `!(a == b)` becomes `a != b` and `!(a != b)` becomes `a == b` for every type; `!(a < b)` becomes `a >= b` (and the other three) only for integral and `char` operands and their boxes; `if (!c) { A } else { B }` becomes `if (c) { B } else { A }` when that removes a negation, `if (c) { } else { B }` becomes `if (!c) { B }`, and `if (c) { if (d) { X } [else { Y }] } else { Z }` becomes `if (¬c) { Z } else if (d) { X } [else { Y }]` (using clean De Morgan when every operand negates cleanly) | floating-point `<`, `<=`, `>`, `>=` are not negations of each other (NaN), so they keep `!( )`; `==` and `!=` are exact negations for every type; both forms unbox the same operands in the same order; an `else if` chain is not swapped (it would nest one level deeper) |
| arithmetic signs | `x + -k` becomes `x - k`, `x - -k` becomes `x + k`, for a numeric literal `k` printed with a minus sign or negated (the minimum integral values and the negative infinities print without a sign and stay). Also `x + -k * y` becomes `x - k * y` and `x - -k * y` becomes `x + k * y`, and likewise when the product is a quotient or a remainder whose left operand is the negative literal (`x + -k / y`, `x - -k % y`) | the left operand is numeric (with a `String`, or a type the rules cannot decide, `+` may be a concatenation: left alone); exact for `int` and `long` in two's complement (`k` the minimum value included) and for `float` and `double`, where `a - b` is defined as `a + (-b)`; the product, quotient and remainder forms because (-k)·y = -(k·y), (-k)/y = -(k/y) and (-k)%y = -(k%y) in two's complement and IEEE arithmetic for `k` other than the type's minimum value, which they exclude (a literal printed with a minus is never one; a negated literal must be non-negative and not the minimum value, since `-(Integer.MIN_VALUE)` is itself), and x + (-z) is x - z in both; the negated product is a computed value, so the binary numeric promotion of the `+` or `-` must widen it exactly as it widens its negation: an integral product must already have the operation's type (`j + -2 * i` with a `long` `j` and an `int` `i` stays: when `2 * i` is `Integer.MIN_VALUE` so is `-2 * i`, and `j + (long) (-2 * i)` is `j - 2^31` where `j - (long) (2 * i)` is `j + 2^31`), while a `float` or `double` product widens exactly |
| redundant copies | an assignment `x = y;` between locals of one declared type, or `x = k;` of a literal of `x`'s type, that stores the value `x` already holds (with no write to `x` or `y` in between on any path, exceptional ones included), the shape try regions leave (`fileOutputStream = fileOutputStream2;` repeated) | the store changes nothing a handler, a `finally` or a later read can observe |
| literal casts | a cast to a primitive numeric type of a numeric literal becomes the literal of that type with the converted value: `(float) 255` is `255.0f`, `(long) 4194304` is `4194304L`, `(byte) -21267` is `(byte) 0xED`, `(int) 2147483648L` is `Integer.MIN_VALUE` (obfuscators and d8 leave `long j5 = (long) 615710221;`, which constant locals then inline) | a cast of a constant to a primitive type is a constant expression (JLS §15.29) of the same type and value, computed by JLS §5.1.2 and §5.1.3 (low bits for integral narrowing, a floating value to `byte`, `short` and `char` through `int`, toward zero with saturation to `int` and `long`, round to nearest to `float` and `double`); a NaN operand stays |
| constant locals | a local assigned exactly once, from a literal (a primitive, `String` or class literal, or `null`), whose every read sees that assignment, is replaced by the literal at each read and its declaration removed: `boolean bool1 = true; this.a = bool1; this.b = bool1;` becomes `this.a = true; this.b = true;`; a constant declaration nothing reads is removed too | the local's name is one dexrs generated (`bool1`, `i2`, `str`, or a provider's proposal), not one from debug info, which is the programmer's and stays; the literal keeps the local's type at every use (`5L` for a `long`, `(byte) 5`, `(char) 65` where needed), and a `String` or class literal goes only into a local of exactly its type; the same member is chosen at every use (overload resolution re-checked, as for boxing); `null` is inlined only where the use's resolution and typing cannot change (otherwise as `(T) null` or not at all); no read lies before the assignment on any path (definite assignment); no local or anonymous class captures the local. A literal is a constant expression and a local is not (JLS §15.29), so the local stays where that changes the meaning: a `while`, `do` or `for` condition, or an `if` condition inside a loop (which loop conditions may turn into one), that would become constant (JLS §14.22); a branch of a conditional that would become a constant of type `int`, or of a type the rules cannot decide, beside a branch of type `byte`, `short` or `char`, a box of one, or a type the rules cannot decide (JLS §15.25); a `String` concatenation whose operands would all be constants (javac folds and interns it, which `==` can tell) |
| trailing return | a `return;` that is the last statement of a `void` method, constructor, initialiser or lambda body | it adds nothing at the end of the body |
| dead checked catches | a catch clause none of whose types its try body can throw, when each type is a checked exception class: a subclass of `Throwable` whose superclass chain, known to the root on the program's and the class set's hierarchy, holds neither `RuntimeException` nor `Error`, and that is neither `Throwable` nor `Exception` (a supertype of `RuntimeException`), goes with its handler and the `if (false) { throw (X) null; }` legalise would add for it (the shape obfuscators leave, a handler of a checked class around each instruction: guards printed without the plugin at P4, AliCrackme_1 7,383, mobywatel 1,656, `com.mistral.jon` 557, gemalto 385, hink 242, CrackMe_OLLVM 52); a try statement left with no clause and no `finally` becomes its body, spliced into the enclosing list when its top-level declarations may take the rest of the list as their scope (no other declaration of their locals, no local the program named alike, in it), a block otherwise and always in a `switch` case group; a declaration directly before it (`T x;`, or `T x = <literal>;` not `final`) then moves to its local's first assignment when that is a plain assignment at the top level of the spliced body, before which nothing names the local (`byte[] arr = null; arr = new byte[24];` becomes `byte[] arr = new byte[24];`) | the body throws an instance of a type only through: an invocation of a method or constructor (a call can throw any `Throwable` at run time, whatever it declares), a lambda or method reference, an explicit constructor call, an implicit invocation (a string concatenation or `+=` with an operand that is not primitive, `String`, a box, an array or `null`, whose `toString()` runs; a for-each over anything but an array; a `try` with resources; an `assert` whose message is not primitive or `String`), a `throw` whose operand's decided type is a class related to the caught one, a subclass or a superclass, or is not decided (`throw null` throws a `NullPointerException` and javac counts no checked exception for it; `throw (T) null` throws one too, but javac counts it as a throw of `T`, its operand's static type, JLS §11.2.2, so it counts as one here: without the clause it would be an unreported exception; legalise's `if (false) { throw (T) null; }` at the top of the try body, for a `T` of one of the statement's checked clauses, goes with its clause and, while that clause stays, is caught there; the pass never rewrites `throw (T) null` to `throw null`, which javac would count as throwing no checked class, so that the clause it keeps would need a guard; legalise counts no checked exception for a bare `throw null` either, as javac does, and over a body that holds one turns its first bare `throw null` outside nested `try` statements, lambdas and local classes into `throw (X) null` for a clause of type `X` that needs it, which throws the same `NullPointerException` and which javac counts as a throw of `X`, so the clause needs no guard; a body without one gets the guard, §8's legalise row), or anything the rules cannot classify (a raw node, a walk cut short); every other statement throws only unchecked exceptions (class initialisation wraps what an initialiser throws in `ExceptionInInitializerError`, unboxing calls the boxes' `final` methods), and no instance of an unchecked class is one of a checked class (classes form a tree); with none of these, no exception reaching the clause is an instance of its types, so the first clause that catches each exception is the same without it and the handler runs on no path (statements after a try statement that no longer completes normally were reachable only through such a handler, and the printer leaves them out, §7); a type whose hierarchy is not known keeps the clause, a multi-catch goes only whole (removing one alternative would retype its variable); the moved declaration's literal is never read (every use follows the assignment); a body with a local or anonymous class (whose methods name the captured locals through their own tables) moves no declaration; with the plugin, the crackme's stage drops the handlers its models prove a call cannot reach, and this pass needs no call knowledge |
| adjacent try statements | `try { A } catch (E e) { H } S try { B } catch (E e) { H }` becomes `try { A S B } catch (E e) { H }`, for a run of try statements that are unlabeled items of one statement list, with the same catch clauses in the same order (the same types, each handler equal to the first statement's up to the name of its catch variable), no resources and no `finally`, every handler unable to complete normally (it ends in `throw`, `return`, or a `break` or `continue` out of the list) and assigning no `final` local, every body but the last able to complete normally, and between them statements `S` that can complete normally and either cannot throw an instance of a caught class (by the dead-checked-catches rules, when every caught type is a checked exception class) or, otherwise, cannot throw at all (declarations with no or a literal initialiser, comments); the shape of every obfuscated method of AliCrackme_1 (`Check` printed 161,347 lines without the plugin at P4, 5,962 with these passes). A declaration between them whose local is named outside the merged body stays before it: as it is with no or a literal initialiser, otherwise split into `T x;` before and `x = init;` in its place; a `T x;` or `T x = <literal>;` directly before the merged statement whose local only its body names, and one at the top level of its body, moves to the local's first assignment as in the row above (the declarations the structurer put before a try only to share their local with the next) | an exception from `A` runs `H`, which leaves both forms, so what follows is skipped in both; one from `S` is no instance of a caught type and propagates past both forms; one from `B` runs the first statement's handler, which is the same code; an exception `H` throws is caught by neither form (a handler's exceptions are not caught by its siblings); without exceptions the same statements run in the same order; the statements are unlabeled items of one list, so no jump of a handler targets one of them or a statement between them; a `final` local a handler assigns would change definite unassignment; a merged body's top-level declarations take a wider scope, and a declaration moved before the merged statement one covering the earlier parts and the first statement's catch clauses, only when no other declaration of its local, nor of a local the program named alike, falls within it; a split declaration stays definitely assigned after the statement (its assignment is at the top level of the body and every handler cannot complete normally); a body with a local or anonymous class moves no declaration into a narrower scope |
| boxing (widened) | the §8 boxing row applied everywhere Java inserts the conversion: `x.intValue()` and the like disappear in an assignment, a return, an argument, an array index, an operand of arithmetic, a comparison, a condition, a `switch` and the right operand of a compound assignment to a numeric or `boolean` variable or its box (JLS §15.26.2; never a `String` `+=`); `Integer.valueOf(x)` and the like in an assignment, a return and an argument; R8's rebinding of an unboxing to `Number` (`Number.intValue()` on a receiver whose type is exactly `Integer`) counts as the box's own, which it dispatches to; nothing changes in a branch of a conditional or under a cast. A box call whose value Java unboxes again goes as well: `Integer.valueOf(x)` where an unboxing conversion takes it (a primitive variable, return or argument slot, an operand, a condition: `boolean z = Boolean.valueOf(c);` is `boolean z = c;`), and the explicit pair `Integer.valueOf(x).intValue()` anywhere, under a cast too (`(long) Integer.valueOf(i).intValue()` is `(long) i`) | Java inserts exactly that conversion at that position (JLS §5); a box call with its unboxing gives back `x` (`valueOf` never returns `null`, the unboxing returns the boxed value) of the same type, when `x` has exactly the box's primitive and is no constant expression (`Integer.valueOf(5)` keeps its box: `5` would make constant what was not, JLS §15.29), and its slot, an unboxing one, widens the primitive as it widened the unboxed value; the same member is chosen after the change (overload resolution re-checked: `list.remove(i.intValue())` keeps its call, since `list.remove(i)` calls `remove(Object)`); `==` and `!=` keep at least one primitive operand (two boxed operands compare references); string concatenation keeps `.xxxValue()` (it would print `null` instead of throwing); a `.xxxValue()` whose value is unused is kept (it is a null check) |
| hex literals | a `byte` value in hex (`(byte) 0xF4`, and `0x7F` without a cast; every element of a `byte[]` initialiser), and an `int` or `long` operand of `&`, `|`, `^` and `~`, the left operand of `<<`, `>>` and `>>>` (a shift distance stays decimal), and the right operand of their compound assignments, in hex unless it lies in `-9 .. 9` (an operand beside a `char`, which the char literals row makes a `char` literal, is no `int` literal any more) (`x & 0xFF`, `y ^ 0x358049D7`, negative values in the operand type's two's complement, `0xFFFFFF00`) | printing only: the same constant of the same type |
| array initialisers (widened) | `f = new T[n]; f[0] = c0; ..; f[n-1] = cn;` with the array stored (into a static, a field or a local) before its elements are filled, the order obfuscators and d8 leave (hink and `com.mistral.jon` print hundreds of element stores in one `static {}`), becomes `f = new T[]{c0, .., cn};` (or the field initialiser of §8); a static whose initialiser is already `new T[n]` (the field initialisers row took the creation) and whose element stores lead its class's `static {}` takes `new T[]{c0, .., cn}` as its initialiser, a static block left empty being hidden | no instruction between the store and the last element store can read the array or let another thread see it: straight-line code with constant indices in bounds and no call, no other field access to it, no element value that reads the array or a local it was copied into, and, for a static, inside its own class's initialisation (the class initialisation lock keeps other threads out), for an instance field, inside a constructor storing into `this`; in the field-initialiser form the stores move across the initialisers of the statics declared between the field and the static block, so those are inert (literals, array creations of literals, creations of framework classes with such arguments) and the values are literals |
| `this` qualifiers | a method call on `this` prints unqualified, as a field access on `this` prints `this.f`, everywhere in a unit: `this.m()` only where a method of that name in a lexically enclosing class or a local or anonymous class would otherwise be chosen (JLS §15.12.1) | printing only; the call resolves to the same method: unqualified when the class `this` denotes has a member of that name (it prints one, or inherits one by JLS §8.4.8, which the plan records from the program and the class set: not private, not a static interface method, of package access only within its package, not overridden by a same-signature declaration on the way; a bridge counts, under its target's name, other synthetic methods do not), since `m()` then searches that class as `this.m()` does; otherwise only when no enclosing class prints or records a method of that name |
| integral facts | facts of integral arithmetic that make a value or a condition constant (the opaque predicates of `AliCrackme_1`'s `Check`): `x % 1` and `x % -1` are `0` of the promoted type for an `int`, `long`, `short`, `byte` or `char` `x` (Java defines `MIN_VALUE % -1` as 0, JLS §15.17.3); `(x & m) < 0` is `false` and `(x & m) >= 0` is `true` for a literal mask `m >= 0` of either width, either operand order (`0 > (x & m)` and `0 <= (x & m)` likewise); a comparison of such a value with an integral literal is decided (`i % 1 != 0` is `false`), and so are `!`, `&&` and `||` over decided operands (`false && r` is `false` without `r`; `true && r` and `false || r` are `r` for a `boolean` `r`; `l && false` is `false` and `l || true` is `true` after `l`, for a `boolean` `l`, its right operand being pure). An `if` whose whole condition is decided becomes its live branch, after the operands the condition no longer evaluates that have an effect or may throw, kept as statements in their original order (`if ((s.hashCode() & 0xF) < 0) { A } else { B }` is `s.hashCode(); B`, `s` not proven non-null); the branch is spliced into the list when its top-level declarations may take the rest of the list as their scope, a block otherwise and always in a `switch` case group that it would declare in. Elsewhere, field initialisers and enum constant arguments included, a decided expression whose operands are pure becomes its literal (`int i2 = x % 1;` is `int i2 = 0;`), and a conditional expression of primitive type whose decided condition is pure becomes its live branch when that has the conditional's type (`(j & 0x20000000L) < 0L ? -1 : (..)` is `(..)`) | the literal has the folded expression's value for every value of its operands: `x & m` has the sign bit of `m`, also when `m` widens to `long`; the effects and exceptions of the operands are kept in order (an operand whose effect has no statement form, an array read, a field of a receiver that may be `null`, the unboxing of a box that may be `null`, keeps the code as it is), and the removed branch runs on no path (statements after an `if` whose live branch cannot complete normally were reachable only through the dead one, and the printer leaves them out, §7); a dead branch declaring a local or anonymous class keeps the `if`; a floating `x` is never folded (`x % 1` is its fractional part); a literal is a constant expression where the folded expression was not (JLS §15.29), so the fold is refused where that changes the meaning: an expression it would make constant that is a loop condition (JLS §14.22) or an `if` condition (decided by the statement form above), the initialiser of a `final` local or field (a constant variable), a `String` concatenation (javac folds and interns it), or a branch of a conditional, of type `int` or undecided, beside a `byte`, `short` or `char` branch, a box of one or an undecided one (JLS §15.25 would retype the conditional); the operands of an operator are folded in evaluation order, each judged with its siblings as they then are, so that two operands cannot together make constant what the rules refuse; each expression is surveyed once before its fold (its nodes' shapes, types and whether they may be constant, and each node's fact on the first question), so that the pass's cost is linear in the size of an expression whatever its depth |
| unused pure expressions | an expression statement whose value is unused and whose evaluation cannot throw and has no effect goes: `Boolean.valueOf("4680".equals(s)).booleanValue();` (`Check`), `System.nanoTime();`, `Math.abs(f / f2);`, and the declarations of unused values the printer makes of a non-statement expression (`Object[] unused = new Object[]{z};`, `View unused = (View) view;` over a value of that class); a statement pure only in part keeps the parts with an effect as statements in their order (`Integer.valueOf(s.hashCode());` is `s.hashCode();`, `Object[] unused = new Object[]{b.c()};` is `b.c();`), and an `if` with two empty arms over a `boolean` condition is its condition's effects | every call is of a member of the purity table of `dexrs-idioms` (`dexrs_idioms::tidy::PURE_MEMBERS`, each member with its reason: the box classes' `valueOf`, `xxxValue`, `equals`, `hashCode`, `toString` and static helpers, `String`'s `equals`, `equalsIgnoreCase`, `hashCode`, `length`, `isEmpty`, `toString` and `valueOf` of a primitive, `Object.getClass()`, `Math`'s and `StrictMath`'s `abs`, `min`, `max`, `System.nanoTime()`, `currentTimeMillis()` and `identityHashCode`), so the pass needs no plugin: each is static, `final` or of a `final` class, so that the member named runs (a call through another reference, `Number.intValue()` or `Object.hashCode()`, counts as an effect), of a class the program does not define, and has no effect and throws nothing for any argument (allocation is no effect, and a virtual machine error may occur anywhere, JLS §11.1.3); every receiver is proven non-null (a string or class literal, `this`, a creation, a concatenation, a table result that is never `null`, a cast of one); every argument and operand converts without throwing (no unboxing of a value not proven non-null, no string conversion of an object other than a `String` or a box); no integral division or remainder but by a non-zero literal; a conditional only when the conversion JLS §15.25 applies to its branches cannot throw (two reference branches that are boxes of two different numeric types, `Integer` and `Long`, make it numeric and the branch taken is unboxed, so each must be proven non-null); a reference cast only when the value is `null` or one the bytecode guarantees to be of the type (the erasure of its member's, local's or creation's declared type is a subtype: a generic value's cast checks heap pollution and stays); a field read only of a field that resolves and is not `volatile` (a volatile read is a synchronization action, JLS §17.4.2, which R8 keeps for that reason with its value unused), through a receiver proven non-null, or a static field of the class whose code reads it (initialised whenever its code runs); an array read never; the statements left evaluate the same effects and throw the same exceptions in the same order, and nothing read the value |
| redundant casts | casts that change nothing: `(T) (Object) e` is `e` when `e`'s static type as printed is `T` (`(BigDecimal) (Object) a.add(b)`, `(Integer) (Object) Integer.valueOf(i)`, the shapes a reflective call leaves once the deobfuscation stage calls the method directly); `(T) (Object) e` is `(T) e` when `e`'s static type and `T` are classes or arrays one of which is a subtype of the other; `(T) e` is `e` when `e`'s static type as printed is `T` (`(String) "DECIMAL64"`, `(byte) b`, `(T) (T) e`, and the identity casts of field initialisers, enum constant arguments and legalise's helpers, which the §8 generic casts pass does not visit) | the static type after the rewrite is the one before it, so overload resolution, a variable-arity call, a conditional's type, a lambda's target, inference and string concatenation see what they saw; a cast that changes the static type where it matters is none of these forms and stays (an upcast feeding an overloaded call, `over((Object) s)`; a cast to another type, `(Integer) (Object) s`); an operand that is a poly expression keeps its cast (a lambda, a method reference, a conditional, a call of a generic method whose result mentions its own type parameters without explicit type arguments, a creation with `<>`), since without it the target would type it (JLS §15.2); the check at run time is kept: the value must be one the bytecode guarantees to be a `T` (the erasure of its member's, local's or creation's declared type is a subtype of `T`'s), so that a generic value (`(Integer) (Object) list.get(0)`) keeps the cast that checks heap pollution, and a legal `(T) e` checks what `(T) (Object) e` checked; `(Object) "x"` is no constant expression and `"x"` is one (JLS §15.29), so a constant operand keeps both casts, while a cast to a primitive type or to `String` is part of a constant expression and its identity form changes nothing |
| char literals | an `int` literal whose value lies in `0 .. 65535` becomes the `char` literal of that value where it meets a `char` (`str.charAt(0) == 66` is `str.charAt(0) == 'B'`; before the pass hink printed 44 such lines, mobywatel 229): (a) an operand of `==`, `!=`, `<`, `<=`, `>` or `>=` whose other operand has type `char`; (b) an operand of `&`, `|` or `^` whose other operand has type `char` (`c & '?'`); (c) every `int` label of a `switch` whose subject has type `char`, when every such label lies in that range; (d) the value of `=`, `&=`, `|=` or `^=` with a `char` target (a local, a field, an array element: `arr[i] ^= 't'` for a `char[]` `arr`), the initialiser of a `char` local or field, and the elements of a `char[]` initialiser; (e) the value of a `return` in a method or synthesised helper whose result is `char` (not in a lambda), an arm of a conditional whose other arm has type `char`, and the arguments in `char` parameters of a method call or creation, all of them together, when the method has fixed arity and no other overload of that arity nor a variable-arity one, or when overload resolution with the changed argument types still selects it. Arithmetic (`c + 1`, `c - 48`, `+=`), shifts, string concatenation and an enum constant's arguments stay numeric. In these contexts the `char` literal replaces the hex literals row's form (`c & 0x3F` is `c & '?'`); hex elsewhere is unchanged. The pass is the last of the tidy order (`dexrs_idioms::tidy::TIDY_ORDER`, after trailing return), so it reads the code every other tidy pass left in that round | the literal changes its type from `int` to `char`, never its value, and both are constant expressions (JLS §15.29): (a) and (b) promote both operands to `int` (JLS §5.6.2), so the result keeps its type and value; (c) a label is matched by value against a `char` subject (JLS §14.11), and a label outside the range would not compile against one, so then no label changes; (d) `=` and an initialiser are assignment contexts, which narrow an `int` constant representable in `char` to the same `char` (JLS §5.2, §10.6), and `x op= v` is `x = (char) (x op v)` with (b)'s promotion (JLS §15.26.2); (e) a `return` is an assignment context (JLS §14.17), and a `return` in a lambda returns the lambda's function type, so it stays; a conditional with a `char` arm and an `int` constant representable in `char` has type `char` (JLS §15.25), as with two `char` arms, while a conditional of two `int` literals is an `int` and stays; an invocation context does not narrow constants (JLS §5.3), so an argument changes only when the overload set the printed call searches (the legalise row's) is complete, every argument is typed and the same method is selected (an incomplete set changes nothing); the type of the other operand, target, subject, arm or parameter is the one `java_type` decides surely, and a `Character` box or an undecided type is no context. The decisions are made on the body as the pass found it and written after: no rewrite changes the type of a node other than its literal, so the rewritten body has the types the decisions read, and each node is typed once however deep the code nests |

Each pass has positive tests and a negative test for every case its condition
excludes (two `Integer` operands of `==`, `!(a < b)` over `double`, an
overloaded `remove`, a `do` with a `continue`, a tail inside a `try`), and the
oracles of §13 hold with it on as with it off.

## 9. Skeleton: class assembly

`dexrs-decompile` builds the `UnitAst` from the plan, the declarations view
and the structured bodies.

- **Nesting.** A class whose `EnclosingClass` or `EnclosingMethod` names a
  class of the unit prints inside it: member classes as members, local
  classes in the method `EnclosingMethod` names (placed by the inner-classes
  pass, or by finish), anonymous classes at their creation site (by the
  anonymous-classes pass). An anonymous class that pass leaves alone prints
  as a local class (placed by the inner-classes pass, for a class with
  captures, where they are in scope, or by finish) with the comment
  `anonymous class placed as a local class by dex-rs: <reason>`, or, where
  finish places it as a member (§10), with `anonymous class placed as a
  member by dex-rs: <reason>`. The reason is the anonymous-classes pass's
  refusal in a few words (`not created at one site`, `superclass and
  interfaces`, `read as C.this by a class nested in it`), `captures kept,
  <reason>` when the inner-classes pass kept the outer instance or captures
  and gave that reason, or `Kotlin coroutine machinery, left for the Kotlin
  printer` for the classes Phase 4 reconstructs as suspend functions and
  lambdas (`docs/KOTLIN.md`); a pass run that ran out of fuel records none,
  and the comment then ends at `by dex-rs`. A class finish places as a
  member prints inner (not `static`) when its code, or the code of a class
  nested in it, reads an enclosing instance `T.this` of a class `T` outside
  it, so that `T.this` stays in scope.
  Synthetic classes that joined the unit by rule (2) of §2 print nested only
  if a pass folds them; otherwise finish prints them as static member classes
  of the unit's top-level class, under their aliases, with a `/* synthetic */`
  comment.
- **Modifiers.** A nested class's modifiers, `static`, `private` and
  `protected` included, come from its `InnerClass` annotation's access flags,
  not from `class_def`; a member class with no constructor taking its
  enclosing class first prints `static` even when R8 dropped the flag. The
  runtime does not check those flags and R8 moves code across classes, so in a
  Java run a `private` class that another unit of its package names (or one
  whose nested class it names) prints without `private`, and a class named from
  another package prints `public`, unless it is `protected` and the code is in
  a subclass of its enclosing class. Modifiers print in JLS order.
- **Members and order.** Fields and the static initialiser print in
  `<clinit>` execution order (the field-initialisers pass decides the
  initialisers); instance fields in the order of their initialisers (the
  fields of an anonymous class whose initialisers were its constructor's
  stores, §8, in the order of the stores, at the place of the first); then
  constructors and methods in DEX order. Legalise qualifies forward
  references (§8).
- **Static values.** A static field's initialiser is its folded `<clinit>`
  store when there is one; otherwise its `static_values` entry, printed only
  when it is not the type's default or the field is final. d8 writes
  `static_values` in field-index order up to the last non-default field, with
  explicit defaults for every field before it, so a default entry for a field
  `<clinit>` assigns is not an initialiser. A static final field with neither
  a `<clinit>` store nor an entry gets its type's default.
- **Final fields.** Bytecode may store a final field several times, on some
  paths only, in another method of the class (obfuscators' `init$0()`), or
  read it before; Java's definite assignment (JLS §16) allows none of it. In
  a Java unit finish runs javac's analysis over the printed initialisers and
  constructors of each class and enum, and a final field that breaks a rule,
  or that code of another class stores, prints without `final` under a
  comment saying why (`final in the input: stored more than once`). No value
  any code reads changes: stores and their order stay, and a static field
  whose non-default DEX value `<clinit>` overwrites prints that value as its
  initialiser again, which `final` had no room for. Only the modifier is
  lost (`Field.getModifiers()`, the freeze of JLS §17.5). A field with a
  constant initialiser nothing else stores keeps `final` and stays a constant
  variable. A static initialiser that cannot complete normally (JLS §8.7)
  prints as `static { if (true) { .. } }`.
- **Declarations.** Annotations with `RUNTIME` and `BUILD` visibility; system
  annotations translated (`Signature` to generic parameters and types, after
  the alignment of §5; `throws` per §2; `AnnotationDefault` to `default` in
  annotation types; `MethodParameters` to parameter names and `final`;
  `InnerClass`, `MemberClasses`, `EnclosingClass`, `EnclosingMethod` to
  nesting; `PermittedSubclasses` to `sealed ... permits`, its permitted
  classes printing `final`, `sealed` or `non-sealed` as their own
  declarations allow; d8 writes that annotation only from min-api 34, so below
  it a sealed hierarchy prints as an ordinary one); interfaces with default, static and private methods;
  `@interface`; `enum`; `record`; constant fields with their initial values.
- **Members not printed.** A bridge method is hidden when it is not static
  and javac regenerates it from the printed declarations, including a bridge
  that forwards to an instance method the class inherits from a superclass
  (javac writes it in the class, with `invoke-super`); otherwise it prints.
  Every other synthetic member prints with a `/* synthetic */` comment unless
  a pass hid it.

**Headers and overrides.** A DEX file overrides by name and descriptor, Java by name and
generic signature through the type arguments of the class's supertypes. kotlinc, R8 and
obfuscators leave hierarchies on which the two disagree, whose declarations are right one
by one and which javac rejects together. A `--target java` plan therefore decides for the
whole program, supertypes first and each class against its supertypes as they print, how
headers, overrides and bridges print (`Plan::hierarchy`); type inference and every unit
read the same table.

- *Header.* A class sees each generic supertype with one parameterisation, or raw, on
  every path (JLS §8.1.5). Where its paths disagree, a direct supertype it names raw takes
  the arguments the other path fixes, and `Object` for a parameter without bounds that
  nothing fixes (`extends SuspendLambda implements Function2<Object, Object, Object>`,
  `extends Lambda<Unit> implements Function0<Unit>`); else its direct supertypes naming
  the other parameterisation print raw; else the program class above that fixes it prints
  its own supertypes raw and the table is decided again, up to 6 times. A class keeps its
  type parameters in every case.
- *Overrides.* Each method must fit what it overrides as the class sees it: the same
  parameter types or their erasures (JLS §8.4.2) and a return type that may stand for the
  overridden one (JLS §8.4.5). One that does not prints its parameters erased, its return
  type too when that must be. A method whose descriptor is wider than what the supertype
  requires (R8 merges a bridge into its target and keeps only the erased form,
  `compareTo(Object)`, `Object next()`) prints with the required types
  (`public int compareTo(g o)`, its leading cast becoming a no-op), so that javac
  regenerates the bridge, unless the class or a supertype declares another method of that
  name with those parameter types (the narrowed method would override it). When its code casts
  such a parameter to a wider class than the required one (kotlinc's bridge of a `(Int)`
  method takes a `Number`), javac's bridge would refuse values the original accepts: the class
  prints with raw supertypes and the method as declared, or narrowed after all when something
  does not fit then. A returned value
  that is not of a narrowed class return type is cast to it, which can throw only where the
  original held a value of another class under the type argument (heap pollution); a type
  variable takes an unchecked cast. When some method fits neither way, the class is tried
  with raw supertypes and the header that leaves fewer misfits is kept. What fits nowhere
  prints as declared: javac then rejects it, where another form would dispatch elsewhere.
- *Bridges.* A bridge is hidden when its target fits everything the bridge overrides, or
  when it only widens the return type of a method of its class. Any other bridge prints,
  and a target that then has the bridge's parameter types is renamed with its override
  group: `Object invoke()` calling `void invoke()`, which kotlinc writes for a function
  returning `Unit`, prints beside `void m123()`. Methods of one name and one parameter list
  with the same instructions and no exception handler, which R8 leaves of covariant bridges,
  print once, with the narrowest return type, unless a subclass could override one alone.
- *Confused methods.* A method that overrides nothing in the DEX file, but would override
  or hide a method of a supertype in Java (another return type, `static` against instance,
  private against inherited), is renamed with its override group, or the other's group is
  when a framework method fixes its name.
- *Missing methods.* An abstract method of a supertype that a concrete class neither
  declares nor inherits (R8 removes an implementation it proves uncalled) gets an
  implementation that throws `new AbstractMethodError()`, with a comment, which is what
  calling it on the original does. A class with an unknown supertype gets none, nor does a
  package-private method of another package.

A declared signature that does not print for one of these reasons is reported ignored. A
`--target kotlin` run has no such table: kotlinc writes the bridges of its units, and its
Java units judge each bridge and erased form by the class's own signature.

**Classes R8 left without a constructor.** R8 removes every constructor of a
class it proves never instantiated. When the superclass has no constructor
without parameters accessible to it, or only one that declares a checked
exception (a default constructor declares none, JLS §8.8.9), javac's default
constructor would not compile, so the class gets one synthesised `private`
constructor without parameters whose body is the §11 stub call `super(<cast
defaults>)` followed by
`throw new AssertionError("dex-rs: no constructor in the input")`, marked
synthesised in the source map and listed in `report.json`; nothing can call it,
since the original class has no constructor. §13.4 leaves synthesised
constructors out of the declarations comparison. It is `protected` instead
when a program class extends the class, since javac's default constructor of
a subclass R8 left without a constructor as well calls it (no instance of
either is ever created); it declares the `throws` clause of the superclass
constructor it calls; an interface, an enum, an enum constant's body and a
record get none, nor does a class whose superclass is unknown or has no
accessible constructor at all (javac's default constructor is then no worse).
A superclass R8 left without a constructor as well offers the one this rule
synthesises for it: when that constructor declares a checked exception,
javac's default constructor of the class could not call it, so the class gets
a synthesised constructor too, of the same form and access rule, whose body
calls it, `super()`, and which declares the same exceptions (each class of a
chain of such classes gets one; past 64 superclasses without a constructor a
superclass counts as getting none). Which classes get one, and the `throws`
clause of each, is decided once for the program at plan time, each class
after its superclass, so that a class and its subclasses agree; a class on
or below a cycle of superclasses without a constructor gets none. Without a
framework class set, when the program does not name
`java.lang.AssertionError`, it throws the §11 stub's exception with the same
message.

**Constructors R8 removed.** R8 also drops a constructor that only passes its
arguments to its superclass's, and one it inlined into the code creating the
class. That code then reads `new-instance C; invoke-direct Base.<init>(a)`, and
a subclass's constructor calls `Base.<init>` past `C`. Java creates `C` through
a constructor of `C` only, so `C` prints one for each such constructor the
program runs on it: `C(params) { super(params); }`, with that constructor's
parameter types (as `C` sees them through its generic superclass when it prints
its generic header, else their erasures), its variable arity and its `throws`
clause. Its access is that constructor's when both classes share a package (a
private one becomes package-private), else `public`. It runs what the
instruction runs, `Base`'s constructor and nothing of `C`: a class printing one
gets no instance field initialiser from its other constructors (§8, field
initialisers), and a blank `final` field is assigned its default value in it.
When `Base` is not `C`'s direct superclass, every class between them prints one
too. The uses are read from the IR of every method and decided once for the
program at plan time (`Plan::passed_ctors`, at most 64 classes between), so the
class, its subclasses and the code creating it agree; the creation keeps naming
`Base`'s constructor, and casts its arguments against the constructors `C`
prints. One whose parameters another constructor of `C` has (`C()` stores a
field, and elsewhere `Object.<init>()` runs on a new `C`, which runs none of
it) leads with a marker parameter, unless that other constructor only passes
its parameters on to the same superclass constructor (R8 inlined it in some
places): the creation then calls it. The marked one is
`C(java.lang.Void dexrs$marker0) { }`, created as `new
C((java.lang.Void) null)`. A class without constructors of its own that needs
only `C() { super(); }` prints none when javac's default constructor is that
one. An interface, a record, an enum and an enum constant's body get none. A
class that prints one never gets the throwing constructor above, and offers its
own to its subclasses'. Neither such a class nor the class declaring the
constructor drops constructor parameters as an inner class (§8). They are
marked and reported as the synthesised constructors above are.

## 10. Finish

Finish uses `PassSets` per unit target (`Java` vs `Kotlin`). After the idiom
fixpoint and legalise (`run_legalise` for Java units, `run_legalise_with` with
`dexrs_kotlin::legalise()` for Kotlin units), per unit:

In a Java unit, after placement, any type in a placed class's header, members,
locals or expressions that names a type variable outside its lexical scope (for
example, an `Enclosing::Method` class left as a `static` member class because
another method also names it) is erased, and legalise runs again whenever
placement inserted a local class or erased an out-of-scope type variable (so
`enclosing_owns` sees placed local classes). Static method generic signatures
that reference an enclosing class's type parameters (kotlinc value-class
`-impl` signatures, JLS §8.4.3.2) are ignored and fall back to their descriptors.
`dexrs$init` uses `ExprKind::ExternCall` for `Class.forName`, `Class.getName`,
`Class.getClassLoader` and `getMessage` when their `MethodId`s are not interned.

Before the checks, in a Java unit, a call `invoke-super java.lang.Object.hashCode()`
on an object other than `this` (the gemalto obfuscator's identity hash, raw `invoke-super
on another object` otherwise) in a method of a class whose superclass is
`java.lang.Object` prints as `System.identityHashCode(Objects.requireNonNull(x))`
(names without method ids, §4): ART resolves `invoke-super` through the calling
class's superclass, so the call runs `Object.hashCode()`, the identity hash, and
throws `NullPointerException` on `null` as `requireNonNull` does. Only in a body
without lambdas (a lambda's code may come from another class) and when the program
names `java.lang.System` and `java.util.Objects`; anything else stays raw.

1. Every method is checked: for Java units with `dexrs_ast::verify_method` (its
   body as `dexrs_ast::verify` checks it: scope, labels, a `CtorCall` only as
   the first statement of a constructor body (or after the statements of a Java
   25 flexible body, §7) and present, possibly implicit, in every tier 1 and 2
   constructor; no raw node; a `compact` flag only on a
   record's canonical constructor that `ClassAst::can_be_compact` accepts) and
   `dexrs_idioms::check_types`; for Kotlin units with
   `dexrs_ast::verify_kotlin_method` / `verify_kotlin_class` and
   `dexrs_kotlin::check_kotlin_with_fuel` / `check_kotlin_expr` (skipping Java's
   checked-exception checks for `<clinit>`). A failing method drops one tier
   and is rebuilt from its IR (`ir_of` for Java, `kir_of` for Kotlin). A
   rebuilt body passes through the unit target's body idioms, the tidy passes
   when they are on (§8.1) and legalise again before it is checked, and keeps
   the removals that class-level passes (field initialisers, inner classes,
   enums, and `RowScope::Class` Kotlin rows) applied to its method; when it
   cannot keep them, those passes are undone for its class and the class is run
   through the fixpoint again. A constructor that drops to tier 2 because its
   body does not start with its constructor call is rebuilt in a whole-unit
   round, never alone, since the constructor-prologue row is a class pass. This
   repeats until every method passes or reaches the bytecode tier.
2. Hiding is derived, not commanded: a member or class a pass marked hidden
   is printed after all if a final body (any tier) still refers to it, the
   bodies of the classes step 3 places included. An enum's hidden `$VALUES`
   that another unit or printed code still reads prints as the enum's first
   field, initialised with `values()`. If a
   final body refers to a field whose stores a pass removed, or calls a
   constructor whose parameters a pass removed, that body drops to the
   bytecode tier instead.
3. Local and anonymous classes no pass placed are placed (§9, nesting). One
   that a static member of its own creates (kotlinc's `INSTANCE`), that the
   method's own declaration or the arguments of its constructor call name, or
   through which code outside the method names a class nested in it, is a
   member class, and prints `Outer.Name` where its name is not in scope.
   A class whose captures a pass dropped and that ends up where a captured
   variable is not in scope keeps its captures as constructor parameters and
   fields: another whole round runs with that decided. A
   local or anonymous class the alias table makes a member that a pass still
   placed in a method drops its first constructor at tier 1 or 2 one tier
   (reason `no Java form: class named outside its enclosing class`) until the
   class passes leave it explicit; finish then places it as a member. The
   notes the class passes leave on an anonymous class they did not inline
   (`dexrs_idioms::class::ANONYMOUS_NOTE` with the anonymous-classes pass's
   reason, and the inner-classes pass's note of why it kept the captures)
   give the placement comment its reason, and finish removes them from
   every class of the unit, so they never print.
4. The verifier (`dexrs_verify::verify_unit`, `docs/VERIFY.md` §7) runs
   according to `VerifyMode` (`Off` by default for Java, `Enforce` by default
   for Kotlin): under `Off` it is skipped; under `Report` it runs once over the
   settled unit and records verdicts without altering the AST; under `Enforce`
   any rejected printed method drops a tier (reason `relower: <kind>`) and the
   round repeats, and any printed method left unverified receives the comment
   `/* dex-rs: not verified: <reason> */`. Printing runs `dexrs_ast::print_java`
   for Java units and `dexrs_ast::print_kotlin` for Kotlin units (a method
   reported in `KotlinOutput::no_form` drops a tier like `too_deep`).
   Right before printing, a type that names an enum constant's body class,
   which has no name in Java (R8 types fields and parameters by it), names the
   enum, in every unit alike.
5. Each method's report records its tier, the reasons for any fallback, and
   the passes that changed it; under `--target kotlin`, finish also judges the
   unit's census entries (`docs/KOTLIN.md` §6.3).

## 11. Fallback

`docs/STRUCTURE.md` §4 defines the tiers. A lift error, an exhausted lift
budget included, drops a method directly to the bytecode tier (there is no
IR). A structuring failure (reason `structure: <kind>`, the kinds being
`dexrs_structure::Error`'s, `unnamed type` among them) ends at the listing
tier, because the statement tier uses the same region tree. A type `Bottom`, a `verify` or `check_types`
failure, a raw node left after the idioms (reason `no Java form: <node>`),
or an exhausted budget in infer, structure or the idioms (reason `budget`)
drops a method one tier at a time. An idiom fixpoint that runs out of fuel
drops the methods it was rewriting, or only the largest of them when it holds
more than half of their code (a merged dispatcher), so the others may fit in
the next round.

- **Bodies of tiers 3 and 4.** Tier 3 prints the method's lifted IR listing
  (also when an IR stage cleaned it, `docs/DEOBF.md` §1.2) and tier
  4 its smali (`Printer::write_method`; when that fails, the error and the
  code item's code units in hex) inside a comment, followed by a body that
  keeps the class compilable. In a Kotlin unit the comment holds the method's
  Java form instead when the Java pipeline prints one (`docs/KOTLIN.md`
  §6.1). A method throws `new
  UnsupportedOperationException("dex-rs: <reason>")`. A constructor (not of
  an enum or record) first calls an accessible `super(..)`, or `this(..)` only to a
  constructor whose own chain reaches `super(..)`, with every argument cast
  to its parameter type as the class sees it through its generic superclass
  (`super((Integer) null)` for `Base(T extends Number)` under
  `extends Base<Integer>`: the erasure `(Number) null` is ambiguous beside a
  `Base(String)`) (`(T) null`, `(byte) 0`, `(char) 0`, `(short) 0`,
  `0`, `0L`, `0f`, `0d`, `false`), then `if (true) { throw ..; }`. The cast
  takes the type the class sees only when the class prints its generic
  header; a class printed raw (listed in `erase_class`, or whose header
  falls back) extends the raw superclass, where a seen type can name a type
  variable the class no longer declares (`(U) null`), so its defaults are
  cast to the parameter types' erasures, which select the one constructor.
  §9's synthesised constructors cast the same way. An enum
  constructor only throws. A record's canonical constructor only throws; a
  non-canonical record constructor calls the canonical one through
  `this(..)` with cast default arguments, then throws. A static initialiser
  is `static { if (true) { throw ..; } }` (javac accepts it, and blank static
  finals stay definitely assigned). An interface field whose initialiser
  cannot be printed calls a private static method that throws.
- **Methods a packer hollowed.** A packer can empty or replace a method's code
  and restore it at run time (Ijiami leaves `return-void` first in a
  constructor's code; Virbox leaves junk bytecode that ART's verifier rejects).
  A method counts as hollowed in two proven cases, both of which cannot run as
  they are: (1) a constructor of a class other than `java.lang.Object` whose
  code, as lifted (not as an IR stage cleaned it), reaches a `return` from its
  entry through ordinary edges (no exception edge) and only instructions after
  which ART's verifier always goes on (constants other than class, method handle
  and method type ones, phis, unary, binary and compare operations) returns
  without calling a constructor on `this`; (2) any method whose lift fails with
  a hard ART verifier rejection (`dexrs_lift::Error::verifier_rejects()`, `docs/IR.md` §3).
  It is not structured; it prints the placeholder `/* dex-rs: body removed by
  the packer */` followed by: for a constructor, the stub's constructor call
  (`super(<cast defaults>)`, a non-canonical record constructor's `this(..)`,
  none in an enum) and, only when the class declares a final instance field or
  is a record (whose definite assignment javac checks), `if (true) { throw ..; }`
  with the reason `body removed by the packer`; for a static initialiser,
  `if (true) { throw ..; }`; for an ordinary method, `throw ..;`. Its report
  says `hollowed`, it has no fallback reason, it is not listed in `fallbacks`,
  and `report.json` counts it apart, as `tiers.hollowed` (in none of the four
  tiers) and in the `hollowed` list of method descriptors (both written only
  when there is one); it prints no `dex-rs: tier` marker before its declaration,
  and `nav.jsonl` gives it the tier `"hollowed"`. Any other constructor without
  a constructor call (one that throws on every path, or calls one only on some),
  and any lift failure not guaranteed to be rejected by ART (budgets, lifter
  limits, unresolved references), is not hollowed and keeps its fallback stub.
- **Class-level fallback.** A class whose Java form is a class-level
  construct prints in that form even when its pass fails. An enum prints its
  constants from the `ACC_ENUM` fields in ordinal order (the ordinal argument
  `<clinit>` passes for each, else the order of the constants array `<clinit>`
  builds; the DEX field order, which is sorted by name, only when neither can
  be read, and the report says which: `order` is `ordinal`, `array` or
  `fields` per class in `class_fallbacks`, whose `reason` is why the enums pass
  refused). A constructor that only passes the name and ordinal on loses them
  and prints at its own tier, as after the pass. A constant whose creation
  `<clinit>` shows passes its real arguments through such a constructor, under a
  comment where its name is computed at run time (an obfuscator decrypts it) or
  where code before it now runs after the constants; when every creation is read,
  the constants whose fields R8 removed print at their ordinals too. Any other
  constant passes cast default arguments to an accessible constructor, under the
  comment `dex-rs: constructor arguments not recovered` when the enum's
  constructors take any beyond the name and ordinal; `values()`, `valueOf(String)`, `$values()`,
  `$VALUES` and the constant-building part of `<clinit>` are always hidden; a
  constant whose field `<clinit>` assigns an instance of a subclass in the
  enum's unit prints as `NAME(defaults) { .. }` holding that subclass's
  fields and its methods other than constructors (a constant body cannot
  declare one), each at its own tier or as a throwing stub; no subclass of
  the enum is ever printed as a class, whether or not a constant was matched
  to it; when `<clinit>` cannot be read, every constant of an enum with
  abstract methods gets a body stubbing each of them. A record prints its
  components from its `dalvik.annotation.Record` annotation when it has one,
  otherwise in the order its canonical constructor stores them, else the order
  of the names its `toString` passes, else by parameter types, and only last in
  DEX field order (`order`: `fields`). The members the pass
  could not account for drop to the bytecode tier, and the class is marked in
  the report.
- **Oracle options.** `DecompileOptions::force_fallback: BTreeSet<MethodId>`
  prints the listed methods at the bytecode tier with reason `forced`;
  `DecompileOptions::erase_class: BTreeSet<ClassId>` prints the listed
  classes without generic signatures or annotations; `PrintOptions::
  qualify_all` (§7). The recompilation oracle uses all three.
- **Panics** are bugs. The driver catches them per method in debug builds
  only, to report the method's name.

## 12. Driver and CLI

```rust
pub const REPORT_FILE: &str = "report.json";
pub const NAV_FILE: &str = "nav.jsonl";
pub fn embedded_framework() -> Result<ClassSet>;
pub fn plan(program: &Program<'_>, opts: &DecompileOptions, hooks: &Hooks<'_>) -> Plan;
pub fn decompile_unit(program: &Program<'_>, plan: &Plan, unit: UnitId, opts: &DecompileOptions, hooks: &Hooks<'_>) -> Result<UnitOutput, DecompileError>;
pub fn decompile_units<E: From<DecompileError>>(program: &Program<'_>, plan: &Plan, units: &[UnitId], opts: &DecompileOptions, hooks: &Hooks<'_>, each: impl FnMut(UnitOutput) -> Result<(), E>) -> Result<(), E>;
pub fn export(program: &Program<'_>, plan: &Plan, out_dir: &Path, opts: &DecompileOptions, hooks: &Hooks<'_>) -> ExportReport; // rayon over units
pub fn export_with_progress(program: &Program<'_>, plan: &Plan, out_dir: &Path, opts: &DecompileOptions, hooks: &Hooks<'_>, progress: Option<&(dyn Fn(ExportProgress) + Sync)>) -> ExportReport;
```

`Hooks` is `dexrs-plugin`'s set of enabled plugin hooks (`docs/PLUGINS.md`
§3); `Hooks::none()` gives the Phase 3 pipeline, and all five driver functions
take it (`dexrs decompile` calls `decompile_units`, and `export` delegates to
`export_with_progress` with `None`). `decompile_unit` and
`decompile_units` return `DecompileError::HooksMismatch` when the hooks'
plugins, options, pipelines or helper identity differ from what the plan
recorded, and `DecompileError::Stage` when the plan holds a fatal JVM helper
failure or `ir_of` returns a `JdkFailure` (a lift failure inside `ir_of` is a
method's fallback reason, as today); `export` and `export_with_progress` check
both before writing anything and record either as their report's first error
(`docs/PLUGINS.md` §3.2, §3.3, `docs/DEOBF.md` §3.4). With `Hooks::none()`
neither can occur.
`DecompileError` is a new enum of `dexrs-decompile` beside its `Error`:
`HooksMismatch`, and `Stage(Box<str>)`, the message of the plan's fatal
failure or of the `JdkFailure` that `ir_of` returned (`JdkFailure`
implements `Display`).
`DecompileOptions` also carries `plugins: PluginOptions` (the enabled plugins
and their options, `docs/PLUGINS.md` §5), `rename_short: bool` (§2),
`keep_stage_irs: usize` (how many cleaned IRs the plan keeps, 0 for all,
`docs/DEOBF.md` §1.3; it changes memory use, not output), `tidy: bool` (the
tidy passes of §8.1, on by default), `target: OutputTarget` (`Java` default,
`Kotlin` for Phase 4), `kotlin_libraries: Vec<PathBuf>` (`--kotlin-lib` jars,
`docs/KOTLIN.md` §2.1), `compose_plain: bool` (`--compose-plain`,
`docs/KOTLIN.md` §4.4), `verify: Option<VerifyMode>` (`None` selects the
target's default via `verify_mode()`: `Off` for Java, `Enforce` for Kotlin),
`nav: bool` (default `false`; collects navigation spans at print time and
writes `nav.jsonl` beside `report.json` during export), and
`input_sha256: Option<String>` (default `None`; lowercase hex SHA-256 of the
input artifact written into the `nav.jsonl` header when `nav` is enabled, `""`
when `None`, ignored when `nav` is `false`);
`Budgets` includes `deobf`, `deobf_plan`, `kotlin_plan`, `kotlin` and `verify`;
`PrintOptions` includes `number_duplicates` (§7), `tidy` (the printing forms
of §8.1, which the driver sets from `DecompileOptions::tidy`) and `nav` (§7,
which the driver sets from `DecompileOptions::nav`); `MethodReport`
includes `deobf: Option<Box<str>>`, the stage's outcome for the method
(`docs/DEOBF.md` §1.1), which is not one of its fallback `reasons`.

`UnitOutput` carries `ast`, `text`, `source_map`, `nav: Option<NavSpans>`
(relative to `text`, `Some` only when `DecompileOptions::nav` or
`PrintOptions::nav` is enabled), `methods`, `classes`,
`budgets_hit`, `rounds`, `obscured`, `verify: Option<UnitVerdicts>`,
`kotlin_output: Option<KotlinUnitOutput>` (carrying `body_nav: Option<NavSpans>`
and `import_targets: Vec<(String, NavTarget)>` for merged `.kt` file-group
assembly) and `kotlin_unit: Option<KotlinUnitSummary>`. `UnitSummary` carries
`verify` and `kotlin_unit` alongside its method and class reports, and
`ExportReport` carries `kotlin: Option<KotlinReport>` and `verify:
Option<VerifyReport>`. `ExportProgress { phase: &'static str, done: usize,
total: usize }` (`new`, `to_json_line()`) reports throttled, strictly
monotonic progress across rayon workers to `export_with_progress`'s callback,
emitting its final update after `nav.jsonl` and `report.json` are flushed (when
`progress` is `None`, no progress tracking runs).

`dexrs decompile <file> [--class <name>] [--framework <dxcs>|--no-framework]`
prints one unit (the one containing `--class`) or all; `dexrs export <file>
-o <dir> [--framework <dxcs>|--no-framework] [--threads N] [--force-fallback
<file>] [--erase-class <file>] [--qualify-all <file>]` writes one `.java` per
unit under its package path (and under `--target kotlin`, writes Kotlin file
groups as `.kt` with a `.kt.map` beside each, merging compatible units of one
source file and splitting otherwise, while Java units still write `.java` and
`.java.map`), a `.java.map` beside each Java file, and `report.json` with the
tier distribution, fallback reasons, budgets hit, the framework set, the
signatures ignored (per class or method, with the reason), the units whose
printer reported an obscured name (`obscured`) and the classes printing a
constructor §9 synthesised (`synthesised_constructors`) and the Java units that
compile only as Java 25 (`java25`, their paths: a constructor prints a flexible
body, §7), each only when there is one, and timings (the slowest methods with their own and shared time, the
slowest units). Units whose paths coincide, exactly or by case on a
case-insensitive output directory, are written as `<stem>$unit<N>.java` (or
`<stem>$unit<N>.kt` for Kotlin units), decided before writing. `dexrs classset`
builds class sets (§3). Output is byte-identical whatever the thread count.

`decompile` and `export` also take `--target java|kotlin`, `--kotlin-lib <jar>`
(repeatable), `--compose-plain`, `--verify off|report|enforce`, `--no-tidy`
(§8.1), `--plugins <id,..>`, `-P <plugin>.<option>=<value>` (repeatable),
`--rename-short`, `--jdk <path>` (the JDK that runs the JVM helper, by its home
directory or its `java`; default `$JAVACHECK_JAVA_HOME/bin/java` when that
variable is set, else the `java` on `PATH`, `docs/DEOBF.md` §3.4) and
`--no-jdk-helper`. A usage error in them exits with status 2 (`docs/PLUGINS.md`
§5). When `string-decrypt` is enabled, the helper's handshake happens once,
before the plan (`docs/DEOBF.md` §3.4). `report.json` then also lists the
enabled plugins with their versions and options, the helper's identity or
absence, the registered pipelines with their versions, the stage's section (the
`StageReport` of `docs/DEOBF.md` §12.3), the `kotlin` section after `stage`
(under `--target kotlin` only, `docs/KOTLIN.md` §6.2–§6.3), and the `verify`
section after `kotlin` (whenever `VerifyMode` is not `Off`, `docs/VERIFY.md`
§8); both `kotlin` and `verify` are absent at Java defaults. The cache key
covers the output target, Kotlin libraries, compose-plain and verify settings,
the plugins with their versions and options, the helper's identity or absence
and the pipelines with their versions (`docs/ARCHITECTURE.md` §4.10).

**Opt-in navigation, progress, and disassembly offset flags (standing zero-cost
rule).** Editor-support flags are strictly opt-in: without them, every exported
file (`.java`, `.kt`, `.map`, `report.json`), disassembly output, export wall
time, and peak RSS are unchanged (no `nav.jsonl` is written, no input SHA-256
is computed for export, no nav spans are collected, and no progress tracking
runs):
- `dexrs export --nav`: collects navigation spans at print time and writes
  `nav.jsonl` (`NAV_FILE`) beside `report.json` for both Java and Kotlin
  exports (including merged `.kt` file groups).
- `dexrs export --progress=json` (also `--progress json`): writes valid,
  monotonically non-decreasing NDJSON progress lines
  (`{"phase":"plan"|"export","done":<n>,"total":<m>}`) to stderr without
  altering stdout or exported files; any other value or a duplicate
  `--progress` flag exits with status 2. When neither `--progress=json` nor
  `--no-progress` is given and stderr is an interactive terminal (`TERM != dumb`),
  `dexrs export` renders a single-line percentage progress indicator on stderr
  (`planning...` then `exporting [====...]  NN% (done/total)`) and clears it
  before exiting; when stderr is not a terminal or `--no-progress` is passed,
  no progress tracking runs. Combining `--progress=json` and `--no-progress`
  exits with status 2.
- `dexrs disasm --offsets`: enables `dexrs_smali::Options::with_offsets(true)`
  to append `# @0x<hex>` (or `# @0x<hex>; <existing>` on float/double literal
  hint lines) DEX code-unit offset comments to every instruction and payload
  header line (`docs/ARCHITECTURE.md` §4.4).

**`nav.jsonl` v1 format.** UTF-8, `\n`-terminated deterministic JSON lines
(escaped identically to `dexrs-json`, byte-identical at 1 and 16 threads):
1. **Header** (line 1):
   `{"kind":"header","format":"dexrs-nav","version":1,"input_sha256":"<64-hex>","target":"java"|"kotlin"}`
   (`input_sha256` is `""` when `DecompileOptions::input_sha256` is `None`).
2. **ID-to-descriptor tables**, emitted in section order and sorted by `id`
   ascending within each section, covering every ID appearing in any exported
   `.java.map`/`.kt.map` or `nav.jsonl` record (with every emitted `class_id`'s
   `TypeId` also closed into `type_id`):
   - `{"kind":"class_id","id":<u32>,"desc":"<descriptor>"}`
   - `{"kind":"type_id","id":<u32>,"desc":"<descriptor>"}`
   - `{"kind":"field_id","id":<u32>,"owner":"<descriptor>","name":"<name>","desc":"<descriptor>"}`
   - `{"kind":"method_id","id":<u32>,"owner":"<descriptor>","name":"<name>","desc":"<proto-descriptor>"}`
3. **Per-file `unit` records**, sorted by relative `path` ascending (one line
   per exported `.java` or `.kt` file, combining merged Kotlin file-group
   units):
   `{"kind":"unit","path":"<rel-path>","target":"java"|"kotlin","tiers":[...],"renames":[...],"folds":[...],"refs":[...]}`
   - `tiers`: sorted by `method` ascending; each object has `"method"`,
     `"tier"` (`"expr"|"stmt"|"listing"|"bytecode"`, or `"hollowed"` for a
     constructor a packer hollowed, §11), `"has_code"`,
     `"hidden"` (string or `null`), `"bottom"`, and `"reasons"`.
   - `renames`: sorted by `(kind, id)` ascending (`"kind"` in
     `"class"|"field"|"method"`, `"id"` as `TypeId`/`FieldId`/`MethodId`),
     for declared symbols with `AliasTable::renamed_from`; each object has
     `"kind"`, `"id"`, `"printed"`, and `"original"`.
   - `folds`: sorted by `(method, at, start)` ascending (tie-broken by `end`
     and fold index) from `stage_records(plan)`; each object has `"method"`,
     `"at"`, `"start"` / `"end"` (the innermost non-empty `SpanId::Expr`
     UTF-16 range `[start, end)` in the file's `SourceMap`, or `null` when
     none survived printing), and `"fold"` (`FoldRecord::to_json`).
   - `refs`: sorted and deduplicated by `(s, e, k, t, id)` ascending; each
     object `{"s":<u32>,"e":<u32>,"k":"<NavKind::as_str>","t":"t"|"c"|"f"|"m","id":<u32>}`
     gives an exact half-open UTF-16 identifier range `[s, e)` (§7).

## 13. Oracles and acceptance

The oracles below judge the Phase 3 pipeline and run with `Hooks::none()`.
The deobfuscation stage has its own oracle (`docs/DEOBF.md` §13) and the
plugins their own tests (`docs/PLUGINS.md` §7); with no plugin enabled, a
build that contains the plugin crates exports byte-identically to one that
does not.

### 13.1 Corpus and variants

The Java fixtures are built three ways: `java-<set>.dex` (d8 `--debug`),
`java-<set>.release.dex` (d8 `--release`) and `java-<set>.r8.dex` (R8
`--release --min-api <api> --no-minification --lib <android.jar>` plus the
set's `d8.flags`, with `-keep class ** { *; }`, `-dontobfuscate`,
`-keepattributes *`), the last added in Phase 3 so that R8 shapes meet an
oracle. Phase 3 also adds two Java sets for constructs the corpus lacks:
`java17` (records, sealed interfaces, switch expressions with `yield`,
pattern-matching `instanceof`, text blocks, `assert`; its `d8.flags` keep the
assertion code with `--force-passthrough-assertions`, which d8 and R8 strip by
default), `records34` (records at min-api 34 kept as
`dalvik.annotation.Record` classes through the set's `jvm.flags`) and
`records35` (records at min-api 35 in d8's default shape). Every threshold of §13.2 to §13.5 and §13.7 applies to each variant
separately; §13.6 measures the d8 `--debug` builds only. The original
classes are compiled at test time with the fixture build's command (`javac
-g -parameters --release 17 -encoding UTF-8 -Xlint:none` plus the set's
`javac.flags`). `<android.jar>` is the `android-37.0/android.jar` the
embedded class set was built from. The harness runs on the JDK that runs
`javacheck` (17 or newer), and the test prints its version.

**Denominator**, per variant: DEX methods with code that are neither
synthetic nor bridge, constructors and `<clinit>` included. Members a pass
hid are reported and excluded.

### 13.2 Recompilation

`tools/javacheck` (Java, built like `tools/kmdump`) runs the protocol; the
Rust test drives it and prints the results.

1. Export every unit of the variant with the platform-matched class set (§3).
2. Round 0 parses each source (`JavacTask.parse`); a syntax error fails its
   whole unit and is reported as a printer bug.
3. Round k compiles all remaining sources with `javac --release 17 (--release 25
   after the set's flags when a remaining unit is listed under `java25`, §7)
   -proc:none -encoding UTF-8 -parameters -implicit:none -Xmaxerrs 1000000
   -Xmaxwarns 0 -XDshould-stop.ifError=FLOW` plus the set's `javac.flags`,
   `-cp <android.jar> -d <out>` (FLOW makes javac report definite-assignment,
   unreachable-code, exception and capture errors even where attribution
   errors exist), and attributes each diagnostic through the source map to
   the innermost range carrying a `MethodId`. A diagnostic inside a member's
   declaration but outside its body or initialiser is a declaration error of
   that member. Diagnostics outside every member range are class-level.
   - A unit with class-level errors in its imports is re-exported with
     `--qualify-all`; a unit with an error in a class header, an annotation or
     a declaration is re-exported with that class in `--erase-class`. In a
     round that re-exports a unit this way, no method of that unit is forced.
   - Otherwise every method with an attributed error is added to
     `--force-fallback`. A declaration error that persists after erasure
     counts as class-level.
   - Rounds repeat, at most 6; if method-attributed errors remain after
     round 6, every such method is forced and one more round runs. Units
     still failing are removed from the source list and listed.
4. **Final round.** The remaining units compile with `-cp <original classes
   of the variant>:<android.jar>` into a fresh directory; a unit that reports
   any error is removed and listed, and the round repeats until javac
   reports no error.
5. A method **recompiles** when it is in the denominator, printed at tier 1
   or 2, never forced, in a unit compiled in the error-free final round.

`unreported exception` diagnostics count against the caller and are also
listed against the callee's `throws`. The test prints, per set and variant,
methods and classes recompiling over the denominator, the tier counts, the
removed units, and the diagnostics grouped by javac code.

**Acceptance:** at least 80% of the denominator recompiles in each variant,
and at least 50% in every set of every variant.

### 13.3 Execution equivalence

`tools/javacheck` calls the original and the recompiled code side by side and
compares what it observes.

- **Environment.** A child JVM per variant: `java
  -XX:+UnlockExperimentalVMOptions -XX:hashCode=2
  -XX:-ShowCodeDetailsInExceptionMessages -Xmx512m -Xss4m`, restarted after
  any timeout. No `android.jar` at run time.
- **Loaders.** Per subject, three fresh `URLClassLoader`s with the platform
  loader as parent: O1 and O2 over the original classes, R over the final
  round's recompiled classes plus the original class files of removed units.
  No object crosses loaders except JDK values; set-typed arguments are built
  in each loader by name.
- **Subjects.** The original's non-synthetic, non-bridge methods and
  constructors of named classes (top-level and member), of any access
  (`setAccessible`), and class initialisation (static state right after
  `Class.forName(name, true, loader)`). They are matched in R by binary name,
  member name and erased descriptor. A subject of a unit that §13.2 removed
  is not called, although R holds its original class file; it is reported as
  `unit-excluded` and counts as not executed. Any other subject missing in R
  is a difference. Anonymous, local, lambda and
  synthetic classes are never matched by name; they are observed through the
  projection. Classes defined only in R are allowed and listed. Subjects run
  sorted by class, name and descriptor, arguments in a fixed order, identical
  on both sides.
- **Domain.** boolean {false, true}. byte, short, int, long {0, 1, -1, 7, 42,
  MIN, MAX} plus every integer constant of the method in the DEX (switch
  keys, literal operands) and its neighbours. char {'\0', 'a', 'x', ' ',
  '\n', 'é', '￿'} plus the method's char constants. float and double {0,
  -0.0, 1, -1, 1.5, MIN_VALUE, MAX_VALUE, NaN, ±∞}. String {null, "", "abc",
  "42", "-7", " 5 "} plus the method's string constants. Arrays of any
  dimension whose innermost component is primitive, String, Object or a boxed
  type: {null, empty, three elements drawn from the component's domain}.
  Object {null, "abc", Integer 7, int[]{1,2,3}}. Boxed types {null} plus the
  boxed primitive domain. List, Collection and Iterable: {null, an empty
  `ArrayList`, an `ArrayList` of three elements from the domain of the element
  type the parameter's signature gives (its bound for a type variable or
  wildcard; `Integer` when raw or unbounded)}. Enums of the set {null} plus
  every constant, by name. Functional and one-method interfaces: {null, a
  `Proxy` returning a fixed value, one throwing `IllegalStateException`}; a
  sealed interface (sealed in the original, which the DEX below API 34 does not
  record) gets no `Proxy`, its domain being {null}. Set classes: {null} plus
  instances built in each loader with each constructor whose parameters are
  in the domain, using the first tuple of that constructor's domain, in which
  every set-class value is null. Receivers: those instances, and every
  constant for enum instance methods. Tuples: the full product up to 512,
  otherwise a deterministic all-pairs cover with every value at least once in
  every position; a subject has at most 2048 tuples, and past that every
  domain is cut to its first L values (base values first, then the method's
  constants), L the largest cut that fits. A set may add drivers under
  `fixtures/src/java/<set>/harness/`, compiled once against the original
  classes and loaded unchanged in every loader.
- **Observation.** Per call: the result or the thrown exception; the
  post-call state of every array or set-class argument, of the receiver, and
  of the static fields of the declaring class and its nested classes; and
  `System.out` and `System.err` written during the call. Arguments are built
  fresh per call and side. A receiver or argument that cannot be built is an
  outcome (`build-failed`), compared like any other.
- **Projection.** Values compare through a loader-neutral projection: null;
  primitives and boxes as (type, value), floating values through
  `floatToIntBits`/`doubleToLongBits` (keeping -0.0, canonicalising NaN);
  String by content; Class by name; enum constants by (declaring class,
  `name()`, `ordinal()`); arrays by component type and elements; List in
  order, Set and Map as multisets; Throwable by (class, message with
  `@[0-9a-f]+` and loader descriptions removed, cause classes); set-class
  instances by (binary name, or `anonymous:<super>:<interfaces>` for
  anonymous, lambda and synthetic classes) and every non-synthetic instance
  field, inherited included, to depth 3 with cycle detection; a functional
  value applied to its domain at depth 1; other JDK objects by class name,
  and content for `CharSequence`.
- **Determinism and termination.** The original runs twice, in O1 and O2; a
  component that differs between them is nondeterministic and excluded for
  that call. Each call has a 2 s deadline; a tuple whose original times out
  or throws a `VirtualMachineError` is excluded (`original-diverges`). On the
  recompiled side a timeout or `VirtualMachineError` where the original
  completed is re-run once with ten times the deadline and four times the
  memory, and counts only if it persists; once one has persisted, later
  recompiled-side failures of the subject count without a re-run, and its
  fourth recompiled-side failure ends it, its remaining tuples reported as
  abandoned.
- **Exclusions.** A call is `fallback-reached` when the recompiled run,
  including the harness's observation of it (functional values applied,
  collections iterated, messages read), throws an
  `UnsupportedOperationException` whose message starts with `dex-rs:`
  anywhere in its cause chain, or a `NoClassDefFoundError` for a class whose
  static initialiser fell back, and `fallback-tainted` when the subject can
  reach a forced or tier-3/4 method through the program model
  (`possible_targets`, plus an edge from every member of a class to its
  `<clinit>`). Neither counts as a difference; both are reported.

**Acceptance:** no difference at all; and per variant at least 75% of the
subjects the domain can call on the original (methods and constructors, and
`<clinit>` where the DEX has one) are executed on the recompiled
side with at least one non-excluded tuple. Per set the test prints calls
executed, nondeterministic, original-diverges, fallback-reached,
fallback-tainted, unit-excluded, and differences.

### 13.4 Declarations

`dexrs-classfile` reads the original and the recompiled class files. For
every non-synthetic named class: access flags, superclass, interfaces,
`Signature`, its `InnerClasses` entry, `EnclosingMethod` and `NestHost`; for
every non-synthetic field: name, descriptor, flags, `Signature`,
`ConstantValue`; for every non-synthetic, non-bridge method: name,
descriptor, flags (`ACC_VARARGS` included), `Signature`, `Exceptions`,
`MethodParameters`, `AnnotationDefault`; runtime-visible annotations and
parameter annotations by type and element values; `PermittedSubclasses` only
where the DEX carries `dalvik.annotation.PermittedSubclasses`, since below
min-api 34 the input does not record it. On the R8 variant, access flags are
compared with the DEX's flags where these differ from the original's only by
R8's widening (package-private or protected made public, which R8 does even
under `-keep`): no decompiler can recover the original access from that input.
The driver lists those members separately. **Acceptance:** no difference on
classes that compile.

### 13.5 Reference profile

The recompiled class files are dexed again with the variant's own d8 or R8
mode and the set's `api`, `d8.flags` and `jvm.flags`, and both DEX files are lifted. For every matched method the
test compares the multisets of invoke targets with their kinds, field reads
and writes, the types of `new-instance`, `new-array`, `check-cast`,
`instance-of` and `const-class`, string constants, catch-handler types, and
the counts of `monitor-enter` and `throw`, after following d8's accessors and
lambda classes to their targets. This catches wrong code the execution
oracle cannot reach. **Acceptance:** at least 95% of recompiled methods have
equal profiles in each variant; every difference is listed.

### 13.6 Types

`docs/TYPES.md` §6.

### 13.7 Determinism

Every fixture is exported twice, with `--threads 1` and `--threads 16`; the
`.java` and `.java.map` files and `report.json` without timings are
byte-identical.

### 13.8 Real applications

Both applications decompile in full with no panic. On each, at least 90% of
methods with code reach tier 1 or 2; the tier distribution, the fallback
reasons and the number of methods with a type `Bottom` are listed. The
per-method budget (an acceptance item of Phase 5, not of Phase 3; until then
measured, listed and kept from getting worse): no method
takes over 200 ms in a release build, counting its own time (lift, infer,
structure, rebuilds and checks) plus its share of its unit's work (the
signatures, the idiom rounds, legalise and printing, apportioned by printed
body size); the 20 slowest methods and units are listed. Exporting
the 151 MB application takes under 60 s on 16 threads. The 9 MB
application's export is compiled with the §13.2 command against
`android.jar`; the test reports its method recompile rate under the §13.2
attribution, diagnostics grouped by javac code, and errors on `java.*`
members absent from the `--release 17` platform counted separately.
