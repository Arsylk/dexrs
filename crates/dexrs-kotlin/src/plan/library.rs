//! Library metadata (`docs/KOTLIN.md` §2.1): the `kotlin.Metadata` of the class-path jars
//! named with `--kotlin-lib`, read through `dexrs-classfile` and `dexrs-container` for the
//! classes the program references and does not define (plus their superclasses and multi-file
//! facade parts within the jars), and the members those jars declare.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;

use dexrs_classfile::{CfAnnotation, CfElementValue, ClassFile, CpUtf8, CpValue, JvmAccess};
use dexrs_container::{Artifact, ZipEntry, ZipLimits};
use dexrs_ir::Fuel;
use dexrs_model::{FieldId, MethodId, Program, Symbols, TypeId};

use crate::error::Error;
use crate::km::{KmFunction, KmPackage, KmProperty};
use crate::metadata::{KotlinClassMetadata, KotlinHeader, KotlinMetadata};
use crate::plan::index::{MemberDeclKind, functions, properties};

/// The most bytes one class file of a library jar may take; larger entries are skipped
/// (counted as load errors).
pub const MAX_CLASS_FILE: u64 = 16 << 20;

/// The most uncompressed bytes all library class files across `--kotlin-lib` jars may produce
/// in one plan run.
const MAX_TOTAL_LIBRARY_BYTES: u64 = 256 << 20;

/// Maximum superclass chain depth followed inside library jars.
const MAX_SUPER_DEPTH: usize = 64;

/// A metadata declaration of a library class that names a member the program references.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LibraryDecl {
    /// The library class whose metadata declares it.
    pub class: TypeId,
    /// Which declaration.
    pub kind: MemberDeclKind,
}

/// One referenced library class.
#[derive(Clone, Debug, Default)]
struct LibClass {
    /// Its decoded metadata, or the decode error; `None` without a `kotlin.Metadata`.
    metadata: Option<Result<KotlinClassMetadata, Error>>,
    /// Merged package declarations from `k = 5` part classes when `metadata` is a
    /// `MultiFileClassFacade` (`k = 4`).
    facade_package: Option<KmPackage>,
    /// The methods the class file (or its library superclasses) declares:
    /// `name -> descriptor -> is_static`.
    methods: BTreeMap<Box<str>, BTreeMap<Box<str>, bool>>,
    /// The fields the class file (or its library superclasses) declares: `name -> descriptors`.
    fields: BTreeMap<Box<str>, BTreeSet<Box<str>>>,
    /// The internal names of every superclass and superinterface the jars declare for the
    /// class, transitively (class-file facts; `java/lang/Object` excluded).
    supertypes: BTreeSet<Box<str>>,
}

/// The library part of the metadata index, with the jars that gave it.
#[derive(Clone, Debug, Default)]
pub struct LibraryMetadata {
    jars: Vec<(PathBuf, [u8; 32])>,
    load_errors: Vec<(PathBuf, Box<str>)>,
    classes: BTreeMap<TypeId, LibClass>,
    methods: BTreeMap<MethodId, LibraryDecl>,
    fields: BTreeMap<FieldId, LibraryDecl>,
    decode_errors: u64,
}

impl LibraryMetadata {
    /// The jars that were read, in `--kotlin-lib` order, each with the SHA-256 of its bytes.
    /// A jar that could not be read is in [`load_errors`](Self::load_errors) instead.
    #[must_use]
    pub fn jars(&self) -> &[(PathBuf, [u8; 32])] {
        &self.jars
    }

    /// The jars or entries that could not be read, with why.
    #[must_use]
    pub fn load_errors(&self) -> &[(PathBuf, Box<str>)] {
        &self.load_errors
    }

    /// How many library annotations failed to decode.
    #[must_use]
    pub const fn decode_errors(&self) -> u64 {
        self.decode_errors
    }

    /// How many referenced classes a jar declares.
    #[must_use]
    pub fn class_count(&self) -> usize {
        self.classes.len()
    }

    /// Whether a jar declares class `ty` (the first jar that has it, in class-path order).
    #[must_use]
    pub fn declares_class(&self, ty: TypeId) -> bool {
        self.classes.contains_key(&ty)
    }

    /// Whether the jar declaring class `ty` (or a library superclass of `ty`) declares a method
    /// `name` with `descriptor`.
    #[must_use]
    pub fn declares_method(&self, ty: TypeId, name: &str, descriptor: &str) -> bool {
        self.classes
            .get(&ty)
            .and_then(|c| c.methods.get(name))
            .is_some_and(|ds| ds.contains_key(descriptor))
    }

