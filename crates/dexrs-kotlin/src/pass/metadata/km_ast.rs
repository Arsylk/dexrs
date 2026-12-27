//! Shared metadata-to-AST conversion, override detection, local-table remapping, and
//! property-index helpers used across K2a's declaration passes (`metadata`, `properties`,
//! `objects`, `data`, `delegated`).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use dexrs_ast::{
    ClassAst, ElvisDefault, Expr, ExprKind, HideKind, JType, JTypeArg, JTypeVarOwner, KBlock,
    KClassKind, KFlags, KFunType, KInit, KLocal, KModifiers, KParam, KType, KTypeArg, KTypeParam,
    KVariance, KVisibility, KotlinClassDecl, KotlinFunDecl, KotlinHide, LambdaBody, LocalDecl,
    LocalId, MemberAst, MethodAst, Modality, NameHint, PropRef, PropertyAst, PropertyId, RefTarget,
    Stmt, TemplatePart, UnitAst, WhenCond,
};
use dexrs_idioms::{UnitFacts, walk};
use dexrs_ir::Fuel;
use dexrs_model::{AccessFlags, ClassId, MethodId, Prim, Program, Symbols, TypeId};

use crate::km::{
    KmClass, KmClassKind, KmClassifier, KmFunction, KmModality, KmProperty, KmType,
    KmTypeParameter, KmTypeProjection, KmVariance, KmVisibility,
};
use crate::metadata::KotlinMetadata;
use crate::plan::{KotlinPlanned, KotlinProgram};

/// Maximum recursion depth when converting `KmType` to `KType`.
const MAX_KM_TYPE_DEPTH: usize = 64;

/// Maximum supertype walk steps when checking `override`.
const MAX_OVERRIDE_WALK: usize = 256;

/// Maximum AST traversal depth for local remapping / substitution helpers.
const MAX_LOCAL_WALK: usize = 256;

/// Extracts [`KotlinPlanned`] from [`UnitFacts::plan`].
#[must_use]
pub(crate) fn planned_of<'a>(facts: &'a UnitFacts<'_>) -> Option<&'a KotlinPlanned> {
    facts
        .plan
        .kotlin()?
        .as_any()
        .downcast_ref::<KotlinPlanned>()
}

/// Maps `KmVisibility` to `KVisibility`.
#[must_use]
pub(crate) const fn km_visibility(v: Option<KmVisibility>) -> KVisibility {
    match v {
        Some(KmVisibility::Internal) => KVisibility::Internal,
        Some(KmVisibility::Protected) => KVisibility::Protected,
        Some(KmVisibility::Private | KmVisibility::PrivateToThis | KmVisibility::Local) => {
            KVisibility::Private
        }
        Some(KmVisibility::Public) | None => KVisibility::Public,
    }
}

/// Maps `KmModality` to `Modality`.
#[must_use]
pub(crate) const fn km_modality(m: KmModality) -> Modality {
    match m {
        KmModality::Final => Modality::Final,
        KmModality::Open => Modality::Open,
        KmModality::Abstract => Modality::Abstract,
        KmModality::Sealed => Modality::Sealed,
    }
}

/// The modality and flags of a function whose JVM method has access flags `access`, from those
/// its metadata (or its JVM shape) gives.
///
/// A method without code is not always abstract: a `native` one prints `external`, whatever the
/// metadata says, since a packer that moves bodies into native code leaves the `@Metadata` of the
/// ordinary function behind. Kotlin allows `external` with neither `abstract` nor `inline`, and
/// `tailrec` describes a body that is gone.
#[must_use]
pub(crate) const fn jvm_body_modifiers(
    access: AccessFlags,
    modality: Modality,
    flags: KFlags,
) -> (Modality, KFlags) {
    if access.is_native() {
        let modality = match modality {
            Modality::Abstract => Modality::Open,
            other => other,
        };
        let flags = flags
            .without(KFlags::INLINE)
            .without(KFlags::TAILREC)
            .with(KFlags::EXTERNAL);
        (modality, flags)
    } else if access.is_abstract() {
        (Modality::Abstract, flags)
    } else {
        (modality, flags)
    }
}

/// The type parameters of `kf`, printed for a JVM method with access flags `access`: `reified`
/// needs `inline`, which a native method does not keep ([`jvm_body_modifiers`]).
#[must_use]
pub(crate) fn fun_type_params(
    symbols: &Symbols,
    scope: &TpScope<'_>,
    access: AccessFlags,
    kf: &KmFunction,
) -> Vec<KTypeParam> {
    let mut tps = km_type_params(symbols, scope, &kf.type_parameters);
    if access.is_native() {
        for tp in &mut tps {
            tp.reified = false;
        }
    }
    tps
}

/// Maps `KmVariance` to `KVariance`.
#[must_use]
pub(crate) const fn km_variance(v: KmVariance) -> KVariance {
    match v {
        KmVariance::In => KVariance::In,
        KmVariance::Out => KVariance::Out,
        KmVariance::Invariant => KVariance::Invariant,
    }
}

/// Type-parameter lookup scope (innermost first).
#[derive(Clone, Default)]
pub(crate) struct TpScope<'a> {
    layers: Vec<&'a [KmTypeParameter]>,
    /// The program's value classes with their underlying types ([`unboxed_value`]).
    values: Option<&'a BTreeMap<TypeId, KmType>>,
}

impl<'a> TpScope<'a> {
    /// Returns a child scope with `tps` checked before existing layers.
    #[must_use]
    pub(crate) fn with(&self, tps: &'a [KmTypeParameter]) -> Self {
        let mut layers = Vec::with_capacity(self.layers.len() + 1);
        layers.push(tps);
        layers.extend(self.layers.iter().copied());
        Self {
            layers,
            values: self.values,
        }
    }

    /// Looks up type parameter `id` from innermost to outermost layer.
    #[must_use]
    pub(crate) fn lookup(&self, id: i32) -> Option<&'a KmTypeParameter> {
        for layer in &self.layers {
            if let Some(tp) = layer.iter().find(|p| p.id == id) {
                return Some(tp);
            }
        }
        None
    }
}

/// Builds a [`TpScope`] for `class`, walking enclosing metadata classes (for `inner` classes).
#[must_use]
pub(crate) fn class_tp_scope<'a>(
    program: &Program<'_>,
    kp: &'a KotlinProgram,
    class: ClassId,
) -> TpScope<'a> {
    let mut layers: Vec<&'a [KmTypeParameter]> = Vec::new();
    let mut cur = Some(class);
    let mut steps = 0usize;
    while let Some(cid) = cur {
        if steps >= 16 {
            break;
        }
        steps += 1;
        let Some(def) = program.get_class_by_id(cid) else {
            break;
        };
        if let Some(KotlinMetadata::Class(kc)) = kp.metadata(cid).map(|m| &m.metadata) {
            layers.push(&kc.type_parameters);
            if let Some(dexrs_model::Enclosing::Method(enclosing_mid)) =
                program.class_decl(def.ty).map(|d| d.enclosing)
            {
                if let Some(kf) = kp
                    .decl_of_method(enclosing_mid)
                    .and_then(|d| kp.index().function(d))
                {
                    if !kf.type_parameters.is_empty() {
                        layers.push(&kf.type_parameters);
                    }
                }
                cur = program
                    .symbols()
                    .get_method(enclosing_mid)
                    .and_then(|sym| program.class_id(sym.class));
                continue;
            }
            if !kc.flags.is_inner() {
                break;
            }
        } else {
            break;
        }
        let desc = program.symbols().type_desc(def.ty);
        cur = outer_class_from_desc(program, desc);
    }
    TpScope {
        layers,
        values: Some(kp.index().value_classes()),
    }
}

fn outer_class_from_desc(program: &Program<'_>, desc: &str) -> Option<ClassId> {
    let stem = desc.strip_suffix(';')?;
    let (prefix, _) = stem.rsplit_once('$')?;
    let outer = format!("{prefix};");
    let ty = program.symbols().lookup_type(&outer)?;
    program.class_id(ty)
}

/// Converts `KmTypeParameter`s into `KTypeParam`s, dropping Kotlin's implicit `Any?` bound.
#[must_use]
pub(crate) fn km_type_params(
    symbols: &Symbols,
    scope: &TpScope<'_>,
    tps: &[KmTypeParameter],
) -> Vec<KTypeParam> {
    tps.iter()
        .map(|tp| {
            let bounds = tp
                .upper_bounds
                .iter()
                .filter(|b| !is_implicit_any_bound(b))
                .map(|b| km_to_ktype(symbols, scope, b, false, None))
                .collect();
            KTypeParam {
                name: tp.name.as_str().into(),
                variance: km_variance(tp.variance),
                reified: tp.flags.is_reified(),
                bounds,
            }
        })
        .collect()
}

/// Whether `b` is Kotlin's implicit `kotlin/Any?` upper bound on a type parameter.
fn is_implicit_any_bound(b: &KmType) -> bool {
    b.is_nullable()
        && b.arguments.is_empty()
        && matches!(&b.classifier, KmClassifier::Class(n) if n == "kotlin/Any")
}

/// Whether `t` is `kotlin/Any` (implicit class supertype).
#[must_use]
pub(crate) fn is_kotlin_any(t: &KmType) -> bool {
    !t.is_nullable()
        && t.arguments.is_empty()
        && matches!(&t.classifier, KmClassifier::Class(n) if n == "kotlin/Any")
}

/// Whether `t` is `kotlin/Enum` or `kotlin/Annotation` (implicit for enum/annotation classes).
#[must_use]
pub(crate) fn is_implicit_supertype(kind: &KClassKind, t: &KmType) -> bool {
    if is_kotlin_any(t) {
        return true;
    }
    match (&t.classifier, kind) {
        (KmClassifier::Class(n), KClassKind::Enum) if n == "kotlin/Enum" => true,
        (KmClassifier::Class(n), KClassKind::Annotation) if n == "kotlin/Annotation" => true,
        _ => false,
    }
}

/// Converts a `KmType` to `KType`.
///
/// `void_unit`: when `true`, non-null `kotlin/Unit` maps to `JType::Prim(Prim::Void)` (for
/// function return types and function-type returns). When `false`, `kotlin/Unit` uses
/// `Lkotlin/Unit;` when interned so parameter/property types agree with `check_kotlin`.
#[must_use]
pub(crate) fn km_to_ktype(
    symbols: &Symbols,
    scope: &TpScope<'_>,
    km: &KmType,
    void_unit: bool,
    fallback: Option<&JType>,
) -> KType {
    km_to_ktype_at(symbols, scope, km, void_unit, fallback, 0)
}

