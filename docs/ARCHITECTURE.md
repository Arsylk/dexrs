# dex-rs architecture

dex-rs is a from-scratch DEX/APK disassembler and decompiler written in Rust.
It lifts Dalvik bytecode to one SSA intermediate representation, recovers
types, structure and language idioms, and prints Kotlin or Java. It is also a
program-analysis library (symbol model, hierarchy, cross references) that the
decompiler is built on, not bolted onto.

This document is the contract every crate is written against. Change it before
changing the code.

## 1. Goals, in priority order

1. **Correct.** Malformed input never panics; it produces an error with an
   offset. Decompiled output is either verified (Phase 4 re-lowering check) or
   carries a marker saying which fallback tier it came from. Nothing is guessed
   silently: an unresolvable type stays a typed hole, not a `String`.
2. **Complete.** Every DEX version 035 to 041, every opcode including the
   invoke-polymorphic, invoke-custom and const-method-handle/type families,
   every metadata structure: annotations, encoded values, debug info, call
   sites, method handles, hiddenapi flags, Kotlin `Metadata`.
3. **Fast.** Zero-copy over memory-mapped input, no allocation per
   instruction, unit-level parallelism, lazy everything, content-addressed
   cache. Budget on a 150 MB APK with 113k classes: load under 1.5 s, warm
   single-class decompile 1 to 5 ms, full export 10 to 20 s on 16 threads.
4. **Clean.** Small crates with one responsibility each, acyclic dependency
   graph, no global state, no `unsafe` outside the memory-map wrapper, public
   APIs documented, every phase shipped with tests.

Non-goals: rebuilding or patching APKs, ODEX/VDEX/CDEX, full Android OS/framework
emulation (pure fuel-bounded DEX execution with an allowlisted JVM delegate lives in
`dexrs-vm`, `docs/VM.md`), full resource XML reconstruction (binary
`AndroidManifest.xml`, generic binary XML files, and lightweight
`resources.arsc` ID → name/value resolution are decoded with zero
dependencies in `dexrs-server::{axml,arsc}`).

## 2. Crate graph

All crates live under `crates/`. Arrows point at dependencies. A crate may only
depend on crates below it in this list.

```
dexrs              (bin)   CLI: info, dump, disasm, classset, decompile, export, eval,
                           plugins, lsp, mcp, serve; wires enabled plugins, JVM helper
                           client (Protocol v1 + v2), replacement-pipeline host,
                           EvalService, and optional `server` feature
dexrs-server               optional feature `server`: multi-project on-demand cache/index
                           engine, persistent `.dexrs-project.json` edits, LSP 3.17 server,
                           and MCP 2025-03-26 server (docs/DAEMON.md)
dexrs-deobf                plugins `string-decrypt` & `cfg-deobf`: deobfuscation stages
                           over `dexrs-vm` (docs/DEOBF.md, docs/VM.md)
dexrs-naming               plugin `smart-naming`: name proposals (docs/PLUGINS.md §6)
dexrs-vm                   fuel-bounded pure-Rust SSA DEX execution kernel + JDK ports
                           (`PureFold` & `Sandbox` modes, docs/VM.md; no `std::process`)
dexrs-decompile            program plan, per-unit driver, class assembly, fallback tiers
dexrs-plugin               plugin API: hook traits, option schema, records, their JSON
                           encodings (docs/PLUGINS.md)
dexrs-verify               re-lowering verifier: AST -> SSA, compare with the SSA the method
                           was structured from (`ir_of`, docs/DEOBF.md §1.2)
dexrs-kotlin               kotlin.Metadata decoder + Kotlin recovery passes
dexrs-idioms               javac, d8 and R8 idiom recovery: AST-to-AST passes
dexrs-structure            region structuring, expression formation, SSA -> AST
dexrs-ast                  language-neutral JVM AST, Java printer, Kotlin printer
dexrs-types                type lattice, constraint generation and solving
dexrs-lift                 bytecode -> CFG -> SSA (with exception edges)
dexrs-ir                   SSA IR definitions, arenas, invariants checker
dexrs-model                program model across DEX files: interned symbols,
                           hierarchy, resolution, reverse-reference index
dexrs-smali                disassembler to smali text (reassemblable by smali)
dexrs-container            APK/ZIP reading, multidex enumeration, mmap, hashing
dexrs-format               zero-copy DEX file reader: every table and item
dexrs-insn                 Dalvik instruction set: opcode table, formats, decoder
dexrs-classfile            JVM class-file declarations reader (framework knowledge)
dexrs-json                 JSON reader and writer, strings as UTF-16 code units, no
                           dependencies (docs/PLUGINS.md §2)
dexrs-testkit     (dev)    fixture discovery, env-gated real-APK tests, helpers
```

