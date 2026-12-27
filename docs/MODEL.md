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
interned, because their identity is per file: `CallSiteId { dex: DexId,
index: CallSiteIdx }` and `MethodHandleId { dex: DexId, index:
MethodHandleIdx }` (in `dexrs_model::ids`, re-exported by `dexrs-ir`) pair an
entry with its table index.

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
    pub fn set_framework(&mut self, set: &'a ClassSet) -> Result<()>;  // before finish (§9)
    pub fn finish(&mut self) -> Result<()>;            // framework join, hierarchy, duplicate detection, lookup tables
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

`finish` drops the classes D8 wrote as stand-ins for platform classes of a newer API level: a
synthetic subclass of `Object` whose one member is a `<clinit>` that throws a new
`NoClassDefFoundError`, when the framework set has the class. On Android the boot class path wins as
well. The set's class then answers everywhere, and class ids stay dense.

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
classes) or a framework class set (§9) defines them. Nothing is ever guessed
from a package name; the `package_hint` observation is exposed separately for
display.

With a class set joined, every walker (`superclass`, `superclass_chain`,
`is_subtype`, `lub`, `resolve_*`, `overrides_of`, `overridden_by`,
`possible_targets`) runs over one internal node index: the defined classes,
numbered as their `ClassId`s, then the framework classes in the set's
descriptor order. `subclasses` and `implementers` keep returning defined
`ClassId`s only; the walks down the hierarchy also follow the framework
classes' own edges, so an application class below `android.widget.TextView`
is found from `android.view.View`. A cycle among framework classes is cut like
any other but reported as an `Anomaly` only for defined classes. Without a set
the node space equals the `ClassId`s and every result is what it was before
the set existed.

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
pub fn resolve_method_def(&self, m: MethodId, kind: InvokeKind) -> Option<(ClassId, usize)>; // found in a DEX entry of any role
pub fn resolve_method_decl(&self, m: MethodId, kind: InvokeKind) -> Option<(TypeId, MethodDecl)>; // also in a framework class
pub fn resolve_field_decl(&self, f: FieldId) -> Option<(TypeId, FieldDecl)>;
pub fn overrides_of(&self, m: MethodId) -> Vec<MethodId>;                     // methods in subtypes overriding m
pub fn overridden_by(&self, m: MethodId) -> Vec<Overridden>;                  // the methods m overrides, up the chain
pub fn possible_targets(&self, m: MethodId, kind: InvokeKind) -> Vec<MethodId>; // hierarchy-based dispatch set

