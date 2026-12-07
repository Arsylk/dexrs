# Plugins

This is the contract for dexrs plugins: what a plugin is, where it attaches to the pipeline,
how it is registered and configured, and the first two ports, `jadx-smart-var-naming` (§6)
and `jadx-string-decrypt` (`docs/DEOBF.md`). Read `docs/ARCHITECTURE.md`,
`docs/DECOMPILE.md` and the "Plugins" section of `docs/ROADMAP.md` first; the fixed
decisions there ("Plugin phase: decisions") hold.

## 1. Model

A plugin is a library crate compiled into the `dexrs` binary behind a cargo feature. There is
no dynamic loading. The binary builds the run's hooks from the plugins the user enables with
`--plugins <id,..>` and passes them to `plan`, `decompile_unit`, `decompile_units` and `export`.
A plugin that is compiled in but not enabled has no effect: every output is byte-identical to a
build without its crate. Runtime extension by users (replacement pipelines, §4.4) goes through
an out-of-process JSON protocol, never through code loaded into the process.

Every hook keeps the pipeline's rules: a hook is a pure function of its inputs, deterministic
whatever the thread count, bounded by `dexrs_ir::Fuel`, and it never fails a unit, except that
a JVM helper infrastructure failure stops the run (`docs/DEOBF.md` §3.4); what it cannot do it
leaves alone.

## 2. Crates

```
dexrs              (bin)   wires the enabled plugins; owns the JVM helper client (DEOBF.md §3.4)
                           and the pipeline host (§4.4)
dexrs-deobf                plugin `string-decrypt`: the deobfuscation stage (docs/DEOBF.md)
dexrs-naming               plugin `smart-naming`: name proposals (§6)
dexrs-decompile            calls the hooks; never names a plugin crate
dexrs-plugin               the plugin API: traits, option schema, records, JSON values
dexrs-json                 JSON reader and writer over UTF-16 strings (a leaf crate)
```

`dexrs-plugin` sits directly below `dexrs-decompile` in the crate list of
`docs/ARCHITECTURE.md` §2 and depends on `dexrs-model`, `dexrs-ir`, `dexrs-ast`,
`dexrs-idioms` and `dexrs-json`. The plugin crates sit above `dexrs-decompile` and below
`dexrs`; they depend on `dexrs-plugin` and the crates below it, never on `dexrs-decompile` or
on each other. `dexrs-idioms` and `dexrs-decompile` never name a plugin type. The dependency
allowlist does not change (`dexrs-deobf` uses `sha2` for SHA-2 digests).

`dexrs-json`, a new leaf crate with no dependencies at the bottom of `docs/ARCHITECTURE.md`
§2's list, holds the JSON reader and writer (RFC 8259) whose strings are UTF-16 code units,
lone surrogates written `\uXXXX`. It moves there from `dexrs-testkit`: `dexrs` cannot use
`dexrs-testkit`, a dev crate that itself depends on `dexrs`, and a codec inside `dexrs-plugin`
would give the test kit a normal dependency on the whole stack, which `dexrs-format`,
`dexrs-model` and `dexrs-ir` would then compile in their own test builds. `dexrs-plugin`
re-exports it as `dexrs_plugin::json` and `dexrs-testkit` re-exports it as before;
`dexrs-plugin` holds, over it, the encodings of `JdkRequest` and `JdkReply` (`docs/DEOBF.md`
§3.4), of pipeline requests and responses (§4.4) and of fold roots (`docs/DEOBF.md` §12.2),
with the value form of §4.4. The helper client of the `dexrs` crate, the pipeline hook and the
deobfuscation tests use them.

## 3. The API

### 3.1 Plugins and hooks

```rust
pub trait Plugin: Send + Sync {
    fn id(&self) -> &'static str;                  // "string-decrypt", "smart-naming"
    fn version(&self) -> &'static str;             // part of the cache key and report.json
    fn options(&self) -> &'static [OptionSpec];    // §5
    fn hooks<'h>(&'h self, opts: &PluginOptions, hooks: &mut HookSet<'h>);
}
pub struct Hooks<'h> {
    pub plugins: Vec<(&'static str, &'static str)>, // (id, version) of each enabled plugin, in id order
    pub stage: Option<&'h dyn IrStage>,            // §4.1, at most one per run
    pub passes: Vec<(&'static dyn Pass, PassScope)>,  // §4.2
    pub names: Option<&'h dyn NameProvider>,       // §4.3
    pub locals: Option<&'h dyn LocalNameProvider>, // §4.3
    pub number_duplicates: bool,                   // §4.3
    pub pipelines: Option<&'h dyn PipelineHost>,   // §4.4, set by the binary
    pub jdk: Option<&'h dyn JdkOracle>,            // §3.5, set by the binary
}
```

