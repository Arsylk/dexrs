//! Conversion from decoded `kotlin.Metadata` declarations to `dexrs-types`'s
//! [`KotlinDecl`] and [`KotlinSlot`] (`docs/KOTLIN.md` §2.3, `docs/TYPES.md` §5).

use dexrs_model::{FieldId, MethodId, Prim, Program, Symbols, TypeId};
use dexrs_types::{KotlinDecl, KotlinSlot, Nullability, Type};

use super::index::{MemberDeclKind, MetadataIndex, functions, properties};
use super::library::LibraryMetadata;
use crate::km::{
    KmClass, KmClassKind, KmClassifier, KmConstructor, KmFunction, KmProperty, KmType,
};
use crate::metadata::KotlinMetadata;

/// Shared context for metadata-to-slot conversion and value-class erasure lookup.
struct DeclCx<'a> {
    program: &'a Program<'a>,
    symbols: &'a Symbols,
    index: &'a MetadataIndex,
    library: &'a LibraryMetadata,
}

/// Computes `KotlinDecl` for method `m` from program or library metadata (`docs/KOTLIN.md`
/// §2.3), checked against `m`'s JVM descriptor. Returns `None` when neither the program's
/// metadata index nor the `--kotlin-lib` jars name `m`.
pub(crate) fn kotlin_decl(
    program: &Program<'_>,
    index: &MetadataIndex,
    library: &LibraryMetadata,
    m: MethodId,
) -> Option<KotlinDecl> {
    let symbols = program.symbols();
    let sym = symbols.get_method(m)?;
    let proto = symbols.get_proto(sym.proto)?;
    let cx = DeclCx {
        program,
        symbols,
        index,
        library,
    };

    // Determine whether `m` is static (`this` occupies `params[0]` for instance methods).
    let is_static = if let Some((class, idx)) = program.method_def(m) {
        class.methods.get(idx).is_some_and(|d| d.access.is_static())
    } else if index.method(m).is_some() {
        // A multi-file facade's reference to its superclass part's function.
        true
    } else if let Some(st) = library.method_is_static(symbols, m) {
        st
    } else {
        library
            .method(m)
            .and_then(|d| library.metadata(d.class))
            .is_some_and(|meta| {
                matches!(
                    meta.metadata,
                    KotlinMetadata::FileFacade(_)
                        | KotlinMetadata::MultiFileClassPart { .. }
                        | KotlinMetadata::MultiFileClassFacade(_)
                )
            })
    };

    if let Some(decl) = index.method(m) {
        let meta = index.metadata(decl.class)?;
        return build_decl(
            &cx,
            &meta.metadata,
            decl.kind,
            is_static,
            &proto.params,
            proto.ret,
        );
    }

    if let Some(decl) = library.method(m) {
        return match decl.kind {
            MemberDeclKind::Function(_) => {
                let f = library.function(decl)?;
                Some(decl_of_function(
                    &cx,
                    f,
                    is_static,
                    &proto.params,
                    proto.ret,
                ))
            }
            MemberDeclKind::Constructor(i) => {
                let meta = library.metadata(decl.class)?;
                let KotlinMetadata::Class(c) = &meta.metadata else {
                    return None;
                };
                let k = c.constructors.get(i as usize)?;
                Some(decl_of_ctor(&cx, c, k, &proto.params))
            }
            MemberDeclKind::Getter(_) => {
                let p = library.property(decl)?;
                Some(decl_of_getter(&cx, p, is_static, &proto.params, proto.ret))
            }
            MemberDeclKind::Setter(_) => {
                let p = library.property(decl)?;
                Some(decl_of_setter(&cx, p, is_static, &proto.params))
            }
            MemberDeclKind::Field(_)
            | MemberDeclKind::Annotations(_)
            | MemberDeclKind::Delegate(_) => None,
        };
    }

    None
}

/// Computes `KotlinSlot` for field `f` from program or library metadata (`docs/KOTLIN.md`
/// §2.3), checked against `f`'s JVM descriptor.
pub(crate) fn kotlin_slot(
    program: &Program<'_>,
    index: &MetadataIndex,
    library: &LibraryMetadata,
    f: FieldId,
) -> Option<KotlinSlot> {
    let symbols = program.symbols();
    let sym = symbols.get_field(f)?;
    let cx = DeclCx {
        program,
        symbols,
        index,
        library,
    };

    if let Some(decl) = index.field(f) {
        let prop = index.property(decl)?;
        return Some(slot_of_km_type(&cx, &prop.return_type, sym.ty));
    }

    if let Some(decl) = library.field(f) {
        let MemberDeclKind::Field(_) = decl.kind else {
            return None;
        };
        let prop = library.property(decl)?;
        return Some(slot_of_km_type(&cx, &prop.return_type, sym.ty));
    }

    None
}