fn km_to_ktype_at(
    symbols: &Symbols,
    scope: &TpScope<'_>,
    km: &KmType,
    void_unit: bool,
    fallback: Option<&JType>,
    depth: usize,
) -> KType {
    if depth >= MAX_KM_TYPE_DEPTH {
        return fallback_ktype(symbols, fallback, km.is_nullable());
    }
    let nullable = km.is_nullable() && !km.flags.is_definitely_non_null();
    let flexible = km.flexible_type_upper_bound.is_some();

    match &km.classifier {
        KmClassifier::TypeParameter(id) => {
            if let Some(tp) = scope.lookup(*id) {
                KType {
                    ty: JType::TypeVar {
                        owner: JTypeVarOwner::Synth,
                        index: u16::try_from(*id).unwrap_or(0),
                        name: tp.name.as_str().into(),
                    },
                    nullable,
                    flexible,
                    mutable: false,
                    args: Vec::new(),
                    fun_type: None,
                }
            } else {
                // Out-of-scope type parameter (e.g. from an enclosing inlined function on an
                // anonymous class): fall back to the erased JVM type rather than emitting an
                // undeclared `T0`. An unconstrained Kotlin type parameter has upper bound `Any?`,
                // so when erasing to `Object` preserve nullability unless definitely non-null.
                let erased_to_obj = fallback.is_none_or(|f| {
                    f.class_id()
                        .is_some_and(|t| symbols.type_desc(t) == "Ljava/lang/Object;")
                });
                let fb_null =
                    nullable || flexible || (erased_to_obj && !km.flags.is_definitely_non_null());
                fallback_ktype(symbols, fallback, fb_null)
            }
        }
        KmClassifier::TypeAlias(_) => {
            // Type aliases are expanded in `km` when kotlinc writes metadata; if only the
            // alias remains, fall back to the JVM type with Kotlin nullability.
            fallback_ktype(symbols, fallback, nullable || flexible)
        }
        KmClassifier::Class(name) => {
            // Primitives
            if let Some(prim) = kotlin_prim_type(name) {
                return KType {
                    ty: JType::Prim(prim),
                    nullable,
                    flexible,
                    mutable: false,
                    args: Vec::new(),
                    fun_type: None,
                };
            }
            // kotlin/Unit
            if name == "kotlin/Unit" {
                if void_unit && !nullable && !flexible {
                    return KType::not_null(JType::Prim(Prim::Void));
                }
                if let Some(unit_ty) = symbols.lookup_type("Lkotlin/Unit;") {
                    return KType {
                        ty: JType::class(unit_ty),
                        nullable,
                        flexible,
                        mutable: false,
                        args: Vec::new(),
                        fun_type: None,
                    };
                }
                return KType {
                    ty: JType::Prim(Prim::Void),
                    nullable,
                    flexible,
                    mutable: false,
                    args: Vec::new(),
                    fun_type: None,
                };
            }
            // kotlin/Nothing
            if name == "kotlin/Nothing" {
                return KType {
                    ty: JType::TypeVar {
                        owner: JTypeVarOwner::Synth,
                        index: 0,
                        name: "Nothing".into(),
                    },
                    nullable,
                    flexible,
                    mutable: false,
                    args: Vec::new(),
                    fun_type: None,
                };
            }
            // Primitive arrays
            if let Some(prim) = kotlin_prim_array(name) {
                return KType {
                    ty: JType::Array(Box::new(JType::Prim(prim))),
                    nullable,
                    flexible,
                    mutable: false,
                    args: Vec::new(),
                    fun_type: None,
                };
            }
            // Reference array: kotlin/Array<T>
            if name == "kotlin/Array" {
                let elem_arg = km.arguments.first().map_or(KTypeArg::Star, |a| {
                    km_proj_to_karg(symbols, scope, a, depth + 1)
                });
                let elem_jty = match &elem_arg {
                    KTypeArg::Type(t) | KTypeArg::Out(t) | KTypeArg::In(t) => match t.ty {
                        // `kotlin/Array<kotlin/Long>` erases to `[Ljava/lang/Long;`, NOT
                        // `[J` (`LongArray`); keep the boxed element class so the printer
                        // emits `Array<Long>` and type checks match `[Ljava/lang/Long;`.
                        JType::Prim(p) => boxed_prim_jtype(symbols, p),
                        _ => t.ty.clone(),
                    },
                    KTypeArg::Star => object_jtype(symbols),
                };
                return KType {
                    ty: JType::Array(Box::new(elem_jty)),
                    nullable,
                    flexible,
                    mutable: false,
                    args: vec![elem_arg],
                    fun_type: None,
                };
            }
            // Function types: kotlin/FunctionN, kotlin/SuspendFunctionN,
            // kotlin/coroutines/SuspendFunctionN
            if let Some((is_suspend_cls, arity)) = kotlin_function_type(name) {
                if arity.checked_add(1) == Some(km.arguments.len()) {
                    let has_ext_recv = km
                        .annotations
                        .iter()
                        .any(|a| a.class_name == "kotlin/ExtensionFunctionType");
                    let composable = km
                        .annotations
                        .iter()
                        .any(|a| a.class_name == "androidx/compose/runtime/Composable");
                    let suspend = is_suspend_cls || km.flags.is_suspend();
                    let arg_types: Vec<KType> = km
                        .arguments
                        .iter()
                        .enumerate()
                        .map(|(i, p)| {
                            let is_ret = i == arity;
                            match p {
                                KmTypeProjection::Star => KType::nullable(object_jtype(symbols)),
                                KmTypeProjection::Type { type_, .. } => {
                                    km_to_ktype_at(symbols, scope, type_, is_ret, None, depth + 1)
                                }
                            }
                        })
                        .collect();
                    let (receiver, params) = if has_ext_recv && !arg_types.is_empty() {
                        let recv = arg_types.first().cloned();
                        let rest = arg_types
                            .get(1..arity)
                            .map_or_else(Vec::new, <[KType]>::to_vec);
                        (recv, rest)
                    } else {
                        let ps = arg_types
                            .get(..arity)
                            .map_or_else(Vec::new, <[KType]>::to_vec);
                        (None, ps)
                    };
                    let ret = arg_types
                        .get(arity)
                        .cloned()
                        .unwrap_or_else(|| KType::not_null(JType::Prim(Prim::Void)));
                    let jvm_ty = fallback
                        .cloned()
                        .or_else(|| {
                            let desc = format!("Lkotlin/jvm/functions/Function{arity};");
                            symbols.lookup_type(&desc).map(JType::class)
                        })
                        .unwrap_or_else(|| object_jtype(symbols));
                    return KType {
                        ty: jvm_ty,
                        nullable,
                        flexible,
                        mutable: false,
                        args: Vec::new(),
                        fun_type: Some(Box::new(KFunType {
                            receiver,
                            params,
                            ret,
                            suspend,
                            composable,
                        })),
                    };
                }
            }
            // Regular / mapped class types
            let (desc, mutable) = kotlin_class_to_jvm(name);
            let ty_id = symbols.lookup_type(&desc);
            if let Some(t) = unboxed_value(symbols, scope, km, ty_id, fallback, depth) {
                return t;
            }
            let args: Vec<KTypeArg> = km
                .arguments
                .iter()
                .map(|a| km_proj_to_karg(symbols, scope, a, depth + 1))
                .collect();
            let outer = km
                .outer_type
                .as_deref()
                .map(|o| Box::new(km_to_ktype_at(symbols, scope, o, false, None, depth + 1).ty));
            let jty = if let Some(id) = ty_id {
                let jargs: Vec<JTypeArg> = args.iter().map(karg_to_jarg).collect();
                JType::Class {
                    ty: id,
                    args: jargs,
                    outer,
                }
            } else if let Some(fb) = fallback {
                fb.clone()
            } else {
                object_jtype(symbols)
            };
            KType {
                ty: jty,
                nullable,
                flexible,
                mutable,
                args,
                fun_type: None,
            }
        }
    }
}

/// The type of a declaration slot that metadata types as a value class and whose JVM type
/// `fallback` is the class's underlying type: that type, which every use of the slot in the
/// JVM code has (kotlinc passes the value unboxed, so the code holds no trace of the class).
/// Declared as the value class, the slot would fit none of them, and its method would get a
/// mangled name. `None` for any other class, and for a slot that holds the class's own objects
/// (a nullable or generic use), as a suspend function's result over a primitive does.
fn unboxed_value(
    symbols: &Symbols,
    scope: &TpScope<'_>,
    km: &KmType,
    class: Option<TypeId>,
    fallback: Option<&JType>,
    depth: usize,
) -> Option<KType> {
    let slot = fallback?;
    if let JType::Prim(p) = slot {
        // No other class has a primitive slot; `kotlin/UInt` needs no metadata here.
        return (*p != Prim::Void).then(|| KType::not_null(slot.clone()));
    }
    if slot.class_id().is_some() && slot.class_id() == class {
        return None;
    }
    let under = scope.values?.get(&class?)?;
    // The underlying type names the value class's own type parameters, which erase.
    let own = TpScope {
        layers: Vec::new(),
        values: scope.values,
    };
    let mut t = km_to_ktype_at(symbols, &own, under, false, Some(slot), depth + 1);
    if matches!(t.ty, JType::Prim(_)) {
        return None;
    }
    t.nullable |= km.is_nullable();
    Some(t)
}

fn km_proj_to_karg(
    symbols: &Symbols,
    scope: &TpScope<'_>,
    proj: &KmTypeProjection,
    depth: usize,
) -> KTypeArg {
    match proj {
        KmTypeProjection::Star => KTypeArg::Star,
        KmTypeProjection::Type { variance, type_ } => {
            let kt = km_to_ktype_at(symbols, scope, type_, false, None, depth);
            match variance {
                KmVariance::In => KTypeArg::In(kt),
                KmVariance::Out => KTypeArg::Out(kt),
                KmVariance::Invariant => KTypeArg::Type(kt),
            }
        }
    }
}

fn karg_to_jarg(a: &KTypeArg) -> JTypeArg {
    match a {
        KTypeArg::Star => JTypeArg::Any,
        KTypeArg::In(t) => JTypeArg::Super(t.ty.clone()),
        KTypeArg::Out(t) => JTypeArg::Extends(t.ty.clone()),
        KTypeArg::Type(t) => JTypeArg::Type(t.ty.clone()),
    }
}

fn fallback_ktype(symbols: &Symbols, fallback: Option<&JType>, nullable: bool) -> KType {
    let ty = fallback.cloned().unwrap_or_else(|| object_jtype(symbols));
    KType {
        ty,
        nullable,
        flexible: false,
        mutable: false,
        args: Vec::new(),
        fun_type: None,
    }
}

/// `java.lang.Object` as a `JType`, or `JType::Null` if not interned.
#[must_use]
pub(crate) fn object_jtype(symbols: &Symbols) -> JType {
    symbols
        .lookup_type("Ljava/lang/Object;")
        .map_or(JType::Null, JType::class)
}

/// Boxed JVM class `JType` for Kotlin primitive `p` (for `kotlin/Array<Primitive>`), falling
/// back to `java.lang.Object` when the boxed class is not interned.
fn boxed_prim_jtype(symbols: &Symbols, p: Prim) -> JType {
    let desc = match p {
        Prim::Boolean => "Ljava/lang/Boolean;",
        Prim::Byte => "Ljava/lang/Byte;",
        Prim::Short => "Ljava/lang/Short;",
        Prim::Char => "Ljava/lang/Character;",
        Prim::Int => "Ljava/lang/Integer;",
        Prim::Long => "Ljava/lang/Long;",
        Prim::Float => "Ljava/lang/Float;",
        Prim::Double => "Ljava/lang/Double;",
        Prim::Void => "Ljava/lang/Void;",
    };
    symbols
        .lookup_type(desc)
        .map_or_else(|| object_jtype(symbols), JType::class)
}