Hard rules:

- `dexrs-insn` depends on nothing. It defines the instruction set over code
  units read little-endian from `&[u8]` and over raw table indices. The input
  buffer has no 2-byte alignment guarantee, so no `&[u16]` is ever formed.
- `dexrs-format` depends only on `dexrs-insn`, for the one `CodeUnit` type
  that try ranges, handler addresses, debug-info addresses and decoded
  instructions share. Neither crate uses an external crate.
- `dexrs-ir` depends only on `dexrs-model` (symbols) and `dexrs-insn`
  (`CodeUnit`). It does not know how bytecode is lifted or how text is
  printed.
- `dexrs-ast` depends on `dexrs-model` and the ids and `InvokeTarget` of
  `dexrs-ir` only. Its source types (`JType`) are its own;
  `dexrs-structure` converts `dexrs-types` results into them. It defines the
  alias table, the name environment, `Tier` and `PrintOptions` that the plan
  fills and the printer reads; the `Plan` itself is a `dexrs-idioms` type
  that `dexrs-decompile` computes.
- `dexrs-classfile` reads one class file from its bytes and depends on
  nothing; ZIP-shaped inputs (JAR, `.jmod`, `ct.sym`) are opened by its
  callers through `dexrs-container`.
- `dexrs-types` never names a `dexrs-kotlin` type. Kotlin facts reach type
  inference as `KotlinDecl` values in `dexrs-types` vocabulary, which
  `dexrs-kotlin` builds from its metadata (Phase 4).
- Plugin crates (`dexrs-deobf`, `dexrs-naming`) depend on `dexrs-plugin`
  and the crates below it, never on `dexrs-decompile` or on each other;
  `dexrs-decompile` and `dexrs-idioms` never name a plugin crate or type. The
  `dexrs` binary enables plugin crates through one cargo feature each
  (`docs/PLUGINS.md` §5). The JVM helper (`tools/jdkhelper`) is a separate
  process the binary starts; no library crate starts or holds a process.
- Dev-dependencies are exempt from the order: a crate's tests may use any
  workspace crate (the differential tests of `dexrs-insn` open files through
  `dexrs-format` and `dexrs-container`).
- No crate reaches around the one below it. The decompiler never touches raw
  bytes; the lifter never touches text.
- External dependencies are a short allowlist in the workspace `Cargo.toml`:
  `memmap2`, `miniz_oxide`, `sha2`, `rayon`. Everything else is written here.
  No `anyhow`, `thiserror`, `clap`, `serde` in library crates. The CLI parses
  its own arguments.

## 3. Conventions that hold everywhere

### Indices and offsets

Every table index and every offset is a newtype. Never pass a bare `u32` where
one of these is meant.

```rust
pub struct StringIdx(pub u32);   pub struct TypeIdx(pub u32);
pub struct ProtoIdx(pub u32);    pub struct FieldIdx(pub u32);
pub struct MethodIdx(pub u32);   pub struct ClassDefIdx(pub u32);
pub struct CallSiteIdx(pub u32); pub struct MethodHandleIdx(pub u32);
pub struct Offset(pub u32);      // byte offset from the start of the DEX
pub struct CodeUnit(pub u32);    // 16-bit unit offset inside a code item (dexrs-insn)
```

