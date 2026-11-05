# The program model

`dexrs-model` turns one or more DEX files into one program: global interned
symbols, class definitions, the class hierarchy, reference resolution and the
reverse-reference index. Every layer above the file format talks about
methods, fields, types and strings through the ids defined here, never
through per-DEX table indices. Read `docs/ARCHITECTURE.md` §4.5 first.

## 1. Ids

Global ids are `u32` newtypes: `StringId`, `TypeId`, `ProtoId`, `FieldId`,
`MethodId`, `ClassId` (defined classes only), plus `DexId(u16)` naming one DEX
entry of the program. Two references to the same method from different DEX
files have the same `MethodId`. Call sites and method handles are not
interned; they are addressed as `(DexId, CallSiteIdx)` and
`(DexId, MethodHandleIdx)` because their identity is per file.

## 2. Symbols

```rust
pub struct Symbols { /* interners */ }
impl Symbols {
    pub fn string(&self, id: StringId) -> &str;        // decoded (lossy for broken MUTF-8, flagged)
    pub fn type_desc(&self, id: TypeId) -> &str;       // "Lcom/x/Y;", "[I", "V"
    pub fn proto(&self, id: ProtoId) -> &ProtoSym;     // { shorty: StringId, ret: TypeId, params: Box<[TypeId]> }
    pub fn field(&self, id: FieldId) -> &FieldSym;     // { class: TypeId, ty: TypeId, name: StringId }
    pub fn method(&self, id: MethodId) -> &MethodSym;  // { class: TypeId, proto: ProtoId, name: StringId }
    pub fn lookup_type(&self, desc: &str) -> Option<TypeId>;
    pub fn lookup_method(&self, class: TypeId, name: &str, proto: ProtoId) -> Option<MethodId>;
    pub fn lookup_field(&self, class: TypeId, name: &str, ty: TypeId) -> Option<FieldId>;
    // descriptor helpers: is_primitive, is_array, element_type, java_name, ...
}
```

Each DEX entry gets a `DexMap` with `Vec<StringId>`, `Vec<TypeId>`,
`Vec<ProtoId>`, `Vec<FieldId>`, `Vec<MethodId>` indexed by the local table
index, built once at load. Translating a local index to a global id is an
array lookup; the lifter never hashes.

## 3. Program

```rust
pub struct Program<'a> { /* borrows every Dex<'a> */ }
impl<'a> Program<'a> {
    pub fn new() -> Self;
    pub fn add_dex(&mut self, name: &str, dex: Dex<'a>, role: Role) -> Result<DexId>;  // Role: Primary | Library | Framework
    pub fn finish(&mut self) -> Result<()>;            // hierarchy, duplicate detection, lookup tables
    pub fn build_xrefs(&mut self);                     // parallel sweep over all code; idempotent
    pub fn symbols(&self) -> &Symbols;
    pub fn dex(&self, id: DexId) -> &Dex<'a>;
    pub fn dexes(&self) -> impl Iterator<Item = (DexId, &Dex<'a>)>;
    pub fn classes(&self) -> impl Iterator<Item = &ClassDef>;
    pub fn class(&self, ty: TypeId) -> Option<&ClassDef>;
    pub fn class_by_id(&self, id: ClassId) -> &ClassDef;
}

pub struct ClassDef {
    pub id: ClassId, pub ty: TypeId, pub dex: DexId, pub def_idx: ClassDefIdx,
    pub access: AccessFlags, pub superclass: Option<TypeId>,
    pub interfaces: Arc<[TypeId]>,   // file order; classes of one entry sharing an interfaces_off share the list
    pub source_file: Option<StringId>,
    pub fields: Box<[FieldDef]>,     // { id: FieldId, access, is_static, index_in_class_data }
    pub methods: Box<[MethodDef]>,   // { id: MethodId, idx: MethodIdx, access, is_direct, index_in_class_data, code: Option<Offset> }
    pub duplicates: Box<[DexId]>,    // other entries defining the same class; the first entry in classesN order wins
}
```

A method's code is read through `program.dex(def.dex).code(off)` on demand.
The model stores no decoded code. `MethodDef` carries the method's identity in
the entry that holds the definition: `idx` is its index in that entry's
`method_ids`, and `index_in_class_data` its position in the class data's
method lists (direct methods first), which is also its position in
`ClassDef::methods` because every listing is kept, a repeated one included.
`MethodDef::encoded()` gives the `dexrs_format::EncodedMethod` the definition
was read from, for the format layer's per-method readers (debug info, local
variables), so nothing walks the class data again. `FieldDef` has the same
`index_in_class_data`, which static values and hidden-API flags follow.