    /// Whether the jar declaring class `ty` (or a library superclass of `ty`) declares a field
    /// `name` with `descriptor`.
    #[must_use]
    pub fn declares_field(&self, ty: TypeId, name: &str, descriptor: &str) -> bool {
        self.classes
            .get(&ty)
            .and_then(|c| c.fields.get(name))
            .is_some_and(|ds| ds.contains(descriptor))
    }

    /// Whether the class files of the jars make library class `ty` a subtype of the class or
    /// interface with descriptor `dst` (`Lpkg/Name;`) through its superclasses and
    /// superinterfaces, transitively. Only supertypes the jars declare are followed (a
    /// supertype outside every jar ends the walk), so `false` means "not known".
    #[must_use]
    pub fn class_file_subtype(&self, ty: TypeId, dst: &str) -> bool {
        let Some(stem) = dst.strip_prefix('L').and_then(|d| d.strip_suffix(';')) else {
            return false;
        };
        self.classes
            .get(&ty)
            .is_some_and(|c| c.supertypes.contains(stem))
    }

    /// The decoded metadata of library class `ty`, `None` when it has none or it failed.
    #[must_use]
    pub fn metadata(&self, ty: TypeId) -> Option<&KotlinClassMetadata> {
        self.classes.get(&ty)?.metadata.as_ref()?.as_ref().ok()
    }

    /// The metadata declaration naming the referenced method `m`.
    #[must_use]
    pub fn method(&self, m: MethodId) -> Option<LibraryDecl> {
        self.methods.get(&m).copied()
    }

    /// The metadata declaration naming the referenced field `f`.
    #[must_use]
    pub fn field(&self, f: FieldId) -> Option<LibraryDecl> {
        self.fields.get(&f).copied()
    }

    /// The function a declaration names, when it is a function.
    #[must_use]
    pub fn function(&self, decl: LibraryDecl) -> Option<&KmFunction> {
        let MemberDeclKind::Function(i) = decl.kind else {
            return None;
        };
        self.class_functions(decl.class)?.get(i as usize)
    }

    /// The property a declaration belongs to, when it is a property accessor or field.
    pub(crate) fn property(&self, decl: LibraryDecl) -> Option<&KmProperty> {
        let i = match decl.kind {
            MemberDeclKind::Getter(i)
            | MemberDeclKind::Setter(i)
            | MemberDeclKind::Field(i)
            | MemberDeclKind::Annotations(i)
            | MemberDeclKind::Delegate(i) => i,
            MemberDeclKind::Function(_) | MemberDeclKind::Constructor(_) => return None,
        };
        self.class_properties(decl.class)?.get(i as usize)
    }

    /// Whether the library method `m` has `ACC_STATIC` in its classfile (including inherited
    /// methods on `-Xmultifile-parts-inherit` facades).
    pub(crate) fn method_is_static(&self, symbols: &Symbols, m: MethodId) -> Option<bool> {
        let sym = symbols.get_method(m)?;
        let name = symbols.get_string(sym.name)?;
        let desc = symbols.proto_descriptor(sym.proto);
        self.classes
            .get(&sym.class)?
            .methods
            .get(name)?
            .get(desc.as_str())
            .copied()
    }

    fn class_functions(&self, ty: TypeId) -> Option<&[KmFunction]> {
        let lc = self.classes.get(&ty)?;
        if let Some(pkg) = &lc.facade_package {
            return Some(&pkg.functions);
        }
        let meta = lc.metadata.as_ref()?.as_ref().ok()?;
        Some(functions(&meta.metadata))
    }

    fn class_properties(&self, ty: TypeId) -> Option<&[KmProperty]> {
        let lc = self.classes.get(&ty)?;
        if let Some(pkg) = &lc.facade_package {
            return Some(&pkg.properties);
        }
        let meta = lc.metadata.as_ref()?.as_ref().ok()?;
        Some(properties(&meta.metadata))
    }
}