`HookSet` collects what each enabled plugin offers, in plugin-id order, through
`stage(&'h dyn IrStage)`, `pass(&'static dyn Pass, PassScope)`, `names(&'h dyn NameProvider)`,
`locals(&'h dyn LocalNameProvider)` and `number_duplicates(bool)`.
`stage`, `names` and `locals` refuse a second offer: two enabled plugins offering an IR stage,
a name provider or a local name provider is a usage error in this phase. Each setter records a
refusal instead of failing; `HookSet::finish(self) -> Result<Hooks<'h>, HookError>` returns the
first one, or else the `Hooks`, and the binary reports a refusal as a usage error (exit status
2, §5). `jdk` and `pipelines` are set by the binary on the finished `Hooks`, not offered by a
plugin through `HookSet`. `Hooks::none()` is the empty set; the oracles of
`docs/DECOMPILE.md` §13 and every existing caller use it.

### 3.2 Entry points

`plan(program, opts, hooks)`, `decompile_unit(program, plan, unit, opts, hooks)`,
`decompile_units(program, plan, units, opts, hooks, each)` and
`export(program, plan, out_dir, opts, hooks)` take `&Hooks<'_>` (`docs/DECOMPILE.md` §12).
`plan` records, in plain types, `hooks.plugins`, the plugins' options as (key, value text)
pairs, the registered pipelines (name, version) and the helper's identity or absence.
`decompile_unit` and `decompile_units` return `Err(DecompileError::HooksMismatch)` when any of
these differs for their hooks and options, and `Err(DecompileError::Stage(..))` when
`plan.stage()` reports `fatal()` or `ir_of` returns a `JdkFailure` (its outer error, §3.3; a
`LiftFailure` is a method's fallback reason, not a unit error); `export` checks both before
writing anything and records either as its report's first error. The binary builds `Hooks`
from `opts.plugins`, so in the CLI they agree. `DecompileOptions` stays a plain value type
(`Clone, Debug, Default, PartialEq, Eq`): hooks are trait objects and travel separately, and
the options that configure them are data (§5).

### 3.3 The plan's view of a stage

`Plan` (a `dexrs-idioms` type, which cannot name `dexrs-plugin`) gains
`stage: Option<Arc<dyn StagePlan>>`. `StagePlan: Send + Sync + Debug` is a data-only trait in
`dexrs-idioms` vocabulary: `kept_ir(m) -> Option<&MethodIr>`, `cleaned(m) -> bool`,
`notes(m) -> &[Box<str>]` (the comment lines `IrStage::notes` rendered when the plan recorded
the method, `docs/DEOBF.md` §1.1, §12.2), `added_refs() -> &DeclRefs`, `fatal() -> Option<&str>`
(§3.2) and `as_any() -> &dyn Any`. `dexrs-decompile` implements it. Its value owns the stage's
`Box<dyn StageFacts>`, the `MethodDeobf` records, the kept IRs and the `StageReport`
(`docs/DEOBF.md` §1.1), which `export` writes as the stage's section of `report.json`, and
holds no hook object. `dexrs-decompile` also exports `stage_records(plan) -> impl
Iterator<Item = (MethodId, &MethodDeobf)>`, the records of the cleaned methods, which the probe
tests read (`docs/DEOBF.md` §13.2).

`dexrs-decompile` defines `ir_of(program, stage: Option<&StageRun>, opts, hooks, m) ->
Result<Result<Cow<'_, MethodIr>, LiftFailure>, JdkFailure>`. `StageRun` is its implementation
of `StagePlan`. Step 3 of `docs/DEOBF.md` §1.3 builds it, step 5 passes it to the aliases
and throws (which run before `Plan::new` and read IR), and `Plan::new` then takes it; later
consumers reach it through `plan.stage()` and `as_any()`. The inner result is the kept IR, the
lifted IR when the stage left the method alone, or `hooks.stage` run again over the facts.
`LiftFailure` is the lift error or budget that the driver reports as a fallback reason today
(`lift: <kind>`, `budget`); the `lift_other` and `inner_table` closures map it to `None`, as
they map a failed lift today. They map a `JdkFailure` to `None` as well and keep the first one
in a `OnceLock` local to the call that built them; `decompile_unit` checks it after the unit
and returns `DecompileError::Stage`, and `plan` checks it after the inner table and records it
as the plan's fatal error when it has none. Without a stage (`stage` is `None`) `ir_of` is the
lift. Nothing in `dexrs-idioms` calls `ir_of`. Passes get IR only through `MethodFacts::ir` and the
`lift_other` and `inner_table` closures that `dexrs-decompile` builds over it, and every other
consumer of `docs/DEOBF.md` §1.2 reads IR through `ir_of`.

### 3.4 Records

A hook's results that reach the output or the report are typed records defined in
`dexrs-plugin` (`MethodDeobf` with its fold records and their roots, its refusals by reason
and the sites the assumption modes would fold, pipeline notes, name proposals, the stage's
`StageReport`). `report.json` writes them in a fixed key order.

### 3.5 The JVM helper

```rust
pub trait JdkOracle: Send + Sync {
    fn identity(&self) -> &JdkIdentity;            // vendor, version; part of the cache key
    fn call(&self, req: &JdkRequest) -> Result<JdkReply, JdkFailure>;
}
```

`JdkRequest` and `JdkReply` are values only (`docs/DEOBF.md` §3.4). `JdkFailure` is an
infrastructure failure, which the binary's implementation has already retried; a hook that
receives one stops the run with that error. The process, its framing, restarts and the per-run
reply cache are the binary's (`dexrs` crate), which starts the helper only when
`string-decrypt` is enabled; a library crate holds no process handle and no lock.

## 4. Hook points

### 4.1 The IR stage

The stage between lift and infer (`docs/DEOBF.md` §1). It is the only hook that changes what
code prints. Its facts are computed in the plan, its output is `ir_of(m)`, and the references
it adds join the plan's references before units and aliases are decided (`docs/DEOBF.md`
§1.4). Reflection de-indirection, cleanup and forwarder inlining run inside it, not as idiom
passes: their conditions are IR facts (handlers, dominance, the evaluator's proofs), and the
references they add must reach the plan, which an AST pass of one unit cannot do.

### 4.2 Idiom passes

The idiom registries accept passes from outside `dexrs-idioms` as a caller-supplied list,
`Hooks::passes`. Each entry declares a `PassScope`: `Body` for a pass whose rewrite of a body
depends on that body alone, `Class` for one that changes declarations or more than one member.
`dexrs-decompile` merges the list with each target's pass list in `PassSets`
wherever finish runs the fixpoint: the whole-unit round (`finish::whole`) and
the incremental rebuild (`finish::rebuild`, `Body` passes only), filtering each
plugin pass by `Pass::targets()` (default `&[IdiomTarget::Java]`, so a plugin
pass runs in a Kotlin unit only when it lists `IdiomTarget::Kotlin`,
`docs/KOTLIN.md` §7). `PassSets` adds the names of `Class` passes to its class
set, so a method such a pass changed is rebuilt in a whole-unit round. A plugin
pass's name must not equal a `COMMON_ORDER` or `JAVA_ORDER` row, `legalise`, or
another plugin pass's name; plugin passes run after the known rows in name
order, as `ordered()` already does for unknown names. They run under the
driver's fuel charges, and their output meets the same guard as every pass:
finish's `verify_method` and `check_types` (or `verify_kotlin_*` and
`check_kotlin_*` in a Kotlin unit), with tier drops on failure
(`docs/DECOMPILE.md` §10). The two ports need no idiom pass (§4.1); the hook is
tested with a test-only pass (§7).