Sentinel `NO_INDEX` is `0xFFFF_FFFF` and is exposed as `TypeIdx::NONE` etc.,
never compared against a magic literal at call sites.

These are per-file indices. The program-wide ids of `dexrs-model` (`StringId`,
`TypeId`, `ProtoId`, `FieldId`, `MethodId`, `ClassId`) are different types
with different names, and so are its records (`ClassDef`, `FieldSym`,
`MethodSym`, `ProtoSym`). The format crate's records of the id tables and of
`class_def` therefore keep the spec's `Item` suffix: `StringIdItem`,
`TypeIdItem`, `ProtoIdItem`, `FieldIdItem`, `MethodIdItem`, `ClassDefItem`,
`CallSiteIdItem`, `MethodHandleItem`; `map_item` is `MapItem`. Apart from
each crate's `Error` and `Result`, no two public types in the workspace share a name.

### Lifetimes and zero copy

`Dex<'a>` borrows `&'a [u8]`. Everything derived from it borrows `'a`. Tables
are accessed by index with a bounds check; iterators do not allocate. Strings
are `DexStr<'a>` holding the raw MUTF-8 bytes and the declared UTF-16 length;
decoding to `String` is explicit and fallible. Comparisons use the raw bytes.

### Errors

Each library crate has one `Error` enum, `#[non_exhaustive]`, implementing
`Display` and `std::error::Error`, with enough context to locate the problem
(`Truncated { at: Offset, need: usize }`, `IndexOutOfRange { table, idx, len }`,
`BadLeb128 { at }`, ...). `Result<T>` is aliased per crate. Libraries never
print, never `unwrap` on input, never `panic!` on input. `debug_assert!` is for
internal invariants only.

### Performance

- Read little-endian scalars through tiny inlined helpers over `&[u8]`.
  Bounds-check once per fixed-size record, not once per field.
- `Insn` is a fixed-size value type: opcode, format, up to five inline register
  operands, a literal, one or two indices, a branch target. No `Vec`.
- Hot loops (table walks, instruction decoding, SSA construction) allocate
  nothing per element. Allocation happens per method or per class into arenas
  that are dropped when the class is done.
- Parallelism lives in the driver and in `Program::build_xrefs` only (rayon
  over units, methods and classes). Library types are
  `Send + Sync` and free of interior mutability, apart from write-once caches
  (`std::sync::OnceLock`) of a value computed from immutable input, such as
  the SHA-256 of an artifact or of a DEX file's bytes. The stateful objects
  outside these rules are the JVM helper client and the replacement-pipeline
  host of the `dexrs` crate (`docs/DEOBF.md` §3.4, `docs/PLUGINS.md` §4.4):
  each a child process or channel behind a lock, with a per-run cache of
  replies. Every helper reply is a pure function of its request and the
  helper's identity, and every reply charges the same fuel whether it was
  cached, so the locks and the caches change timing, never results (a
  pipeline's replies are deterministic only if the pipeline is, PLUGINS
  §4.4).
- `unsafe` is confined to the one function in `dexrs-container` that maps a
  file. All other crates carry `#![forbid(unsafe_code)]`.

### Documentation and tests

Every public item has a doc comment. Every crate has unit tests next to the
code, integration tests under `tests/`, and runs clean under
`cargo clippy --all-targets -- -D warnings`. See `docs/TESTING.md`.

## 4. Layer by layer

### 4.1 `dexrs-format`

A faithful, lazy view of one DEX file.