`Program::new()` interns `java.lang.Object` (`object_type()`, the root of every
hierarchy and the fallback of `join`) and `java.lang.Throwable`
(`throwable_type()`, the exception type of a catch-all handler) before any
entry is added.

## 4. Hierarchy

Built in `finish()`: for every defined class, its superclass and interfaces;
reverse edges `subclasses(TypeId) -> &[ClassId]` and `implementers(TypeId) ->
&[ClassId]`; `superclass(ty) -> Option<TypeId>`; `superclass_chain(ty)`;
`is_subtype(sub, sup)`; `lub(a, b) -> Lub { ty, widened }` (least upper
bound for type inference; `join(a, b)` is its `ty`). Types that are
not defined in any loaded artifact are external: their hierarchy is unknown,
`is_subtype` answers `Unknown`, and `join` falls back to `java.lang.Object`
unless a framework or library artifact (loaded with `Role::Framework` or
`Role::Library`, for example `framework.jar` converted to DEX or an AAR's
classes) defines them. Nothing is ever guessed from a package name; the
`package_hint` observation is exposed separately for display.

## 5. Resolution

```rust
pub enum Resolution {
    Defined { class: ClassId, def: usize },                // index into ClassDef::methods/fields
    DefinedInSuper { declared: TypeId, found: ClassId, def: usize },
    External { kind: ExternalKind },                        // Framework | Library | Unknown
    Unresolved,                                             // declaring class is defined but has no such member
}
pub fn resolve_method(&self, m: MethodId, kind: InvokeKind) -> Resolution;   // JVM lookup: class, superclasses, then interfaces (default methods)
pub fn resolve_field(&self, f: FieldId) -> Resolution;
pub fn overrides_of(&self, m: MethodId) -> Vec<MethodId>;                     // methods in subclasses overriding m
pub fn overridden_by(&self, m: MethodId) -> Vec<MethodId>;                    // the methods m overrides, up the chain
pub fn possible_targets(&self, m: MethodId, kind: InvokeKind) -> Vec<MethodId>; // hierarchy-based dispatch set
```

## 6. Reverse-reference index

One parallel sweep (rayon over classes) decodes every instruction with
`dexrs-insn` and records `Site { method: MethodId, at: CodeUnit, op: Opcode, dex: DexId }`
under its target: strings (`const-string`), types (`const-class`,
`new-instance`, `check-cast`, `instance-of`, `new-array`,
`filled-new-array`), fields with read/write distinction, methods with the
invoke kind, protos (`invoke-polymorphic`), call sites. Class-level
relations (extends, implements) come from the hierarchy. Storage is a CSR
layout: one `Vec<Site>` sorted by key with an offset table per key, so a query
is two array lookups and no hashing. Memory budget: under 100 MB for a
7 M-instruction application.

```rust
pub fn xrefs_to_method(&self, m: MethodId) -> &[Site];
pub fn xrefs_to_field(&self, f: FieldId) -> &[Site];      // plus read/write filter
pub fn xrefs_to_type(&self, t: TypeId) -> &[Site];
pub fn xrefs_to_string(&self, s: StringId) -> &[Site];
pub fn strings_matching(&self, needle: &str) -> impl Iterator<Item = StringId>;   // substring, over the interner
pub fn callees(&self, m: MethodId) -> impl Iterator<Item = (CodeUnit, MethodId, InvokeKind)>;
```

## 7. Budgets

On the 151 MB application (10 DEX, 113k classes, 582k method ids, 7 M
instructions): `add_dex` for all entries plus `finish()` under 1.0 s and
`build_xrefs()` under 0.5 s on 16 threads; resident memory for the model plus
index under 400 MB. Measured by the `apk` integration tests and reported.

## 8. Oracle

`tools/refmodel` (Go, over the `dex-mcp` engine at `/opt/github/dex-mcp`,
whose index was validated against jadx in this project's history) prints, for
an artifact, the class list with superclass and interfaces, the subclass and
implementer sets, and for every method, field, string and type the count of
referencing sites. The model's tests compare against it on the fixtures (with
committed reference files) and on the real applications when `go` is present.
