//! From the protobuf messages of [`schema`](crate::schema) to the declarations of
//! [`km`](crate::km): what kotlin-metadata-jvm's `Readers.kt`, its JVM extensions
//! (`JvmMetadataExtensions`) and the compiler's `JvmProtoBufUtil` do when they read
//! metadata.
//!
//! - A type is given inline or as an index into the type table of the class, package
//!   or lambda. A table entry at or after `first_nullable` is nullable.
//! - A type parameter referred to by name is looked up by its string index among the
//!   type parameters of the enclosing declarations, innermost first.
//! - A version requirement is an index into the table of the class or package; a
//!   lambda has none. A missing requirement is an error, unless the metadata is older
//!   than 1.4, whose tables were written wrongly.
//! - A JVM signature that the metadata does not give in full is computed from the
//!   Kotlin types the way the compiler's `ClassMapperLite` maps them, and is absent
//!   when a type is not a class type.
//!
//! Types are read recursively, at most [`MAX_TYPE_DEPTH`] levels deep and at most
//! [`MAX_TYPES`] in all, so a type table whose entries refer to each other cannot make
//! decoding loop or blow up.

use std::collections::HashMap;

use crate::error::{Error, Result};
use crate::km::{
    JvmFieldSignature, JvmMethodSignature, KmAnnotation, KmAnnotationArgument, KmClass,
    KmClassFlags, KmClassifier, KmCompilerPluginData, KmConstructor, KmConstructorFlags,
    KmContract, KmEffect, KmEffectExpression, KmEffectExpressionFlags, KmEnumEntry,
    KmFlexibleTypeUpperBound, KmFunction, KmFunctionFlags, KmJvmClassFlags, KmJvmPropertyFlags,
    KmLambda, KmPackage, KmProperty, KmPropertyAccessorAttributes, KmPropertyAccessorFlags,
    KmPropertyFlags, KmType, KmTypeAlias, KmTypeAliasFlags, KmTypeFlags, KmTypeParameter,
    KmTypeParameterFlags, KmTypeProjection, KmValueParameter, KmValueParameterFlags, KmVariance,
    KmVersion, KmVersionRequirement, KmVersionRequirementLevel, KmVersionRequirementVersionKind,
    MAX_TYPE_DEPTH, MAX_TYPES,
};
use crate::names::JvmNameResolver;
use crate::schema::{
    MAX_DECODED_SIZE, PbAnnotation, PbAnnotationValue, PbClass, PbCompilerPluginData,
    PbConstructor, PbContract, PbExpression, PbFunction, PbJvmMethodSignature, PbPackage,
    PbProjection, PbProperty, PbType, PbTypeAlias, PbTypeParameter, PbTypeTable, PbValueParameter,
    PbValueType, PbVersionRequirement, PbVersionRequirementTable,
};

/// The JVM module name of metadata that names none (`JvmProtoBufUtil.DEFAULT_MODULE_NAME`).
pub const DEFAULT_MODULE_NAME: &str = "main";

/// The JVM descriptor of a Kotlin class name: what the compiler's `ClassMapperLite`
/// maps it to when it computes a signature the metadata leaves out.
///
/// Built-in classes map to their JVM counterparts (`kotlin/Int` to `I`,
/// `kotlin/IntArray` to `[I`, `kotlin/Unit` to `V`, `kotlin/collections/List` and
/// `kotlin/collections/MutableList` to `Ljava/util/List;`, `kotlin/Function3` to
/// `Lkotlin/jvm/functions/Function3;`, `kotlin/Int.Companion` to
/// `Lkotlin/jvm/internal/IntCompanionObject;`); any other class to `L`, its name with
/// every `.` replaced by `$`, and `;`.
#[must_use]
pub fn class_descriptor(class_name: &str) -> String {
    if let Some(d) = class_name
        .strip_prefix("kotlin/")
        .and_then(builtin_descriptor)
    {
        return d;
    }
    format!("L{};", class_name.replace('.', "$"))
}

/// `ClassMapperLite`'s table, for the part of a class name after `kotlin/`.
fn builtin_descriptor(name: &str) -> Option<String> {
    const PRIMITIVES: [(&str, &str); 8] = [
        ("Boolean", "Z"),
        ("Char", "C"),
        ("Byte", "B"),
        ("Short", "S"),
        ("Int", "I"),
        ("Float", "F"),
        ("Long", "J"),
        ("Double", "D"),
    ];
    const JAVA_LANG: [&str; 7] = [
        "String",
        "CharSequence",
        "Throwable",
        "Cloneable",
        "Number",
        "Comparable",
        "Enum",
    ];
    const JAVA_UTIL: [&str; 6] = [
        "Iterator",
        "Collection",
        "List",
        "Set",
        "Map",
        "ListIterator",
    ];
    // Boolean has a companion too, but the compiler leaves it out of this list.
    const COMPANIONS: [&str; 9] = [
        "Char", "Byte", "Short", "Int", "Float", "Long", "Double", "String", "Enum",
    ];
    let object = |internal: &str| Some(format!("L{internal};"));
    for (kotlin, jvm) in PRIMITIVES {
        if name == kotlin {
            return Some(jvm.to_owned());
        }
        if name.strip_suffix("Array") == Some(kotlin) {
            return Some(format!("[{jvm}"));
        }
    }
    match name {
        "Unit" => return Some("V".to_owned()),
        "Any" => return object("java/lang/Object"),
        "Nothing" => return object("java/lang/Void"),
        "Annotation" => return object("java/lang/annotation/Annotation"),
        "collections/Iterable" | "collections/MutableIterable" => {
            return object("java/lang/Iterable");
        }
        "collections/Map.Entry" | "collections/MutableMap.MutableEntry" => {
            return object("java/util/Map$Entry");
        }
        _ => {}
    }
    if JAVA_LANG.contains(&name) {
        return object(&format!("java/lang/{name}"));
    }
    if let Some(c) = name.strip_prefix("collections/") {
        let c = c.strip_prefix("Mutable").unwrap_or(c);
        if JAVA_UTIL.contains(&c) {
            return object(&format!("java/util/{c}"));
        }
    }
    if let Some(n) = name.strip_prefix("Function").and_then(function_arity) {
        return object(&format!("kotlin/jvm/functions/Function{n}"));
    }
    if name
        .strip_prefix("reflect/KFunction")
        .and_then(function_arity)
        .is_some()
    {
        return object("kotlin/reflect/KFunction");
    }
    if let Some(c) = name.strip_suffix(".Companion") {
        if COMPANIONS.contains(&c) {
            return object(&format!("kotlin/jvm/internal/{c}CompanionObject"));
        }
    }
    None
}

/// The arity of `FunctionN` and `KFunctionN` that the compiler's table lists: 0 to 22,
/// written without leading zeros.
fn function_arity(digits: &str) -> Option<u32> {
    let n: u32 = digits.parse().ok()?;
    (n <= 22 && n.to_string() == digits).then_some(n)
}

/// A type and whether the type table makes it nullable.
type TypeRef<'p> = (&'p PbType, bool);

/// Where a type read inside another type goes.
#[derive(Clone, Copy)]
enum TypeSlot {
    /// A type argument with this variance.
    Argument(KmVariance),
    /// The abbreviated type.
    Abbreviated,
    /// The outer type.
    Outer,
    /// The flexible upper bound.
    FlexibleUpperBound,
}

/// The type parameters in scope: a declaration's own, then its parents'.
struct Scope<'s> {
    params: &'s [PbTypeParameter],
    /// The ids of `params` by the string index of their names, built for declarations
    /// with more than [`Scope::LINEAR`] type parameters; the last declaration of a name
    /// wins, as in Kotlin's map.
    by_name: Option<HashMap<i32, Option<i32>>>,
    parent: Option<&'s Scope<'s>>,
}

impl<'s> Scope<'s> {
    const ROOT: Scope<'static> = Scope {
        params: &[],
        by_name: None,
        parent: None,
    };

    /// Up to this many type parameters, a lookup scans them.
    const LINEAR: usize = 8;

    fn new(params: &'s [PbTypeParameter], parent: Option<&'s Scope<'s>>) -> Self {
        let by_name = (params.len() > Self::LINEAR).then(|| {
            params
                .iter()
                .filter_map(|p| p.name.map(|name| (name, p.id)))
                .collect()
        });
        Self {
            params,
            by_name,
            parent,
        }
    }

    /// The id of the type parameter whose name has string index `name`. Within one
    /// declaration the last one wins, as Kotlin's map keeps the last.
    fn id_of(&self, name: i32) -> Option<i32> {
        let mut scope = Some(self);
        while let Some(s) = scope {
            let found = match &s.by_name {
                Some(map) => map.get(&name).copied(),
                None => s
                    .params
                    .iter()
                    .rev()
                    .find(|p| p.name == Some(name))
                    .map(|p| p.id),
            };
            if let Some(id) = found {
                return id;
            }
            scope = s.parent;
        }
        None
    }
}

/// Reads the class `class`, building at most `budget` bytes (see
/// [`MAX_DECODED_SIZE`]).
pub(crate) fn read_class(
    class: &PbClass,
    names: &JvmNameResolver<'_>,
    ignore_unknown_requirements: bool,
    budget: usize,
) -> Result<KmClass> {
    let mut r = Reader::new(
        names,
        class.type_table.as_ref(),
        class.version_requirement_table.as_ref(),
        ignore_unknown_requirements,
        budget,
    );
    r.class(class)
}

/// Reads the package `package`, building at most `budget` bytes.
pub(crate) fn read_package(
    package: &PbPackage,
    names: &JvmNameResolver<'_>,
    ignore_unknown_requirements: bool,
    budget: usize,
) -> Result<KmPackage> {
    let mut r = Reader::new(
        names,
        package.type_table.as_ref(),
        package.version_requirement_table.as_ref(),
        ignore_unknown_requirements,
        budget,
    );
    r.package(package)
}

/// Reads the function of a lambda class, building at most `budget` bytes. It has a
/// type table of its own and no table of version requirements.
pub(crate) fn read_lambda(
    function: &PbFunction,
    names: &JvmNameResolver<'_>,
    ignore_unknown_requirements: bool,
    budget: usize,
) -> Result<KmLambda> {
    let mut r = Reader::new(
        names,
        function.type_table.as_ref(),
        None,
        ignore_unknown_requirements,
        budget,
    );
    Ok(KmLambda {
        function: r.function(function, &Scope::ROOT)?,
    })
}