/// The internal names of every superclass and superinterface of `pc` reachable through the
/// parsed class files (bounded: at most `MAX_SUPER_DEPTH * 16` classes are visited).
fn supertype_closure(
    parsed: &BTreeMap<Box<str>, ParsedClass>,
    pc: &ParsedClass,
) -> BTreeSet<Box<str>> {
    let mut out: BTreeSet<Box<str>> = BTreeSet::new();
    let mut stack: Vec<&str> = pc.super_name.iter().map(AsRef::as_ref).collect();
    stack.extend(pc.interfaces.iter().map(AsRef::as_ref));
    let mut steps = 0usize;
    while let Some(cur) = stack.pop() {
        steps += 1;
        if steps > MAX_SUPER_DEPTH * 16 {
            break;
        }
        if !out.insert(cur.into()) {
            continue;
        }
        if let Some(sp) = parsed.get(cur) {
            stack.extend(sp.super_name.iter().map(AsRef::as_ref));
            stack.extend(sp.interfaces.iter().map(AsRef::as_ref));
        }
    }
    out
}

/// Raw parsed information for one class file loaded from a library jar (either directly
/// referenced by the program or reached as a superclass / multi-file facade part).
#[derive(Default)]
struct ParsedClass {
    ty: Option<TypeId>,
    super_name: Option<Box<str>>,
    interfaces: Vec<Box<str>>,
    metadata: Option<Result<KotlinClassMetadata, Error>>,
    methods: BTreeMap<Box<str>, BTreeMap<Box<str>, bool>>,
    fields: BTreeMap<Box<str>, BTreeSet<Box<str>>>,
}

/// Reads the jars through `dexrs-container`, keeping the classes `program` references and does
/// not define, together with their library superclasses and multi-file facade parts. Returns
/// `(library, fuel_exhausted)`.
pub(crate) fn load(
    program: &Program<'_>,
    jars: &[PathBuf],
    fuel: &mut Fuel,
) -> (LibraryMetadata, bool) {
    let mut lib = LibraryMetadata::default();
    if jars.is_empty() {
        return (lib, false);
    }
    let limits = ZipLimits::DEFAULT
        .with_max_entry_size(MAX_CLASS_FILE)
        .with_max_total_size(MAX_TOTAL_LIBRARY_BYTES);

    let mut opened: Vec<(PathBuf, Artifact, u64)> = Vec::new();
    for path in jars {
        let artifact = match Artifact::open_with(path, limits) {
            Ok(a) => a,
            Err(e) => {
                lib.load_errors.push((path.clone(), e.to_string().into()));
                continue;
            }
        };
        if artifact.zip().is_none() {
            lib.load_errors
                .push((path.clone(), "not a zip archive".into()));
            continue;
        }
        lib.jars.push((path.clone(), *artifact.sha256()));
        opened.push((path.clone(), artifact, 0));
    }

    let mut exhausted = fuel.is_exhausted();
    if !exhausted && !opened.is_empty() {
        exhausted = load_from_opened(program, &mut opened, limits, &mut lib, fuel);
    }
    index_members(program, &mut lib);
    (lib, exhausted)
}