fn kotlin_prim_type(name: &str) -> Option<Prim> {
    match name {
        "kotlin/Boolean" => Some(Prim::Boolean),
        "kotlin/Byte" => Some(Prim::Byte),
        "kotlin/Short" => Some(Prim::Short),
        "kotlin/Char" => Some(Prim::Char),
        "kotlin/Int" => Some(Prim::Int),
        "kotlin/Long" => Some(Prim::Long),
        "kotlin/Float" => Some(Prim::Float),
        "kotlin/Double" => Some(Prim::Double),
        _ => None,
    }
}

fn kotlin_prim_array(name: &str) -> Option<Prim> {
    match name {
        "kotlin/BooleanArray" => Some(Prim::Boolean),
        "kotlin/ByteArray" => Some(Prim::Byte),
        "kotlin/ShortArray" => Some(Prim::Short),
        "kotlin/CharArray" => Some(Prim::Char),
        "kotlin/IntArray" => Some(Prim::Int),
        "kotlin/LongArray" => Some(Prim::Long),
        "kotlin/FloatArray" => Some(Prim::Float),
        "kotlin/DoubleArray" => Some(Prim::Double),
        _ => None,
    }
}

fn kotlin_function_type(name: &str) -> Option<(bool, usize)> {
    if let Some(rest) = name.strip_prefix("kotlin/Function") {
        return rest.parse::<usize>().ok().map(|n| (false, n));
    }
    if let Some(rest) = name
        .strip_prefix("kotlin/coroutines/SuspendFunction")
        .or_else(|| name.strip_prefix("kotlin/SuspendFunction"))
    {
        return rest.parse::<usize>().ok().map(|n| (true, n));
    }
    None
}

/// Maps a Kotlin metadata class name to `(jvm_descriptor, is_mutable_collection)`.
#[must_use]
pub(crate) fn kotlin_class_to_jvm(name: &str) -> (String, bool) {
    match name {
        "kotlin/Any" => ("Ljava/lang/Object;".to_owned(), false),
        "kotlin/String" => ("Ljava/lang/String;".to_owned(), false),
        "kotlin/CharSequence" => ("Ljava/lang/CharSequence;".to_owned(), false),
        "kotlin/Throwable" => ("Ljava/lang/Throwable;".to_owned(), false),
        "kotlin/Comparable" => ("Ljava/lang/Comparable;".to_owned(), false),
        "kotlin/Cloneable" => ("Ljava/lang/Cloneable;".to_owned(), false),
        "kotlin/Number" => ("Ljava/lang/Number;".to_owned(), false),
        "kotlin/Enum" => ("Ljava/lang/Enum;".to_owned(), false),
        "kotlin/Annotation" => ("Ljava/lang/annotation/Annotation;".to_owned(), false),
        "kotlin/collections/Iterable" => ("Ljava/lang/Iterable;".to_owned(), false),
        "kotlin/collections/MutableIterable" => ("Ljava/lang/Iterable;".to_owned(), true),
        "kotlin/collections/Iterator" => ("Ljava/util/Iterator;".to_owned(), false),
        "kotlin/collections/MutableIterator" => ("Ljava/util/Iterator;".to_owned(), true),
        "kotlin/collections/ListIterator" => ("Ljava/util/ListIterator;".to_owned(), false),
        "kotlin/collections/MutableListIterator" => ("Ljava/util/ListIterator;".to_owned(), true),
        "kotlin/collections/Collection" => ("Ljava/util/Collection;".to_owned(), false),
        "kotlin/collections/MutableCollection" => ("Ljava/util/Collection;".to_owned(), true),
        "kotlin/collections/List" => ("Ljava/util/List;".to_owned(), false),
        "kotlin/collections/MutableList" => ("Ljava/util/List;".to_owned(), true),
        "kotlin/collections/Set" => ("Ljava/util/Set;".to_owned(), false),
        "kotlin/collections/MutableSet" => ("Ljava/util/Set;".to_owned(), true),
        "kotlin/collections/Map" => ("Ljava/util/Map;".to_owned(), false),
        "kotlin/collections/MutableMap" => ("Ljava/util/Map;".to_owned(), true),
        "kotlin/collections/Map.Entry" => ("Ljava/util/Map$Entry;".to_owned(), false),
        "kotlin/collections/MutableMap.MutableEntry" => ("Ljava/util/Map$Entry;".to_owned(), true),
        _ => (crate::class_descriptor(name), false),
    }
}

/// Per-pass cache of accessible supertype method signatures for `override` detection, avoiding
/// repeated supertype BFS walks across methods and properties of the same class.
#[derive(Default)]
pub(crate) struct OverrideCache {
    entries: BTreeMap<TypeId, SuperMethods>,
}

struct SuperMethods {
    implements_cloneable: bool,
    /// `(method_name, raw_params_desc)` declared by accessible supertypes.
    sigs: BTreeSet<(Box<str>, Box<str>)>,
    /// Non-program/non-framework library supertypes checked via `kp.library().declares_method`.
    lib_supers: Vec<TypeId>,
}

impl OverrideCache {
    /// Checks whether instance method `m` of class `class_ty` overrides a method declared by any
    /// supertype (program, framework, or `--kotlin-lib`, plus `kotlin.Any`'s `equals`/`hashCode`/
    /// `toString` and `Cloneable.clone`).
    #[must_use]
    pub(crate) fn is_override_method(
        &mut self,
        program: &Program<'_>,
        kp: &KotlinProgram,
        class_ty: TypeId,
        m: MethodId,
        fuel: &mut Fuel,
    ) -> bool {
        let s = program.symbols();
        let Some(sym) = s.get_method(m) else {
            return false;
        };
        let Some(orig_name) = s.get_string(sym.name) else {
            return false;
        };
        if orig_name.starts_with('<') {
            return false;
        }
        if let Some((cdef, idx)) = program.method_def(m) {
            if cdef
                .methods
                .get(idx)
                .is_some_and(|md| md.access.is_static() || md.access.is_private())
            {
                return false;
            }
        }
        let Some(proto) = s.get_proto(sym.proto) else {
            return false;
        };
        let params: String = proto.params.iter().map(|&t| s.type_desc(t)).collect();
        let full_desc = s.proto_descriptor(sym.proto);
        self.is_override_by_sig(program, kp, class_ty, orig_name, &params, &full_desc, fuel)
    }

    /// Checks whether a method with JVM name `name`, raw parameter descriptors `params` (without
    /// parentheses), and optional full JVM descriptor `full_desc` overrides any supertype member
    /// of `class_ty`.
    #[allow(
        clippy::too_many_arguments,
        reason = "cached supertype override check taking signature parts and fuel"
    )]
    #[must_use]
    pub(crate) fn is_override_by_sig(
        &mut self,
        program: &Program<'_>,
        kp: &KotlinProgram,
        class_ty: TypeId,
        name: &str,
        params: &str,
        full_desc: &str,
        fuel: &mut Fuel,
    ) -> bool {
        if name.starts_with('<') {
            return false;
        }
        // `kotlin.Any` exposes `equals(Object)`, `hashCode()`, `toString()`.
        if matches!(
            (name, params),
            ("equals", "Ljava/lang/Object;") | ("hashCode" | "toString", "")
        ) {
            return true;
        }

        let entry = self
            .entries
            .entry(class_ty)
            .or_insert_with(|| collect_super_methods(program, kp, class_ty, fuel));

        if name == "clone" && params.is_empty() && entry.implements_cloneable {
            return true;
        }
        if entry.sigs.contains(&(name.into(), params.into())) {
            return true;
        }
        if !full_desc.is_empty() {
            let lib = kp.library();
            for &sup in &entry.lib_supers {
                if lib.declares_method(sup, name, full_desc) {
                    return true;
                }
            }
        }
        false
    }
}

fn collect_super_methods(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class_ty: TypeId,
    fuel: &mut Fuel,
) -> SuperMethods {
    let s = program.symbols();
    let object_ty = s.lookup_type("Ljava/lang/Object;");
    let cloneable_ty = s.lookup_type("Ljava/lang/Cloneable;");
    let sub_pkg = s
        .type_desc(class_ty)
        .rsplit_once('/')
        .map_or("", |(p, _)| p);

    let mut visited: BTreeSet<TypeId> = BTreeSet::from([class_ty]);
    let mut queue: VecDeque<TypeId> = VecDeque::new();
    for sup in direct_supertypes(program, kp, class_ty) {
        if visited.insert(sup) {
            queue.push_back(sup);
        }
    }

    let mut implements_cloneable = false;
    let mut sigs: BTreeSet<(Box<str>, Box<str>)> = BTreeSet::new();
    let mut lib_supers: Vec<TypeId> = Vec::new();
    let mut steps = 0usize;

    while let Some(sup) = queue.pop_front() {
        steps += 1;
        if steps > MAX_OVERRIDE_WALK || fuel.consume(1).is_err() {
            break;
        }
        if Some(sup) == cloneable_ty {
            implements_cloneable = true;
        }
        if Some(sup) != object_ty {
            if let Some(def) = program.class(sup) {
                let sup_pkg = s.type_desc(sup).rsplit_once('/').map_or("", |(p, _)| p);
                let same_pkg = sub_pkg == sup_pkg;
                for m in &def.methods {
                    if m.access.is_static()
                        || m.access.is_private()
                        || (m.access.is_synthetic() && !m.access.is_bridge())
                    {
                        continue;
                    }
                    let package_private = !m.access.is_public() && !m.access.is_protected();
                    if package_private && !same_pkg {
                        continue;
                    }
                    let Some(sym) = s.get_method(m.id) else {
                        continue;
                    };
                    let Some(mname) = s.get_string(sym.name) else {
                        continue;
                    };
                    if mname.starts_with('<') {
                        continue;
                    }
                    let mparams: String = s
                        .get_proto(sym.proto)
                        .map(|p| p.params.iter().map(|&t| s.type_desc(t)).collect())
                        .unwrap_or_default();
                    sigs.insert((mname.into(), mparams.into()));
                }
            } else {
                if let Some(fw) = program
                    .framework()
                    .and_then(|set| set.find(s.type_desc(sup)))
                {
                    for m in fw.methods() {
                        let access = AccessFlags(m.access());
                        if access.is_static() || access.is_private() {
                            continue;
                        }
                        let mname = m.name();
                        if mname.starts_with('<') {
                            continue;
                        }
                        let desc = m.descriptor();
                        let mp = desc
                            .strip_prefix('(')
                            .and_then(|d| d.split_once(')'))
                            .map_or("", |(p, _)| p);
                        sigs.insert((mname.into(), mp.into()));
                    }
                }
                lib_supers.push(sup);
                if let Some(KotlinMetadata::Class(kc)) =
                    kp.library().metadata(sup).map(|m| &m.metadata)
                {
                    for f in &kc.functions {
                        if let Some(sig) = &f.signature {
                            let mp = sig
                                .descriptor
                                .strip_prefix('(')
                                .and_then(|d| d.split_once(')'))
                                .map_or("", |(p, _)| p);
                            sigs.insert((sig.name.as_str().into(), mp.into()));
                        }
                    }
                    for p in &kc.properties {
                        for sig in p.getter_signature.iter().chain(p.setter_signature.iter()) {
                            let mp = sig
                                .descriptor
                                .strip_prefix('(')
                                .and_then(|d| d.split_once(')'))
                                .map_or("", |(p, _)| p);
                            sigs.insert((sig.name.as_str().into(), mp.into()));
                        }
                    }
                }
            }
        }
        for next in direct_supertypes(program, kp, sup) {
            if visited.insert(next) {
                queue.push_back(next);
            }
        }
    }

    SuperMethods {
        implements_cloneable,
        sigs,
        lib_supers,
    }
}