fn required(
    value: Option<i32>,
    message: &'static str,
    field: &'static str,
    at: usize,
) -> Result<i32> {
    value.ok_or(Error::MissingField { message, field, at })
}

/// Converts the messages of one metadata to declarations. Everything it builds is
/// charged to `budget`, as its size in memory: names and descriptors by their length,
/// nodes by their `size_of`, lists by their length times their element's size. A type
/// table entry or a string referred to many times is charged every time it is
/// converted, so a small table cannot expand into more than the budget.
struct Reader<'p> {
    names: &'p JvmNameResolver<'p>,
    types: &'p [PbType],
    first_nullable: Option<i32>,
    requirements: &'p [PbVersionRequirement],
    ignore_unknown_requirements: bool,
    types_left: usize,
    budget: usize,
}

impl<'p> Reader<'p> {
    fn new(
        names: &'p JvmNameResolver<'p>,
        types: Option<&'p PbTypeTable>,
        requirements: Option<&'p PbVersionRequirementTable>,
        ignore_unknown_requirements: bool,
        budget: usize,
    ) -> Self {
        Self {
            names,
            types: types.map_or(&[], |t| &t.type_),
            first_nullable: types.and_then(|t| t.first_nullable),
            requirements: requirements.map_or(&[], |t| &t.requirement),
            ignore_unknown_requirements,
            types_left: MAX_TYPES,
            budget,
        }
    }

    /// Spends `bytes` of the budget.
    fn charge(&mut self, bytes: usize) -> Result<()> {
        self.budget = self
            .budget
            .checked_sub(bytes)
            .ok_or(Error::BudgetExceeded {
                limit: MAX_DECODED_SIZE,
            })?;
        Ok(())
    }

    /// Spends the size of `n` values of type `T`.
    fn reserve<T>(&mut self, n: usize) -> Result<()> {
        self.charge(size_of::<T>().saturating_mul(n))
    }

    /// The string with index `index`, charged.
    fn string(&mut self, index: i32) -> Result<String> {
        let s = self.names.string(index)?;
        self.charge(s.len())?;
        Ok(s)
    }

    /// The class name with index `index`, charged.
    fn class_name(&mut self, index: i32) -> Result<String> {
        let s = self.names.class_name(index)?;
        self.charge(s.len())?;
        Ok(s)
    }

    fn opt_string(&mut self, index: Option<i32>) -> Result<Option<String>> {
        index.map(|i| self.string(i)).transpose()
    }

    fn strings(&mut self, indices: &[i32]) -> Result<Vec<String>> {
        self.reserve::<String>(indices.len())?;
        indices.iter().map(|&i| self.string(i)).collect()
    }

    // ---- types ---------------------------------------------------------------------