fn build_decl(
    cx: &DeclCx<'_>,
    meta: &KotlinMetadata,
    kind: MemberDeclKind,
    is_static: bool,
    jvm_params: &[TypeId],
    jvm_ret: TypeId,
) -> Option<KotlinDecl> {
    match kind {
        MemberDeclKind::Function(i) => {
            let f = functions(meta).get(i as usize)?;
            Some(decl_of_function(cx, f, is_static, jvm_params, jvm_ret))
        }
        MemberDeclKind::Constructor(i) => {
            let KotlinMetadata::Class(c) = meta else {
                return None;
            };
            let k = c.constructors.get(i as usize)?;
            Some(decl_of_ctor(cx, c, k, jvm_params))
        }
        MemberDeclKind::Getter(i) => {
            let p = properties(meta).get(i as usize)?;
            Some(decl_of_getter(cx, p, is_static, jvm_params, jvm_ret))
        }
        MemberDeclKind::Setter(i) => {
            let p = properties(meta).get(i as usize)?;
            Some(decl_of_setter(cx, p, is_static, jvm_params))
        }
        MemberDeclKind::Field(_) | MemberDeclKind::Annotations(_) | MemberDeclKind::Delegate(_) => {
            None
        }
    }
}

fn decl_of_function(
    cx: &DeclCx<'_>,
    f: &KmFunction,
    is_static: bool,
    jvm_params: &[TypeId],
    jvm_ret: TypeId,
) -> KotlinDecl {
    let mut params = Vec::with_capacity(jvm_params.len() + usize::from(!is_static));
    if !is_static {
        params.push(KotlinSlot::new(Nullability::NotNull));
    }
    let mut jvm_idx = 0usize;
    for ctx_p in &f.context_parameters {
        if let Some(&desc_ty) = jvm_params.get(jvm_idx) {
            params.push(slot_of_km_type(cx, &ctx_p.type_, desc_ty));
            jvm_idx += 1;
        }
    }
    let receiver = if let Some(recv_ty) = &f.receiver_parameter_type {
        if let Some(&desc_ty) = jvm_params.get(jvm_idx) {
            let slot = slot_of_km_type(cx, recv_ty, desc_ty);
            params.push(slot.clone());
            jvm_idx += 1;
            Some(slot)
        } else {
            None
        }
    } else {
        None
    };
    for vp in &f.value_parameters {
        if let Some(&desc_ty) = jvm_params.get(jvm_idx) {
            params.push(slot_of_km_type(cx, &vp.type_, desc_ty));
            jvm_idx += 1;
        }
    }
    // Trailing synthetic parameters ($completion, Composer, $changed, $default, markers).
    while jvm_idx < jvm_params.len() {
        params.push(KotlinSlot::default());
        jvm_idx += 1;
    }
    let ret = if f.flags.is_suspend() {
        // A suspend function's JVM method returns Object (may be COROUTINE_SUSPENDED or boxed).
        // `COROUTINE_SUSPENDED` is a non-null enum singleton, and post-inversion `kir_of` removes
        // all `COROUTINE_SUSPENDED` edges; keep `ty: None` so JVM `Object` erasure in
        // `dexrs-types` is unaffected, while recording exact nullability from metadata.
        if f.return_type.flexible_type_upper_bound.is_some() {
            KotlinSlot::platform()
        } else if f.return_type.flags.is_nullable() {
            KotlinSlot::new(Nullability::Nullable)
        } else if suspend_return_is_non_null(cx, &f.return_type, 0) {
            KotlinSlot::new(Nullability::NotNull)
        } else {
            KotlinSlot::default()
        }
    } else {
        slot_of_km_type(cx, &f.return_type, jvm_ret)
    };
    KotlinDecl {
        params,
        ret,
        receiver,
        fields: Vec::new(),
    }
}

/// Computes the number of leading synthetic JVM parameters of a constructor from `KmClass`
/// kind and flags: enum classes/entries carry `($enum$name: String, $enum$ordinal: int)` (+2),
/// and `inner` classes carry the enclosing outer instance `this$0` (+1).
fn leading_ctor_synthetics(symbols: &Symbols, c: &KmClass, jvm_params: &[TypeId]) -> usize {
    let mut leading = 0usize;
    if matches!(
        c.flags.kind(),
        Some(KmClassKind::EnumClass | KmClassKind::EnumEntry)
    ) {
        if let (Some(&t0), Some(&t1)) = (jvm_params.first(), jvm_params.get(1)) {
            if symbols.type_desc(t0) == "Ljava/lang/String;" && symbols.type_desc(t1) == "I" {
                leading += 2;
            }
        }
    }
    if c.flags.is_inner() {
        if let Some(&t) = jvm_params.get(leading) {
            if !symbols.is_primitive(t) {
                leading += 1;
            }
        }
    }
    leading
}