fn direct_supertypes(program: &Program<'_>, kp: &KotlinProgram, ty: TypeId) -> Vec<TypeId> {
    if let Some(d) = program.class_decl(ty) {
        return d
            .superclass
            .into_iter()
            .chain(d.interfaces.iter().copied())
            .collect();
    }
    if let Some(KotlinMetadata::Class(kc)) = kp.library().metadata(ty).map(|m| &m.metadata) {
        let s = program.symbols();
        let mut out = Vec::new();
        for sup in &kc.supertypes {
            if let KmClassifier::Class(name) = &sup.classifier {
                let (desc, _) = kotlin_class_to_jvm(name);
                if let Some(sup_ty) = s.lookup_type(&desc) {
                    if !out.contains(&sup_ty) {
                        out.push(sup_ty);
                    }
                }
            }
        }
        return out;
    }
    Vec::new()
}

/// Builds a [`KotlinClassDecl`] header from `KmClass` metadata (without setting `DATA`, `VALUE`,
/// `Object`, `DataObject`, or `Companion` yet — those are validated by their own rows).
#[must_use]
pub(crate) fn build_class_decl(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class: &ClassAst,
    kc: &KmClass,
) -> KotlinClassDecl {
    let s = program.symbols();
    let kind = match kc.flags.kind() {
        Some(KmClassKind::Interface) => {
            if kc.flags.is_fun_interface() {
                KClassKind::FunInterface
            } else {
                KClassKind::Interface
            }
        }
        Some(KmClassKind::EnumClass | KmClassKind::EnumEntry) => KClassKind::Enum,
        Some(KmClassKind::AnnotationClass) => KClassKind::Annotation,
        // `Object` and `CompanionObject` start as `Class` until §4.10's rows validate them.
        _ => KClassKind::Class,
    };
    let mut flags = KFlags::NONE;
    if kc.flags.is_inner() {
        flags = flags.with(KFlags::INNER);
    }
    if kc.flags.is_external() {
        flags = flags.with(KFlags::EXTERNAL);
    }
    let scope = class_tp_scope(program, kp, class.id);
    let type_params = km_type_params(s, &scope, &kc.type_parameters);
    let supertypes = kc
        .supertypes
        .iter()
        .filter(|st| !is_implicit_supertype(&kind, st))
        .map(|st| {
            let mut kt = km_to_ktype(s, &scope, st, false, None);
            // Kotlin forbids variance projections (`in`/`out`) on immediate arguments to a supertype.
            for arg in &mut kt.args {
                let unwrapped = match arg {
                    KTypeArg::In(inner) | KTypeArg::Out(inner) => Some(inner.clone()),
                    _ => None,
                };
                if let Some(inner) = unwrapped {
                    *arg = KTypeArg::Type(inner);
                }
            }
            kt
        })
        .collect();
    let modality = match kind {
        KClassKind::Interface | KClassKind::FunInterface => {
            if kc.flags.modality() == KmModality::Sealed {
                Modality::Sealed
            } else {
                Modality::Abstract
            }
        }
        KClassKind::Enum | KClassKind::Annotation => Modality::Final,
        _ => km_modality(kc.flags.modality()),
    };
    KotlinClassDecl {
        kind,
        modifiers: KModifiers {
            visibility: km_visibility(kc.flags.visibility()),
            modality,
            flags,
            jvm: Vec::new(),
        },
        type_params,
        supertypes,
        primary: None,
        properties: Vec::new(),
        init_order: Vec::new(),
        companion: None,
        locals: Vec::new(),
    }
}

/// Builds a [`KotlinFunDecl`] from a `KmFunction` for method `m`, returning `None` when the
/// JVM parameter list does not match the metadata declaration (e.g. suspend, composable,
/// context params, or value-class mangled).
#[must_use]
pub(crate) fn build_fun_decl(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class: &ClassAst,
    m: &mut MethodAst,
    kf: &KmFunction,
    overrides_cache: &mut OverrideCache,
    fuel: &mut Fuel,
) -> Option<KotlinFunDecl> {
    // Suspend functions are owned by K4; composables by K3.
    if kf.flags.is_suspend() || kp.facts().is_composable(m.id) {
        return None;
    }
    // Context parameters are not modeled on `KotlinFunDecl` yet.
    if !kf.context_parameters.is_empty() {
        return None;
    }
    let has_recv = kf.receiver_parameter_type.is_some();
    let expected_params = usize::from(has_recv) + kf.value_parameters.len();
    if m.params.len() != expected_params {
        return None;
    }
    let s = program.symbols();
    let class_scope = class_tp_scope(program, kp, class.id);
    let fn_scope = class_scope.with(&kf.type_parameters);
    let type_params = fun_type_params(s, &fn_scope, m.access, kf);

    let (receiver, receiver_local, val_offset) = if let Some(r_km) = &kf.receiver_parameter_type {
        let p0 = m.params.first()?;
        let fb = m.body.local(p0.local).map(|d| d.ty.clone());
        let r_kt = km_to_ktype(s, &fn_scope, r_km, false, fb.as_ref());
        (Some(r_kt), Some(p0.local), 1usize)
    } else {
        (None, None, 0usize)
    };

    let mut params = Vec::with_capacity(kf.value_parameters.len());
    for (i, vp) in kf.value_parameters.iter().enumerate() {
        let jp = m.params.get(val_offset + i)?;
        let fb = m.body.local(jp.local).map(|d| d.ty.clone());
        let (vararg, kty) = if let Some(elem) = &vp.vararg_element_type {
            let elem_fb = match &fb {
                Some(JType::Array(e)) => Some((**e).clone()),
                _ => None,
            };
            (
                true,
                km_to_ktype(s, &fn_scope, elem, false, elem_fb.as_ref()),
            )
        } else {
            (
                false,
                km_to_ktype(s, &fn_scope, &vp.type_, false, fb.as_ref()),
            )
        };
        if let Some(ld) = m.body.local_mut(jp.local) {
            if ld.name_hint.as_ref().is_none_or(|h| h.source_rank() > 2) && !vp.name.is_empty() {
                ld.name_hint = Some(NameHint::Metadata(vp.name.as_str().into()));
            }
            if ld.kotlin.is_none() && !vararg {
                ld.kotlin = Some(KLocal {
                    ty: kty.clone(),
                    null: kty.null(),
                    explicit_type: false,
                });
            }
        }
        params.push(KParam {
            local: jp.local,
            name: vp.name.as_str().into(),
            ty: kty,
            default: None,
            vararg,
        });
    }

    let void_unit = m.ret.is_void();
    let ret = km_to_ktype(s, &fn_scope, &kf.return_type, void_unit, Some(&m.ret));

    let mut flags = KFlags::NONE;
    if kf.flags.is_inline() {
        flags = flags.with(KFlags::INLINE);
    }
    if kf.flags.is_infix() {
        flags = flags.with(KFlags::INFIX);
    }
    if kf.flags.is_operator() {
        flags = flags.with(KFlags::OPERATOR);
    }
    if kf.flags.is_tailrec() {
        flags = flags.with(KFlags::TAILREC);
    }
    if kf.flags.is_external() {
        flags = flags.with(KFlags::EXTERNAL);
    }
    let overrides = !m.access.is_static()
        && overrides_cache.is_override_method(program, kp, class.ty, m.id, fuel);
    if overrides {
        flags = flags.with(KFlags::OVERRIDE);
    }

    let is_iface = class.kind.is_interface()
        || class
            .kotlin
            .as_deref()
            .is_some_and(|k| matches!(k.kind, KClassKind::Interface | KClassKind::FunInterface));
    let is_anon_lambda = kf.name == "<anonymous>";
    let mut visibility = km_visibility(kf.flags.visibility());
    if is_anon_lambda && m.access.is_public() {
        // Synthetic lambda metadata (`k = 3`) marks the lambda function `PRIVATE` with name
        // `<anonymous>`, whereas the JVM method in an un-inlined lambda class is `public
        // final invoke(...)` overriding `FunctionN.invoke`.
        visibility = KVisibility::Public;
    }
    let (mut modality, flags) =
        jvm_body_modifiers(m.access, km_modality(kf.flags.modality()), flags);
    if !m.has_no_body()
        && is_iface
        && modality == Modality::Final
        && visibility != KVisibility::Private
    {
        modality = Modality::Open;
    }

    let mut jvm = Vec::new();
    if m.access.is_declared_synchronized() || (m.access.is_synchronized() && m.access.is_native()) {
        jvm.push(dexrs_ast::JvmAnnotation::Synchronized);
    }
    if m.access.is_strict() {
        jvm.push(dexrs_ast::JvmAnnotation::Strictfp);
    }

    let printed_name: Box<str> = if is_anon_lambda {
        s.get_method(m.id)
            .and_then(|sym| s.get_string(sym.name))
            .unwrap_or("invoke")
            .into()
    } else {
        kf.name.as_str().into()
    };

    Some(KotlinFunDecl {
        name: printed_name,
        modifiers: KModifiers {
            visibility,
            modality,
            flags,
            jvm,
        },
        type_params,
        receiver,
        receiver_local,
        params,
        ret,
    })
}

/// Ensures `class.kotlin` is `Some(...)`, initializing it from metadata if present or with
/// `fallback_kind` otherwise.
pub(crate) fn ensure_class_kotlin<'a>(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class: &'a mut ClassAst,
    fallback_kind: KClassKind,
) -> &'a mut KotlinClassDecl {
    if class.kotlin.is_none() {
        let decl = match kp.metadata(class.id).map(|m| &m.metadata) {
            Some(KotlinMetadata::Class(kc)) => build_class_decl(program, kp, class, kc),
            _ => KotlinClassDecl::new(fallback_kind),
        };
        return class.kotlin.insert(Box::new(decl));
    }
    class
        .kotlin
        .get_or_insert_with(|| Box::new(KotlinClassDecl::new(fallback_kind)))
}