    /// The type table entry `id`.
    fn table_type(&self, id: i32) -> Result<TypeRef<'p>> {
        let len = self.types.len();
        let t = usize::try_from(id)
            .ok()
            .and_then(|i| self.types.get(i))
            .ok_or(Error::TypeIndex { index: id, len })?;
        Ok((t, self.first_nullable.is_some_and(|first| id >= first)))
    }

    /// The type given inline or, when there is none, by its table index.
    fn type_of(&self, inline: Option<&'p PbType>, id: Option<i32>) -> Result<Option<TypeRef<'p>>> {
        match (inline, id) {
            (Some(t), _) => Ok(Some((t, false))),
            (None, Some(id)) => self.table_type(id).map(Some),
            (None, None) => Ok(None),
        }
    }

    /// The types of a repeated field of the message at `at`: the inline ones, or the
    /// table entries when there are none.
    fn types_of(
        &mut self,
        inline: &'p [PbType],
        ids: &[i32],
        at: usize,
    ) -> Result<Vec<TypeRef<'p>>> {
        if inline.is_empty() {
            // Each entry becomes at least one type node.
            if ids.len() > self.types_left {
                return Err(Error::TooManyTypes { at });
            }
            self.reserve::<TypeRef<'p>>(ids.len())?;
            ids.iter().map(|&id| self.table_type(id)).collect()
        } else {
            self.reserve::<TypeRef<'p>>(inline.len())?;
            Ok(inline.iter().map(|t| (t, false)).collect())
        }
    }

    fn opt_type(
        &mut self,
        inline: Option<&'p PbType>,
        id: Option<i32>,
        scope: &Scope<'_>,
    ) -> Result<Option<KmType>> {
        match self.type_of(inline, id)? {
            Some(t) => self.read_type(t, scope, 0).map(Some),
            None => Ok(None),
        }
    }

    fn req_type(
        &mut self,
        inline: Option<&'p PbType>,
        id: Option<i32>,
        scope: &Scope<'_>,
        what: &'static str,
        at: usize,
    ) -> Result<KmType> {
        let t = self
            .type_of(inline, id)?
            .ok_or(Error::MissingType { what, at })?;
        self.read_type(t, scope, 0)
    }

    fn read_types(
        &mut self,
        inline: &'p [PbType],
        ids: &[i32],
        scope: &Scope<'_>,
        at: usize,
    ) -> Result<Vec<KmType>> {
        let types = self.types_of(inline, ids, at)?;
        self.reserve::<KmType>(types.len())?;
        types
            .into_iter()
            .map(|t| self.read_type(t, scope, 0))
            .collect()
    }

    /// Reads a type and, recursively, the types it contains.
    fn read_type(&mut self, t: TypeRef<'p>, scope: &Scope<'_>, depth: usize) -> Result<KmType> {
        self.read_type_boxed(t, scope, depth).map(|ty| *ty)
    }

    /// [`read_type`](Self::read_type), with the recursion: a single recursive call,
    /// and only boxes and references on the stack, so that a level costs little stack
    /// whichever way types nest. The rest of a node is built by the helpers it calls.
    fn read_type_boxed(
        &mut self,
        t: TypeRef<'p>,
        scope: &Scope<'_>,
        depth: usize,
    ) -> Result<Box<KmType>> {
        let pb = t.0;
        if depth >= MAX_TYPE_DEPTH {
            return Err(Error::TypeTooDeep { at: pb.at });
        }
        let mut ty = self.type_node(t, scope)?;
        // The arguments in order, then the abbreviated, outer and flexible upper types.
        for k in 0..pb.argument.len() + 3 {
            if let Some((slot, child)) = self.child(pb, k, &mut ty)? {
                let child = self.read_type_boxed(child, scope, depth + 1)?;
                self.attach(pb, &mut ty, slot, child)?;
            }
        }
        self.type_annotations(pb, &mut ty)?;
        Ok(ty)
    }

    /// The `k`-th type inside `pb` and where it goes: its arguments, then its
    /// abbreviated, outer and flexible upper types. A star projection has no type and
    /// is added to `ty` here.
    #[inline(never)]
    fn child(
        &self,
        pb: &'p PbType,
        k: usize,
        ty: &mut KmType,
    ) -> Result<Option<(TypeSlot, TypeRef<'p>)>> {
        if let Some(argument) = pb.argument.get(k) {
            let variance = match argument.projection() {
                PbProjection::Star => {
                    ty.arguments.push(KmTypeProjection::Star);
                    return Ok(None);
                }
                PbProjection::In => KmVariance::In,
                PbProjection::Out => KmVariance::Out,
                PbProjection::Inv => KmVariance::Invariant,
            };
            let t = self
                .type_of(argument.type_.as_deref(), argument.type_id)?
                .ok_or(Error::MissingTypeArgument { at: argument.at })?;
            return Ok(Some((TypeSlot::Argument(variance), t)));
        }
        let (slot, inline, id) = match k - pb.argument.len() {
            0 => (
                TypeSlot::Abbreviated,
                pb.abbreviated_type.as_deref(),
                pb.abbreviated_type_id,
            ),
            1 => (TypeSlot::Outer, pb.outer_type.as_deref(), pb.outer_type_id),
            _ => (
                TypeSlot::FlexibleUpperBound,
                pb.flexible_upper_bound.as_deref(),
                pb.flexible_upper_bound_id,
            ),
        };
        Ok(self.type_of(inline, id)?.map(|t| (slot, t)))
    }

    /// Puts `child`, read for `slot`, into `ty`.
    #[inline(never)]
    fn attach(
        &mut self,
        pb: &'p PbType,
        ty: &mut KmType,
        slot: TypeSlot,
        child: Box<KmType>,
    ) -> Result<()> {
        match slot {
            TypeSlot::Argument(variance) => ty.arguments.push(KmTypeProjection::Type {
                variance,
                type_: *child,
            }),
            TypeSlot::Abbreviated => ty.abbreviated_type = Some(child),
            TypeSlot::Outer => ty.outer_type = Some(child),
            TypeSlot::FlexibleUpperBound => {
                self.reserve::<KmFlexibleTypeUpperBound>(1)?;
                ty.flexible_type_upper_bound = Some(Box::new(KmFlexibleTypeUpperBound {
                    type_: *child,
                    type_flexibility_id: self.opt_string(pb.flexible_type_capabilities_id)?,
                }));
            }
        }
        Ok(())
    }

    /// A type node without its argument types, nested types and annotations: flags,
    /// classifier and an argument list with room for every argument.
    #[inline(never)]
    fn type_node(&mut self, t: TypeRef<'p>, scope: &Scope<'_>) -> Result<Box<KmType>> {
        let (pb, table_nullable) = t;
        self.types_left = self
            .types_left
            .checked_sub(1)
            .ok_or(Error::TooManyTypes { at: pb.at })?;
        self.reserve::<KmType>(1)?;
        self.reserve::<KmTypeProjection>(pb.argument.len())?;
        let nullable = table_nullable || pb.nullable.unwrap_or(false);
        let flags = KmTypeFlags(i32::from(nullable) | (pb.flags.unwrap_or(0) << 1));
        let classifier = if let Some(c) = pb.class_name {
            KmClassifier::Class(self.class_name(c)?)
        } else if let Some(a) = pb.type_alias_name {
            KmClassifier::TypeAlias(self.class_name(a)?)
        } else if let Some(id) = pb.type_parameter {
            KmClassifier::TypeParameter(id)
        } else if let Some(name) = pb.type_parameter_name {
            KmClassifier::TypeParameter(
                scope
                    .id_of(name)
                    .ok_or(Error::UnknownTypeParameter { name, at: pb.at })?,
            )
        } else {
            return Err(Error::NoClassifier { at: pb.at });
        };
        Ok(Box::new(KmType {
            flags,
            classifier,
            arguments: Vec::with_capacity(pb.argument.len()),
            abbreviated_type: None,
            outer_type: None,
            flexible_type_upper_bound: None,
            is_raw: pb.is_raw.unwrap_or(false),
            annotations: Vec::new(),
        }))
    }

    #[inline(never)]
    fn type_annotations(&mut self, pb: &'p PbType, ty: &mut KmType) -> Result<()> {
        ty.annotations = self.annotations(&pb.annotation)?;
        Ok(())
    }

    fn type_parameter(
        &mut self,
        tp: &'p PbTypeParameter,
        scope: &Scope<'_>,
    ) -> Result<KmTypeParameter> {
        let variance = tp.variance.unwrap_or(KmVariance::Invariant);
        let name = self.string(required(tp.name, "TypeParameter", "name", tp.at)?)?;
        let id = required(tp.id, "TypeParameter", "id", tp.at)?;
        let upper_bounds = self.read_types(&tp.upper_bound, &tp.upper_bound_id, scope, tp.at)?;
        Ok(KmTypeParameter {
            flags: KmTypeParameterFlags(i32::from(tp.reified.unwrap_or(false))),
            name,
            id,
            variance,
            upper_bounds,
            annotations: self.annotations(&tp.annotation)?,
        })
    }

    fn type_parameters(
        &mut self,
        list: &'p [PbTypeParameter],
        scope: &Scope<'_>,
    ) -> Result<Vec<KmTypeParameter>> {
        self.reserve::<KmTypeParameter>(list.len())?;
        list.iter()
            .map(|tp| self.type_parameter(tp, scope))
            .collect()
    }

    // ---- declarations --------------------------------------------------------------

    fn class(&mut self, class: &'p PbClass) -> Result<KmClass> {
        self.reserve::<KmClass>(1)?;
        let scope = Scope::new(&class.type_parameter, None);
        let flags = KmClassFlags(class.flags());
        let name = self.class_name(required(class.fq_name, "Class", "fq_name", class.at)?)?;
        let type_parameters = self.type_parameters(&class.type_parameter, &scope)?;
        let supertypes =
            self.read_types(&class.supertype, &class.supertype_id, &scope, class.at)?;
        self.reserve::<KmConstructor>(class.constructor.len())?;
        let constructors = class
            .constructor
            .iter()
            .map(|c| self.constructor(c, &scope))
            .collect::<Result<_>>()?;
        let functions = self.functions(&class.function, &scope)?;
        let properties = self.properties(&class.property, &scope)?;
        let type_aliases = self.type_aliases(&class.type_alias, &scope)?;
        let companion_object = self.opt_string(class.companion_object_name)?;
        let nested_classes = self.strings(&class.nested_class_name)?;
        self.reserve::<KmEnumEntry>(class.enum_entry.len())?;
        let mut enum_entries = Vec::with_capacity(class.enum_entry.len());
        for entry in &class.enum_entry {
            let name = entry
                .name
                .ok_or(Error::EnumEntryWithoutName { at: entry.at })?;
            enum_entries.push(KmEnumEntry {
                name: self.string(name)?,
                annotations: self.annotations(&entry.annotation)?,
            });
        }
        self.reserve::<String>(class.sealed_subclass_fq_name.len())?;
        let sealed_subclasses = class
            .sealed_subclass_fq_name
            .iter()
            .map(|&n| self.class_name(n))
            .collect::<Result<_>>()?;
        let inline_class_underlying_property_name =
            self.opt_string(class.inline_class_underlying_property_name)?;
        let inline_class_underlying_type = match self.inline_class_underlying_type(class)? {
            Some(t) => Some(self.read_type(t, &scope, 0)?),
            None => None,
        };
        let context_receiver_types = self.read_types(
            &class.context_receiver_type,
            &class.context_receiver_type_id,
            &scope,
            class.at,
        )?;
        let version_requirements = self.version_requirements(&class.version_requirement)?;
        let compiler_plugin_data = self.plugin_data(&class.compiler_plugin_data)?;
        let annotations = self.annotations(&class.annotation)?;
        let anonymous_object_origin_name = self.opt_string(class.anonymous_object_origin_name)?;
        let local_delegated_properties = self.properties(&class.class_local_variable, &scope)?;
        let module_name = self.module_name(class.class_module_name)?;
        Ok(KmClass {
            flags,
            name,
            type_parameters,
            supertypes,
            functions,
            properties,
            type_aliases,
            constructors,
            companion_object,
            nested_classes,
            enum_entries,
            sealed_subclasses,
            inline_class_underlying_property_name,
            inline_class_underlying_type,
            context_receiver_types,
            version_requirements,
            compiler_plugin_data,
            annotations,
            module_name,
            anonymous_object_origin_name,
            local_delegated_properties,
            jvm_flags: KmJvmClassFlags(class.jvm_class_flags.unwrap_or(0)),
        })
    }

    /// The underlying type of a value class: given by the class, or else the type of
    /// the one property without a receiver whose name is the underlying property's.
    /// Every name compared is charged, so many properties with long names cannot make
    /// the search slow.
    fn inline_class_underlying_type(&mut self, class: &'p PbClass) -> Result<Option<TypeRef<'p>>> {
        if let Some(t) = self.type_of(
            class.inline_class_underlying_type.as_deref(),
            class.inline_class_underlying_type_id,
        )? {
            return Ok(Some(t));
        }
        let Some(wanted) = class.inline_class_underlying_property_name else {
            return Ok(None);
        };
        let wanted = self.string(wanted)?;
        let mut found = None;
        for p in &class.property {
            if self
                .type_of(p.receiver_type.as_deref(), p.receiver_type_id)?
                .is_some()
            {
                continue;
            }
            if self.string(required(p.name, "Property", "name", p.at)?)? != wanted {
                continue;
            }
            if found.is_some() {
                // Kotlin's singleOrNull: two candidates are none.
                return Ok(None);
            }
            found = Some(p);
        }
        match found {
            Some(p) => self
                .type_of(p.return_type.as_deref(), p.return_type_id)?
                .ok_or(Error::MissingType {
                    what: "property return type",
                    at: p.at,
                })
                .map(Some),
            None => Ok(None),
        }
    }

    fn package(&mut self, package: &'p PbPackage) -> Result<KmPackage> {
        let scope = Scope::ROOT;
        let functions = self.functions(&package.function, &scope)?;
        let properties = self.properties(&package.property, &scope)?;
        let type_aliases = self.type_aliases(&package.type_alias, &scope)?;
        let local_delegated_properties =
            self.properties(&package.package_local_variable, &scope)?;
        let module_name = self.module_name(package.package_module_name)?;
        Ok(KmPackage {
            functions,
            properties,
            type_aliases,
            module_name,
            local_delegated_properties,
        })
    }

    fn module_name(&mut self, index: Option<i32>) -> Result<String> {
        match index {
            Some(i) => self.string(i),
            None => Ok(DEFAULT_MODULE_NAME.to_owned()),
        }
    }

    fn functions(&mut self, list: &'p [PbFunction], scope: &Scope<'_>) -> Result<Vec<KmFunction>> {
        self.reserve::<KmFunction>(list.len())?;
        list.iter().map(|f| self.function(f, scope)).collect()
    }

    fn properties(&mut self, list: &'p [PbProperty], scope: &Scope<'_>) -> Result<Vec<KmProperty>> {
        self.reserve::<KmProperty>(list.len())?;
        list.iter().map(|p| self.property(p, scope)).collect()
    }

    fn type_aliases(
        &mut self,
        list: &'p [PbTypeAlias],
        scope: &Scope<'_>,
    ) -> Result<Vec<KmTypeAlias>> {
        self.reserve::<KmTypeAlias>(list.len())?;
        list.iter().map(|a| self.type_alias(a, scope)).collect()
    }

    fn constructor(&mut self, c: &'p PbConstructor, scope: &Scope<'_>) -> Result<KmConstructor> {
        let value_parameters = self.value_parameters(&c.value_parameter, scope)?;
        let version_requirements = self.version_requirements(&c.version_requirement)?;
        let compiler_plugin_data = self.plugin_data(&c.compiler_plugin_data)?;
        let annotations = self.annotations(&c.annotation)?;
        let signature = self.constructor_signature(c)?;
        Ok(KmConstructor {
            flags: KmConstructorFlags(c.flags()),
            value_parameters,
            version_requirements,
            compiler_plugin_data,
            annotations,
            signature,
        })
    }

    fn function(&mut self, f: &'p PbFunction, outer: &Scope<'_>) -> Result<KmFunction> {
        let flags = KmFunctionFlags(f.flags());
        let name = self.string(required(f.name, "Function", "name", f.at)?)?;
        let scope = Scope::new(&f.type_parameter, Some(outer));
        let type_parameters = self.type_parameters(&f.type_parameter, &scope)?;
        let receiver_parameter_type =
            self.opt_type(f.receiver_type.as_deref(), f.receiver_type_id, &scope)?;
        let companion_extension_receiver_type = self.opt_type(
            f.companion_extension_receiver_type.as_deref(),
            f.companion_extension_receiver_type_id,
            &scope,
        )?;
        let context_parameters = self.context_parameters(
            &f.context_parameter,
            &f.context_receiver_type,
            &f.context_receiver_type_id,
            &scope,
            f.at,
        )?;
        let value_parameters = self.value_parameters(&f.value_parameter, &scope)?;
        let return_type = self.req_type(
            f.return_type.as_deref(),
            f.return_type_id,
            &scope,
            "function return type",
            f.at,
        )?;
        let contract = match &f.contract {
            Some(c) => Some(self.contract(c, &scope)?),
            None => None,
        };
        let version_requirements = self.version_requirements(&f.version_requirement)?;
        let compiler_plugin_data = self.plugin_data(&f.compiler_plugin_data)?;
        let annotations = self.annotations(&f.annotation)?;
        let extension_receiver_parameter_annotations =
            self.annotations(&f.extension_receiver_annotation)?;
        let signature = self.method_signature(f)?;
        let lambda_class_origin_name = self.opt_string(f.lambda_class_origin_name)?;
        Ok(KmFunction {
            flags,
            name,
            type_parameters,
            receiver_parameter_type,
            companion_extension_receiver_type,
            extension_receiver_parameter_annotations,
            context_parameters,
            value_parameters,
            return_type,
            contract,
            version_requirements,
            compiler_plugin_data,
            annotations,
            signature,
            lambda_class_origin_name,
        })
    }

    fn property(&mut self, p: &'p PbProperty, outer: &Scope<'_>) -> Result<KmProperty> {
        let raw = p.flags();
        let name = self.string(required(p.name, "Property", "name", p.at)?)?;
        let getter_flags = p
            .getter_flags
            .map_or_else(|| default_accessor_flags(raw, p.at), Ok)?;
        let setter_flags = p
            .setter_flags
            .map_or_else(|| default_accessor_flags(raw, p.at), Ok)?;
        // kotlin-metadata-jvm sets hasGetter on every property it reads.
        let flags = KmPropertyFlags(raw | KmPropertyFlags::HAS_GETTER);
        let mut getter = KmPropertyAccessorAttributes {
            flags: KmPropertyAccessorFlags(getter_flags),
            annotations: Vec::new(),
        };
        let mut setter = flags.has_setter().then(|| KmPropertyAccessorAttributes {
            flags: KmPropertyAccessorFlags(setter_flags),
            annotations: Vec::new(),
        });
        let scope = Scope::new(&p.type_parameter, Some(outer));
        let type_parameters = self.type_parameters(&p.type_parameter, &scope)?;
        let receiver_parameter_type =
            self.opt_type(p.receiver_type.as_deref(), p.receiver_type_id, &scope)?;
        let companion_extension_receiver_type = self.opt_type(
            p.companion_extension_receiver_type.as_deref(),
            p.companion_extension_receiver_type_id,
            &scope,
        )?;
        let context_parameters = self.context_parameters(
            &p.context_parameter,
            &p.context_receiver_type,
            &p.context_receiver_type_id,
            &scope,
            p.at,
        )?;
        let setter_parameter = match &p.setter_value_parameter {
            Some(v) => Some(self.value_parameter(v, &scope)?),
            None => None,
        };
        let return_type = self.req_type(
            p.return_type.as_deref(),
            p.return_type_id,
            &scope,
            "property return type",
            p.at,
        )?;
        let version_requirements = self.version_requirements(&p.version_requirement)?;
        let compiler_plugin_data = self.plugin_data(&p.compiler_plugin_data)?;
        let annotations = self.annotations(&p.annotation)?;
        getter.annotations = self.annotations(&p.getter_annotation)?;
        if let Some(setter) = &mut setter {
            setter.annotations = self.annotations(&p.setter_annotation)?;
        }
        let extension_receiver_parameter_annotations =
            self.annotations(&p.extension_receiver_annotation)?;
        let backing_field_annotations = self.annotations(&p.backing_field_annotation)?;
        let delegate_field_annotations = self.annotations(&p.delegate_field_annotation)?;
        let field_signature = self.field_signature(p)?;
        let signatures = p.property_signature.as_ref();
        let getter_signature = self.plain_signature(signatures.and_then(|s| s.getter.as_ref()))?;
        let setter_signature = self.plain_signature(signatures.and_then(|s| s.setter.as_ref()))?;
        let synthetic_method_for_annotations =
            self.plain_signature(signatures.and_then(|s| s.synthetic_method.as_ref()))?;
        let synthetic_method_for_delegate =
            self.plain_signature(signatures.and_then(|s| s.delegate_method.as_ref()))?;
        Ok(KmProperty {
            flags,
            name,
            getter,
            setter,
            type_parameters,
            receiver_parameter_type,
            companion_extension_receiver_type,
            extension_receiver_parameter_annotations,
            context_parameters,
            setter_parameter,
            return_type,
            version_requirements,
            compiler_plugin_data,
            annotations,
            backing_field_annotations,
            delegate_field_annotations,
            jvm_flags: KmJvmPropertyFlags(p.jvm_flags.unwrap_or(0)),
            field_signature,
            getter_signature,
            setter_signature,
            synthetic_method_for_annotations,
            synthetic_method_for_delegate,
        })
    }

    fn type_alias(&mut self, a: &'p PbTypeAlias, outer: &Scope<'_>) -> Result<KmTypeAlias> {
        let name = self.string(required(a.name, "TypeAlias", "name", a.at)?)?;
        let scope = Scope::new(&a.type_parameter, Some(outer));
        let type_parameters = self.type_parameters(&a.type_parameter, &scope)?;
        let underlying_type = self.req_type(
            a.underlying_type.as_deref(),
            a.underlying_type_id,
            &scope,
            "type alias underlying type",
            a.at,
        )?;
        let expanded_type = self.req_type(
            a.expanded_type.as_deref(),
            a.expanded_type_id,
            &scope,
            "type alias expanded type",
            a.at,
        )?;
        let annotations = self.annotations(&a.annotation)?;
        let version_requirements = self.version_requirements(&a.version_requirement)?;
        let compiler_plugin_data = self.plugin_data(&a.compiler_plugin_data)?;
        Ok(KmTypeAlias {
            flags: KmTypeAliasFlags(a.flags()),
            name,
            type_parameters,
            underlying_type,
            expanded_type,
            annotations,
            version_requirements,
            compiler_plugin_data,
        })
    }

    fn value_parameter(
        &mut self,
        v: &'p PbValueParameter,
        scope: &Scope<'_>,
    ) -> Result<KmValueParameter> {
        let name = self.string(required(v.name, "ValueParameter", "name", v.at)?)?;
        let type_ = self.req_type(
            v.type_.as_deref(),
            v.type_id,
            scope,
            "value parameter type",
            v.at,
        )?;
        let vararg_element_type = self.opt_type(
            v.vararg_element_type.as_deref(),
            v.vararg_element_type_id,
            scope,
        )?;
        let annotation_parameter_default_value = match &v.annotation_parameter_default_value {
            Some(d) => Some(self.argument(d)?),
            None => None,
        };
        Ok(KmValueParameter {
            flags: KmValueParameterFlags(v.flags()),
            name,
            type_,
            vararg_element_type,
            annotation_parameter_default_value,
            annotations: self.annotations(&v.annotation)?,
        })
    }

    fn value_parameters(
        &mut self,
        list: &'p [PbValueParameter],
        scope: &Scope<'_>,
    ) -> Result<Vec<KmValueParameter>> {
        self.reserve::<KmValueParameter>(list.len())?;
        list.iter()
            .map(|v| self.value_parameter(v, scope))
            .collect()
    }

    /// The context parameters, or else the context receivers of older metadata as
    /// parameters named `_` with no flags. As in kotlin-metadata-jvm, receivers count
    /// only when they are given inline.
    fn context_parameters(
        &mut self,
        parameters: &'p [PbValueParameter],
        receivers: &'p [PbType],
        receiver_ids: &[i32],
        scope: &Scope<'_>,
        at: usize,
    ) -> Result<Vec<KmValueParameter>> {
        if !parameters.is_empty() || receivers.is_empty() {
            return self.value_parameters(parameters, scope);
        }
        let types = self.read_types(receivers, receiver_ids, scope, at)?;
        self.reserve::<KmValueParameter>(types.len())?;
        types
            .into_iter()
            .map(|type_| {
                Ok(KmValueParameter {
                    flags: KmValueParameterFlags(0),
                    name: "_".to_owned(),
                    type_,
                    vararg_element_type: None,
                    annotation_parameter_default_value: None,
                    annotations: Vec::new(),
                })
            })
            .collect()
    }

    // ---- version requirements, contracts, plugin data ------------------------------

    fn version_requirements(&mut self, ids: &[i32]) -> Result<Vec<KmVersionRequirement>> {
        self.reserve::<KmVersionRequirement>(ids.len())?;
        ids.iter().map(|&id| self.version_requirement(id)).collect()
    }

    fn version_requirement(&mut self, id: i32) -> Result<KmVersionRequirement> {
        let info = usize::try_from(id)
            .ok()
            .and_then(|i| self.requirements.get(i));
        let Some(info) = info else {
            if !self.ignore_unknown_requirements {
                return Err(Error::VersionRequirementIndex {
                    index: id,
                    len: self.requirements.len(),
                });
            }
            return Ok(KmVersionRequirement {
                kind: None,
                level: KmVersionRequirementLevel::Hidden,
                error_code: None,
                message: None,
                version: KmVersion::INFINITY,
            });
        };
        let version = match (info.version_full, info.version) {
            (Some(full), _) => KmVersion {
                major: full & 255,
                minor: (full >> 8) & 255,
                patch: (full >> 16) & 255,
            },
            (None, Some(v)) => KmVersion {
                major: v & 7,
                minor: (v >> 3) & 15,
                patch: (v >> 7) & 127,
            },
            (None, None) => KmVersion::INFINITY,
        };
        Ok(KmVersionRequirement {
            kind: Some(
                info.version_kind
                    .unwrap_or(KmVersionRequirementVersionKind::LanguageVersion),
            ),
            level: info.level.unwrap_or(KmVersionRequirementLevel::Error),
            error_code: info.error_code,
            message: self.opt_string(info.message)?,
            version,
        })
    }

    fn contract(&mut self, c: &'p PbContract, scope: &Scope<'_>) -> Result<KmContract> {
        self.reserve::<KmEffect>(c.effect.len())?;
        let mut effects = Vec::with_capacity(c.effect.len());
        for e in &c.effect {
            // An effect without a type (or with one this schema does not know) is
            // skipped.
            let Some(type_) = e.effect_type else {
                continue;
            };
            let constructor_arguments = self.expressions(&e.effect_constructor_argument, scope)?;
            let conclusion = match &e.conclusion_of_conditional_effect {
                Some(x) => Some(self.expression(x, scope)?),
                None => None,
            };
            effects.push(KmEffect {
                type_,
                invocation_kind: e.kind,
                constructor_arguments,
                conclusion,
            });
        }
        Ok(KmContract { effects })
    }

    fn expressions(
        &mut self,
        list: &'p [PbExpression],
        scope: &Scope<'_>,
    ) -> Result<Vec<KmEffectExpression>> {
        self.reserve::<KmEffectExpression>(list.len())?;
        list.iter().map(|x| self.expression(x, scope)).collect()
    }

    fn expression(&mut self, x: &'p PbExpression, scope: &Scope<'_>) -> Result<KmEffectExpression> {
        let is_instance_type =
            self.opt_type(x.is_instance_type.as_deref(), x.is_instance_type_id, scope)?;
        let and_arguments = self.expressions(&x.and_argument, scope)?;
        let or_arguments = self.expressions(&x.or_argument, scope)?;
        Ok(KmEffectExpression {
            flags: KmEffectExpressionFlags(x.flags.unwrap_or(0)),
            parameter_index: x.value_parameter_reference,
            constant_value: x.constant_value,
            is_instance_type,
            and_arguments,
            or_arguments,
        })
    }

    /// Plugin data by plugin id: a later entry for the same id replaces the value and
    /// keeps the position, as Kotlin's `LinkedHashMap` does.
    fn plugin_data(&mut self, list: &[PbCompilerPluginData]) -> Result<Vec<KmCompilerPluginData>> {
        self.reserve::<KmCompilerPluginData>(list.len())?;
        let mut out: Vec<KmCompilerPluginData> = Vec::with_capacity(list.len());
        let mut index = NameIndex::for_len(list.len());
        for d in list {
            let plugin_id = self.string(required(
                d.plugin_id,
                "CompilerPluginData",
                "plugin_id",
                d.at,
            )?)?;
            let data = d.data.as_deref().unwrap_or_default();
            self.charge(data.len())?;
            let data = data.to_vec();
            let found = index.find(&plugin_id, out.iter().map(|e| e.plugin_id.as_str()));
            if let Some(existing) = found.and_then(|i| out.get_mut(i)) {
                existing.data = data;
            } else {
                self.charge(index.cost(&plugin_id))?;
                index.insert(&plugin_id, out.len());
                out.push(KmCompilerPluginData { plugin_id, data });
            }
        }
        Ok(out)
    }

    // ---- annotations ---------------------------------------------------------------

    fn annotations(&mut self, list: &[PbAnnotation]) -> Result<Vec<KmAnnotation>> {
        self.reserve::<KmAnnotation>(list.len())?;
        list.iter().map(|a| self.annotation(a)).collect()
    }

    /// An annotation. Its arguments are keyed by name: one named again replaces the
    /// value and keeps its position, as Kotlin's `LinkedHashMap` does.
    fn annotation(&mut self, a: &PbAnnotation) -> Result<KmAnnotation> {
        // A nested annotation that is absent reads as the default instance, id 0.
        let class_name = self.class_name(a.id.unwrap_or(0))?;
        self.reserve::<(String, KmAnnotationArgument)>(a.argument.len())?;
        let mut arguments: Vec<(String, KmAnnotationArgument)> =
            Vec::with_capacity(a.argument.len());
        let mut index = NameIndex::for_len(a.argument.len());
        for arg in &a.argument {
            let value = arg.value.as_ref().ok_or(Error::MissingField {
                message: "Annotation.Argument",
                field: "value",
                at: arg.at,
            })?;
            let value = self.argument(value)?;
            let name = self.string(required(
                arg.name_id,
                "Annotation.Argument",
                "name_id",
                arg.at,
            )?)?;
            let found = index.find(&name, arguments.iter().map(|(n, _)| n.as_str()));
            if let Some(slot) = found.and_then(|i| arguments.get_mut(i)) {
                slot.1 = value;
            } else {
                self.charge(index.cost(&name))?;
                index.insert(&name, arguments.len());
                arguments.push((name, value));
            }
        }
        Ok(KmAnnotation {
            class_name,
            arguments,
        })
    }

    /// The value of an annotation argument. Absent fields read as their defaults, as
    /// the protobuf runtime's getters return them: a value without a type is a `Byte`.
    fn argument(&mut self, v: &PbAnnotationValue) -> Result<KmAnnotationArgument> {
        let int = v.int_value.unwrap_or(0);
        if v.flags.unwrap_or(0) & 1 != 0 {
            return match v.value_type() {
                PbValueType::Byte => Ok(KmAnnotationArgument::UByte(int as u8)),
                PbValueType::Short => Ok(KmAnnotationArgument::UShort(int as u16)),
                PbValueType::Int => Ok(KmAnnotationArgument::UInt(int as u32)),
                PbValueType::Long => Ok(KmAnnotationArgument::ULong(int as u64)),
                _ => Err(Error::UnsignedNonInteger { at: v.at }),
            };
        }
        Ok(match v.value_type() {
            PbValueType::Byte => KmAnnotationArgument::Byte(int as i8),
            PbValueType::Char => KmAnnotationArgument::Char(int as u16),
            PbValueType::Short => KmAnnotationArgument::Short(int as i16),
            PbValueType::Int => KmAnnotationArgument::Int(int as i32),
            PbValueType::Long => KmAnnotationArgument::Long(int),
            PbValueType::Float => KmAnnotationArgument::Float(v.float_value.unwrap_or(0.0)),
            PbValueType::Double => KmAnnotationArgument::Double(v.double_value.unwrap_or(0.0)),
            PbValueType::Boolean => KmAnnotationArgument::Boolean(int != 0),
            PbValueType::String => {
                KmAnnotationArgument::String(self.string(v.string_value.unwrap_or(0))?)
            }
            PbValueType::Class => {
                let class_name = self.class_name(v.class_id.unwrap_or(0))?;
                match v.array_dimension_count.unwrap_or(0) {
                    0 => KmAnnotationArgument::KClass(class_name),
                    count if count > 0 => KmAnnotationArgument::ArrayKClass {
                        class_name,
                        array_dimension_count: count,
                    },
                    count => return Err(Error::BadArrayDimension { count, at: v.at }),
                }
            }
            PbValueType::Enum => KmAnnotationArgument::Enum {
                enum_class_name: self.class_name(v.class_id.unwrap_or(0))?,
                enum_entry_name: self.string(v.enum_value_id.unwrap_or(0))?,
            },
            PbValueType::Annotation => KmAnnotationArgument::Annotation(match &v.annotation {
                Some(a) => self.annotation(a)?,
                None => self.annotation(&PbAnnotation::default())?,
            }),
            PbValueType::Array => {
                self.reserve::<KmAnnotationArgument>(v.array_element.len())?;
                KmAnnotationArgument::Array(
                    v.array_element
                        .iter()
                        .map(|e| self.argument(e))
                        .collect::<Result<_>>()?,
                )
            }
        })
    }

    // ---- JVM signatures ------------------------------------------------------------

    /// `ClassMapperLite`'s descriptor of a class type, or `None` for other types.
    fn default_descriptor(&mut self, t: &PbType) -> Result<Option<String>> {
        let Some(c) = t.class_name else {
            return Ok(None);
        };
        let name = self.names.qualified_class_name(c)?;
        let descriptor = class_descriptor(&name);
        self.charge(name.len() + descriptor.len())?;
        Ok(Some(descriptor))
    }

    /// Appends the descriptors of `types` to `out`; `false` when one has none.
    fn push_descriptors(&mut self, out: &mut String, types: &[TypeRef<'p>]) -> Result<bool> {
        for (t, _) in types {
            match self.default_descriptor(t)? {
                Some(d) => out.push_str(&d),
                None => return Ok(false),
            }
        }
        Ok(true)
    }

    fn parameter_types(&mut self, list: &'p [PbValueParameter]) -> Result<Vec<TypeRef<'p>>> {
        self.reserve::<TypeRef<'p>>(list.len())?;
        list.iter()
            .map(|v| {
                self.type_of(v.type_.as_deref(), v.type_id)?
                    .ok_or(Error::MissingType {
                        what: "value parameter type",
                        at: v.at,
                    })
            })
            .collect()
    }

    /// `JvmProtoBufUtil.getJvmMethodSignature`.
    fn method_signature(&mut self, f: &'p PbFunction) -> Result<Option<JvmMethodSignature>> {
        let signature = f.method_signature.as_ref();
        let name = match signature.and_then(|s| s.name) {
            Some(n) => n,
            None => required(f.name, "Function", "name", f.at)?,
        };
        let descriptor = if let Some(d) = signature.and_then(|s| s.desc) {
            self.string(d)?
        } else {
            self.reserve::<TypeRef<'p>>(f.value_parameter.len() + 1)?;
            let mut types: Vec<TypeRef<'p>> = Vec::with_capacity(f.value_parameter.len() + 1);
            if let Some(r) = self.type_of(f.receiver_type.as_deref(), f.receiver_type_id)? {
                types.push(r);
            }
            types.extend(self.parameter_types(&f.value_parameter)?);
            let mut d = String::from("(");
            if !self.push_descriptors(&mut d, &types)? {
                return Ok(None);
            }
            d.push(')');
            let ret = self
                .type_of(f.return_type.as_deref(), f.return_type_id)?
                .ok_or(Error::MissingType {
                    what: "function return type",
                    at: f.at,
                })?;
            if !self.push_descriptors(&mut d, &[ret])? {
                return Ok(None);
            }
            d
        };
        Ok(Some(JvmMethodSignature {
            name: self.string(name)?,
            descriptor,
        }))
    }

    /// `JvmProtoBufUtil.getJvmConstructorSignature`.
    fn constructor_signature(
        &mut self,
        c: &'p PbConstructor,
    ) -> Result<Option<JvmMethodSignature>> {
        let signature = c.constructor_signature.as_ref();
        let name = match signature.and_then(|s| s.name) {
            Some(n) => self.string(n)?,
            None => "<init>".to_owned(),
        };
        let descriptor = if let Some(d) = signature.and_then(|s| s.desc) {
            self.string(d)?
        } else {
            let types = self.parameter_types(&c.value_parameter)?;
            let mut d = String::from("(");
            if !self.push_descriptors(&mut d, &types)? {
                return Ok(None);
            }
            d.push_str(")V");
            d
        };
        Ok(Some(JvmMethodSignature { name, descriptor }))
    }

    /// `JvmProtoBufUtil.getJvmFieldSignature` with `requireHasFieldFlag`: only a
    /// property whose signature names a field has one.
    fn field_signature(&mut self, p: &'p PbProperty) -> Result<Option<JvmFieldSignature>> {
        let Some(field) = p.property_signature.as_ref().and_then(|s| s.field.as_ref()) else {
            return Ok(None);
        };
        let name = match field.name {
            Some(n) => n,
            None => required(p.name, "Property", "name", p.at)?,
        };
        let descriptor = if let Some(d) = field.desc {
            self.string(d)?
        } else {
            let t = self
                .type_of(p.return_type.as_deref(), p.return_type_id)?
                .ok_or(Error::MissingType {
                    what: "property return type",
                    at: p.at,
                })?;
            match self.default_descriptor(t.0)? {
                Some(d) => d,
                None => return Ok(None),
            }
        };
        Ok(Some(JvmFieldSignature {
            name: self.string(name)?,
            descriptor,
        }))
    }

    /// An accessor signature as the metadata gives it; an absent name or descriptor
    /// reads as string 0, as the protobuf getters return 0.
    fn plain_signature(
        &mut self,
        s: Option<&PbJvmMethodSignature>,
    ) -> Result<Option<JvmMethodSignature>> {
        let Some(s) = s else {
            return Ok(None);
        };
        Ok(Some(JvmMethodSignature {
            name: self.string(s.name.unwrap_or(0))?,
            descriptor: self.string(s.desc.unwrap_or(0))?,
        }))
    }
}

/// The positions of the names of a list keyed by name, which keeps the first position
/// of a name and the last value given for it, as Kotlin's `LinkedHashMap` does. A list
/// of up to [`NameIndex::LINEAR`] entries is scanned; a longer one gets a map, so that
/// many distinct names take linear time.
struct NameIndex {
    map: Option<HashMap<String, usize>>,
}

impl NameIndex {
    const LINEAR: usize = 8;

    /// An index for a list that will receive `len` entries at most.
    fn for_len(len: usize) -> Self {
        Self {
            map: (len > Self::LINEAR).then(HashMap::new),
        }
    }

    /// The position of `name`, given the names of the list so far.
    fn find<'n>(&self, name: &str, mut names: impl Iterator<Item = &'n str>) -> Option<usize> {
        match &self.map {
            Some(map) => map.get(name).copied(),
            None => names.position(|n| n == name),
        }
    }

    /// What [`insert`](Self::insert) of `name` allocates.
    fn cost(&self, name: &str) -> usize {
        if self.map.is_some() {
            size_of::<(String, usize)>() + name.len()
        } else {
            0
        }
    }

    /// Records that `name` is at `position`.
    fn insert(&mut self, name: &str, position: usize) {
        if let Some(map) = &mut self.map {
            map.insert(name.to_owned(), position);
        }
    }
}

/// The accessor flags of a property whose metadata gives none: the property's
/// `hasAnnotations`, visibility and modality (`getDefaultPropertyAccessorFlags`). Kotlin
/// fails on a visibility it does not define, and so does this.
fn default_accessor_flags(flags: i32, at: usize) -> Result<i32> {
    if KmPropertyFlags(flags).visibility().is_none() {
        return Err(Error::UndefinedVisibility { flags, at });
    }
    Ok(flags & 0x3F)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{
        PbJvmFieldSignature, PbJvmPropertySignature, PbStringTableRecord, PbStringTableTypes,
        PbTypeArgument,
    };

    /// A string table in which index `i` is `d2[i]`.
    fn table(n: usize) -> PbStringTableTypes {
        PbStringTableTypes {
            record: vec![PbStringTableRecord {
                range: Some(n as i32),
                ..PbStringTableRecord::default()
            }],
            local_name: vec![],
        }
    }

    fn d2(strings: &[&str]) -> Vec<Vec<u16>> {
        strings.iter().map(|s| s.encode_utf16().collect()).collect()
    }

    fn class_type(name: i32) -> PbType {
        PbType {
            class_name: Some(name),
            ..PbType::default()
        }
    }

    #[test]
    fn class_mapper_lite_maps_builtins_and_others() {
        let cases = [
            ("kotlin/Int", "I"),
            ("kotlin/IntArray", "[I"),
            ("kotlin/BooleanArray", "[Z"),
            ("kotlin/Unit", "V"),
            ("kotlin/Any", "Ljava/lang/Object;"),
            ("kotlin/Nothing", "Ljava/lang/Void;"),
            ("kotlin/String", "Ljava/lang/String;"),
            ("kotlin/Enum", "Ljava/lang/Enum;"),
            ("kotlin/Annotation", "Ljava/lang/annotation/Annotation;"),
            ("kotlin/collections/List", "Ljava/util/List;"),
            (
                "kotlin/collections/MutableListIterator",
                "Ljava/util/ListIterator;",
            ),
            ("kotlin/collections/MutableIterable", "Ljava/lang/Iterable;"),
            ("kotlin/collections/Map.Entry", "Ljava/util/Map$Entry;"),
            (
                "kotlin/collections/MutableMap.MutableEntry",
                "Ljava/util/Map$Entry;",
            ),
            ("kotlin/Function0", "Lkotlin/jvm/functions/Function0;"),
            ("kotlin/Function22", "Lkotlin/jvm/functions/Function22;"),
            ("kotlin/reflect/KFunction3", "Lkotlin/reflect/KFunction;"),
            (
                "kotlin/Int.Companion",
                "Lkotlin/jvm/internal/IntCompanionObject;",
            ),
            // Not in the table: the default mapping.
            ("kotlin/Function23", "Lkotlin/Function23;"),
            ("kotlin/Function01", "Lkotlin/Function01;"),
            ("kotlin/Boolean.Companion", "Lkotlin/Boolean$Companion;"),
            ("kotlin/Array", "Lkotlin/Array;"),
            (
                "kotlin/collections/MutableMutableList",
                "Lkotlin/collections/MutableMutableList;",
            ),
            ("fx/kotlin/Outer.Inner", "Lfx/kotlin/Outer$Inner;"),
            ("Top", "LTop;"),
        ];
        for (kotlin, jvm) in cases {
            assert_eq!(class_descriptor(kotlin), jvm, "{kotlin}");
        }
    }

    #[test]
    fn type_table_entries_after_first_nullable_are_nullable() {
        let strings = d2(&["kotlin/Int", "kotlin/String"]);
        let types = table(2);
        let names = JvmNameResolver::new(&types, &strings);
        let tt = PbTypeTable {
            type_: vec![
                class_type(0),
                PbType {
                    nullable: Some(true),
                    ..class_type(0)
                },
                class_type(1),
            ],
            first_nullable: Some(2),
        };
        let r = Reader::new(&names, Some(&tt), None, false, MAX_DECODED_SIZE);
        assert!(!r.table_type(0).unwrap().1);
        assert!(!r.table_type(1).unwrap().1);
        assert!(r.table_type(2).unwrap().1);
        let mut r = r;
        let scope = Scope::ROOT;
        let t1 = r.table_type(1).unwrap();
        assert!(r.read_type(t1, &scope, 0).unwrap().is_nullable());
        let t2 = r.table_type(2).unwrap();
        assert!(r.read_type(t2, &scope, 0).unwrap().is_nullable());
        assert_eq!(r.table_type(3), Err(Error::TypeIndex { index: 3, len: 3 }));
        // A first_nullable of -1 makes every entry nullable.
        let tt = PbTypeTable {
            first_nullable: Some(-1),
            ..tt
        };
        let r = Reader::new(&names, Some(&tt), None, false, MAX_DECODED_SIZE);
        assert!(r.table_type(0).unwrap().1);
    }

    #[test]
    fn type_parameters_are_found_by_name_innermost_first() {
        let strings = d2(&["T", "U", "kotlin/Any"]);
        let types = table(3);
        let names = JvmNameResolver::new(&types, &strings);
        let tp = |id: i32, name: i32| PbTypeParameter {
            id: Some(id),
            name: Some(name),
            ..PbTypeParameter::default()
        };
        let outer_params = [tp(0, 0), tp(1, 1)];
        let inner_params = [tp(5, 0)];
        let outer = Scope::new(&outer_params, None);
        let inner = Scope::new(&inner_params, Some(&outer));
        assert_eq!(inner.id_of(0), Some(5));
        assert_eq!(inner.id_of(1), Some(1));
        assert_eq!(inner.id_of(2), None);
        let mut r = Reader::new(&names, None, None, false, MAX_DECODED_SIZE);
        let by_name = PbType {
            type_parameter_name: Some(1),
            ..PbType::default()
        };
        let t = r.read_type((&by_name, false), &inner, 0).unwrap();
        assert_eq!(t.classifier, KmClassifier::TypeParameter(1));
        let unknown = PbType {
            type_parameter_name: Some(2),
            ..PbType::default()
        };
        assert_eq!(
            r.read_type((&unknown, false), &inner, 0),
            Err(Error::UnknownTypeParameter { name: 2, at: 0 })
        );
        assert_eq!(
            r.read_type((&PbType::default(), false), &inner, 0),
            Err(Error::NoClassifier { at: 0 })
        );
    }

    #[test]
    fn type_flags_combine_nullability_and_metadata_flags() {
        let strings = d2(&["kotlin/Function1"]);
        let types = table(1);
        let names = JvmNameResolver::new(&types, &strings);
        let mut r = Reader::new(&names, None, None, false, MAX_DECODED_SIZE);
        let suspend = PbType {
            flags: Some(1),
            nullable: Some(true),
            ..class_type(0)
        };
        let t = r.read_type((&suspend, false), &Scope::ROOT, 0).unwrap();
        assert_eq!(t.flags, KmTypeFlags(0b11));
        assert!(t.flags.is_suspend() && t.is_nullable());
    }

    #[test]
    fn a_cyclic_type_table_is_too_deep_not_endless() {
        let strings = d2(&["kotlin/collections/List"]);
        let types = table(1);
        let names = JvmNameResolver::new(&types, &strings);
        // Entry 0 is List<entry 0>.
        let tt = PbTypeTable {
            type_: vec![PbType {
                argument: vec![PbTypeArgument {
                    type_id: Some(0),
                    ..PbTypeArgument::default()
                }],
                ..class_type(0)
            }],
            first_nullable: None,
        };
        let mut r = Reader::new(&names, Some(&tt), None, false, MAX_DECODED_SIZE);
        let t = r.table_type(0).unwrap();
        assert_eq!(
            r.read_type(t, &Scope::ROOT, 0),
            Err(Error::TypeTooDeep { at: 0 })
        );
    }

    #[test]
    fn shared_type_table_entries_are_bounded_in_total() {
        let strings = d2(&["kotlin/Pair"]);
        let types = table(1);
        let names = JvmNameResolver::new(&types, &strings);
        // Entry i is Pair<entry i+1, entry i+1>: 2^40 nodes when expanded.
        let n = 40;
        let tt = PbTypeTable {
            type_: (0..=n)
                .map(|i| {
                    let arg = PbTypeArgument {
                        type_id: Some(i + 1),
                        ..PbTypeArgument::default()
                    };
                    if i == n {
                        class_type(0)
                    } else {
                        PbType {
                            argument: vec![arg.clone(), arg],
                            ..class_type(0)
                        }
                    }
                })
                .collect(),
            first_nullable: None,
        };
        // The budget stops this first; without one, MAX_TYPES does.
        let mut r = Reader::new(&names, Some(&tt), None, false, MAX_DECODED_SIZE);
        let t = r.table_type(0).unwrap();
        assert_eq!(
            r.read_type(t, &Scope::ROOT, 0),
            Err(Error::BudgetExceeded {
                limit: MAX_DECODED_SIZE
            })
        );
        let mut r = Reader::new(&names, Some(&tt), None, false, usize::MAX);
        let t = r.table_type(0).unwrap();
        assert_eq!(
            r.read_type(t, &Scope::ROOT, 0),
            Err(Error::TooManyTypes { at: 0 })
        );
    }

    /// A type table of `MAX_TYPE_DEPTH` entries, each nesting the next one the way
    /// `path` says (0 argument, 1 outer, 2 flexible upper bound, 3 abbreviated). The last
    /// one carries a type annotation whose argument is an array nested `annotation`
    /// levels deep.
    fn chain(path: usize, annotation: usize) -> PbTypeTable {
        let n = MAX_TYPE_DEPTH as i32 - 1;
        let mut value = PbAnnotationValue {
            type_: Some(PbValueType::String),
            string_value: Some(0),
            ..PbAnnotationValue::default()
        };
        for _ in 0..annotation {
            value = PbAnnotationValue {
                type_: Some(PbValueType::Array),
                array_element: vec![value],
                ..PbAnnotationValue::default()
            };
        }
        let deep = PbAnnotation {
            id: Some(0),
            argument: vec![crate::schema::PbAnnotationArgument {
                name_id: Some(0),
                value: Some(value),
                ..crate::schema::PbAnnotationArgument::default()
            }],
            ..PbAnnotation::default()
        };
        PbTypeTable {
            type_: (0..=n)
                .map(|i| {
                    let mut t = class_type(0);
                    if i == n {
                        t.annotation = vec![deep.clone()];
                        return t;
                    }
                    let next = Some(i + 1);
                    match path {
                        0 => {
                            t.argument = vec![PbTypeArgument {
                                type_id: next,
                                ..PbTypeArgument::default()
                            }];
                        }
                        1 => t.outer_type_id = next,
                        2 => t.flexible_upper_bound_id = next,
                        _ => t.abbreviated_type_id = next,
                    }
                    t
                })
                .collect(),
            first_nullable: None,
        }
    }

    #[test]
    fn deep_types_need_little_stack() {
        // For each way types nest, a chain of MAX_TYPE_DEPTH types whose deepest one has
        // an annotation nested 60 levels deep (protobuf's depth limit allows no more
        // under a type table) is read and dropped on a 640 KiB stack, well under the
        // 1 MiB the mutation tests give a fixture, in a debug build. One level more is
        // too deep.
        for path in 0..4 {
            let handle = std::thread::Builder::new()
                .name(format!("path {path}"))
                .stack_size(640 << 10)
                .spawn(move || {
                    let strings = d2(&["kotlin/collections/List"]);
                    let types = table(1);
                    let names = JvmNameResolver::new(&types, &strings);
                    let tt = chain(path, 60);
                    let mut r = Reader::new(&names, Some(&tt), None, false, MAX_DECODED_SIZE);
                    let t = r.table_type(0).unwrap();
                    let ty = r.read_type(t, &Scope::ROOT, 0).unwrap();
                    drop(ty);
                    let mut r = Reader::new(&names, Some(&tt), None, false, MAX_DECODED_SIZE);
                    let t = r.table_type(0).unwrap();
                    r.read_type(t, &Scope::ROOT, 1)
                })
                .unwrap();
            assert_eq!(
                handle.join().unwrap(),
                Err(Error::TypeTooDeep { at: 0 }),
                "path {path}"
            );
        }
    }

    /// Entry 0 is `class_type(0)` with `stars` star arguments and `annotation` as its
    /// annotations; entry i (1 to 12) is `Pair<entry i-1, entry i-1>`, so reading entry
    /// 12 reads entry 0 4,096 times and 8,191 types in all.
    fn shared_dag(stars: usize, annotation: Vec<PbAnnotation>) -> PbTypeTable {
        let star = PbTypeArgument {
            projection: Some(PbProjection::Star),
            ..PbTypeArgument::default()
        };
        let mut type_ = vec![PbType {
            argument: vec![star; stars],
            annotation,
            ..class_type(0)
        }];
        for i in 1..=12 {
            let arg = PbTypeArgument {
                type_id: Some(i - 1),
                ..PbTypeArgument::default()
            };
            type_.push(PbType {
                argument: vec![arg.clone(), arg],
                ..class_type(0)
            });
        }
        PbTypeTable {
            type_,
            first_nullable: None,
        }
    }

    fn read_entry(names: &JvmNameResolver<'_>, tt: &PbTypeTable, id: i32) -> Result<KmType> {
        let mut r = Reader::new(names, Some(tt), None, false, MAX_DECODED_SIZE);
        let t = r.table_type(id).unwrap();
        r.read_type(t, &Scope::ROOT, 0)
    }

    #[test]
    fn shared_types_are_charged_every_time_they_are_read() {
        let exceeded = Err(Error::BudgetExceeded {
            limit: MAX_DECODED_SIZE,
        });
        let types = table(1);
        let short = d2(&["a"]);
        let names = JvmNameResolver::new(&types, &short);
        // 8,191 types with one-letter names fit in the budget ...
        assert!(read_entry(&names, &shared_dag(0, vec![]), 12).is_ok());
        // ... but not with a 4,096-unit name each (32 MiB of names) ...
        let long = vec!["a".repeat(4096).encode_utf16().collect::<Vec<u16>>()];
        let long_names = JvmNameResolver::new(&types, &long);
        assert!(read_entry(&long_names, &shared_dag(0, vec![]), 0).is_ok());
        assert_eq!(
            read_entry(&long_names, &shared_dag(0, vec![]), 12),
            exceeded
        );
        // ... nor with 100 star arguments on the shared entry, read 4,096 times ...
        let stars = shared_dag(100, vec![]);
        assert!(read_entry(&names, &stars, 0).is_ok());
        assert_eq!(read_entry(&names, &stars, 12), exceeded);
        // ... nor with a type annotation on it whose argument is an array of 1,000
        // values.
        let value = PbAnnotationValue {
            type_: Some(PbValueType::Array),
            array_element: vec![PbAnnotationValue::default(); 1000],
            ..PbAnnotationValue::default()
        };
        let annotation = PbAnnotation {
            id: Some(0),
            argument: vec![crate::schema::PbAnnotationArgument {
                name_id: Some(0),
                value: Some(value),
                ..crate::schema::PbAnnotationArgument::default()
            }],
            ..PbAnnotation::default()
        };
        let annotated = shared_dag(0, vec![annotation]);
        assert!(read_entry(&names, &annotated, 0).is_ok());
        assert_eq!(read_entry(&names, &annotated, 12), exceeded);
    }

    #[test]
    fn a_requirement_message_is_charged_every_time_it_is_named() {
        let strings = vec!["m".repeat(65_535).encode_utf16().collect::<Vec<u16>>()];
        let types = table(1);
        let names = JvmNameResolver::new(&types, &strings);
        let vt = PbVersionRequirementTable {
            requirement: vec![PbVersionRequirement {
                message: Some(0),
                ..PbVersionRequirement::default()
            }],
        };
        let mut r = Reader::new(&names, None, Some(&vt), false, MAX_DECODED_SIZE);
        assert_eq!(r.version_requirements(&[0; 100]).unwrap().len(), 100);
        let mut r = Reader::new(&names, None, Some(&vt), false, MAX_DECODED_SIZE);
        assert_eq!(
            r.version_requirements(&[0; 1000]),
            Err(Error::BudgetExceeded {
                limit: MAX_DECODED_SIZE
            })
        );
    }

    #[test]
    fn more_type_ids_than_types_left_fail_before_they_are_collected() {
        let strings = d2(&["a"]);
        let types = table(1);
        let names = JvmNameResolver::new(&types, &strings);
        let tt = PbTypeTable {
            type_: vec![class_type(0)],
            first_nullable: None,
        };
        let mut r = Reader::new(&names, Some(&tt), None, false, MAX_DECODED_SIZE);
        let ids = vec![0; MAX_TYPES + 1];
        assert_eq!(
            r.read_types(&[], &ids, &Scope::ROOT, 7),
            Err(Error::TooManyTypes { at: 7 })
        );
        assert_eq!(
            r.read_types(&[], &ids[..3], &Scope::ROOT, 7).unwrap().len(),
            3
        );
    }

    #[test]
    fn long_lists_keyed_by_name_keep_kotlins_map_semantics() {
        // Names n0..n19 are strings 0..19.
        let names_list: Vec<String> = (0..20).map(|i| format!("n{i}")).collect();
        let strings: Vec<Vec<u16>> = names_list
            .iter()
            .map(|s| s.encode_utf16().collect())
            .collect();
        let types = table(20);
        let names = JvmNameResolver::new(&types, &strings);
        let mut r = Reader::new(&names, None, None, false, MAX_DECODED_SIZE);
        // Twenty arguments named n0..n19, then n3 and n15 again: they keep their
        // positions and take the later values.
        let arg = |name: i32, v: i64| crate::schema::PbAnnotationArgument {
            name_id: Some(name),
            value: Some(PbAnnotationValue {
                type_: Some(PbValueType::Int),
                int_value: Some(v),
                ..PbAnnotationValue::default()
            }),
            ..crate::schema::PbAnnotationArgument::default()
        };
        let mut args: Vec<_> = (0..20).map(|i| arg(i, i64::from(i))).collect();
        args.push(arg(3, 300));
        args.push(arg(15, 1500));
        let a = r
            .annotation(&PbAnnotation {
                id: Some(0),
                argument: args,
                ..PbAnnotation::default()
            })
            .unwrap();
        assert_eq!(a.arguments.len(), 20);
        for (i, (name, value)) in a.arguments.iter().enumerate() {
            let expected = match i {
                3 => 300,
                15 => 1500,
                _ => i as i32,
            };
            assert_eq!(name, &names_list[i]);
            assert_eq!(value, &KmAnnotationArgument::Int(expected));
        }
        // Plugin data in the same way.
        let data = |id: i32, b: u8| PbCompilerPluginData {
            plugin_id: Some(id),
            data: Some(vec![b]),
            ..PbCompilerPluginData::default()
        };
        let mut list: Vec<_> = (0..12).map(|i| data(i, i as u8)).collect();
        list.push(data(11, 99));
        list.push(data(0, 98));
        let out = r.plugin_data(&list).unwrap();
        assert_eq!(out.len(), 12);
        assert_eq!(
            (out[0].plugin_id.as_str(), &out[0].data[..]),
            ("n0", &[98][..])
        );
        assert_eq!(
            (out[11].plugin_id.as_str(), &out[11].data[..]),
            ("n11", &[99][..])
        );
        // Type parameters by name, in a scope of many: the last declaration of a name
        // wins, and enclosing scopes are searched after it.
        let tp = |id: i32, name: i32| PbTypeParameter {
            id: Some(id),
            name: Some(name),
            ..PbTypeParameter::default()
        };
        let mut params: Vec<_> = (0..12).map(|i| tp(i, i)).collect();
        params.push(tp(42, 5));
        let outer_params = [tp(100, 19)];
        let outer = Scope::new(&outer_params, None);
        let inner = Scope::new(&params, Some(&outer));
        assert!(inner.by_name.is_some() && outer.by_name.is_none());
        assert_eq!(inner.id_of(5), Some(42));
        assert_eq!(inner.id_of(11), Some(11));
        assert_eq!(inner.id_of(19), Some(100));
        assert_eq!(inner.id_of(18), None);
    }

    #[test]
    fn version_requirements_decode_both_layouts() {
        let strings = d2(&["msg"]);
        let types = table(1);
        let names = JvmNameResolver::new(&types, &strings);
        let vt = PbVersionRequirementTable {
            requirement: vec![
                // 1.4.2 in the short layout: 1 | 4 << 3 | 2 << 7.
                PbVersionRequirement {
                    version: Some(1 | 4 << 3 | 2 << 7),
                    version_full: None,
                    level: Some(KmVersionRequirementLevel::Warning),
                    error_code: Some(7),
                    message: Some(0),
                    version_kind: Some(KmVersionRequirementVersionKind::CompilerVersion),
                },
                // 1.20.300 in the full layout, which wins.
                PbVersionRequirement {
                    version: Some(1),
                    version_full: Some(1 | 20 << 8 | 300 << 16),
                    ..PbVersionRequirement::default()
                },
                PbVersionRequirement::default(),
            ],
        };
        let mut r = Reader::new(&names, None, Some(&vt), false, MAX_DECODED_SIZE);
        let a = r.version_requirement(0).unwrap();
        assert_eq!(
            a,
            KmVersionRequirement {
                kind: Some(KmVersionRequirementVersionKind::CompilerVersion),
                level: KmVersionRequirementLevel::Warning,
                error_code: Some(7),
                message: Some("msg".into()),
                version: KmVersion {
                    major: 1,
                    minor: 4,
                    patch: 2
                },
            }
        );
        let b = r.version_requirement(1).unwrap();
        // 300 & 255 = 44.
        assert_eq!(
            b.version,
            KmVersion {
                major: 1,
                minor: 20,
                patch: 44
            }
        );
        assert_eq!(b.level, KmVersionRequirementLevel::Error);
        assert_eq!(
            b.kind,
            Some(KmVersionRequirementVersionKind::LanguageVersion)
        );
        assert_eq!(
            r.version_requirement(2).unwrap().version,
            KmVersion::INFINITY
        );
        assert_eq!(
            r.version_requirement(3),
            Err(Error::VersionRequirementIndex { index: 3, len: 3 })
        );
        // Metadata before 1.4 ignores what the table lacks.
        let mut r = Reader::new(&names, None, Some(&vt), true, MAX_DECODED_SIZE);
        let unknown = r.version_requirement(-1).unwrap();
        assert_eq!(unknown.kind, None);
        assert_eq!(unknown.level, KmVersionRequirementLevel::Hidden);
        assert_eq!(unknown.version, KmVersion::INFINITY);
    }

    #[test]
    fn annotation_arguments_follow_the_runtime_defaults() {
        let strings = d2(&["a/A", "x", "y", "s", "E"]);
        let types = table(5);
        let names = JvmNameResolver::new(&types, &strings);
        let mut r = Reader::new(&names, None, None, false, MAX_DECODED_SIZE);
        let value = |t: Option<PbValueType>| PbAnnotationValue {
            type_: t,
            int_value: Some(-1),
            ..PbAnnotationValue::default()
        };
        // No type is a Byte; Char keeps sixteen bits; unsigned values keep their bits.
        assert_eq!(
            r.argument(&value(None)).unwrap(),
            KmAnnotationArgument::Byte(-1)
        );
        assert_eq!(
            r.argument(&value(Some(PbValueType::Char))).unwrap(),
            KmAnnotationArgument::Char(0xFFFF)
        );
        let unsigned = |t| PbAnnotationValue {
            flags: Some(1),
            ..value(Some(t))
        };
        assert_eq!(
            r.argument(&unsigned(PbValueType::Byte)).unwrap(),
            KmAnnotationArgument::UByte(255)
        );
        assert_eq!(
            r.argument(&unsigned(PbValueType::Long)).unwrap(),
            KmAnnotationArgument::ULong(u64::MAX)
        );
        assert_eq!(
            r.argument(&unsigned(PbValueType::String)),
            Err(Error::UnsignedNonInteger { at: 0 })
        );
        let class = |dims| PbAnnotationValue {
            type_: Some(PbValueType::Class),
            class_id: Some(0),
            array_dimension_count: dims,
            ..PbAnnotationValue::default()
        };
        assert_eq!(
            r.argument(&class(None)).unwrap(),
            KmAnnotationArgument::KClass("a/A".into())
        );
        assert_eq!(
            r.argument(&class(Some(2))).unwrap(),
            KmAnnotationArgument::ArrayKClass {
                class_name: "a/A".into(),
                array_dimension_count: 2
            }
        );
        assert_eq!(
            r.argument(&class(Some(-1))),
            Err(Error::BadArrayDimension { count: -1, at: 0 })
        );
        let enum_value = PbAnnotationValue {
            type_: Some(PbValueType::Enum),
            class_id: Some(0),
            enum_value_id: Some(4),
            ..PbAnnotationValue::default()
        };
        assert_eq!(
            r.argument(&enum_value).unwrap(),
            KmAnnotationArgument::Enum {
                enum_class_name: "a/A".into(),
                enum_entry_name: "E".into()
            }
        );
        // An argument named twice keeps its first position and its last value.
        let arg = |name: i32, s: i32| crate::schema::PbAnnotationArgument {
            at: 0,
            name_id: Some(name),
            value: Some(PbAnnotationValue {
                type_: Some(PbValueType::String),
                string_value: Some(s),
                ..PbAnnotationValue::default()
            }),
        };
        let a = PbAnnotation {
            at: 0,
            id: Some(0),
            argument: vec![arg(1, 3), arg(2, 3), arg(1, 4)],
        };
        let a = r.annotation(&a).unwrap();
        assert_eq!(a.class_name, "a/A");
        assert_eq!(
            a.arguments,
            [
                ("x".to_owned(), KmAnnotationArgument::String("E".into())),
                ("y".to_owned(), KmAnnotationArgument::String("s".into())),
            ]
        );
    }

    #[test]
    fn signatures_are_computed_when_the_metadata_leaves_them_out() {
        let strings = d2(&[
            "f",
            "kotlin/Int",
            "kotlin/String",
            "T",
            "getF",
            "()I",
            "x",
            "Lfoo;",
        ]);
        let types = table(8);
        let names = JvmNameResolver::new(&types, &strings);
        let mut r = Reader::new(&names, None, None, false, MAX_DECODED_SIZE);
        let param = |t: PbType| PbValueParameter {
            name: Some(6),
            type_: Some(Box::new(t)),
            ..PbValueParameter::default()
        };
        let f = PbFunction {
            name: Some(0),
            receiver_type: Some(Box::new(class_type(2))),
            value_parameter: vec![param(class_type(1))],
            return_type: Some(Box::new(class_type(1))),
            ..PbFunction::default()
        };
        let sig = r.method_signature(&f).unwrap().unwrap();
        assert_eq!(sig.to_string(), "f(Ljava/lang/String;I)I");
        // A type parameter has no default descriptor: no signature.
        let generic = PbFunction {
            value_parameter: vec![param(PbType {
                type_parameter: Some(0),
                ..PbType::default()
            })],
            ..f.clone()
        };
        assert_eq!(r.method_signature(&generic).unwrap(), None);
        // A descriptor in the metadata wins, a name alone keeps the computed one.
        let named = PbFunction {
            method_signature: Some(PbJvmMethodSignature {
                name: Some(4),
                desc: None,
            }),
            ..f.clone()
        };
        assert_eq!(
            r.method_signature(&named).unwrap().unwrap().to_string(),
            "getF(Ljava/lang/String;I)I"
        );
        let c = PbConstructor {
            value_parameter: vec![param(class_type(1))],
            ..PbConstructor::default()
        };
        assert_eq!(
            r.constructor_signature(&c).unwrap().unwrap().to_string(),
            "<init>(I)V"
        );
        // A field signature needs the field message; its parts default.
        let p = PbProperty {
            name: Some(6),
            return_type: Some(Box::new(class_type(2))),
            property_signature: Some(PbJvmPropertySignature {
                field: Some(PbJvmFieldSignature::default()),
                getter: Some(PbJvmMethodSignature {
                    name: Some(4),
                    desc: Some(5),
                }),
                ..PbJvmPropertySignature::default()
            }),
            ..PbProperty::default()
        };
        assert_eq!(
            r.field_signature(&p).unwrap().unwrap().to_string(),
            "x:Ljava/lang/String;"
        );
        let no_field = PbProperty {
            property_signature: Some(PbJvmPropertySignature::default()),
            ..p.clone()
        };
        assert_eq!(r.field_signature(&no_field).unwrap(), None);
        // An accessor signature without a descriptor reads string 0.
        let half = PbJvmMethodSignature {
            name: Some(4),
            desc: None,
        };
        assert_eq!(
            r.plain_signature(Some(&half)).unwrap().unwrap().to_string(),
            "getFf"
        );
    }

    #[test]
    fn accessor_flags_default_to_the_shared_property_bits() {
        // A public final var with getter and setter: public final accessors.
        assert_eq!(default_accessor_flags(1798, 0), Ok(6));
        // hasAnnotations, private, abstract, var: the first three survive.
        let flags = 1 | 1 << 1 | 2 << 4 | 1 << 8;
        assert_eq!(default_accessor_flags(flags, 0), Ok(1 | 1 << 1 | 2 << 4));
        // Visibility 7 is undefined, and Kotlin cannot derive accessor flags from it.
        assert_eq!(
            default_accessor_flags(0x13F, 0),
            Err(Error::UndefinedVisibility {
                flags: 0x13F,
                at: 0
            })
        );
    }
}