fn load_from_opened(
    program: &Program<'_>,
    opened: &mut [(PathBuf, Artifact, u64)],
    limits: ZipLimits,
    lib: &mut LibraryMetadata,
    fuel: &mut Fuel,
) -> bool {
    let symbols = program.symbols();
    // Pass 1: index all `.class` entries across jars in classpath order (first jar wins).
    let mut entries: BTreeMap<Box<str>, (usize, ZipEntry<'_>)> = BTreeMap::new();
    for (jar_idx, (path, artifact, _)) in opened.iter().enumerate() {
        let Some(zip) = artifact.zip() else {
            continue;
        };
        for entry in zip.entries() {
            if fuel.consume(1).is_err() {
                return true;
            }
            let Ok(entry) = entry else {
                lib.load_errors
                    .push((path.clone(), "unreadable entry".into()));
                continue;
            };
            let name = entry.name();
            let Some(stem) = name.strip_suffix(".class") else {
                continue;
            };
            if stem.ends_with("module-info") || stem.starts_with("META-INF/") {
                continue;
            }
            entries.entry(stem.into()).or_insert((jar_idx, entry));
        }
    }

    // Seed worklist with every referenced, non-program-defined class present in the jars.
    let mut queue: VecDeque<Box<str>> = VecDeque::new();
    let mut queued: BTreeSet<Box<str>> = BTreeSet::new();
    for stem in entries.keys() {
        let desc = format!("L{stem};");
        if let Some(ty) = symbols.lookup_type(&desc) {
            if !program.is_defined(ty) && queued.insert(stem.clone()) {
                queue.push_back(stem.clone());
            }
        }
    }

    // Pass 2: inflate and parse needed classes, following superclasses and k=4 facade parts.
    let mut total_budget = MAX_TOTAL_LIBRARY_BYTES;
    let mut jar_inflated: Vec<u64> = vec![0; opened.len()];
    let mut parsed: BTreeMap<Box<str>, ParsedClass> = BTreeMap::new();

    while let Some(stem) = queue.pop_front() {
        let Some(&(jar_idx, entry)) = entries.get(stem.as_ref()) else {
            continue;
        };
        let Some((path, artifact, _)) = opened.get(jar_idx) else {
            continue;
        };
        let uncomp = entry.uncompressed_size();
        // Charge fuel before inflating so even a hostile archive cannot inflate without budget.
        let inflate_cost = (uncomp / 8).max(1);
        if fuel.consume(inflate_cost).is_err() {
            return true;
        }
        // Enforce cumulative expansion ratio against the jar's compressed archive size.
        let max_jar_bytes = limits
            .ratio_floor
            .saturating_add((artifact.bytes().len() as u64).saturating_mul(limits.max_ratio));
        let cur_inflated = jar_inflated.get(jar_idx).copied().unwrap_or(0);
        if uncomp > MAX_CLASS_FILE || cur_inflated.saturating_add(uncomp) > max_jar_bytes {
            lib.load_errors.push((
                path.join(&*entry.name()),
                "suspicious total expansion ratio or entry too large".into(),
            ));
            continue;
        }
        let data = match entry.read_within(&mut total_budget) {
            Ok(d) => d,
            Err(e) => {
                lib.load_errors
                    .push((path.join(&*entry.name()), e.to_string().into()));
                continue;
            }
        };
        if let Some(slot) = jar_inflated.get_mut(jar_idx) {
            *slot = slot.saturating_add(data.len() as u64);
        }
        let class = match ClassFile::parse(&data) {
            Ok(c) => c,
            Err(e) => {
                lib.load_errors
                    .push((path.join(&*entry.name()), e.to_string().into()));
                continue;
            }
        };
        let parse_cost = (class.methods().len() as u64)
            .saturating_add(class.fields().len() as u64)
            .saturating_add(1);
        if fuel.consume(parse_cost).is_err() {
            return true;
        }

        let mut pc = ParsedClass {
            ty: symbols
                .lookup_type(&format!("L{stem};"))
                .filter(|&ty| !program.is_defined(ty)),
            super_name: class
                .super_class()
                .map(|c| lossy(c.name))
                .filter(|s| s.as_ref() != "java/lang/Object"),
            interfaces: class.interfaces().iter().map(|c| lossy(c.name)).collect(),
            ..ParsedClass::default()
        };
        for m in class.methods() {
            let is_static = m.access.contains(JvmAccess::STATIC);
            pc.methods
                .entry(lossy(m.name))
                .or_default()
                .insert(lossy(m.descriptor), is_static);
        }
        for f in class.fields() {
            pc.fields
                .entry(lossy(f.name))
                .or_default()
                .insert(lossy(f.descriptor));
        }
        pc.metadata = class
            .visible_annotations()
            .and_then(|a| {
                a.iter()
                    .find(|a| &*lossy(a.type_descriptor) == "Lkotlin/Metadata;")
            })
            .map(|a| header_of(a).and_then(|h| h.decode()));
        if matches!(pc.metadata, Some(Err(_))) {
            lib.decode_errors = lib.decode_errors.saturating_add(1);
        }

        // Enqueue superclass if present in jars (handles `-Xmultifile-parts-inherit` facades
        // like `IntrinsicsKt extends IntrinsicsKt__IntrinsicsKt` and inherited members).
        if let Some(sup) = &pc.super_name {
            if entries.contains_key(sup.as_ref()) && queued.insert(sup.clone()) {
                queue.push_back(sup.clone());
            }
        }
        // Enqueue superinterfaces too, so a supertype closure crosses library classes the
        // program never names (`CoroutineDispatcher` -> `ContinuationInterceptor` ->
        // `CoroutineContext$Element` -> `CoroutineContext`).
        for i in &pc.interfaces {
            if entries.contains_key(i.as_ref()) && queued.insert(i.clone()) {
                queue.push_back(i.clone());
            }
        }
        // Enqueue `k = 5` part classes of a `MultiFileClassFacade` (`k = 4`).
        if let Some(Ok(meta)) = &pc.metadata {
            if let KotlinMetadata::MultiFileClassFacade(parts) = &meta.metadata {
                for part in parts {
                    let norm: Box<str> = part.replace('.', "/").into();
                    if entries.contains_key(norm.as_ref()) && queued.insert(norm.clone()) {
                        queue.push_back(norm);
                    }
                }
            }
        }
        parsed.insert(stem, pc);
    }

    // Materialize `LibClass` for every referenced library class, inheriting superclass members
    // and merging `k = 5` part packages onto `k = 4` facades.
    for (stem, pc) in &parsed {
        let Some(ty) = pc.ty else {
            continue;
        };
        let mut lc = LibClass {
            metadata: pc.metadata.clone(),
            facade_package: None,
            methods: pc.methods.clone(),
            fields: pc.fields.clone(),
            supertypes: supertype_closure(&parsed, pc),
        };

        // Inherit methods and fields along the superclass chain inside the jars (cycle-guarded).
        let mut seen_super: BTreeSet<&str> = BTreeSet::new();
        seen_super.insert(stem.as_ref());
        let mut cur_super = pc.super_name.as_deref();
        for _ in 0..MAX_SUPER_DEPTH {
            let Some(sup) = cur_super else {
                break;
            };
            if !seen_super.insert(sup) {
                break;
            }
            let Some(sup_pc) = parsed.get(sup) else {
                break;
            };
            for (mname, descs) in &sup_pc.methods {
                let entry = lc.methods.entry(mname.clone()).or_default();
                for (desc, &is_static) in descs {
                    entry.entry(desc.clone()).or_insert(is_static);
                }
            }
            for (fname, descs) in &sup_pc.fields {
                let entry = lc.fields.entry(fname.clone()).or_default();
                for desc in descs {
                    entry.insert(desc.clone());
                }
            }
            cur_super = sup_pc.super_name.as_deref();
        }

        // For a `MultiFileClassFacade`, merge its loaded `k = 5` parts' declarations into
        // `facade_package` (in the facade's `d1` part order) and also inherit declared part
        // methods/fields if not already present.
        if let Some(Ok(meta)) = &pc.metadata {
            if let KotlinMetadata::MultiFileClassFacade(parts) = &meta.metadata {
                let mut merged = KmPackage {
                    functions: Vec::new(),
                    properties: Vec::new(),
                    type_aliases: Vec::new(),
                    module_name: String::new(),
                    local_delegated_properties: Vec::new(),
                };
                for part in parts {
                    let norm = part.replace('.', "/");
                    let Some(part_pc) = parsed.get(norm.as_str()) else {
                        continue;
                    };
                    if let Some(Ok(part_meta)) = &part_pc.metadata {
                        if let KotlinMetadata::MultiFileClassPart { package, .. } =
                            &part_meta.metadata
                        {
                            merged.functions.extend(package.functions.iter().cloned());
                            merged.properties.extend(package.properties.iter().cloned());
                            merged
                                .type_aliases
                                .extend(package.type_aliases.iter().cloned());
                            if merged.module_name.is_empty() && !package.module_name.is_empty() {
                                merged.module_name.clone_from(&package.module_name);
                            }
                        }
                    }
                    // Also record part method staticness if the facade inherits rather than re-declares.
                    for (mname, descs) in &part_pc.methods {
                        let entry = lc.methods.entry(mname.clone()).or_default();
                        for (desc, &is_static) in descs {
                            entry.entry(desc.clone()).or_insert(is_static);
                        }
                    }
                    for (fname, descs) in &part_pc.fields {
                        let entry = lc.fields.entry(fname.clone()).or_default();
                        for desc in descs {
                            entry.insert(desc.clone());
                        }
                    }
                }
                if !merged.functions.is_empty() || !merged.properties.is_empty() {
                    lc.facade_package = Some(merged);
                }
            }
        }

        lib.classes.insert(ty, lc);
    }

    false
}

fn lossy(s: CpUtf8<'_>) -> Box<str> {
    s.to_string_lossy().into()
}

/// The `KotlinHeader` of a class file's `kotlin.Metadata` annotation, matching `dex.rs`'s
/// `from_annotation` accounting: only the last occurrence of each element is decoded, and `d1`
/// and `d2` share a single [`crate::MAX_HEADER_SIZE`] budget counting both UTF-16 bytes and
/// per-string `Vec<u16>` overhead before allocation.
fn header_of(a: &CfAnnotation<'_>) -> Result<KotlinHeader, Error> {
    let bad = |name: &'static str, expected: &'static str| Error::BadElement {
        name,
        expected,
        at: dexrs_format::Offset(0),
    };
    let mut k = None;
    let mut mv = None;
    let mut d1 = None;
    let mut d2 = None;
    let mut xs = None;
    let mut pn = None;
    let mut xi = None;
    for e in &a.elements {
        match &*e.name.to_string_lossy() {
            "k" => k = Some(&e.value),
            "mv" => mv = Some(&e.value),
            "d1" => d1 = Some(&e.value),
            "d2" => d2 = Some(&e.value),
            "xs" => xs = Some(&e.value),
            "pn" => pn = Some(&e.value),
            "xi" => xi = Some(&e.value),
            _ => {}
        }
    }
    let mut h = KotlinHeader::default();
    if let Some(v) = k {
        h.kind = Some(int(v).ok_or_else(|| bad("k", "an int"))?);
    }
    if let Some(v) = xi {
        h.extra_int = Some(int(v).ok_or_else(|| bad("xi", "an int"))?);
    }
    if let Some(v) = mv {
        let CfElementValue::Array(vs) = v else {
            return Err(bad("mv", "an array of ints"));
        };
        if vs.len() > crate::MAX_VERSION_LENGTH {
            return Err(Error::BadVersion { len: vs.len() });
        }
        let mut out = Vec::with_capacity(vs.len());
        for item in vs {
            out.push(int(item).ok_or_else(|| bad("mv", "an array of ints"))?);
        }
        h.metadata_version = Some(out);
    }
    let mut left = crate::MAX_HEADER_SIZE;
    if let Some(v) = d1 {
        h.data1 = header_strings(v, "d1", &mut left)?;
    }
    if let Some(v) = d2 {
        h.data2 = header_strings(v, "d2", &mut left)?;
    }
    if let Some(v) = xs {
        h.extra_string = Some(header_text(v, "xs")?);
    }
    if let Some(v) = pn {
        h.package_name = Some(header_text(v, "pn")?);
    }
    Ok(h)
}

fn header_strings(
    v: &CfElementValue<'_>,
    el: &'static str,
    left: &mut usize,
) -> Result<Vec<Vec<u16>>, Error> {
    let bad = || Error::BadElement {
        name: el,
        expected: "an array of strings",
        at: dexrs_format::Offset(0),
    };
    let CfElementValue::Array(vs) = v else {
        return Err(bad());
    };
    let vec_overhead = std::mem::size_of::<Vec<u16>>();
    if vs
        .len()
        .checked_mul(vec_overhead)
        .is_none_or(|min| min > *left)
    {
        return Err(Error::HeaderTooLarge {
            limit: crate::MAX_HEADER_SIZE,
            at: dexrs_format::Offset(0),
        });
    }
    let mut out = Vec::with_capacity(vs.len());
    for (index, item) in vs.iter().enumerate() {
        let s = string(item).ok_or_else(bad)?;
        let cost = s
            .as_bytes()
            .len()
            .saturating_mul(2)
            .saturating_add(vec_overhead);
        let Some(rem) = left.checked_sub(cost) else {
            return Err(Error::HeaderTooLarge {
                limit: crate::MAX_HEADER_SIZE,
                at: dexrs_format::Offset(0),
            });
        };
        *left = rem;
        let units: Vec<u16> =
            s.utf16()
                .collect::<Result<_, _>>()
                .map_err(|_| Error::BadString {
                    element: el,
                    index,
                    at: None,
                })?;
        out.push(units);
    }
    Ok(out)
}

fn header_text(v: &CfElementValue<'_>, el: &'static str) -> Result<String, Error> {
    let s = string(v).ok_or(Error::BadElement {
        name: el,
        expected: "a string",
        at: dexrs_format::Offset(0),
    })?;
    let s = s.to_str().map_err(|_| Error::BadString {
        element: el,
        index: 0,
        at: None,
    })?;
    Ok(s.into_owned())
}

fn int(v: &CfElementValue<'_>) -> Option<i32> {
    match v {
        CfElementValue::Const {
            value: CpValue::Integer(i),
            ..
        } => Some(*i),
        _ => None,
    }
}

fn string<'a>(v: &CfElementValue<'a>) -> Option<CpUtf8<'a>> {
    match v {
        CfElementValue::Const {
            value: CpValue::String(s),
            ..
        } => Some(*s),
        _ => None,
    }
}