fn decl_of_ctor(
    cx: &DeclCx<'_>,
    c: &KmClass,
    k: &KmConstructor,
    jvm_params: &[TypeId],
) -> KotlinDecl {
    let mut params = Vec::with_capacity(jvm_params.len() + 1);
    params.push(KotlinSlot::new(Nullability::NotNull)); // `this`
    let leading = leading_ctor_synthetics(cx.symbols, c, jvm_params);
    let offset = if leading + k.value_parameters.len() <= jvm_params.len() {
        leading
    } else {
        0
    };
    for _ in 0..offset {
        params.push(KotlinSlot::default());
    }
    let mut jvm_idx = offset;
    for vp in &k.value_parameters {
        if let Some(&desc_ty) = jvm_params.get(jvm_idx) {
            params.push(slot_of_km_type(cx, &vp.type_, desc_ty));
            jvm_idx += 1;
        }
    }
    // Trailing synthetic parameters (default masks, DefaultConstructorMarker, etc.).
    while jvm_idx < jvm_params.len() {
        params.push(KotlinSlot::default());
        jvm_idx += 1;
    }
    KotlinDecl {
        params,
        ret: KotlinSlot::default(),
        receiver: None,
        fields: Vec::new(),
    }
}

fn decl_of_getter(
    cx: &DeclCx<'_>,
    p: &KmProperty,
    is_static: bool,
    jvm_params: &[TypeId],
    jvm_ret: TypeId,
) -> KotlinDecl {
    let mut params = Vec::with_capacity(jvm_params.len() + usize::from(!is_static));
    if !is_static {
        params.push(KotlinSlot::new(Nullability::NotNull));
    }
    let mut jvm_idx = 0usize;
    for ctx_p in &p.context_parameters {
        if let Some(&desc_ty) = jvm_params.get(jvm_idx) {
            params.push(slot_of_km_type(cx, &ctx_p.type_, desc_ty));
            jvm_idx += 1;
        }
    }
    let receiver = if let Some(recv_ty) = &p.receiver_parameter_type {
        if let Some(&desc_ty) = jvm_params.get(jvm_idx) {
            let slot = slot_of_km_type(cx, recv_ty, desc_ty);
            params.push(slot.clone());
            jvm_idx += 1;
            Some(slot)
        } else {
            None
        }
    } else {
        None
    };
    while jvm_idx < jvm_params.len() {
        params.push(KotlinSlot::default());
        jvm_idx += 1;
    }
    let ret = slot_of_km_type(cx, &p.return_type, jvm_ret);
    KotlinDecl {
        params,
        ret,
        receiver,
        fields: Vec::new(),
    }
}

fn decl_of_setter(
    cx: &DeclCx<'_>,
    p: &KmProperty,
    is_static: bool,
    jvm_params: &[TypeId],
) -> KotlinDecl {
    let mut params = Vec::with_capacity(jvm_params.len() + usize::from(!is_static));
    if !is_static {
        params.push(KotlinSlot::new(Nullability::NotNull));
    }
    let mut jvm_idx = 0usize;
    for ctx_p in &p.context_parameters {
        if let Some(&desc_ty) = jvm_params.get(jvm_idx) {
            params.push(slot_of_km_type(cx, &ctx_p.type_, desc_ty));
            jvm_idx += 1;
        }
    }
    let receiver = if let Some(recv_ty) = &p.receiver_parameter_type {
        if let Some(&desc_ty) = jvm_params.get(jvm_idx) {
            let slot = slot_of_km_type(cx, recv_ty, desc_ty);
            params.push(slot.clone());
            jvm_idx += 1;
            Some(slot)
        } else {
            None
        }
    } else {
        None
    };
    let val_ty = p
        .setter_parameter
        .as_ref()
        .map_or(&p.return_type, |sp| &sp.type_);
    if let Some(&desc_ty) = jvm_params.get(jvm_idx) {
        params.push(slot_of_km_type(cx, val_ty, desc_ty));
        jvm_idx += 1;
    }
    while jvm_idx < jvm_params.len() {
        params.push(KotlinSlot::default());
        jvm_idx += 1;
    }
    KotlinDecl {
        params,
        ret: KotlinSlot::default(),
        receiver,
        fields: Vec::new(),
    }
}