```
src/lib.rs        Dex<'a>: open(bytes), header, tables, item accessors
src/error.rs      Error, Result
src/bytes.rs      le readers, (u)leb128, cursor with offset-carrying errors
src/mutf8.rs      MUTF-8 decode (strict and lossy), encode, utf16 length
src/header.rs     header_item, version detection (035..041), v041 container
src/map.rs        map_list and map item types
src/ids.rs        string_id, type_id, proto_id, field_id, method_id, class_def,
                  call_site_id, method_handle; typed iterators
src/strings.rs    DexStr<'a>, string_data_item
src/types.rs      TypeDescriptor<'a> helpers; type_list
src/class_data.rs class_data_item, encoded fields and methods with access flags
src/code.rs       code_item: registers/ins/outs, insns as &[u8] (2*insns_size bytes), tries,
                  encoded_catch_handler_list
src/debug.rs      debug_info_item: parameter names, state machine -> positions
                  and local-variable ranges
src/annotations.rs annotations_directory, annotation_set(_ref_list),
                  annotation_item, encoded_annotation
src/encoded.rs    encoded_value and encoded_array (all 0x00..0x1f value types)
src/callsite.rs   call_site_item decoding (method handle, name, proto, args)
src/hiddenapi.rs  hiddenapi_class_data_item (v039+)
src/access.rs     access flag bitsets with Display for classes/fields/methods
```

Accessors return `Result`. Nothing is validated eagerly beyond the header and
the table bounds; items are validated when read. A `Dex::verify()` method
walks everything and reports the first error, for tests and the CLI.

### 4.2 `dexrs-insn`

The Dalvik instruction set as data.

```
src/lib.rs        re-exports
src/opcode.rs     Opcode: all 256 byte values, with name(), format(),
                  ref_kind(), flags() from one static table
src/format.rs     Format enum: 10x 12x 11n 11x 10t 20t 22x 21t 21s 21h 21c
                  23x 22b 22t 22s 22c 30t 32x 31i 31t 31c 35c 3rc 45cc 4rcc 51l
                  plus unused 20bc 22cs 35ms 35mi 3rms 3rmi so that every byte
                  decodes to something
src/insn.rs       Insn (fixed size), Operand views, decode(code, at)
src/payload.rs    packed-switch, sparse-switch, fill-array-data payloads
src/iter.rs       insns(): linear sweep over a code item that yields payloads as
                  pseudo-instructions; real_insns(): the same sweep without them
src/flags.rs      CAN_THROW, CAN_CONTINUE, BRANCH, SWITCH, RETURN, INVOKE,
                  SETS_RESULT, SETS_REGISTER, SETS_WIDE, ...
```

`RefKind` is `None | String | Type | Field | Method | Proto | CallSite |
MethodHandle`. `decode` reads exactly `format.units()` code units, errors on
truncation, and never allocates. An unused opcode decodes to
`Opcode::Unused(byte)` with format 10x so that iteration can continue.

### 4.3 `dexrs-container`

`Bytes` (owned `Vec<u8>` or memory map), `Artifact` (a file plus its SHA-256),
`DexEntry` (name + bytes), ZIP central directory reading with stored and
deflate entries, multidex enumeration in `classes.dex, classes2.dex, ...`
order, and the v041 container split. The only `unsafe` block in the workspace
is the mmap call.

Archives are read the way Android's libziparchive and ART read them: what
Android loads, `dex_entries` loads. The encryption bit and a local header that
disagrees with the central directory are informational, a CRC-32 mismatch is
reported on the entry instead of failing, and a damaged record that is not a
DEX entry does not stop the listing. `ZipLimits::strict` refuses everything
Android only tolerates. A logical file of a v041 container is opened over the
whole container with `Dex::open_at`, never from a sub-slice.

### 4.4 `dexrs-smali`

Prints a class in smali syntax that `smali` 3.0.10 reassembles. Test oracle:
disassemble a fixture with dex-rs, assemble with `smali`, disassemble both the
original and the round-tripped DEX with `baksmali`, diff. Output includes
`.source`, annotations, field values, `.registers`, labels, `.catch`, switch
and array payloads, `.line`, `.local`, `.param`, `.restart local`, `.end
local`, `.prologue`/`.epilogue`.

`Printer::write_method(&mut self, class: ClassDefIdx, method: MethodIdx,
out: &mut dyn fmt::Write) -> Result<()>` prints one method alone: the
`.method` ... `.end method` block that the class's text holds for the first
definition of `method` in the class data, byte for byte, commented out when
baksmali comments it out as a duplicate. The decompiler's bytecode tier uses
it (`docs/DECOMPILE.md` §11); the caller passes `MethodDef::idx`. Its oracle
is every method block of the baksmali references of the fixtures.