/// Inserts `(key, decl)` into `map`, marking `key` ambiguous (`None`) if two distinct
/// declarations claim the same member (`docs/KOTLIN.md` §2.1).
fn record_unique<K: Ord>(map: &mut BTreeMap<K, Option<LibraryDecl>>, key: K, decl: LibraryDecl) {
    match map.get_mut(&key) {
        None => {
            map.insert(key, Some(decl));
        }
        Some(slot) => {
            if *slot != Some(decl) {
                *slot = None;
            }
        }
    }
}

/// Maps the members the program references to the library declarations naming them.
fn index_members(program: &Program<'_>, lib: &mut LibraryMetadata) {
    let symbols = program.symbols();
    let mut methods: BTreeMap<MethodId, Option<LibraryDecl>> = BTreeMap::new();
    let mut fields: BTreeMap<FieldId, Option<LibraryDecl>> = BTreeMap::new();
    for (&ty, class) in &lib.classes {
        let decl = |kind| LibraryDecl { class: ty, kind };
        let method = |name: &str, desc: &str| {
            let proto = symbols.lookup_proto_desc(desc)?;
            symbols.lookup_method(ty, name, proto)
        };
        let funcs: &[KmFunction] = if let Some(pkg) = &class.facade_package {
            &pkg.functions
        } else if let Some(Ok(meta)) = &class.metadata {
            functions(&meta.metadata)
        } else {
            &[]
        };
        for (i, f) in funcs.iter().enumerate() {
            let Some(sig) = &f.signature else { continue };
            if let Some(m) = method(&sig.name, &sig.descriptor) {
                record_unique(
                    &mut methods,
                    m,
                    decl(MemberDeclKind::Function(index_u32(i))),
                );
            }
        }
        if let Some(Ok(meta)) = &class.metadata {
            if let KotlinMetadata::Class(c) = &meta.metadata {
                for (i, k) in c.constructors.iter().enumerate() {
                    let Some(sig) = &k.signature else { continue };
                    if let Some(m) = method(&sig.name, &sig.descriptor) {
                        record_unique(
                            &mut methods,
                            m,
                            decl(MemberDeclKind::Constructor(index_u32(i))),
                        );
                    }
                }
            }
        }
        let props: &[KmProperty] = if let Some(pkg) = &class.facade_package {
            &pkg.properties
        } else if let Some(Ok(meta)) = &class.metadata {
            properties(&meta.metadata)
        } else {
            &[]
        };
        for (i, p) in props.iter().enumerate() {
            let i = index_u32(i);
            for (sig, kind) in [
                (&p.getter_signature, MemberDeclKind::Getter(i)),
                (&p.setter_signature, MemberDeclKind::Setter(i)),
            ] {
                if let Some(sig) = sig {
                    if let Some(m) = method(&sig.name, &sig.descriptor) {
                        record_unique(&mut methods, m, decl(kind));
                    }
                }
            }
            if let Some(sig) = &p.field_signature {
                if let Some(f) = symbols
                    .lookup_type(&sig.descriptor)
                    .and_then(|t| symbols.lookup_field(ty, &sig.name, t))
                {
                    record_unique(&mut fields, f, decl(MemberDeclKind::Field(i)));
                }
            }
        }
    }
    lib.methods = methods
        .into_iter()
        .filter_map(|(k, v)| v.map(|d| (k, d)))
        .collect();
    lib.fields = fields
        .into_iter()
        .filter_map(|(k, v)| v.map(|d| (k, d)))
        .collect();
}