/// Converts one `KmType` to a [`KotlinSlot`], checking its JVM erasure against `jvm_ty`
/// (`docs/KOTLIN.md` §2.3). A mismatch drops the slot to [`KotlinSlot::default()`].
fn slot_of_km_type(cx: &DeclCx<'_>, km: &KmType, jvm_ty: TypeId) -> KotlinSlot {
    let desc = cx.symbols.type_desc(jvm_ty);
    if desc == "V" {
        return KotlinSlot::default();
    }
    if !erasure_matches(cx, km, jvm_ty, 0) {
        return KotlinSlot::default();
    }
    let flexible = km.flexible_type_upper_bound.is_some();
    if flexible {
        return KotlinSlot::platform();
    }
    let nullability = if km.flags.is_nullable() {
        Nullability::Nullable
    } else {
        Nullability::NotNull
    };
    let ty = prim_of_desc(desc).map(Type::Prim);
    KotlinSlot {
        ty,
        nullability,
        flexible: false,
    }
}

/// Maximum recursion depth when unwrapping nested `@JvmInline value class` underlying types.
const MAX_VALUE_CLASS_DEPTH: usize = 8;

/// Whether `km`'s JVM erasure is compatible with the descriptor `jvm_ty`.
fn erasure_matches(cx: &DeclCx<'_>, km: &KmType, jvm_ty: TypeId, depth: usize) -> bool {
    let symbols = cx.symbols;
    let desc = symbols.type_desc(jvm_ty);
    let nullable = km.flags.is_nullable();
    let flexible = km.flexible_type_upper_bound.is_some();
    match &km.classifier {
        KmClassifier::TypeParameter(_) | KmClassifier::TypeAlias(_) => {
            // A type parameter erases to its upper bound (a reference type, never primitive).
            !symbols.is_primitive(jvm_ty)
        }
        KmClassifier::Class(name) => {
            // 1. Kotlin function types: `kotlin/FunctionN` and `kotlin/SuspendFunctionN`.
            if let Some(ok) = function_type_erasure_matches(name, km, desc) {
                return ok;
            }
            // 2. `kotlin/Array`: reference or nested array (`[L...;` or `[[...`), never primitive.
            if name == "kotlin/Array" {
                return desc.starts_with("[L") || desc.starts_with("[[");
            }
            // 3. Built-in mapped types (primitives, collections, Any, String, Unit, Nothing, ...).
            if let Some(expected) = mapped_jvm_desc(name, nullable, flexible) {
                if expected == desc {
                    return true;
                }
                if name == "kotlin/Unit" && (desc == "V" || desc == "Lkotlin/Unit;") {
                    return true;
                }
                if is_kotlin_prim(name) && !nullable {
                    if let Some(boxed) = mapped_jvm_desc(name, true, false) {
                        if desc == boxed || desc == "Ljava/lang/Object;" {
                            return true;
                        }
                    }
                }
                return false;
            }
            // 4. Ordinary Kotlin class: `a/b/Outer.Inner` -> `La/b/Outer$Inner;`.
            let expected = crate::class_descriptor(name);
            if desc == expected {
                return true;
            }
            // 5. Built-in stdlib `@JvmInline value class`es (available even without `--kotlin-lib`).
            if stdlib_value_class_matches(name, nullable, desc) {
                return true;
            }
            // 6. Program or library `@JvmInline value class`: check its underlying type's erasure.
            if depth < MAX_VALUE_CLASS_DEPTH {
                if let Some(underlying) = value_class_underlying(cx, &expected) {
                    if !nullable || underlying.flags.is_nullable() {
                        return erasure_matches(cx, underlying, jvm_ty, depth + 1);
                    }
                }
            }
            false
        }
    }
}

/// Checks exact arity for `kotlin/Function<N>` and `kotlin/SuspendFunction<N>`.
/// Returns `Some(matches)` if `name` is one of those function types, else `None`.
fn function_type_erasure_matches(name: &str, km: &KmType, desc: &str) -> Option<bool> {
    if name == "kotlin/Function" {
        return Some(desc == "Lkotlin/Function;");
    }
    let (arity, extra) = if let Some(rest) = name.strip_prefix("kotlin/Function") {
        let n: usize = rest.parse().ok()?;
        (n, 0usize)
    } else {
        let rest = name.strip_prefix("kotlin/SuspendFunction")?;
        let n: usize = rest.parse().ok()?;
        // Suspend function types take an extra trailing `Continuation` argument on the JVM.
        (n, 1usize)
    };
    let jvm_arity = arity.saturating_add(extra);
    if desc == "Lkotlin/jvm/functions/FunctionN;" {
        return Some(jvm_arity > 22 || has_composable_annotation(km));
    }
    let Some(rest) = desc
        .strip_prefix("Lkotlin/jvm/functions/Function")
        .and_then(|s| s.strip_suffix(';'))
    else {
        return Some(false);
    };
    let Ok(desc_arity) = rest.parse::<usize>() else {
        return Some(false);
    };
    if desc_arity == jvm_arity {
        return Some(true);
    }
    // `@Composable` function types add `Composer` plus one or more `int` `$changed` masks.
    if has_composable_annotation(km) && desc_arity >= jvm_arity.saturating_add(2) {
        return Some(true);
    }
    Some(false)
}