/// Returns the metadata properties slice for `class`, if any.
#[must_use]
pub(crate) fn class_km_properties(kp: &KotlinProgram, class: ClassId) -> &[KmProperty] {
    match kp.metadata(class).map(|m| &m.metadata) {
        Some(KotlinMetadata::Class(c)) => &c.properties,
        Some(
            KotlinMetadata::FileFacade(p) | KotlinMetadata::MultiFileClassPart { package: p, .. },
        ) => &p.properties,
        _ => &[],
    }
}

/// Computes Java's `String.hashCode()` over UTF-16 code units (used by `data object` `hashCode`).
#[must_use]
pub(crate) fn java_string_hash(s: &str) -> i32 {
    let mut h: i32 = 0;
    for u in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(i32::from(u));
    }
    h
}

/// Computes the dotted Kotlin fully-qualified name of `ty` as kotlinc hashes it for `data object`
/// (e.g. `fx.kotlin.objects.Screen.Loading`).
#[must_use]
pub(crate) fn printed_fq_name(
    symbols: &Symbols,
    aliases: &dexrs_ast::AliasTable,
    ty: TypeId,
) -> String {
    let mut parts = Vec::new();
    let mut cur = ty;
    let mut pkg = String::new();
    for _ in 0..32 {
        let name = aliases.class_name(symbols, cur);
        parts.push(name.simple.into_owned());
        if let (dexrs_ast::ClassNesting::Member, Some(outer)) = (name.nesting, name.outer) {
            cur = outer;
        } else {
            pkg = name.package.into_owned();
            break;
        }
    }
    parts.reverse();
    let joined = parts.join(".");
    if pkg.is_empty() {
        joined
    } else {
        format!("{pkg}.{joined}")
    }
}

/// Appends `src` locals onto `dst` and returns a mapping `old_idx -> new LocalId`.
pub(crate) fn merge_locals(dst: &mut Vec<LocalDecl>, src: &[LocalDecl]) -> Vec<LocalId> {
    let mut map = Vec::with_capacity(src.len());
    for d in src {
        let idx = dst.len();
        let id = LocalId::from_index(idx).unwrap_or(LocalId(u32::MAX));
        dst.push(d.clone());
        map.push(id);
    }
    map
}

/// Appends only the locals in `src` that are actually referenced or declared inside `expr` onto
/// `dst`, and remaps `expr` in place. Avoids O(D * L) local-table blowup when extracting multiple
/// expressions from one large method.
pub(crate) fn merge_referenced_locals(
    dst: &mut Vec<LocalDecl>,
    src: &[LocalDecl],
    expr: &mut Expr,
) {
    let mut used: BTreeSet<LocalId> = BTreeSet::new();
    collect_all_local_ids_in_expr(expr, &mut used, 0);
    if used.is_empty() {
        return;
    }
    let mut map: Vec<LocalId> = (0..src.len())
        .map(|i| LocalId::from_index(i).unwrap_or(LocalId(u32::MAX)))
        .collect();
    for old_id in used {
        if let Some(d) = src.get(old_id.index()) {
            let new_idx = dst.len();
            let new_id = LocalId::from_index(new_idx).unwrap_or(LocalId(u32::MAX));
            dst.push(d.clone());
            if let Some(slot) = map.get_mut(old_id.index()) {
                *slot = new_id;
            }
        }
    }
    remap_expr_locals(expr, &map);
}

fn collect_all_local_ids_in_expr(expr: &Expr, out: &mut BTreeSet<LocalId>, depth: usize) {
    if depth >= MAX_LOCAL_WALK {
        return;
    }
    match &expr.kind {
        ExprKind::Local(id) => {
            out.insert(*id);
        }
        ExprKind::Lambda { params, body, .. } => {
            out.extend(params.iter().copied());
            match body {
                LambdaBody::Expr(e) => collect_all_local_ids_in_expr(e, out, depth + 1),
                LambdaBody::Block(ss) => collect_all_local_ids_in_stmts(ss, out, depth + 1),
            }
        }
        ExprKind::KLambda(kl) => {
            out.extend(kl.params.iter().map(|p| p.local));
            collect_all_local_ids_in_stmts(&kl.body.stmts, out, depth + 1);
            if let Some(v) = &kl.body.value {
                collect_all_local_ids_in_expr(v, out, depth + 1);
            }
        }
        ExprKind::When(w) => {
            if let Some(subj) = &w.subject {
                collect_all_local_ids_in_expr(&subj.e, out, depth + 1);
                if let Some(b) = subj.binding {
                    out.insert(b);
                }
            }
            for arm in &w.arms {
                for c in &arm.conds {
                    if let WhenCond::Value(e) | WhenCond::In { range: e, .. } = c {
                        collect_all_local_ids_in_expr(e, out, depth + 1);
                    }
                }
                collect_all_local_ids_in_stmts(&arm.body.stmts, out, depth + 1);
                if let Some(v) = &arm.body.value {
                    collect_all_local_ids_in_expr(v, out, depth + 1);
                }
            }
            if let Some(el) = &w.else_ {
                collect_all_local_ids_in_stmts(&el.stmts, out, depth + 1);
                if let Some(v) = &el.value {
                    collect_all_local_ids_in_expr(v, out, depth + 1);
                }
            }
        }
        ExprKind::TryExpr {
            body,
            catches,
            finally,
        } => {
            collect_all_local_ids_in_stmts(&body.stmts, out, depth + 1);
            if let Some(v) = &body.value {
                collect_all_local_ids_in_expr(v, out, depth + 1);
            }
            for c in catches {
                out.insert(c.param);
                collect_all_local_ids_in_stmts(&c.body.stmts, out, depth + 1);
                if let Some(v) = &c.body.value {
                    collect_all_local_ids_in_expr(v, out, depth + 1);
                }
            }
            if let Some(f) = finally {
                collect_all_local_ids_in_stmts(f, out, depth + 1);
            }
        }
        ExprKind::IfExpr { cond, then, else_ } => {
            collect_all_local_ids_in_expr(cond, out, depth + 1);
            collect_all_local_ids_in_stmts(&then.stmts, out, depth + 1);
            if let Some(v) = &then.value {
                collect_all_local_ids_in_expr(v, out, depth + 1);
            }
            collect_all_local_ids_in_stmts(&else_.stmts, out, depth + 1);
            if let Some(v) = &else_.value {
                collect_all_local_ids_in_expr(v, out, depth + 1);
            }
        }
        ExprKind::Run(b) => {
            collect_all_local_ids_in_stmts(&b.stmts, out, depth + 1);
            if let Some(v) = &b.value {
                collect_all_local_ids_in_expr(v, out, depth + 1);
            }
        }
        ExprKind::Remember { keys, calc } => {
            for k in keys {
                collect_all_local_ids_in_expr(k, out, depth + 1);
            }
            collect_all_local_ids_in_stmts(&calc.stmts, out, depth + 1);
            if let Some(v) = &calc.value {
                collect_all_local_ids_in_expr(v, out, depth + 1);
            }
        }
        ExprKind::Elvis { value, default } => {
            collect_all_local_ids_in_expr(value, out, depth + 1);
            match &**default {
                ElvisDefault::Expr(e) | ElvisDefault::Throw(e) | ElvisDefault::Return(Some(e)) => {
                    collect_all_local_ids_in_expr(e, out, depth + 1);
                }
                ElvisDefault::Return(None) | ElvisDefault::Break(_) | ElvisDefault::Continue(_) => {
                }
            }
        }
        ExprKind::StringTemplate(parts) => {
            for p in parts {
                if let TemplatePart::Expr(e) = p {
                    collect_all_local_ids_in_expr(e, out, depth + 1);
                }
            }
        }
        ExprKind::KCall(kc) => {
            if let Some(r) = &kc.recv {
                collect_all_local_ids_in_expr(r, out, depth + 1);
            }
            for a in &kc.args {
                collect_all_local_ids_in_expr(&a.value, out, depth + 1);
            }
        }
        _ => {
            walk::expr_parts(expr, &mut |part| match part {
                walk::Part::Expr(e) => collect_all_local_ids_in_expr(e, out, depth + 1),
                walk::Part::Stmts(ss) => collect_all_local_ids_in_stmts(ss, out, depth + 1),
            });
        }
    }
}

fn collect_all_local_ids_in_stmts(stmts: &[Stmt], out: &mut BTreeSet<LocalId>, depth: usize) {
    if depth >= MAX_LOCAL_WALK {
        return;
    }
    for s in stmts {
        collect_all_local_ids_in_stmt(s, out, depth + 1);
    }
}

fn collect_all_local_ids_in_stmt(stmt: &Stmt, out: &mut BTreeSet<LocalId>, depth: usize) {
    if depth >= MAX_LOCAL_WALK {
        return;
    }
    match stmt {
        Stmt::Declare { local, init } => {
            out.insert(*local);
            if let Some(e) = init {
                collect_all_local_ids_in_expr(e, out, depth + 1);
            }
        }
        Stmt::ForEach {
            var, iter, body, ..
        } => {
            out.insert(*var);
            collect_all_local_ids_in_expr(iter, out, depth + 1);
            collect_all_local_ids_in_stmts(body, out, depth + 1);
        }
        Stmt::ForIn {
            var, range, body, ..
        } => {
            out.insert(*var);
            collect_all_local_ids_in_expr(range, out, depth + 1);
            collect_all_local_ids_in_stmts(body, out, depth + 1);
        }
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
        } => {
            for r in resources {
                out.insert(r.local);
                if let Some(e) = &r.init {
                    collect_all_local_ids_in_expr(e, out, depth + 1);
                }
            }
            collect_all_local_ids_in_stmts(body, out, depth + 1);
            for c in catches {
                out.insert(c.param);
                collect_all_local_ids_in_stmts(&c.body, out, depth + 1);
            }
            if let Some(f) = finally {
                collect_all_local_ids_in_stmts(f, out, depth + 1);
            }
        }
        Stmt::Labeled { stmt: inner, .. } => collect_all_local_ids_in_stmt(inner, out, depth + 1),
        other => {
            walk::stmt_parts(other, &mut |part| match part {
                walk::Part::Expr(e) => collect_all_local_ids_in_expr(e, out, depth + 1),
                walk::Part::Stmts(ss) => collect_all_local_ids_in_stmts(ss, out, depth + 1),
            });
        }
    }
}

fn remap_id(id: &mut LocalId, map: &[LocalId]) {
    if let Some(&new_id) = map.get(id.index()) {
        *id = new_id;
    }
}

/// Remaps every [`LocalId`] inside `stmts` using `map`.
pub(crate) fn remap_stmts_locals(stmts: &mut [Stmt], map: &[LocalId]) {
    remap_stmts_at(stmts, map, 0);
}

fn remap_stmts_at(stmts: &mut [Stmt], map: &[LocalId], depth: usize) {
    if depth >= MAX_LOCAL_WALK {
        return;
    }
    for s in stmts {
        remap_stmt_at(s, map, depth + 1);
    }
}