`Options::offsets: bool` (default `false`, configurable via
`Options::with_offsets(bool)`) enables opt-in DEX code-unit offset comments
(`dexrs disasm --offsets`): every instruction and payload header line gets a
trailing `# @0x<hex>` comment, or `# @0x<hex>; <existing>` when the line
already ends in a float or double literal hint comment, matching decoded
instructions and payloads 1:1 while preserving valid smali syntax. When
`false`, output is byte-identical to baksmali.

### 4.5 `dexrs-model`

One program across many DEX files. Interns every class, string, proto, field
and method into global IDs; builds the class hierarchy; resolves references to
`Defined | DefinedInSuper | External { Framework | Library | Unknown } |
Unresolved` (`docs/MODEL.md` §5);
builds the reverse-reference index by one parallel sweep over all code; offers
subclass, implementer, override and call-target queries. This is the index the
LSP/MCP layer serves and the decompiler consults for virtual dispatch.

### 4.6 `dexrs-ir` and `dexrs-lift`

One SSA IR for the whole pipeline. Per method:

- `Block`s in an arena, with ordered `Inst`s, a terminator, successor edges
  tagged by `EdgeKind` (`Fallthrough | Jump | IfTrue | IfFalse | Switch(key) |
  SwitchDefault | Catch(type or any)`), and predecessor lists.
- `Value`s in an arena, each defined once by an instruction, a phi, a
  parameter or a handler's `Exception`, carrying their `Def` and a
  `TypeHint`; every `Inst` records its code unit (`at`).
- Instructions are an enum of operations over `ValueId`s, not over registers.
  Register names disappear at lift time. Wide pairs are one value.
- Exception edges are explicit: every throwing instruction splits its block or
  the block is split at try-range boundaries, so handler blocks have precise
  predecessors and the caught-exception value is defined by the handler
  block's `Exception` instruction.
- SSA is built directly from bytecode with Braun et al.'s on-the-fly algorithm
  (no dominance frontiers needed), then pruned. Dominators via
  Cooper-Harvey-Kennedy. `ir::verify()` checks every invariant and runs in
  tests on every method of every fixture and, when available, every method of
  the real APKs.

The IR does not change shape between passes. Later passes add attributes
(types, names, structure) in side tables keyed by `ValueId`/`BlockId`.

### 4.7 `dexrs-types`

A lattice over JVM types extended with Kotlin nullability and generic
arguments. Every value, and every use of a constant, gets a type variable;
instructions emit `Exact`, `OneOf`, `WidensTo`, `SubtypeOf`, `Join` and, for
debug-info locals, `Declared` constraints, solved by a worklist with repair
before conflict. Prototypes and field types are fixed points; a signature is
ignored when its erasure disagrees with the descriptor, and a debug-info
type loses to an `Exact`. An unsolved variable stays `Hole { candidates }`.
The contract is `docs/TYPES.md`.

### 4.8 `dexrs-structure` and `dexrs-ast`

Pattern-independent structuring on the dominator tree: try regions first, then
loops from back edges with exit refinement, then acyclic regions by condition
based refinement, with tail duplication where R8 merged shared tails. Phis at
join points become conditional expressions (`?:`); the structurer makes no
Kotlin forms (`OutputTarget` is carried for the cache key and stored by the
structurer, which structures both targets alike, leaving Kotlin expression
forms to `dexrs-kotlin` passes). Expression formation inlines single-use values
in Java's evaluation order. The AST is language-neutral and typed; the printers
own precedence, imports, local naming, escaping and formatting, and the field
qualification javac needs belongs to legalise (`docs/DECOMPILE.md` §8). Every
expression keeps its provenance so navigation and source maps are free.
`dexrs-ast` also provides an opt-in identifier navigation span collector
(`PrintOptions::nav`, default `false`): when enabled, the Java and Kotlin
printers record canonical sorted UTF-16 `[start, end)` `NavSpans` across all
14 `NavKind`s on `JavaOutput::nav` and `KotlinOutput::{nav, import_targets,
file_nav()}` (`docs/DECOMPILE.md` §7); when disabled, no navigation state is
allocated. The contract is `docs/STRUCTURE.md`.