fn has_composable_annotation(km: &KmType) -> bool {
    km.annotations
        .iter()
        .any(|a| a.class_name == "androidx/compose/runtime/Composable")
}

/// Built-in Kotlin stdlib `@JvmInline value class` erasures (used even without `--kotlin-lib`).
fn stdlib_value_class_matches(name: &str, nullable: bool, desc: &str) -> bool {
    match name {
        "kotlin/Result" => desc == "Ljava/lang/Object;",
        "kotlin/UByte" if !nullable => {
            matches!(desc, "B" | "Ljava/lang/Byte;" | "Ljava/lang/Object;")
        }
        "kotlin/UShort" if !nullable => {
            matches!(desc, "S" | "Ljava/lang/Short;" | "Ljava/lang/Object;")
        }
        "kotlin/UInt" if !nullable => {
            matches!(desc, "I" | "Ljava/lang/Integer;" | "Ljava/lang/Object;")
        }
        "kotlin/ULong" if !nullable => {
            matches!(desc, "J" | "Ljava/lang/Long;" | "Ljava/lang/Object;")
        }
        "kotlin/UByteArray" => desc == "[B",
        "kotlin/UShortArray" => desc == "[S",
        "kotlin/UIntArray" => desc == "[I",
        "kotlin/ULongArray" => desc == "[J",
        _ => false,
    }
}

/// Returns the underlying `KmType` if `expected_desc` names a known `@JvmInline value class`
/// in program or library metadata.
fn value_class_underlying<'a>(cx: &'a DeclCx<'a>, expected_desc: &str) -> Option<&'a KmType> {
    let ty = cx.symbols.lookup_type(expected_desc)?;
    if let Some(cid) = cx.program.class_id(ty) {
        if let Some(meta) = cx.index.metadata(cid) {
            if let KotlinMetadata::Class(kc) = &meta.metadata {
                if kc.flags.is_value() {
                    return kc.inline_class_underlying_type.as_ref();
                }
            }
        }
    }
    if let Some(meta) = cx.library.metadata(ty) {
        if let KotlinMetadata::Class(kc) = &meta.metadata {
            if kc.flags.is_value() {
                return kc.inline_class_underlying_type.as_ref();
            }
        }
    }
    None
}

/// Whether a `suspend fun` return type `km` is guaranteed non-null on the JVM (excluding
/// `COROUTINE_SUSPENDED`, which is itself non-null). On the JVM, `kotlin/Result<T>` and
/// `@JvmInline value class`es return their unboxed underlying value, which may be `null` when
/// the underlying type is nullable, flexible, `kotlin/Result`, or an unconstrained type parameter.
fn suspend_return_is_non_null(cx: &DeclCx<'_>, km: &KmType, depth: usize) -> bool {
    if km.flexible_type_upper_bound.is_some() || km.flags.is_nullable() {
        return false;
    }
    match &km.classifier {
        KmClassifier::Class(name) => {
            if name == "kotlin/Result" {
                return false;
            }
            let expected = crate::class_descriptor(name);
            if let Some(underlying) = value_class_underlying(cx, &expected) {
                if depth >= MAX_VALUE_CLASS_DEPTH {
                    return false;
                }
                return suspend_return_is_non_null(cx, underlying, depth + 1);
            }
            true
        }
        KmClassifier::TypeParameter(_) => km.flags.is_definitely_non_null(),
        KmClassifier::TypeAlias(_) => false,
    }
}

fn is_kotlin_prim(name: &str) -> bool {
    matches!(
        name,
        "kotlin/Boolean"
            | "kotlin/Byte"
            | "kotlin/Char"
            | "kotlin/Short"
            | "kotlin/Int"
            | "kotlin/Long"
            | "kotlin/Float"
            | "kotlin/Double"
    )
}