fn remap_stmt_at(stmt: &mut Stmt, map: &[LocalId], depth: usize) {
    if depth >= MAX_LOCAL_WALK {
        return;
    }
    match stmt {
        Stmt::Declare { local, init } => {
            remap_id(local, map);
            if let Some(e) = init {
                remap_expr_at(e, map, depth + 1);
            }
        }
        Stmt::ForEach {
            var, iter, body, ..
        } => {
            remap_id(var, map);
            remap_expr_at(iter, map, depth + 1);
            remap_stmts_at(body, map, depth + 1);
        }
        Stmt::ForIn {
            var, range, body, ..
        } => {
            remap_id(var, map);
            remap_expr_at(range, map, depth + 1);
            remap_stmts_at(body, map, depth + 1);
        }
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
        } => {
            for r in resources {
                remap_id(&mut r.local, map);
                if let Some(e) = &mut r.init {
                    remap_expr_at(e, map, depth + 1);
                }
            }
            remap_stmts_at(body, map, depth + 1);
            for c in catches {
                remap_id(&mut c.param, map);
                remap_stmts_at(&mut c.body, map, depth + 1);
            }
            if let Some(f) = finally {
                remap_stmts_at(f, map, depth + 1);
            }
        }
        Stmt::Labeled { stmt: inner, .. } => remap_stmt_at(inner, map, depth + 1),
        other => {
            walk::stmt_parts_mut(other, &mut |part| match part {
                walk::PartMut::Expr(e) => remap_expr_at(e, map, depth + 1),
                walk::PartMut::Stmts(ss) => remap_stmts_at(ss, map, depth + 1),
                walk::PartMut::Stmt(s) => remap_stmt_at(s, map, depth + 1),
            });
        }
    }
}

/// Remaps every [`LocalId`] inside `expr` using `map`.
pub(crate) fn remap_expr_locals(expr: &mut Expr, map: &[LocalId]) {
    remap_expr_at(expr, map, 0);
}

fn remap_expr_at(expr: &mut Expr, map: &[LocalId], depth: usize) {
    if depth >= MAX_LOCAL_WALK {
        return;
    }
    match &mut expr.kind {
        ExprKind::Local(id) => remap_id(id, map),
        ExprKind::Lambda { params, body, .. } => {
            for p in params {
                remap_id(p, map);
            }
            match body {
                LambdaBody::Expr(e) => remap_expr_at(e, map, depth + 1),
                LambdaBody::Block(ss) => remap_stmts_at(ss, map, depth + 1),
            }
        }
        ExprKind::KLambda(kl) => {
            for p in &mut kl.params {
                remap_id(&mut p.local, map);
            }
            remap_kblock_at(&mut kl.body, map, depth + 1);
        }
        ExprKind::When(w) => {
            if let Some(subj) = &mut w.subject {
                remap_expr_at(&mut subj.e, map, depth + 1);
                if let Some(b) = &mut subj.binding {
                    remap_id(b, map);
                }
            }
            for arm in &mut w.arms {
                for c in &mut arm.conds {
                    match c {
                        WhenCond::Value(e) | WhenCond::In { range: e, .. } => {
                            remap_expr_at(e, map, depth + 1);
                        }
                        WhenCond::Null | WhenCond::Is { .. } => {}
                    }
                }
                remap_kblock_at(&mut arm.body, map, depth + 1);
            }
            if let Some(el) = &mut w.else_ {
                remap_kblock_at(el, map, depth + 1);
            }
        }
        ExprKind::TryExpr {
            body,
            catches,
            finally,
        } => {
            remap_kblock_at(body, map, depth + 1);
            for c in catches {
                remap_id(&mut c.param, map);
                remap_kblock_at(&mut c.body, map, depth + 1);
            }
            if let Some(f) = finally {
                remap_stmts_at(f, map, depth + 1);
            }
        }
        ExprKind::IfExpr { cond, then, else_ } => {
            remap_expr_at(cond, map, depth + 1);
            remap_kblock_at(then, map, depth + 1);
            remap_kblock_at(else_, map, depth + 1);
        }
        ExprKind::Run(b) => remap_kblock_at(b, map, depth + 1),
        ExprKind::Remember { keys, calc } => {
            for k in keys {
                remap_expr_at(k, map, depth + 1);
            }
            remap_kblock_at(calc, map, depth + 1);
        }
        ExprKind::Elvis { value, default } => {
            remap_expr_at(value, map, depth + 1);
            match &mut **default {
                ElvisDefault::Expr(e) | ElvisDefault::Throw(e) => {
                    remap_expr_at(e, map, depth + 1);
                }
                ElvisDefault::Return(Some(e)) => remap_expr_at(e, map, depth + 1),
                ElvisDefault::Return(None) | ElvisDefault::Break(_) | ElvisDefault::Continue(_) => {
                }
            }
        }
        ExprKind::StringTemplate(parts) => {
            for p in parts {
                if let TemplatePart::Expr(e) = p {
                    remap_expr_at(e, map, depth + 1);
                }
            }
        }
        ExprKind::KCall(kc) => {
            if let Some(r) = &mut kc.recv {
                remap_expr_at(r, map, depth + 1);
            }
            for a in &mut kc.args {
                remap_expr_at(&mut a.value, map, depth + 1);
            }
        }
        _ => {
            walk::expr_parts_mut(expr, &mut |part| match part {
                walk::PartMut::Expr(e) => remap_expr_at(e, map, depth + 1),
                walk::PartMut::Stmts(ss) => remap_stmts_at(ss, map, depth + 1),
                walk::PartMut::Stmt(s) => remap_stmt_at(s, map, depth + 1),
            });
        }
    }
}

fn remap_kblock_at(b: &mut KBlock, map: &[LocalId], depth: usize) {
    if depth >= MAX_LOCAL_WALK {
        return;
    }
    remap_stmts_at(&mut b.stmts, map, depth + 1);
    if let Some(v) = &mut b.value {
        remap_expr_at(v, map, depth + 1);
    }
}

/// Checks whether every free [`LocalId`] read inside `expr` is in `allowed` (locals declared
/// inside nested lambdas / `run` blocks are bound there).
#[must_use]
pub(crate) fn expr_uses_only_locals(expr: &Expr, allowed: &BTreeSet<LocalId>) -> bool {
    let Some(bound) = locals_bound_in(expr) else {
        return false;
    };
    let mut ok = true;
    let w = walk::for_each_expr_in(expr, &mut |e| {
        if let ExprKind::Local(id) = &e.kind {
            if !allowed.contains(id) && !bound.contains(id) {
                ok = false;
            }
        }
    });
    ok && !w.truncated
}

/// The locals `expr` binds itself, so they are not free in it: the parameters of its
/// lambdas and the locals their bodies declare. `None` when a walk is truncated.
fn locals_bound_in(expr: &Expr) -> Option<BTreeSet<LocalId>> {
    let mut bound = BTreeSet::new();
    let mut truncated = false;
    let w = walk::for_each_expr_in(expr, &mut |e| match &e.kind {
        ExprKind::KLambda(kl) => {
            bound.extend(kl.params.iter().map(|p| p.local));
            let w = walk::for_each_stmt(&kl.body.stmts, &mut |st| {
                if let Stmt::Declare { local, .. } = st {
                    bound.insert(*local);
                }
            });
            truncated |= w.truncated;
        }
        ExprKind::Lambda { params, .. } => bound.extend(params.iter().copied()),
        _ => {}
    });
    (!w.truncated && !truncated).then_some(bound)
}

/// Counts occurrences of `Local(target)` in `expr`.
#[must_use]
pub(crate) fn count_local_in_expr(expr: &Expr, target: LocalId) -> Option<usize> {
    let mut n = 0usize;
    let w = walk::for_each_expr_in(expr, &mut |e| {
        if matches!(e.kind, ExprKind::Local(id) if id == target) {
            n = n.saturating_add(1);
        }
    });
    (!w.truncated).then_some(n)
}

/// Counts occurrences of `Local(target)` in `stmts`.
#[must_use]
pub(crate) fn count_local_in_stmts(stmts: &[Stmt], target: LocalId) -> Option<usize> {
    let mut n = 0usize;
    let w = walk::for_each_expr(stmts, &mut |e| {
        if matches!(e.kind, ExprKind::Local(id) if id == target) {
            n = n.saturating_add(1);
        }
    });
    (!w.truncated).then_some(n)
}

/// Collects every `LocalId` referenced in expression positions within `stmts` in a single O(N)
/// walk. Returns `None` if traversal truncated due to depth limit.
#[must_use]
pub(crate) fn collect_used_locals_in_stmts(stmts: &[Stmt]) -> Option<BTreeSet<LocalId>> {
    let mut used = BTreeSet::new();
    let w = walk::for_each_expr(stmts, &mut |e| {
        if let ExprKind::Local(id) = &e.kind {
            used.insert(*id);
        }
    });
    (!w.truncated).then_some(used)
}

/// Replaces every `ExprKind::Local(target)` in `expr` with `replacement.clone()`.
pub(crate) fn substitute_local_in_expr(expr: &mut Expr, target: LocalId, replacement: &Expr) {
    let _ = walk::rewrite_expr_tree(expr, |e| {
        if matches!(e.kind, ExprKind::Local(id) if id == target) {
            let prov = e.prov;
            *e = replacement.clone();
            if e.prov.is_none() {
                e.prov = prov;
            }
            true
        } else {
            false
        }
    });
}

/// Replaces every `ExprKind::Local(target)` in `stmts` with `replacement.clone()`.
pub(crate) fn substitute_local_in_stmts(
    stmts: &mut Vec<Stmt>,
    target: LocalId,
    replacement: &Expr,
) {
    let _ = walk::rewrite_exprs(stmts, |e| {
        if matches!(e.kind, ExprKind::Local(id) if id == target) {
            let prov = e.prov;
            *e = replacement.clone();
            if e.prov.is_none() {
                e.prov = prov;
            }
            true
        } else {
            false
        }
    });
}