### 4.3 Naming

**Members.** The alias table (`docs/DECOMPILE.md` §2) decides every printed name. A
`NameProvider` only proposes base names:

```rust
pub trait NameView { fn class_simple_name(&self, ty: TypeId) -> &str; } // the printed simple name (AliasTable)
pub struct Accessor { pub field: FieldId, pub setter: bool }
pub trait NameProvider: Send + Sync {
    fn class_base(&self, program: &Program<'_>, ty: TypeId) -> Option<Box<str>>;
    fn field_base(&self, program: &Program<'_>, names: &dyn NameView, f: FieldId) -> Option<Box<str>>;
    fn accessor(&self, program: &Program<'_>, m: MethodId, ir: &MethodIr) -> Option<Accessor>;
}
```

The plan asks it only where the table would otherwise print a derived name (`C<id>`, `f<id>`,
`m<id>`): the names the rules of §2 rename, the classes the obscured-package rule of
`docs/DECOMPILE.md` §7 renames and, with the rename option of §6.2, short obfuscated names. It
never asks for an enum constant, whose name comes from `<clinit>`, or for any other alias the
table takes from the program. The table decides every class alias before it asks for any field,
so a field's type already has its printed name when `field_base` runs.

A proposal that is not a Java identifier, is a keyword or a restricted identifier is ignored.
A proposal stands in for the original name in every rule of `docs/DECOMPILE.md` §2: a proposal
that one of those rules would rename (a nested class named like an enclosing class, a field
named like a root package used in its scope, a name javac synthesises such as
`$assertionsDisabled`, `val$x`, `lambda$..` or `$deserializeLambda$`, a qualified-name
collision, or, when that option is on, a name the short-name rule of §6.2 renames) is ignored,
and the derived name is used. The alias table decides in key order
(classes by `TypeId`, fields by declaration in class and field-id order, methods by group
representative), checks each candidate against every name already decided and every original
name in the scope the rule concerns, and resolves a collision by its own scheme: the base, then
the base followed by the key's number (`context412`), then the derived name (`f412`). A
per-provider counter, such as the plugin's `SmartAliasProvider.unique`, is not used: its result
depended on visit order, and `name` + `2` could collide with a real member `name2`.