pub enum Overridden { Method(MethodId), Framework { ty: TypeId, name: Box<str>, descriptor: Box<str> } }
```

A member found in a framework class of the set resolves to `External { kind:
Framework }`; `resolve_method_decl` and `resolve_field_decl` give the class
that declares it and its declaration (§10). A set lists the public API, and
the platform may have more (hidden and private members), so a lookup that
finds nothing after searching a framework class is `External { kind: Unknown
}`, never `Unresolved`; the invoke-kind checks still make a mismatch
`Unresolved`. `overridden_by` reports a framework method the program
references as `Overridden::Method` and one it never names, which has no
`MethodId`, as `Overridden::Framework`. `overrides_of` and `possible_targets`
list framework methods only when they have an id; `possible_targets` includes
the reference itself for a selection that reaches a framework method without
one, and `m` itself for a non-final framework receiver; it is empty for an
abstract method of the program with no implementation. `overrides_of` is the
inverse of `overridden_by` on declared methods: walking down from a class it
does not descend into interfaces.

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

The targets of method handles are filed apart from the instruction
operands: a `const-method-handle` instruction, and an `invoke-custom`
instruction for each distinct method or field that its call site's bootstrap
handle or a method handle among its extra arguments names (a lambda body that
`LambdaMetafactory` links, a method reference), are also filed under that
method or field, in two more key ranges of the same CSR. `xrefs_to_method`
and `xrefs_to_field` do not include them, so their counts stay those of
`tools/refmodel`; `handle_refs_to_method` and `handle_refs_to_field` give
them, and `XrefStats::handle_target_sites` counts them apart from `sites`.

```rust
pub fn xrefs_to_method(&self, m: MethodId) -> &[Site];
pub fn handle_refs_to_method(&self, m: MethodId) -> &[Site];
pub fn handle_refs_to_field(&self, f: FieldId) -> &[Site];
pub fn xrefs_to_field(&self, f: FieldId) -> &[Site];      // plus read/write filter
pub fn xrefs_to_type(&self, t: TypeId) -> &[Site];
pub fn xrefs_to_string(&self, s: StringId) -> &[Site];
pub fn strings_matching(&self, needle: &str) -> impl Iterator<Item = StringId>;   // substring, over the interner
pub fn callees(&self, m: MethodId) -> Callees<'_>;   // (CodeUnit, MethodId, InvokeKind), decoded on demand
```

Each `call_site_item` is decoded once per offset, with at most one value per
entry byte (`Anomaly::CallSiteTargetsTruncated` beyond that); handle-target
sites are counted per instruction, not per handle target.

## 7. Budgets

On the 151 MB application (10 DEX, 113k classes, 582k method ids, 7 M
instructions): `add_dex` for all entries plus `finish()` under 1.0 s and
`build_xrefs()` under 0.5 s on 16 threads; resident memory for the model plus
index under 400 MB. Measured by the `apk` integration tests and reported.
Reading the class set of `android.jar` (`ClassSet::from_bytes`) and joining
it at `finish` takes under 50 ms (`docs/DECOMPILE.md` §3), measured by
`apk_android_jar_class_set_loads_and_joins_within_budget`. The join for a
whole application is measured and printed by
`apk_applications_resolve_through_the_android_jar_set`; only the empty-program
case is asserted, because a loaded machine pushes the application join close
to the budget.

## 8. Oracle

`tools/refmodel` (Go, over the `dex-mcp` engine,
whose index was validated against jadx in this project's history) prints, for
an artifact, the class list with superclass and interfaces, the subclass and
implementer sets, and for every method, field, string and type the count of
referencing sites. The model's tests compare against it on the fixtures (with
committed reference files) and on the real applications when `go` is present.
The listing is the same with a framework class set joined: framework classes
are not definitions and hold no code.

## 9. Framework classes and class sets

A class set (`dexrs_model::classset`) is a compact binary file of JVM class
declarations, `docs/DECOMPILE.md` §3: per class its descriptor, access, its
own `InnerClasses` entry (outer class, simple name, inner access flags),
member classes, superclass, interfaces and generic signature; per field its
name, descriptor, access, signature and constant value; per method its name,
descriptor, access, signature, declared exceptions, `MethodParameters` and
annotation default. `ClassSet::from_bytes` owns the bytes and checks all of
them once (every offset, count and index, sorted strings, classes and
methods, UTF-8, well-formed descriptors, values within a depth of 32), so its
views (`SetClass`, `SetField`, `SetMethod`) never fail; `ClassSetBuilder`
writes one from `ClassRecord`s, the first record of a descriptor winning. The
format (version 1) is documented in the module: little-endian, a sorted
string table, fixed-size class, field and method records whose member ranges
tile the tables, methods sorted by name and descriptor for binary search,
fields in declaration order, a pool of class-descriptor indices and a tagged
value area.

`Program::set_framework(&mut self, set: &'a ClassSet)` before `finish()`
joins a set; after `finish` it fails with `Error::FrameworkAfterFinish`, and a
second call before replaces the set. At `finish` every set class whose
descriptor no DEX entry defines, whatever the entry's role, gets a `TypeId`
and a node (§4); its superclass and interfaces and the types and strings its
declarations name (member and outer classes, declared exceptions, constant
strings, the types, names and enum constants of annotation defaults) are
interned then, each distinct string once. Its members are not interned: a
member reference of the program is matched by name (through a map from the
program's string ids to the set's, built at the join) and by descriptor text,
compared without allocating. `framework()` gives the set, `is_framework(ty)`
says whether a type is a framework class, and `framework_methods(ty, name)`
gives the overload set a framework class declares under a name (each
`FrameworkMethod` with its descriptor text, its id when the program
references it, and its declaration), interning nothing.

`ClassSet::from_bytes` bounds every list total by the pool and every value's
text by the set's size, and the builder refuses the same; framework access
flags are normalised as d8 writes them.

## 10. Declarations view

One view answers alike for DEX-defined and framework classes:

```rust
pub fn class_decl(&self, ty: TypeId) -> Option<ClassDecl>;
pub fn method_decl(&self, m: MethodId) -> Option<MethodDecl>;
pub fn field_decl(&self, f: FieldId) -> Option<FieldDecl>;

pub struct ClassDecl { access, class_access, nested, superclass, interfaces, signature: Option<Box<str>>,
                       enclosing: Enclosing, simple_name: Option<Box<str>>, member_classes }
pub enum Enclosing { None, Class(TypeId), Method(MethodId) }
pub struct MethodDecl { access, signature, throws: Box<[TypeId]>, parameters: Option<Box<[ParamDecl]>>,
                        annotation_default: Option<ProgramValue> }
pub struct FieldDecl { access, signature, constant: Option<ProgramValue> }
```

For a DEX class the answers come from its winning definition and the system
annotations (`InnerClass` gives `access` and `simple_name`, `EnclosingClass`
and `EnclosingMethod` give `enclosing`, `MemberClasses`, `Signature` joined,
`Throws`, `MethodParameters`, the class's `AnnotationDefault` for its
methods) and from its static values (`constant` is a static field's entry in
the class's static values, if it has one); a malformed annotation is left
out. For a framework class they come from the set: `access` from its
`InnerClasses` entry when it has one, `enclosing` its outer class,
`ACC_CONSTRUCTOR` added to `<init>` and `<clinit>`, and a `ConstantValue`
typed by the field's descriptor as DEX types it (a `char` constant is a
`Char`, not an `Int`). A top-level class's `simple_name` is the part of its
binary name after the last `/`. `ProgramValue` is a constant in program ids
(`Byte` ... `Double`, `Boolean`, `Null`, `String(StringId)`, `Type`, `Field`,
`Method`, `Enum(FieldId)`, `MethodType(ProtoId)`, `MethodHandle(MethodHandleId)`,
`Array(Box<[ProgramValue]>)`, `Annotation(Box<ProgramAnnotation>)`).

Declaration texts are bounded by `MAX_DECL_TEXT`; `field_decls(class)` and
`method_decls(class)` give a class's declarations at once.

## 11. Call sites and method handles

```rust
pub fn call_site(&self, id: CallSiteId) -> Result<CallSiteSym>;   // { bootstrap: MethodHandleId, name: StringId, proto: ProtoId, args: Box<[ProgramValue]> }
pub fn method_handle(&self, id: MethodHandleId) -> Result<MethodHandleSym>; // { kind: MethodHandleKind, target: HandleTarget }
pub enum HandleTarget { Method(MethodId), Field(FieldId) }
```

Both are decoded on demand from their entry through its `DexMap`. They fail
with `Error::Format` when the item cannot be read and with `Error::BadItem`
for a foreign entry, an index past its table or a handle kind the format does
not define.