fn mapped_jvm_desc(name: &str, nullable: bool, flexible: bool) -> Option<&'static str> {
    let boxed = nullable || flexible;
    Some(match name {
        "kotlin/Boolean" => {
            if boxed {
                "Ljava/lang/Boolean;"
            } else {
                "Z"
            }
        }
        "kotlin/Byte" => {
            if boxed {
                "Ljava/lang/Byte;"
            } else {
                "B"
            }
        }
        "kotlin/Char" => {
            if boxed {
                "Ljava/lang/Character;"
            } else {
                "C"
            }
        }
        "kotlin/Short" => {
            if boxed {
                "Ljava/lang/Short;"
            } else {
                "S"
            }
        }
        "kotlin/Int" => {
            if boxed {
                "Ljava/lang/Integer;"
            } else {
                "I"
            }
        }
        "kotlin/Long" => {
            if boxed {
                "Ljava/lang/Long;"
            } else {
                "J"
            }
        }
        "kotlin/Float" => {
            if boxed {
                "Ljava/lang/Float;"
            } else {
                "F"
            }
        }
        "kotlin/Double" => {
            if boxed {
                "Ljava/lang/Double;"
            } else {
                "D"
            }
        }
        "kotlin/Unit" => "Lkotlin/Unit;",
        "kotlin/Any" => "Ljava/lang/Object;",
        "kotlin/String" => "Ljava/lang/String;",
        "kotlin/CharSequence" => "Ljava/lang/CharSequence;",
        "kotlin/Throwable" => "Ljava/lang/Throwable;",
        "kotlin/Comparable" => "Ljava/lang/Comparable;",
        "kotlin/Number" => "Ljava/lang/Number;",
        "kotlin/Cloneable" => "Ljava/lang/Cloneable;",
        "kotlin/Enum" => "Ljava/lang/Enum;",
        "kotlin/Annotation" => "Ljava/lang/annotation/Annotation;",
        "kotlin/Nothing" => "Ljava/lang/Void;",
        "kotlin/BooleanArray" => "[Z",
        "kotlin/ByteArray" => "[B",
        "kotlin/CharArray" => "[C",
        "kotlin/ShortArray" => "[S",
        "kotlin/IntArray" => "[I",
        "kotlin/LongArray" => "[J",
        "kotlin/FloatArray" => "[F",
        "kotlin/DoubleArray" => "[D",
        "kotlin/collections/Iterable" | "kotlin/collections/MutableIterable" => {
            "Ljava/lang/Iterable;"
        }
        "kotlin/collections/Iterator" | "kotlin/collections/MutableIterator" => {
            "Ljava/util/Iterator;"
        }
        "kotlin/collections/ListIterator" | "kotlin/collections/MutableListIterator" => {
            "Ljava/util/ListIterator;"
        }
        "kotlin/collections/Collection" | "kotlin/collections/MutableCollection" => {
            "Ljava/util/Collection;"
        }
        "kotlin/collections/List" | "kotlin/collections/MutableList" => "Ljava/util/List;",
        "kotlin/collections/Set" | "kotlin/collections/MutableSet" => "Ljava/util/Set;",
        "kotlin/collections/Map" | "kotlin/collections/MutableMap" => "Ljava/util/Map;",
        "kotlin/collections/Map.Entry" | "kotlin/collections/MutableMap.MutableEntry" => {
            "Ljava/util/Map$Entry;"
        }
        _ => return None,
    })
}