A field proposal's scope is the declaring class's hierarchy, the types of the method rule below
(the class, its supertypes, its subtypes and every supertype of those, framework included): a
field printed like a field of one of them would hide it (JLS §8.3), so that a static or
interface field read by its simple name or through a subclass binds to another field and a
protected framework field no longer compiles, or would make a simple name ambiguous (JLS
§8.3.3). A class one of whose related types is neither defined nor in the class set keeps its
fields' derived names. An anonymous class prints no name and is never asked about. Each kind of
member proposal (fields, accessors) is bounded by a work budget (types walked, members indexed,
names looked up; 4,000,000 units per kind, spent in key order); past it the remaining proposals
keep their derived names.

For methods the plan also refuses a name that would change dispatch or overload resolution: it
never renames a group containing a framework method (already a §2 rule). It rejects a proposal
equal to the printed name of any method in the group's classes, their supertypes, their
subtypes, and every supertype of those subtypes (framework included in each), when that method
has the same parameter count or is a variable-arity method with no more fixed parameters than
that count. A subtype's other supertypes matter because a renamed method inherited into the
subtype can come to implement or override their methods, a default method included.
Variable-arity methods matter because an existing call resolved to `m(T...)` would resolve to a
renamed fixed-arity `m` (JLS §15.12.2, phase 1 before phase 3). Legalise checks overloads and
field hiding by printed name (`docs/DECOMPILE.md` §8), so a renamed member is judged by the name
javac sees. Under `--target kotlin`, `NameProvider::accessor` skips methods named by a
`KmProperty` so Kotlin property accessors keep their JVM names for property folding
(`docs/KOTLIN.md` §7).

**Locals.** `LocalDecl::name_hint` is `Option<NameHint>` with
`NameHint::{Dex(StringId), Proposed(Box<str>), Metadata(Box<str>), DebugMetadata(Box<str>),
Intrinsic(Box<str>), ToString(Box<str>)}`: debug info, `MethodParameters` and the idioms set
`Dex`; Kotlin's `docs/KOTLIN.md` §2.4 sources 2, 4, 5 and 6 set the four Kotlin variants; a
`LocalNameProvider` sets `Proposed`. `LocalDecl` also carries
`origin: Option<MethodId>`, set by every idiom that moves locals from another method's body into
this one (the lambda inliner, `dexrs-idioms/src/class/lambdas.rs`, which copies the
implementation method's `LocalDecl`s) and `None` for the method's own locals.

```rust
pub trait LocalNameProvider: Send + Sync {
    fn propose(&self, program: &Program<'_>, names: &dyn NameView, ir: &MethodIr, decl: &LocalDecl)
        -> Option<Box<str>>;
}
```

Finish asks it immediately before every print of a round (a round may print, find a method too
deep, and rebuild), for every local and parameter other than `this` whose hint is not a higher-
ranking hint the printer takes (for Java, a `Dex` hint that is a Java identifier and not a
restricted identifier; for Kotlin, any of `docs/KOTLIN.md` §2.4 sources 2–6 — `Metadata`,
`Dex`, `DebugMetadata`, `Intrinsic`, `ToString` — accepted as a base name) and not already
`Proposed` (the plugin also renamed invalid debug-info names, `SmartVarNamingPass.shouldName`),
with the plan's alias table as `names` and with the IR the local's values index: `ir_of` for
Java units, and `kir_of` for Kotlin units (`origin` when it is set, else the method being
printed, including `KotlinClassDecl::locals` and `PropertyAst::{get_body, set_body}`). Asking
again gives the same answer. The printer's namer (`dexrs-ast/src/print/names.rs`, `Namer::base`
for Java; `dexrs-ast/src/print/kotlin/names.rs` for Kotlin) takes a `Proposed` hint as the base
name before its type table (ranking after `docs/KOTLIN.md` §2.4 sources 2–6 in Kotlin units); a
proposal that is not a valid bare identifier for the unit's language (in Java, not a Java
identifier or a restricted identifier; in Kotlin, not a bare Kotlin identifier or a hard
keyword — proposals are never backticked) is ignored there too. Uniqueness, field shadowing
and the avoidance of type and root-package names (`docs/DECOMPILE.md` §7) apply to every
proposal after the provider has answered.