fn index_u32(i: usize) -> u32 {
    u32::try_from(i).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_classfile::ClassFile;

    #[test]
    fn record_unique_drops_ambiguous_library_declarations() {
        let mut map: BTreeMap<MethodId, Option<LibraryDecl>> = BTreeMap::new();
        let d1 = LibraryDecl {
            class: TypeId(1),
            kind: MemberDeclKind::Function(0),
        };
        let d2 = LibraryDecl {
            class: TypeId(1),
            kind: MemberDeclKind::Function(1),
        };
        let m_unique = MethodId(0);
        let m_ambig = MethodId(1);

        record_unique(&mut map, m_unique, d1);
        // Same declaration inserted twice stays unique.
        record_unique(&mut map, m_unique, d1);
        assert_eq!(map.get(&m_unique), Some(&Some(d1)));

        // Two distinct declarations for the same member drop both.
        record_unique(&mut map, m_ambig, d1);
        record_unique(&mut map, m_ambig, d2);
        assert_eq!(map.get(&m_ambig), Some(&None));
    }

    #[test]
    fn header_of_shares_max_header_size_across_d1_and_d2_and_counts_vec_overhead() {
        // Build a valid minimal classfile carrying a RuntimeVisibleAnnotations `kotlin.Metadata`
        // whose `d1` and `d2` each take ~5 MiB (individually < 8 MiB MAX_HEADER_SIZE, combined > 8 MiB).
        // First build a string of 50,000 'a' bytes (cost ~100,024 bytes per element).
        // 50 elements in d1 (~5 MiB) + 50 elements in d2 (~5 MiB) -> must fail with HeaderTooLarge.
        let mut cp: Vec<Vec<u8>> = Vec::new();
        let push_utf8 = |cp: &mut Vec<Vec<u8>>, s: &[u8]| -> u16 {
            let mut e = Vec::with_capacity(3 + s.len());
            e.push(1); // CONSTANT_Utf8
            e.extend_from_slice(&(s.len() as u16).to_be_bytes());
            e.extend_from_slice(s);
            cp.push(e);
            cp.len() as u16
        };
        let push_class = |cp: &mut Vec<Vec<u8>>, name_idx: u16| -> u16 {
            let mut e = Vec::with_capacity(3);
            e.push(7); // CONSTANT_Class
            e.extend_from_slice(&name_idx.to_be_bytes());
            cp.push(e);
            cp.len() as u16
        };

        let this_name = push_utf8(&mut cp, b"p/Big");
        let this_cls = push_class(&mut cp, this_name);
        let super_name = push_utf8(&mut cp, b"java/lang/Object");
        let super_cls = push_class(&mut cp, super_name);
        let rva_name = push_utf8(&mut cp, b"RuntimeVisibleAnnotations");
        let meta_desc = push_utf8(&mut cp, b"Lkotlin/Metadata;");
        let d1_name = push_utf8(&mut cp, b"d1");
        let d2_name = push_utf8(&mut cp, b"d2");
        let big_str = vec![b'a'; 50_000];
        let big_idx = push_utf8(&mut cp, &big_str);

        // Build RuntimeVisibleAnnotations payload: 1 annotation with d1=[big x 50], d2=[big x 50].
        let mut rva = Vec::new();
        rva.extend_from_slice(&1u16.to_be_bytes()); // num_annotations
        rva.extend_from_slice(&meta_desc.to_be_bytes());
        rva.extend_from_slice(&2u16.to_be_bytes()); // num_element_value_pairs
        for el_name in [d1_name, d2_name] {
            rva.extend_from_slice(&el_name.to_be_bytes());
            rva.push(b'[');
            rva.extend_from_slice(&50u16.to_be_bytes());
            for _ in 0..50 {
                rva.push(b's');
                rva.extend_from_slice(&big_idx.to_be_bytes());
            }
        }

        let mut cf = Vec::new();
        cf.extend_from_slice(&0xCAFE_BABEu32.to_be_bytes());
        cf.extend_from_slice(&0u16.to_be_bytes()); // minor
        cf.extend_from_slice(&52u16.to_be_bytes()); // major
        cf.extend_from_slice(&((cp.len() + 1) as u16).to_be_bytes());
        for entry in cp {
            cf.extend_from_slice(&entry);
        }
        cf.extend_from_slice(&0x0021u16.to_be_bytes()); // access
        cf.extend_from_slice(&this_cls.to_be_bytes());
        cf.extend_from_slice(&super_cls.to_be_bytes());
        cf.extend_from_slice(&0u16.to_be_bytes()); // interfaces
        cf.extend_from_slice(&0u16.to_be_bytes()); // fields
        cf.extend_from_slice(&0u16.to_be_bytes()); // methods
        cf.extend_from_slice(&1u16.to_be_bytes()); // attributes
        cf.extend_from_slice(&rva_name.to_be_bytes());
        cf.extend_from_slice(&(rva.len() as u32).to_be_bytes());
        cf.extend_from_slice(&rva);

        let parsed = ClassFile::parse(&cf).expect("parse synthetic classfile");
        let ann = &parsed.visible_annotations().expect("rva")[0];
        let err = header_of(ann).expect_err("combined d1+d2 > MAX_HEADER_SIZE must fail");
        assert!(
            matches!(err, Error::HeaderTooLarge { .. }),
            "expected HeaderTooLarge, got {err:?}"
        );
    }
}