/// Visits every expression in the unit (all non-hidden methods, fields, enum constants,
/// primary ctor defaults/delegation, properties, init blocks) and applies `f`, charging `fuel`
/// per member / property / init block and stopping early on fuel exhaustion.
pub(crate) fn rewrite_all_unit_exprs_fuel(
    unit: &mut UnitAst,
    fuel: &mut Fuel,
    f: &mut impl FnMut(&mut Expr) -> bool,
) -> bool {
    let mut changed = false;
    for c in &mut unit.classes {
        if c.hidden
            .as_ref()
            .is_some_and(|h| h.why != HideKind::Anonymous)
        {
            continue;
        }
        if fuel.consume(1).is_err() {
            return changed;
        }
        for k in &mut c.enum_constants {
            for a in &mut k.args {
                changed |= walk::rewrite_expr_tree(a, &mut *f).changed;
            }
        }
        for (_, k) in &mut c.named_enum_constants {
            for a in &mut k.args {
                changed |= walk::rewrite_expr_tree(a, &mut *f).changed;
            }
        }
        for m in &mut c.members {
            match m {
                MemberAst::Method(x) if x.hidden.is_none() => {
                    if fuel.consume(1).is_err() {
                        return changed;
                    }
                    changed |= walk::rewrite_exprs(&mut x.body.stmts, &mut *f).changed;
                    if let Some(kf) = &mut x.kotlin {
                        for p in &mut kf.params {
                            if let Some(d) = &mut p.default {
                                changed |= walk::rewrite_expr_tree(d, &mut *f).changed;
                            }
                        }
                    }
                }
                MemberAst::Synth(x) => {
                    if fuel.consume(1).is_err() {
                        return changed;
                    }
                    changed |= walk::rewrite_exprs(&mut x.body.stmts, &mut *f).changed;
                }
                MemberAst::Field(fl) if fl.hidden.is_none() => {
                    if let Some(init) = &mut fl.init {
                        if fuel.consume(1).is_err() {
                            return changed;
                        }
                        changed |= walk::rewrite_expr_tree(init, &mut *f).changed;
                    }
                }
                _ => {}
            }
        }
        if let Some(kd) = &mut c.kotlin {
            if let Some(p) = &mut kd.primary {
                for param in &mut p.params {
                    if let Some(d) = &mut param.default {
                        changed |= walk::rewrite_expr_tree(d, &mut *f).changed;
                    }
                }
                if let Some(deleg) = &mut p.delegation {
                    for a in deleg {
                        changed |= walk::rewrite_expr_tree(a, &mut *f).changed;
                    }
                }
            }
            for prop in &mut kd.properties {
                if fuel.consume(1).is_err() {
                    return changed;
                }
                if let Some(init) = &mut prop.init {
                    changed |= walk::rewrite_expr_tree(init, &mut *f).changed;
                }
                if let Some(del) = &mut prop.delegate {
                    changed |= walk::rewrite_expr_tree(del, &mut *f).changed;
                }
                if let Some(gb) = &mut prop.get_body {
                    changed |= walk::rewrite_exprs(&mut gb.stmts, &mut *f).changed;
                }
                if let Some(sb) = &mut prop.set_body {
                    changed |= walk::rewrite_exprs(&mut sb.stmts, &mut *f).changed;
                }
            }
            for item in &mut kd.init_order {
                if let KInit::Block(stmts) = item {
                    if fuel.consume(1).is_err() {
                        return changed;
                    }
                    changed |= walk::rewrite_exprs(stmts, &mut *f).changed;
                }
            }
        }
    }
    changed
}

/// Inserts `prop` into `class.kotlin.properties` at position `pos` (clamped to `len()`),
/// updating every `PropertyId { class: cid, index }`, `PrimaryCtor::property`, `KInit::Property`,
/// and `KotlinHide::{Accessor, Delegate, Annotations}` across `unit` whose index was `>= pos`.
///
/// When appending at the end (`pos == old_len`), no existing `PropertyId` can have `index >= pos`,
/// so the unit-wide reindexing walk is skipped in O(1).
pub(crate) fn insert_property_at(
    unit: &mut UnitAst,
    cid: ClassId,
    target_pos: usize,
    prop: PropertyAst,
    fuel: &mut Fuel,
) -> u32 {
    let (pos, needs_reindex) = {
        let Some(c) = unit.class_mut(cid) else {
            return 0;
        };
        let Some(kd) = c.kotlin.as_deref_mut() else {
            return 0;
        };
        let old_len = kd.properties.len();
        let pos = target_pos.min(old_len);
        kd.properties.insert(pos, prop);
        let pos_u32 = u32::try_from(pos).unwrap_or(u32::MAX);
        if pos == old_len {
            return pos_u32;
        }
        if let Some(primary) = &mut kd.primary {
            for i in primary.property.iter_mut().flatten() {
                if *i >= pos_u32 {
                    *i = i.saturating_add(1);
                }
            }
        }
        for init in &mut kd.init_order {
            if let KInit::Property(i) = init {
                if *i >= pos_u32 {
                    *i = i.saturating_add(1);
                }
            }
        }
        (pos_u32, true)
    };

    if !needs_reindex {
        return pos;
    }

    // Reindexing requires a full unit walk to preserve AST consistency; charge fuel for it
    // (without skipping reindexing mid-way, which would leave stale `PropertyId` indices).
    let member_cost: u64 = unit
        .classes
        .iter()
        .map(|c| c.members.len() as u64 + 1)
        .sum();
    let _ = fuel.consume(member_cost);
    let mut unlimited = Fuel::new(u64::MAX);
    let _ = rewrite_all_unit_exprs_fuel(unit, &mut unlimited, &mut |e| {
        match &mut e.kind {
            ExprKind::PropertyRead {
                prop: PropRef::Kotlin(pid),
                ..
            }
            | ExprKind::CallableRef {
                target: RefTarget::Property(PropRef::Kotlin(pid)),
                ..
            } if pid.class == cid && pid.index >= pos => {
                pid.index = pid.index.saturating_add(1);
                return true;
            }
            _ => {}
        }
        false
    });
    for c in &mut unit.classes {
        for m in &mut c.members {
            let hidden = match m {
                MemberAst::Field(f) => &mut f.hidden,
                MemberAst::Method(x) => &mut x.hidden,
                MemberAst::Class(_) | MemberAst::Synth(_) => continue,
            };
            if let Some(h) = hidden {
                match &mut h.why {
                    HideKind::Kotlin(
                        KotlinHide::Accessor(pid)
                        | KotlinHide::Delegate(pid)
                        | KotlinHide::Annotations(pid),
                    ) if pid.class == cid && pid.index >= pos => {
                        pid.index = pid.index.saturating_add(1);
                    }
                    _ => {}
                }
            }
        }
    }
    pos
}

/// Finds the existing index in `kd.properties` for a property matching `name`, `field`, or
/// `getter`/`setter`.
#[must_use]
pub(crate) fn find_property_slot(
    kd: &KotlinClassDecl,
    name: &str,
    field: Option<dexrs_model::FieldId>,
    getter: Option<MethodId>,
) -> Option<u32> {
    kd.properties
        .iter()
        .position(|p| {
            &*p.name == name
                || (field.is_some() && p.field == field)
                || (getter.is_some() && p.getter == getter)
        })
        .and_then(|i| u32::try_from(i).ok())
}

/// Builds a `name -> first_meta_idx` lookup map for `km_props` once per class so slot lookups
/// avoid repeated linear scans over `km_props`.
#[must_use]
pub(crate) fn km_prop_index(km_props: &[KmProperty]) -> BTreeMap<&str, usize> {
    let mut map = BTreeMap::new();
    for (i, kp) in km_props.iter().enumerate() {
        map.entry(kp.name.as_str()).or_insert(i);
    }
    map
}

/// Computes the insertion position in `kd.properties` for metadata property `meta_idx` using a
/// precomputed [`km_prop_index`] map. Scanning backwards returns `kd.properties.len()` in O(log P)
/// on the common in-order append path.
#[must_use]
pub(crate) fn target_property_slot_indexed(
    kd: &KotlinClassDecl,
    index: &BTreeMap<&str, usize>,
    meta_idx: usize,
) -> usize {
    for (i, p) in kd.properties.iter().enumerate().rev() {
        if index.get(&*p.name).is_some_and(|&mi| mi < meta_idx) {
            return i + 1;
        }
    }
    0
}

/// Returns whether a property access expression `PropertyId` is safe to build for cross-unit
/// calls into `target_class`.
#[must_use]
pub(crate) fn is_kotlin_class_in_kotlin_unit(
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    class: ClassId,
) -> bool {
    facts
        .plan
        .unit_of(class)
        .is_some_and(|u| planned.units.is_kotlin_unit(u))
}

/// Builds a `PropertyId` for `(class, index)`.
#[must_use]
pub(crate) const fn prop_id(class: ClassId, index: u32) -> PropertyId {
    PropertyId { class, index }
}

/// Builds a `HiddenReason` with `why` and `absorbed_by: Some(by)`.
#[must_use]
pub(crate) const fn hidden_by(why: HideKind, by: dexrs_ast::MemberKey) -> dexrs_ast::HiddenReason {
    dexrs_ast::HiddenReason {
        why,
        absorbed_by: Some(by),
    }
}

/// Returns whether `ir` has any exception handler block (`Op::Exception`).
#[must_use]
pub(crate) fn ir_has_handlers(ir: &dexrs_ir::MethodIr) -> bool {
    ir.insts
        .iter()
        .any(|i| matches!(i.op, dexrs_ir::Op::Exception { .. }))
}

/// Specialises a raw collection constructor initialiser (`ArrayList<Any?>() as MutableList<*>`
/// or `HashMap<Any?, Any?>()`) to match a generic property's declared `KType` arguments (e.g.
/// `ArrayList<String>()`, `HashMap<String, Int>()`). Bytecode-identical because type arguments
/// are erased on the JVM.
pub(crate) fn specialise_raw_collection_init(
    program: &Program<'_>,
    expr: &mut Expr,
    prop_ty: &KType,
) {
    if prop_ty.args.is_empty() || prop_ty.fun_type.is_some() {
        return;
    }
    let Some(prop_cls) = prop_ty.ty.class_id() else {
        return;
    };
    let concrete_jargs: Option<Vec<JTypeArg>> = prop_ty
        .args
        .iter()
        .map(|a| match a {
            KTypeArg::Type(t) if !t.nullable && !t.flexible && t.fun_type.is_none() => {
                Some(JTypeArg::Type(t.ty.clone()))
            }
            _ => None,
        })
        .collect();
    let Some(jargs) = concrete_jargs else {
        return;
    };
    let s = program.symbols();
    // Unwrap a redundant widening `Cast` from a raw `New` to `prop_cls` (kotlinc compiles
    // `mutableListOf<T>()` to `(List) new ArrayList()`).
    let unwrapped = match &expr.kind {
        ExprKind::Cast { ty, e } if ty.class_id() == Some(prop_cls) => match &e.kind {
            ExprKind::New {
                ty: JType::Class {
                    ty: new_ty, args, ..
                },
                ..
            } if args.is_empty()
                && raw_collection_arity(s.type_desc(*new_ty)) == Some(jargs.len())
                && program.is_subtype(*new_ty, prop_cls) == dexrs_model::Subtype::Yes =>
            {
                Some((**e).clone())
            }
            _ => None,
        },
        _ => None,
    };
    if let Some(inner) = unwrapped {
        *expr = inner;
    }
    if let ExprKind::New {
        ty: JType::Class {
            ty: new_ty, args, ..
        },
        ..
    } = &mut expr.kind
    {
        if args.is_empty()
            && (*new_ty == prop_cls
                || (raw_collection_arity(s.type_desc(*new_ty)) == Some(jargs.len())
                    && program.is_subtype(*new_ty, prop_cls) == dexrs_model::Subtype::Yes))
        {
            *args = jargs;
            expr.ty = JType::Class {
                ty: *new_ty,
                args: args.clone(),
                outer: None,
            };
        }
    }
}