Numbering is on when `Hooks::number_duplicates` or `PrintOptions::number_duplicates` asks for
it; the CLI never sets the print option itself. Off, a base's first local keeps it and later
ones get `2`, `3`, ... (today's scheme); on, a base that more than one local of the method takes
gets `1`, `2`, ... for every one of them in declaration order, each taking the next number whose
name is free, and a base used once stays plain.

### 4.4 Replacement pipelines

A replacement pipeline is user code that decides the value of a call the built-in folds left
alone. The fixed constraint: runtime pipelines go through an out-of-process JSON protocol on
Phase 5's transports. The plugin phase defines the hook, the protocol and the value boundary;
until the transports exist no pipeline can be registered from outside, the hook's tests use an
in-process `PipelineHost`, and with no pipeline registered the output is byte-identical to a run
without the hook.

```rust
pub struct PipelineSpec { pub name: Box<str>, pub version: Box<str>, pub matcher: PipelineMatcher }
pub trait PipelineHost: Send + Sync {
    fn pipelines(&self) -> &[PipelineSpec];
    fn call(&self, pipeline: usize, frame: &str) -> Result<Box<str>, JdkFailure>;
}
```

**Registration.** A pipeline has a name, a version string supplied by its author, and a matcher:
an exact raw method id (`da.ba.aa.fa.s(CLjava/lang/String;)Ljava/lang/String;`, the jadx raw id
form) or a predicate built from `exact`, `owner`, `name`, `returns`, `descriptor`, `anyOf`,
`allOf` (the plugin's `PipelineMatcher`). The raw class name of an array type is
`java.lang.Object`, as jadx's `ClassInfo` makes it.

**Lifecycle.** dexrs calls the pipeline host; the host never calls dexrs. The pipelines (name,
version, matcher) are fixed before `plan()`: the host announces them in one `hello` frame,
answered before any request. They are recorded in the plan with the enabled plugins (§3.2) and
are part of the cache key; registering or removing one requires a new plan. Frames are the JVM
helper's (`docs/DEOBF.md` §3.4): length-prefixed, each request with an id its response repeats.
A response that misses its deadline (60 s), a closed channel or a malformed frame is an
infrastructure failure under the helper's rules. Phase 5 supplies the channel; this phase's
in-process host implements the same trait and encodes every request and decodes every response
through `dexrs_plugin::json`.

**Hook point.** The last resolver of the deobfuscation stage (`docs/DEOBF.md`), after
evaluation, folding and de-indirection, on already-resolved arguments (the plugin's
`ScriptPipelineResolver`, last in `StringDecryptPass:81-98`): after de-indirection and the
appended-key resolver of `docs/DEOBF.md` §11.2, before the sweeps. One request per call whose
target a matcher selects and that the built-ins did not fold: a call of a method other than a
constructor whose result something reads and that no fold, de-indirection or collapse took, in
a block the folded branches still reach. The matchers are tried before any operand is built.
The request's operands are the constants the stage proved (plain values included), static
tables, and `docs/DEOBF.md` §5.5 local arrays, each of at most 2^16 elements and code units;
anything else, a larger operand and any value resting on a device range, is `unknown`.
Exact-id pipelines run before predicate ones, then registration order; the first `replace` that
passes the value boundary wins, and `keep`, `comment`, `fail` and a refused `replace` pass to
the next pipeline, as in the plugin. A `fail` counts `pipeline-fail`; notes print as
`<pipeline>: <text>`. The resolvers' fuel is `docs/DEOBF.md` §1.5's: one unit per code unit of
each request frame and of its response, on every call, within the share the pipelines and the
assumption resolvers have together.

**Request** (the frame), one JSON object: `pipeline`, `id` (raw id), `owner`, `name`, `shortId`,
`returnType` and `targetType` (descriptors), `args` (the declared arguments, each a value or
`null` when not constant), `receiver` (a value or `null`), `rawArgs` (the invoke's operands in
order, each a value, or `{"t": "unknown", "type": <descriptor>}` when the stage did not prove it
constant). A value is `{"t": <kind>, "v": ..}` with kind one of `int`, `long` (a decimal
string), `float` (its bits as a signed int), `double` (its bits as a signed long, as a decimal
string), `boolean`, `char`, `byte`, `short`, `string` (a JSON string written as UTF-16 code units,
lone surrogates as `\uXXXX`), `class` (a descriptor), `null` (with a descriptor), `unknown` (with
a descriptor), or an array kind (`[I`, `[B`, `[C`, `[Ljava/lang/String;`, ...) with an element
list; a primitive array lists bare element values, `long` and `double` elements as decimal
strings. Values nest at most 256 levels (an object's build arguments two below it), and a value
that fails `WireValue::check` is unrepresentable. Fold roots (`docs/DEOBF.md` §12.2) use the same value form; an `unknown` operand of a
root also carries `"receiver": true` when the evaluation used it as a receiver.

**Response**, one JSON object with `action`: `keep`; `comment` (a note, no replacement); `fail`
(a message, counted, no replacement); `replace` with `value`, optional `targetType`,
`cleanupArgs` (argument indices) and `comment`. A replacement passes the same value boundary as
built-in folds (`docs/DEOBF.md` §6.3, §6.4): it must be representable, a primitive of the
result's own kind (an `int` stands for a `boolean`, `byte`, `short` or `char` in range) or a
reference assignable to the result's type, and assignable to its `targetType` too (which
narrows, never widens), under §6.3's array rule and §6.4's identity rule; otherwise it is
refused, counted with its reason, and the next pipeline is asked, and when none replaces it the
call is kept. A `replace` removes the call it answers, whatever its effects, as
the plugin's replacement did: the pipeline's author asserts that the call has no effect the
program relies on. So a replacement is an assumption fold (`docs/DEOBF.md` §11): its record
carries `assumption: pipeline <name> <version>`, the method comment prints one line naming the
pipeline (`docs/DEOBF.md` §12.2), the report counts these folds in their own category, and they
are outside the soundness claim of `docs/DEOBF.md` §13; the call's removal record names the
pipeline too. `cleanupArgs` names declared arguments: an array the method builds there
(`new-array`, `filled-new-array`) goes with its stores once nothing else reads it, through the
dead-array sweep of `docs/DEOBF.md` §7.3, with `cleanup` on also when `cleanup-orphan-arrays`
is off; any other index is ignored. A transport error, and a response that does not decode,
is an infrastructure failure (`StageOutcome::Fatal`); a pipeline's own error answer is
`fail`. The
plugin's `replaceInsn` (returning a jadx instruction) has no counterpart: no IR crosses the
boundary.

**Determinism.** The `PipelineHost` implementation (the binary's, or a test's) caches responses
for the run by (pipeline, request), like the helper client (`docs/ARCHITECTURE.md` §3), so every
site with the same frame gets the same answer whatever the thread count; a hit charges the fuel
the miss charged. Across runs the output is deterministic only if every pipeline is a pure
function of its frame; `report.json` lists the registered pipelines with their versions, and
they are part of the cache key. Pipeline notes go into the method comment untruncated
(`docs/DEOBF.md` §12.2).

## 5. Options

```rust
pub struct OptionSpec { pub name: &'static str, pub kind: OptionKind, pub default: PluginValue,
                        pub doc: &'static str }
pub enum OptionKind { Bool, Int { min: i64, max: i64 }, Str, Choice(&'static [&'static str]) }
pub enum PluginValue { Bool(bool), Int(i64), Str(Box<str>) }
pub struct PluginOptions { /* BTreeMap<Box<str>, PluginValue>, keyed "<plugin>.<option>" */ }
```

`DecompileOptions` gains `plugins: PluginOptions`: the enabled plugin ids, and for each its
complete option map, defaults filled in, validated against its schema. It derives `Eq` and
`Hash`, and is written to `report.json` and to the cache key in key order, together with each
plugin's version. `Budgets` gains `deobf` (the base of the stage's per-method budget, its
evaluations included; `docs/DEOBF.md` §1.5 scales it with the method's size) and `deobf_plan`
(the stage's whole-program facts).

The CLI (which parses its own arguments) gives `decompile` and `export` two flags:
`--plugins <id,..>` enables plugins, and `-P <plugin>.<option>=<value>` (repeatable) sets an
option of an enabled plugin. An unknown plugin, an option of a plugin that is not enabled, an
unknown option, a value of the wrong kind or out of range, a plugin whose cargo feature is
not compiled in, and a refusal `HookSet::finish` returns (§3.1) are usage errors with exit
status 2. The `dexrs` crate declares one cargo
feature per plugin crate (`string-decrypt`, `smart-naming`), both in its default features.

## 6. Smart naming

The port of `jadx-smart-var-naming` 1.1.2 (`/opt/github/jadx/jadx-plugins/jadx-smart-var-naming`),
plugin id `smart-naming`, crate `dexrs-naming`. It proposes names; it decides none (§4.3).

### 6.1 Options

| option | default | dexrs meaning |
|---|---|---|
| `impl-naming` | `true` | class names from supertypes (`XImpl`), and hierarchy names for locals of meaningless types |
| `number-duplicates` | `true` | the plugin offers `HookSet::number_duplicates(true)` (§3.1, §4.3) |
| `deobf-naming` | `true` | propose class and field names for classes and fields the alias table renames |
| `infer-method-names` | `true` | accessor names (§6.4); with `deobf-naming` off it has no effect |

The plugin's `enabled` is `--plugins smart-naming`.

### 6.2 Which names change

jadx renames only what its deobfuscation settings select, and the plugin changes only the name
jadx generates (`SmartAliasProvider` javadoc). dexrs's alias table renames only illegal,
reserved and colliding names, so the plugin would have little to act on. `docs/DECOMPILE.md` §2
therefore gains a core option, `DecompileOptions::rename_short` (CLI `--rename-short`), off by
default and independent of plugins: it also renames classes, fields and methods whose names are
shorter than 3 or longer than 64 UTF-16 code units (jadx's deobfuscation defaults). It never
renames: an override group containing a framework method; constructors and static initialisers;
enum constants (their names come from `<clinit>`, §2); native methods and the classes that
declare them (JNI binds by name); fields of a class that implements `java.io.Serializable`; and
any class whose dotted binary name (`a.b.C$D`, the `Class.forName` form), or member whose
name, equals a loaded string, since a reflective lookup would no longer find it. A loaded string
is one a `const-string` instruction loads (`xrefs_to_string` has a site) or a `Text` constant the
deobfuscation stage folded; pool entries that only member and type ids reference do not count,
since every name is one. Names a program computes at run time and the stage did not fold are not
seen, so the exclusion is best effort; this is one more reason the execution oracle does not run
such exports. Without a name provider, a short name is renamed to the derived name (`C<id>`,
`f<id>`, `m<id>`) like any other rename. Exports with `--rename-short` cannot be run by the
execution oracle, which matches classes and members by name.

### 6.3 Proposals

- **Classes** (`impl-naming`): walking from the class up its superclass chain (at most 20
  classes, `HIERARCHY_WALK_LIMIT`), at each class first its interfaces, then its superclass,
  the first *known* supertype with a meaningful simple name gives `<SimpleName>Impl`
  (`TypeNameInference.classBaseFromHierarchy`). A type is known when the plugin's
  `KnownTypeNames` table lists it or the class set defines it. The plugin's package-prefix test
  (`FRAMEWORK_PKGS`: `java.`, `android.`, `androidx.`, `kotlin.`, `com.google.`, ...) is replaced
  by those two, since dexrs decides nothing from a package name (`docs/MODEL.md` §4); library
  types the APK carries count only through the table.
- **Fields**: the variable name of the field's type (below), read through `NameView`, so a field
  of an obfuscated class the table renamed `RunnableImpl` is `runnableImpl` (the plugin's
  `SmartAliasProvider.forField` used `getAliasShortName()` the same way). `deobf-naming` off asks
  nothing.
- **Locals and parameters** (`SmartVarNamingPass`), for every local the provider is asked about
  (§4.3), in this order:
  1. the defining call, when the values of the local (`LocalDecl::values`) whose defining call
     gives a name all give the same one, and at least one does; values defined otherwise (phis,
     constants, other calls) are ignored, as in the plugin
     (`TypeNameInference.varNameForKnownCallResult:83-92`). The calls: reflection lookups
     (`getMethod("x")` gives `xMethod`, `getField` `xField`, sanitised); `getSystemService` (the
     plugin's table of 43 names, else `<key>Service`); keyed lookups on `Intent`, `Bundle`,
     `BaseBundle`, `PersistableBundle`, `SharedPreferences`, `JSONObject` and the `Map` family
     (`<key>`, `has<Key>`, `is<Key>Null`). The keys are the constant arguments of `ir_of`, so a
     key the stage decrypted names the variable.
  2. the type: the `KnownTypeNames` table; `<element>Arr` for an array; nothing for a type
     variable; for a class whose printed simple name (`NameView`) `isMeaningfulShortName`
     rejects, as the plugin applies it to `getAliasShortName()`
     (`TypeNameInference.varNameForType:68`, `varNameForKnownOrMeaningful:466`), with
     `impl-naming`, its superclass's name when the superclass is not `Object` and is known or
     meaningful, else the name of the first known or meaningful interface plus `Impl`
     (`varNameFromHierarchy:438-456`); otherwise the class's printed simple name decapitalised.
  3. nothing, and the printer's own type table applies (`str`, `list`, `obj`, ...).
- `KnownTypeNames.fromName` capitalises with the default locale (`toUpperCase()`, line 48); the
  port maps ASCII only.

Two differences from the plugin: `number-duplicates` numbers every base the printer uses, its
own type names included (the plugin numbered only its proposals, so `int` locals kept jadx's
`i`, `i2`); and the `getSystemService` rule does not require an `android.*` declaring class
(dexrs decides nothing from a package name).

### 6.4 Accessor names

With `infer-method-names`, the plan names verified trivial accessors after it has decided the
field aliases. A method gets `get<Field>` or `set<Field>`, `<Field>` being the field's printed
name with its first character capitalised (ASCII), when:

- its override group has one member and it is not a constructor;
- the alias table renames it (the rules of §6.2 selected it; the plugin's `DEOBF_PLACEHOLDER`
  test of jadx's generated names);
- its `ir_of` body, read under the plan's lift budget, is exactly one of: `return this.f` in an
  instance method without parameters; `return C.f` in a method without parameters;
  `this.f = p0; return;` in an instance method with one parameter; `C.f = p0; return;` in a
  method with one parameter (`SmartMethodNamingPass.detectAccessor`);
- the name passes §4.3's method checks (no method with that printed name and a matching arity,
  variable-arity methods included, in the class, its supertypes, its subtypes or their
  supertypes).

The plugin's own check (`nameTaken`) looked at the declaring class only, and renamed inside
jadx's per-method pass, after callers printed earlier had kept the old name; the plan decides
once for every unit.

## 7. Tests

- **Neutrality.** Run by `scripts/check.sh`: the default build and
  `cargo build --profile release-test -p dexrs --bin dexrs --no-default-features --target-dir target/no-plugins`
  each export every Phase 3 fixture and variant, and the two trees are byte-identical. A build of
  the binary target alone is needed because feature unification turns the plugin features back
  on in any test build; `dexrs-testkit`'s dependency on `dexrs` therefore sets
  `default-features = false`, and a test that needs a plugin depends on its crate directly.
- **Determinism.** `docs/DECOMPILE.md` §13.7 with each plugin enabled.
- **Hooks.** A test-only `Body` pass and a test-only `Class` pass registered through
  `Hooks::passes` run in the whole-unit and incremental rounds as §4.2 says; a name equal to a
  known row is refused; a second stage or name provider offered to `HookSet` makes
  `HookSet::finish` return its refusal.
- **Naming.** On every Java fixture set and variant with `smart-naming`: the recompilation rate
  of §13.2 is not lower than without it, and the execution oracle shows no difference (local
  names only; members keep their names unless a §2 rule renames them). With `--rename-short`
  (with and without the plugin): the recompilation rate is reported, every renamed method keeps
  its override relations (the declarations reader on the recompiled classes finds, for every
  method, the overridden set the original has, under the alias mapping), and no two members of
  one class print the same name and parameter list.
- **Proposals.** `KnownTypeNamesTest`'s assertions as unit tests of `dexrs-naming`, and a fixture
  set `fixtures/src/java/naming/` with one site per rule of §6.3 and §6.4 and its expected printed
  name: `getSystemService` from the table and the `<key>Service` fallback, each keyed-lookup
  family, `getMethod`/`getField` lookups, `<element>Arr`, the hierarchy fallback for an
  obfuscated type, a local whose debug-info name the printer does not take (§4.3): in the Java
  set a local named `record` or `var`, and in a smali fixture under `fixtures/src/smali/` one
  whose name is not a Java identifier, an `XImpl` class and a field proposal under
  `--rename-short`, `get<Field>`/`set<Field>` accessors and each refusal (override group, overload, name taken in a supertype, a subtype or a subtype's
  other supertype, a variable-arity method), `number-duplicates` on and off.
- **Pipelines.** An in-process `PipelineHost` that encodes every request and decodes every
  response through `dexrs_plugin::json`, covering every response kind, the ordering rule,
  refusal on a type mismatch (the call kept, the next pipeline asked), `cleanupArgs` (a
  consumed blob's build removed, one stored after the call kept), an `unknown` operand, and the
  cache: a host without a cache gets one request per call (a frame shared by three sites three
  times), a caching host as many host calls and the same records and files at 1 and at 16
  threads, and a host warmed with every frame of a cold run no miss and the same records and
  files. With no pipeline registered every export of every deobf fixture is byte-identical to
  the export without a host, and with `script-pipelines=false` the host is never asked. The
  calls are the appended-key decryptors of the `appkey` fixture set, which the built-ins leave
  alone (`dexrs-deobf`'s `tests/pipeline_oracle.rs`, and `tests/stage5.rs` for the value
  boundary); a transport failure is `Fatal`.
- **Deobfuscation.** `docs/DEOBF.md` §13.