fn prim_of_desc(desc: &str) -> Option<Prim> {
    Some(match desc {
        "Z" => Prim::Boolean,
        "B" => Prim::Byte,
        "C" => Prim::Char,
        "S" => Prim::Short,
        "I" => Prim::Int,
        "J" => Prim::Long,
        "F" => Prim::Float,
        "D" => Prim::Double,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::km::{
        KmClassFlags, KmConstructorFlags, KmJvmClassFlags, KmTypeFlags, KmValueParameter,
        KmValueParameterFlags,
    };

    fn km_type(class_name: &str, nullable: bool) -> KmType {
        KmType {
            flags: KmTypeFlags(i32::from(nullable)),
            classifier: KmClassifier::Class(class_name.to_owned()),
            arguments: Vec::new(),
            abbreviated_type: None,
            outer_type: None,
            flexible_type_upper_bound: None,
            is_raw: false,
            annotations: Vec::new(),
        }
    }

    fn empty_km_class(flags: KmClassFlags) -> KmClass {
        KmClass {
            flags,
            name: String::new(),
            type_parameters: Vec::new(),
            supertypes: Vec::new(),
            functions: Vec::new(),
            properties: Vec::new(),
            type_aliases: Vec::new(),
            constructors: Vec::new(),
            companion_object: None,
            nested_classes: Vec::new(),
            enum_entries: Vec::new(),
            sealed_subclasses: Vec::new(),
            inline_class_underlying_property_name: None,
            inline_class_underlying_type: None,
            context_receiver_types: Vec::new(),
            version_requirements: Vec::new(),
            compiler_plugin_data: Vec::new(),
            annotations: Vec::new(),
            module_name: String::new(),
            anonymous_object_origin_name: None,
            local_delegated_properties: Vec::new(),
            jvm_flags: KmJvmClassFlags(0),
        }
    }

    fn km_param(name: &str, type_: KmType) -> KmValueParameter {
        KmValueParameter {
            flags: KmValueParameterFlags(0),
            name: name.to_owned(),
            type_,
            vararg_element_type: None,
            annotation_parameter_default_value: None,
            annotations: Vec::new(),
        }
    }

    fn km_ctor(value_parameters: Vec<KmValueParameter>) -> KmConstructor {
        KmConstructor {
            flags: KmConstructorFlags(0),
            value_parameters,
            version_requirements: Vec::new(),
            compiler_plugin_data: Vec::new(),
            annotations: Vec::new(),
            signature: None,
        }
    }

    #[test]
    fn erasure_matches_rejects_mismatched_classes_primitives_arrays_and_function_arities() {
        let mut symbols = Symbols::default();
        let int_ty = symbols.intern_type("I").unwrap();
        let str_ty = symbols.intern_type("Ljava/lang/String;").unwrap();
        let foo_ty = symbols.intern_type("Lfoo/Bar;").unwrap();
        let int_arr = symbols.intern_type("[I").unwrap();
        let str_arr = symbols.intern_type("[Ljava/lang/String;").unwrap();
        let int_2d = symbols.intern_type("[[I").unwrap();
        let fn1 = symbols
            .intern_type("Lkotlin/jvm/functions/Function1;")
            .unwrap();
        let fn2 = symbols
            .intern_type("Lkotlin/jvm/functions/Function2;")
            .unwrap();

        let program = Program::new();
        let index = MetadataIndex::default();
        let library = LibraryMetadata::default();
        let cx = DeclCx {
            program: &program,
            symbols: &symbols,
            index: &index,
            library: &library,
        };

        // Arbitrary mismatched class vs String or primitive must be rejected.
        assert!(!erasure_matches(&cx, &km_type("foo/Bar", true), str_ty, 0));
        assert!(!erasure_matches(&cx, &km_type("foo/Bar", false), int_ty, 0));
        assert!(erasure_matches(&cx, &km_type("foo/Bar", true), foo_ty, 0));

        // kotlin/Array must reject primitive arrays like [I and accept [L...; and [[...
        assert!(!erasure_matches(
            &cx,
            &km_type("kotlin/Array", false),
            int_arr,
            0
        ));
        assert!(erasure_matches(
            &cx,
            &km_type("kotlin/Array", false),
            str_arr,
            0
        ));
        assert!(erasure_matches(
            &cx,
            &km_type("kotlin/Array", false),
            int_2d,
            0
        ));

        // FunctionN and SuspendFunctionN must check exact arity.
        assert!(erasure_matches(
            &cx,
            &km_type("kotlin/Function1", false),
            fn1,
            0
        ));
        assert!(!erasure_matches(
            &cx,
            &km_type("kotlin/Function1", false),
            fn2,
            0
        ));
        assert!(!erasure_matches(
            &cx,
            &km_type("kotlin/SuspendFunction1", false),
            fn1,
            0
        ));
        assert!(erasure_matches(
            &cx,
            &km_type("kotlin/SuspendFunction1", false),
            fn2,
            0
        ));
    }

    #[test]
    fn decl_of_ctor_aligns_enum_and_inner_class_leading_synthetics() {
        let mut symbols = Symbols::default();
        let str_ty = symbols.intern_type("Ljava/lang/String;").unwrap();
        let int_ty = symbols.intern_type("I").unwrap();
        let outer_ty = symbols.intern_type("Lpkg/Outer;").unwrap();
        let marker_ty = symbols
            .intern_type("Lkotlin/jvm/internal/DefaultConstructorMarker;")
            .unwrap();

        let program = Program::new();
        let index = MetadataIndex::default();
        let library = LibraryMetadata::default();
        let cx = DeclCx {
            program: &program,
            symbols: &symbols,
            index: &index,
            library: &library,
        };

        // `enum class Color(val label: String?)` -> JVM params `[String, I, String]`.
        let enum_cls = empty_km_class(KmClassFlags(2 << 6));
        assert_eq!(enum_cls.flags.kind(), Some(KmClassKind::EnumClass));
        let enum_ctor = km_ctor(vec![km_param("label", km_type("kotlin/String", true))]);
        let d_enum = decl_of_ctor(&cx, &enum_cls, &enum_ctor, &[str_ty, int_ty, str_ty]);
        assert_eq!(d_enum.params.len(), 4);
        assert_eq!(d_enum.params[0].nullability, Nullability::NotNull); // this
        assert_eq!(d_enum.params[1].nullability, Nullability::Unknown); // $enum$name
        assert_eq!(d_enum.params[2].nullability, Nullability::Unknown); // $enum$ordinal
        assert_eq!(d_enum.params[3].nullability, Nullability::Nullable); // label: String?

        // Enum constructor with trailing default mask + marker too:
        let d_enum_def = decl_of_ctor(
            &cx,
            &enum_cls,
            &enum_ctor,
            &[str_ty, int_ty, str_ty, int_ty, marker_ty],
        );
        assert_eq!(d_enum_def.params.len(), 6);
        assert_eq!(d_enum_def.params[1].nullability, Nullability::Unknown);
        assert_eq!(d_enum_def.params[2].nullability, Nullability::Unknown);
        assert_eq!(d_enum_def.params[3].nullability, Nullability::Nullable);
        assert_eq!(d_enum_def.params[4].nullability, Nullability::Unknown);
        assert_eq!(d_enum_def.params[5].nullability, Nullability::Unknown);

        // `inner class Inner(val peer: Outer?)` -> JVM params `[Outer, Outer]`.
        let inner_cls = empty_km_class(KmClassFlags(1 << 9));
        assert!(inner_cls.flags.is_inner());
        let inner_ctor = km_ctor(vec![km_param("peer", km_type("pkg/Outer", true))]);
        let d_inner = decl_of_ctor(&cx, &inner_cls, &inner_ctor, &[outer_ty, outer_ty]);
        assert_eq!(d_inner.params.len(), 3);
        assert_eq!(d_inner.params[0].nullability, Nullability::NotNull); // this
        assert_eq!(d_inner.params[1].nullability, Nullability::Unknown); // this$0
        assert_eq!(d_inner.params[2].nullability, Nullability::Nullable); // peer: Outer?
    }

    #[test]
    fn suspend_return_excludes_kotlin_result_and_unwraps_value_classes() {
        use crate::km::{KmFlexibleTypeUpperBound, KmFunctionFlags};

        let mut symbols = Symbols::default();
        let obj_ty = symbols.intern_type("Ljava/lang/Object;").unwrap();
        let cont_ty = symbols
            .intern_type("Lkotlin/coroutines/Continuation;")
            .unwrap();

        let program = Program::new();
        let index = MetadataIndex::default();
        let library = LibraryMetadata::default();
        let cx = DeclCx {
            program: &program,
            symbols: &symbols,
            index: &index,
            library: &library,
        };

        let mk_suspend = |ret: KmType| KmFunction {
            flags: KmFunctionFlags(6 | (1 << 13)),
            name: "f".to_owned(),
            type_parameters: Vec::new(),
            receiver_parameter_type: None,
            companion_extension_receiver_type: None,
            extension_receiver_parameter_annotations: Vec::new(),
            context_parameters: Vec::new(),
            value_parameters: Vec::new(),
            return_type: ret,
            contract: None,
            version_requirements: Vec::new(),
            compiler_plugin_data: Vec::new(),
            annotations: Vec::new(),
            signature: None,
            lambda_class_origin_name: None,
        };

        // `suspend fun(): Result<String>` -> unboxes to Object (may be null), must stay Unknown.
        let d_res = decl_of_function(
            &cx,
            &mk_suspend(km_type("kotlin/Result", false)),
            true,
            &[cont_ty],
            obj_ty,
        );
        assert_eq!(d_res.ret, KotlinSlot::default());

        // `suspend fun(): String` -> non-null concrete class -> NotNull.
        let d_str = decl_of_function(
            &cx,
            &mk_suspend(km_type("kotlin/String", false)),
            true,
            &[cont_ty],
            obj_ty,
        );
        assert_eq!(d_str.ret, KotlinSlot::new(Nullability::NotNull));

        // `suspend fun <T> (): T!` -> flexible -> Platform.
        let mut flex_tp = KmType {
            flags: KmTypeFlags(0),
            classifier: KmClassifier::TypeParameter(0),
            arguments: Vec::new(),
            abbreviated_type: None,
            outer_type: None,
            flexible_type_upper_bound: Some(Box::new(KmFlexibleTypeUpperBound {
                type_: km_type("kotlin/Any", true),
                type_flexibility_id: Some("kotlin.jvm.PlatformType".to_owned()),
            })),
            is_raw: false,
            annotations: Vec::new(),
        };
        let d_flex = decl_of_function(&cx, &mk_suspend(flex_tp.clone()), true, &[cont_ty], obj_ty);
        assert_eq!(d_flex.ret, KotlinSlot::platform());

        // `suspend fun <T> (): T & Any` -> definitely non-null -> NotNull.
        flex_tp.flexible_type_upper_bound = None;
        flex_tp.flags = KmTypeFlags(1 << 2);
        let d_dnn = decl_of_function(&cx, &mk_suspend(flex_tp), true, &[cont_ty], obj_ty);
        assert_eq!(d_dnn.ret, KotlinSlot::new(Nullability::NotNull));
    }
}