/// If `bridge_id` on `class_ty` is a JVM synthetic bridge (`ACC_BRIDGE`) whose single-block
/// DEX IR delegates directly to another non-bridge instance method `target` on `class_ty` with
/// the same name and arity (casting/unboxing parameters and optionally boxing the return value),
/// returns `Some(target)`.
#[must_use]
pub(crate) fn generic_bridge_target(
    program: &Program<'_>,
    facts: &UnitFacts<'_>,
    class_ty: TypeId,
    bridge_id: MethodId,
) -> Option<MethodId> {
    use dexrs_ir::{Def, InvokeKind, InvokeTarget, Op, Terminator, ValueId};

    let s = program.symbols();
    let bsym = s.get_method(bridge_id)?;
    let bname = s.get_string(bsym.name)?;
    let ir = facts.ir(bridge_id)?;
    if ir.blocks.len() != 1 || ir_has_handlers(&ir) {
        return None;
    }
    let blk = ir.blocks.first()?;
    if !blk.catches.is_empty() {
        return None;
    }
    let this_val = *ir.params.first()?;

    let is_unbox = |m: MethodId| -> bool {
        let sym = s.method(m);
        let cls = s.type_desc(sym.class);
        let mn = s.get_string(sym.name).unwrap_or("");
        matches!(
            (cls, mn),
            (
                "Ljava/lang/Number;"
                    | "Ljava/lang/Integer;"
                    | "Ljava/lang/Long;"
                    | "Ljava/lang/Short;"
                    | "Ljava/lang/Byte;"
                    | "Ljava/lang/Float;"
                    | "Ljava/lang/Double;",
                "intValue"
                    | "longValue"
                    | "shortValue"
                    | "byteValue"
                    | "floatValue"
                    | "doubleValue"
            ) | ("Ljava/lang/Boolean;", "booleanValue")
                | ("Ljava/lang/Character;", "charValue")
        )
    };
    let is_box = |m: MethodId| -> bool {
        let sym = s.method(m);
        let cls = s.type_desc(sym.class);
        let mn = s.get_string(sym.name).unwrap_or("");
        mn == "valueOf"
            && matches!(
                cls,
                "Ljava/lang/Integer;"
                    | "Ljava/lang/Long;"
                    | "Ljava/lang/Short;"
                    | "Ljava/lang/Byte;"
                    | "Ljava/lang/Float;"
                    | "Ljava/lang/Double;"
                    | "Ljava/lang/Boolean;"
                    | "Ljava/lang/Character;"
            )
    };
    let peel_cast_or_unbox = |mut v: ValueId| -> ValueId {
        for _ in 0..8 {
            let Some(op) = crate::plan::shape::def_op(&ir, v) else {
                break;
            };
            match op {
                Op::CheckCast { obj, .. } => v = *obj,
                Op::Invoke {
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } if is_unbox(*m) => {
                    let ops = ir.operands_of(*args);
                    if let Some(&recv) = ops.first() {
                        v = recv;
                    } else {
                        break;
                    }
                }
                _ => break,
            }
        }
        v
    };

    let mut found: Option<(MethodId, Option<ValueId>)> = None;
    for (inst_idx, inst) in ir.insts.iter().enumerate() {
        match inst.op {
            Op::CheckCast { .. } | Op::Const { .. } | Op::Phi { .. } => {}
            Op::Invoke {
                kind: InvokeKind::Virtual,
                target: InvokeTarget::Method(m),
                ..
            } if is_unbox(m) => {}
            Op::Invoke {
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(m),
                ..
            } if is_box(m) => {}
            Op::Invoke {
                kind: InvokeKind::Virtual | InvokeKind::Direct | InvokeKind::Interface,
                target: InvokeTarget::Method(target),
                args,
                ..
            } => {
                if found.is_some() || target == bridge_id {
                    return None;
                }
                let tsym = s.get_method(target)?;
                if tsym.class != class_ty || s.get_string(tsym.name)? != bname {
                    return None;
                }
                let ops = ir.operands_of(args);
                if ops.len() != ir.params.len() || ops.first().copied() != Some(this_val) {
                    return None;
                }
                for (op_v, param_v) in ops.iter().skip(1).zip(ir.params.iter().skip(1)) {
                    if peel_cast_or_unbox(*op_v) != *param_v {
                        return None;
                    }
                }
                let dst = ir.values.iter().enumerate().find_map(|(vi, vd)| {
                    matches!(vd.def, Def::Inst(id) if id.0 as usize == inst_idx)
                        .then_some(ValueId(vi as u32))
                });
                found = Some((target, dst));
            }
            _ => return None,
        }
    }

    let (target, call_dst) = found?;
    match blk.term {
        Terminator::Return(None) => {
            if call_dst.is_some() {
                return None;
            }
        }
        Terminator::Return(Some(rv)) => {
            let mut cur = rv;
            for _ in 0..4 {
                if Some(cur) == call_dst {
                    break;
                }
                let Some(op) = crate::plan::shape::def_op(&ir, cur) else {
                    break;
                };
                match op {
                    Op::CheckCast { obj, .. } => cur = *obj,
                    Op::Invoke {
                        kind: InvokeKind::Static,
                        target: InvokeTarget::Method(m),
                        args,
                        ..
                    } if is_box(*m) => {
                        let ops = ir.operands_of(*args);
                        if let Some(&arg0) = ops.first() {
                            cur = arg0;
                        } else {
                            break;
                        }
                    }
                    _ => break,
                }
            }
            if Some(cur) != call_dst {
                return None;
            }
        }
        _ => return None,
    }
    Some(target)
}

fn raw_collection_arity(desc: &str) -> Option<usize> {
    match desc {
        "Ljava/util/ArrayList;"
        | "Ljava/util/LinkedList;"
        | "Ljava/util/HashSet;"
        | "Ljava/util/LinkedHashSet;"
        | "Ljava/util/TreeSet;" => Some(1),
        "Ljava/util/HashMap;" | "Ljava/util/LinkedHashMap;" | "Ljava/util/TreeMap;" => Some(2),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::km::{
        KmClassifier, KmJvmPropertyFlags, KmProperty, KmPropertyAccessorAttributes,
        KmPropertyAccessorFlags, KmPropertyFlags, KmType, KmTypeFlags,
    };

    fn mk_km_type(cls_name: String) -> KmType {
        KmType {
            flags: KmTypeFlags(0),
            classifier: KmClassifier::Class(cls_name),
            arguments: Vec::new(),
            abbreviated_type: None,
            outer_type: None,
            flexible_type_upper_bound: None,
            is_raw: false,
            annotations: Vec::new(),
        }
    }

    #[test]
    fn km_to_ktype_usize_max_function_arity_does_not_panic() {
        let symbols = Symbols::default();
        let scope = TpScope::default();
        for cls_name in [
            format!("kotlin/Function{}", usize::MAX),
            format!("kotlin/SuspendFunction{}", usize::MAX),
            format!("kotlin/coroutines/SuspendFunction{}", usize::MAX),
        ] {
            let km = mk_km_type(cls_name);
            let kty = km_to_ktype(&symbols, &scope, &km, false, None);
            assert!(
                kty.fun_type.is_none(),
                "overflowing function arity must not be classified as KFunType"
            );
        }
    }

    /// A slot that metadata types as a value class has the JVM type it holds: the underlying
    /// type, which the body uses, but the class itself where the slot holds its objects.
    #[test]
    fn unboxed_value_class_slots_take_their_jvm_type() {
        let mut symbols = Symbols::default();
        let class = symbols.intern_type("La/Name;").expect("type");
        let string = symbols.intern_type("Ljava/lang/String;").expect("type");
        let object = symbols.intern_type("Ljava/lang/Object;").expect("type");
        let values = BTreeMap::from([(class, mk_km_type("kotlin/String".to_owned()))]);
        let scope = TpScope {
            layers: Vec::new(),
            values: Some(&values),
        };
        let km = mk_km_type("a/Name".to_owned());
        let slot = |t: JType| km_to_ktype(&symbols, &scope, &km, false, Some(&t));
        assert_eq!(slot(JType::LONG), KType::not_null(JType::LONG));
        assert_eq!(slot(JType::class(string)).ty, JType::class(string));
        assert_eq!(slot(JType::class(class)).ty, JType::class(class));
        // A primitive in an `Object` slot is boxed: a suspend function's result.
        let values = BTreeMap::from([(class, mk_km_type("kotlin/Long".to_owned()))]);
        let scope = TpScope {
            layers: Vec::new(),
            values: Some(&values),
        };
        let boxed = km_to_ktype(&symbols, &scope, &km, true, Some(&JType::class(object)));
        assert_eq!(boxed.ty, JType::class(class));
    }

    #[test]
    fn target_property_slot_indexed_and_append_scale_linearly() {
        let count = 1_000usize;
        let km_props: Vec<KmProperty> = (0..count)
            .map(|i| KmProperty {
                flags: KmPropertyFlags(518),
                name: format!("p{i}"),
                getter: KmPropertyAccessorAttributes {
                    flags: KmPropertyAccessorFlags(6),
                    annotations: Vec::new(),
                },
                setter: None,
                type_parameters: Vec::new(),
                receiver_parameter_type: None,
                companion_extension_receiver_type: None,
                extension_receiver_parameter_annotations: Vec::new(),
                context_parameters: Vec::new(),
                setter_parameter: None,
                return_type: mk_km_type("kotlin/Int".to_owned()),
                version_requirements: Vec::new(),
                compiler_plugin_data: Vec::new(),
                annotations: Vec::new(),
                backing_field_annotations: Vec::new(),
                delegate_field_annotations: Vec::new(),
                jvm_flags: KmJvmPropertyFlags(0),
                field_signature: None,
                getter_signature: None,
                setter_signature: None,
                synthetic_method_for_annotations: None,
                synthetic_method_for_delegate: None,
            })
            .collect();
        let index = km_prop_index(&km_props);
        let cid = ClassId(0);
        let mut cls = ClassAst::new(cid, TypeId(0), AccessFlags::PUBLIC);
        cls.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Class)));
        let mut unit = UnitAst::new(cid, vec![cls]);
        let mut fuel = Fuel::new(100_000);

        for (i, kp) in km_props.iter().enumerate() {
            let pos = {
                let kd = unit.class(cid).and_then(|c| c.kotlin.as_deref());
                kd.map_or(0, |d| target_property_slot_indexed(d, &index, i))
            };
            assert_eq!(pos, i);
            let prop = PropertyAst {
                name: kp.name.as_str().into(),
                ty: KType::not_null(JType::INT),
                mutable: false,
                field: None,
                getter: None,
                setter: None,
                setter_access: None,
                lateinit: false,
                constant: false,
                jvm_field: false,
                init: None,
                delegate: None,
                get_body: None,
                set_body: None,
                annotations: Vec::new(),
                modifiers: KModifiers::default(),
            };
            let inserted = insert_property_at(&mut unit, cid, pos, prop, &mut fuel);
            assert_eq!(inserted as usize, i);
        }
        // Appending at end must never charge reindexing fuel!
        assert_eq!(fuel.remaining(), 100_000);
        assert_eq!(
            unit.class(cid)
                .and_then(|c| c.kotlin.as_deref())
                .map(|d| d.properties.len()),
            Some(count)
        );
    }
}