`dexrs-idioms` exposes `IdiomTarget::Kotlin`, `Pass::targets` (defaulting to
`&[IdiomTarget::Java]`), `run_legalise_with` (so finish runs target-specific
legalise passes), and `KotlinPlan` on `Plan` (`Plan::kotlin`, holding
`Arc<dexrs_kotlin::KotlinPlanned>` under `--target kotlin`).

### 4.9 `dexrs-kotlin`

A hand-written protobuf wire decoder over the Kotlin metadata schema (class,
function, property, type, type parameter, value parameter, versions, JVM
extensions); the Kotlin plan (the metadata index, library metadata read from
class-path jars through `dexrs-classfile`, the runtime map, unit languages and
file groups); the Kotlin IR step, which inverts coroutine state machines into
`kir_of` (an IR step, because it deletes CFG edges); then recovery passes:
intrinsics removal, property folding (local delegated properties included),
string templates, lambda and SAM recovery (with the inlining of R8's static
nested-lambda helpers), `when`, safe calls and elvis, smart casts, elision of
generated members, Compose boilerplate, the coroutine rows (suspend functions and
lambdas, the `suspendCoroutine`, `suspendCancellableCoroutine` and
`suspendCoroutineUninterceptedOrReturn` builders, whose kotlinx roles also
resolve by shape when R8 renamed them), R8 inversions (merged
continuations, outlines, enum unboxing, inlined accessors); and Kotlin legalise
with its checker. The contract is
`docs/KOTLIN.md`.

### 4.10 `dexrs-verify` and `dexrs-decompile`

The verifier re-lowers a whole unit (field initialisers back into
constructors and `<clinit>`, lambda and anonymous bodies back into their
methods) and checks, for each original `MethodId`, that the re-lowered IR is
isomorphic (modulo names) to `ir_of` (the lifted IR unless an IR stage cleaned
it, `docs/DEOBF.md` §1.2) after the same canonicalisation, grouping AST nodes
by the method their provenance names. For a method of a Java unit `ir_of` is
the IR the method was structured from; a method of a Kotlin unit is
structured from `kir_of`, and the verifier checks the coroutine inversion
against `ir_of` as `docs/VERIFY.md` §6.1 says. It is off by default for Java
output, on (`enforce`) for Kotlin output; the contract is `docs/VERIFY.md`.
`dexrs-verify` implements `VerifyMode` (`Off`, `Report`, `Enforce`),
`verify_unit` (Java and Kotlin re-lowering, canonicalisation, simulation, and
coroutine/Compose checks), and `VerifyReport`, called from `dexrs-decompile`'s
finish step. The driver computes
the program plan once, runs the pipeline per unit (a top-level class and
everything printed inside it) in parallel, and per method inside a unit,
applies fallback tiers per method (expression, statement, IR listing,
bytecode listing). Persistent content-addressed caching (keyed by the hashes of
every input artifact and of the class set, the unit, the output target, the
options including enabled plugins and their options, the JVM helper's identity
or absence, and cache layout/format versions) is implemented in `dexrs-server`
(`docs/DAEMON.md`).
`docs/DECOMPILE.md` is the contract for the pipeline, framework knowledge
(`dexrs-classfile` and the class set of `android.jar`), the idiom passes of
`dexrs-idioms`, class assembly, and the recompilation and execution oracles.

### 4.11 Plugins

Compile-time plugin crates attach through the hooks of `docs/PLUGINS.md`: an
IR stage between lift and infer, idiom passes, name providers and
replacement pipelines. The first two are the deobfuscation stage
(`docs/DEOBF.md`) and smart naming. A plugin compiled in but not enabled
changes no output.

## 5. Phase plan

See `docs/ROADMAP.md`. Each phase ends with its acceptance tests green and a
commit. No phase starts before the previous one is green.
