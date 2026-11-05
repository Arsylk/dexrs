//! The JSON of `tools/kmdump` (see its README.md), built from what dex-rs decodes.
//!
//! `KmDump.java` prints what kotlin-metadata-jvm 2.4.21 reads from every
//! `kotlin.Metadata` annotation of a fixture into
//! `fixtures/ref/<fixture>.kotlin-metadata.json`. This module builds the same JSON
//! value from dex-rs's structures, member for member and in the same order, so the two
//! can be compared structurally. Every function mirrors the Java method of the same
//! name.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use dexrs_kotlin::{
    KmAnnotation, KmAnnotationArgument, KmClass, KmClassifier, KmConstructor, KmFunction,
    KmModality, KmPackage, KmProperty, KmPropertyAccessorAttributes, KmType, KmTypeAlias,
    KmTypeParameter, KmTypeProjection, KmValueParameter, KmVariance, KmVisibility,
    KotlinClassMetadata, KotlinHeader, KotlinMetadata, read_header,
};

use super::for_each_class;
use super::json::Json;

/// The JSON object of every class with Kotlin metadata in the fixture at `path`, keyed
/// by descriptor, in UTF-16 order. A descriptor defined more than once is reported for
/// its first definition, as `KmDump.java` (and ART) do.
pub fn dump(path: &Path) -> Json {
    let mut seen: HashSet<Vec<u16>> = HashSet::new();
    let mut entries: BTreeMap<Vec<u16>, Json> = BTreeMap::new();
    for_each_class(path, |class| {
        if !seen.insert(class.descriptor.clone()) {
            return;
        }
        let entry = match read_header(class.dex, &class.def) {
            Ok(None) => return,
            Ok(Some(h)) => entry(&h),
            Err(e) => failed(Json::Null, &e.to_string()),
        };
        entries.insert(class.descriptor.clone(), entry);
    });
    Json::Object(
        entries
            .into_iter()
            .map(|(k, v)| (String::from_utf16_lossy(&k), v))
            .collect(),
    )
}

struct Obj(Vec<(String, Json)>);

impl Obj {
    fn new() -> Self {
        Self(Vec::new())
    }

    fn put(&mut self, k: &str, v: Json) {
        self.0.push((k.to_owned(), v));
    }

    fn done(self) -> Json {
        Json::Object(self.0)
    }
}

fn header_json(h: &KotlinHeader) -> Json {
    let mut m = Obj::new();
    m.put("k", h.kind.map_or(Json::Null, |k| Json::int(k.into())));
    m.put(
        "mv",
        h.metadata_version.as_ref().map_or(Json::Null, |mv| {
            Json::Array(mv.iter().map(|&n| Json::int(n.into())).collect())
        }),
    );
    m.put(
        "xi",
        h.extra_int.map_or(Json::Null, |n| Json::int(n.into())),
    );
    m.put("xs", Json::opt_str(h.extra_string.as_deref()));
    m.put("pn", Json::opt_str(h.package_name.as_deref()));
    m.done()
}

fn failed(header: Json, error: &str) -> Json {
    let mut e = Obj::new();
    e.put("header", header);
    e.put("kind", Json::Null);
    e.put("metadataVersion", Json::Null);
    e.put("lenient", Json::Bool(true));
    e.put("error", Json::str(error));
    e.done()
}

/// Whether kotlin-metadata-jvm 2.4.21's `readStrict` accepts the version: newer than
/// 1.0 and, comparing major and minor only, not newer than 2.5 (2.4 when `xi` asks for
/// strict version semantics). Otherwise `KmDump.java` falls back to `readLenient`.
fn strict_accepts(m: &KotlinClassMetadata) -> bool {
    let v = m.version;
    let limit = if m.flags & (1 << 3) != 0 {
        (2, 4)
    } else {
        (2, 5)
    };
    v.major >= 1 && !(v.major == 1 && v.minor == 0) && (v.major, v.minor) <= limit
}

fn entry(h: &KotlinHeader) -> Json {
    let m = match h.decode() {
        Ok(m) => m,
        Err(e) => return failed(header_json(h), &e.to_string()),
    };
    let mut e = Obj::new();
    e.put("header", header_json(h));
    e.put("kind", Json::str(m.metadata.kind_name()));
    e.put("metadataVersion", Json::str(&m.version.to_string()));
    e.put("lenient", Json::Bool(!strict_accepts(&m)));
    match &m.metadata {
        KotlinMetadata::Class(c) => class_members(&mut e, c),
        KotlinMetadata::FileFacade(p) => package_members(&mut e, p),
        KotlinMetadata::MultiFileClassPart {
            package,
            facade_class_name,
        } => {
            e.put("facadeClassName", Json::str(facade_class_name));
            package_members(&mut e, package);
        }
        KotlinMetadata::MultiFileClassFacade(parts) => {
            e.put("partClassNames", strings(parts));
        }
        KotlinMetadata::SyntheticClass(lambda) => {
            e.put("isLambda", Json::Bool(lambda.is_some()));
            e.put(
                "function",
                lambda
                    .as_ref()
                    .map_or(Json::Null, |l| function(&l.function, &Scope::root())),
            );
        }
        KotlinMetadata::Unknown => {}
    }
    e.done()
}

/// `KmDump.Scope`: the type parameter names a type can use, the declaration's own
/// first (the first of a repeated id wins), then the enclosing class's.
struct Scope<'p> {
    outer: Option<&'p Scope<'p>>,
    names: HashMap<i32, String>,
}

impl Scope<'_> {
    fn root() -> Scope<'static> {
        Scope {
            outer: None,
            names: HashMap::new(),
        }
    }

    fn with<'s>(&'s self, params: &[KmTypeParameter]) -> Scope<'s> {
        let mut names = HashMap::new();
        for p in params {
            names.entry(p.id).or_insert_with(|| p.name.clone());
        }
        Scope {
            outer: Some(self),
            names,
        }
    }

    fn name(&self, id: i32) -> String {
        let mut s = Some(self);
        while let Some(scope) = s {
            if let Some(n) = scope.names.get(&id) {
                return n.clone();
            }
            s = scope.outer;
        }
        format!("T#{id}")
    }
}

fn class_members(e: &mut Obj, c: &KmClass) {
    let root = Scope::root();
    let cs = root.with(&c.type_parameters);
    e.put("name", Json::str(&c.name));
    e.put("flags", class_flags(c));
    e.put(
        "typeParameters",
        list(&c.type_parameters, |t| type_parameter(t, &cs)),
    );
    e.put(
        "supertypes",
        list(&c.supertypes, |t| Json::str(&ty(t, &cs))),
    );
    e.put(
        "constructors",
        list(&c.constructors, |k| constructor(k, &cs)),
    );
    e.put("functions", list(&c.functions, |f| function(f, &cs)));
    e.put("properties", list(&c.properties, |p| property(p, &cs)));
    e.put("typeAliases", list(&c.type_aliases, |a| type_alias(a, &cs)));
    e.put("nestedClasses", strings(&c.nested_classes));
    e.put(
        "companionObject",
        Json::opt_str(c.companion_object.as_deref()),
    );
    e.put("sealedSubclasses", strings(&c.sealed_subclasses));
    e.put(
        "enumEntries",
        list(&c.enum_entries, |entry| Json::str(&entry.name)),
    );
    e.put(
        "inlineClassUnderlyingPropertyName",
        Json::opt_str(c.inline_class_underlying_property_name.as_deref()),
    );
    e.put(
        "inlineClassUnderlyingType",
        c.inline_class_underlying_type
            .as_ref()
            .map_or(Json::Null, |t| Json::str(&ty(t, &cs))),
    );
    e.put("moduleName", Json::str(&c.module_name));
    e.put(
        "anonymousObjectOriginName",
        Json::opt_str(c.anonymous_object_origin_name.as_deref()),
    );
    e.put(
        "localDelegatedProperties",
        list(&c.local_delegated_properties, |p| property(p, &cs)),
    );
}

fn package_members(e: &mut Obj, p: &KmPackage) {
    let root = Scope::root();
    let s = &root;
    e.put("functions", list(&p.functions, |f| function(f, s)));
    e.put("properties", list(&p.properties, |x| property(x, s)));
    e.put("typeAliases", list(&p.type_aliases, |a| type_alias(a, s)));
    e.put("moduleName", Json::str(&p.module_name));
    e.put(
        "localDelegatedProperties",
        list(&p.local_delegated_properties, |x| property(x, s)),
    );
}

fn constructor(k: &KmConstructor, s: &Scope<'_>) -> Json {
    let mut m = Obj::new();
    m.put("flags", {
        let mut f = Flags::new();
        f.visibility(k.flags.visibility());
        f.flag("isSecondary", k.flags.is_secondary());
        f.flag(
            "hasNonStableParameterNames",
            k.flags.has_non_stable_parameter_names(),
        );
        f.flag("hasAnnotations", k.flags.has_annotations());
        f.done()
    });
    m.put(
        "valueParameters",
        list(&k.value_parameters, |p| value_parameter(p, s)),
    );
    m.put(
        "signature",
        Json::opt_str(k.signature.as_ref().map(ToString::to_string).as_deref()),
    );
    m.done()
}

fn function(f: &KmFunction, outer: &Scope<'_>) -> Json {
    let s = outer.with(&f.type_parameters);
    let mut m = Obj::new();
    m.put("name", Json::str(&f.name));
    m.put("flags", {
        let fl = f.flags;
        let mut x = Flags::new();
        x.visibility(fl.visibility());
        x.modality(fl.modality());
        x.name(fl.kind().name());
        x.flag("isOperator", fl.is_operator());
        x.flag("isInfix", fl.is_infix());
        x.flag("isInline", fl.is_inline());
        x.flag("isTailrec", fl.is_tailrec());
        x.flag("isExternal", fl.is_external());
        x.flag("isSuspend", fl.is_suspend());
        x.flag("isExpect", fl.is_expect());
        x.flag(
            "hasNonStableParameterNames",
            fl.has_non_stable_parameter_names(),
        );
        x.flag("hasAnnotations", fl.has_annotations());
        x.done()
    });
    m.put(
        "typeParameters",
        list(&f.type_parameters, |t| type_parameter(t, &s)),
    );
    m.put(
        "receiverParameterType",
        type_or_null(f.receiver_parameter_type.as_ref(), &s),
    );
    m.put(
        "valueParameters",
        list(&f.value_parameters, |p| value_parameter(p, &s)),
    );
    m.put("returnType", Json::str(&ty(&f.return_type, &s)));
    m.put(
        "signature",
        Json::opt_str(f.signature.as_ref().map(ToString::to_string).as_deref()),
    );
    m.put(
        "lambdaClassOriginName",
        Json::opt_str(f.lambda_class_origin_name.as_deref()),
    );
    m.done()
}

fn property(p: &KmProperty, outer: &Scope<'_>) -> Json {
    let s = outer.with(&p.type_parameters);
    let mut m = Obj::new();
    m.put("name", Json::str(&p.name));
    m.put("flags", {
        let fl = p.flags;
        let mut x = Flags::new();
        x.visibility(fl.visibility());
        x.modality(fl.modality());
        x.name(fl.kind().name());
        x.flag("isVar", fl.is_var());
        x.flag("isConst", fl.is_const());
        x.flag("isLateinit", fl.is_lateinit());
        x.flag("hasConstant", fl.has_constant());
        x.flag("isExternal", fl.is_external());
        x.flag("isDelegated", fl.is_delegated());
        x.flag("isExpect", fl.is_expect());
        x.flag("hasAnnotations", fl.has_annotations());
        x.flag(
            "isMovedFromInterfaceCompanion",
            p.jvm_flags.is_moved_from_interface_companion(),
        );
        x.done()
    });
    m.put("getterFlags", accessor_flags(&p.getter));
    m.put(
        "setterFlags",
        p.setter.as_ref().map_or(Json::Null, accessor_flags),
    );
    m.put(
        "typeParameters",
        list(&p.type_parameters, |t| type_parameter(t, &s)),
    );
    m.put(
        "receiverParameterType",
        type_or_null(p.receiver_parameter_type.as_ref(), &s),
    );
    m.put("returnType", Json::str(&ty(&p.return_type, &s)));
    m.put(
        "setterParameter",
        p.setter_parameter
            .as_ref()
            .map_or(Json::Null, |v| value_parameter(v, &s)),
    );
    let sig = |x: Option<String>| Json::opt_str(x.as_deref());
    m.put(
        "fieldSignature",
        sig(p.field_signature.as_ref().map(ToString::to_string)),
    );
    m.put(
        "getterSignature",
        sig(p.getter_signature.as_ref().map(ToString::to_string)),
    );
    m.put(
        "setterSignature",
        sig(p.setter_signature.as_ref().map(ToString::to_string)),
    );
    m.put(
        "syntheticMethodForAnnotations",
        sig(p
            .synthetic_method_for_annotations
            .as_ref()
            .map(ToString::to_string)),
    );
    m.put(
        "syntheticMethodForDelegate",
        sig(p
            .synthetic_method_for_delegate
            .as_ref()
            .map(ToString::to_string)),
    );
    m.done()
}

fn accessor_flags(a: &KmPropertyAccessorAttributes) -> Json {
    let fl = a.flags;
    let mut x = Flags::new();
    x.visibility(fl.visibility());
    x.modality(fl.modality());
    x.flag("isNotDefault", fl.is_not_default());
    x.flag("isExternal", fl.is_external());
    x.flag("isInline", fl.is_inline());
    x.flag("hasAnnotations", fl.has_annotations());
    x.done()
}

fn value_parameter(p: &KmValueParameter, s: &Scope<'_>) -> Json {
    let mut m = Obj::new();
    m.put("name", Json::str(&p.name));
    m.put("flags", {
        let fl = p.flags;
        let mut x = Flags::new();
        x.flag("declaresDefaultValue", fl.declares_default_value());
        x.flag("isCrossinline", fl.is_crossinline());
        x.flag("isNoinline", fl.is_noinline());
        x.flag("hasAnnotations", fl.has_annotations());
        x.done()
    });
    m.put("type", Json::str(&ty(&p.type_, s)));
    m.put(
        "varargElementType",
        type_or_null(p.vararg_element_type.as_ref(), s),
    );
    m.done()
}

fn type_parameter(t: &KmTypeParameter, s: &Scope<'_>) -> Json {
    let mut m = Obj::new();
    m.put("id", Json::int(t.id.into()));
    m.put("name", Json::str(&t.name));
    m.put("variance", Json::str(t.variance.name()));
    let mut f = Flags::new();
    f.flag("isReified", t.flags.is_reified());
    m.put("flags", f.done());
    m.put(
        "upperBounds",
        list(&t.upper_bounds, |b| Json::str(&ty(b, s))),
    );
    m.done()
}

fn type_alias(a: &KmTypeAlias, outer: &Scope<'_>) -> Json {
    let s = outer.with(&a.type_parameters);
    let mut m = Obj::new();
    m.put("name", Json::str(&a.name));
    m.put("flags", {
        let mut x = Flags::new();
        x.visibility(a.flags.visibility());
        x.flag("hasAnnotations", a.flags.has_annotations());
        x.done()
    });
    m.put(
        "typeParameters",
        list(&a.type_parameters, |t| type_parameter(t, &s)),
    );
    m.put("underlyingType", Json::str(&ty(&a.underlying_type, &s)));
    m.put("expandedType", Json::str(&ty(&a.expanded_type, &s)));
    m.done()
}

fn list<T>(items: &[T], render: impl FnMut(&T) -> Json) -> Json {
    Json::Array(items.iter().map(render).collect())
}

fn strings(items: &[String]) -> Json {
    Json::Array(items.iter().map(|s| Json::str(s)).collect())
}

fn type_or_null(t: Option<&KmType>, s: &Scope<'_>) -> Json {
    t.map_or(Json::Null, |t| Json::str(&ty(t, s)))
}

/// A `flags` list: the enum attributes' names, then the true booleans.
struct Flags(Vec<Json>);

impl Flags {
    fn new() -> Self {
        Self(Vec::new())
    }

    fn name(&mut self, n: &str) {
        self.0.push(Json::str(n));
    }

    fn visibility(&mut self, v: Option<KmVisibility>) {
        // kotlin-metadata-jvm fails on a visibility it does not define; the fixtures
        // have none.
        self.name(v.map_or("?", |v| v.name()));
    }

    fn modality(&mut self, m: KmModality) {
        self.name(m.name());
    }

    fn flag(&mut self, n: &str, set: bool) {
        if set {
            self.name(n);
        }
    }

    fn done(self) -> Json {
        Json::Array(self.0)
    }
}

fn class_flags(c: &KmClass) -> Json {
    let fl = c.flags;
    let mut x = Flags::new();
    x.visibility(fl.visibility());
    x.modality(fl.modality());
    x.name(fl.kind().map_or("?", |k| k.name()));
    x.flag("isInner", fl.is_inner());
    x.flag("isData", fl.is_data());
    x.flag("isExternal", fl.is_external());
    x.flag("isExpect", fl.is_expect());
    x.flag("isValue", fl.is_value());
    x.flag("isFunInterface", fl.is_fun_interface());
    x.flag("hasEnumEntries", fl.has_enum_entries());
    x.flag("hasAnnotations", fl.has_annotations());
    x.flag(
        "hasMethodBodiesInInterface",
        c.jvm_flags.has_method_bodies_in_interface(),
    );
    x.flag(
        "isCompiledInCompatibilityMode",
        c.jvm_flags.is_compiled_in_compatibility_mode(),
    );
    x.done()
}

/// `KmDump.type`: the type string of the README.
fn ty(t: &KmType, s: &Scope<'_>) -> String {
    let mut b = String::new();
    append_type(&mut b, t, s);
    b
}

fn append_type(b: &mut String, t: &KmType, s: &Scope<'_>) {
    for a in &t.annotations {
        b.push_str(&annotation_to_string(a));
        b.push(' ');
    }
    if t.is_raw {
        b.push_str("/* raw */ ");
    }
    if t.flags.is_suspend() {
        b.push_str("suspend ");
    }
    match &t.classifier {
        KmClassifier::Class(name) => match &t.outer_type {
            None => b.push_str(name),
            Some(outer) => {
                append_type(b, outer, s);
                b.push('.');
                b.push_str(name.rsplit('.').next().unwrap_or(name));
            }
        },
        KmClassifier::TypeAlias(name) => {
            b.push_str(name);
            b.push('^');
        }
        KmClassifier::TypeParameter(id) => b.push_str(&s.name(*id)),
    }
    if !t.arguments.is_empty() {
        b.push('<');
        for (i, p) in t.arguments.iter().enumerate() {
            if i > 0 {
                b.push_str(", ");
            }
            match p {
                KmTypeProjection::Star => b.push('*'),
                KmTypeProjection::Type { variance, type_ } => {
                    match variance {
                        KmVariance::In => b.push_str("in "),
                        KmVariance::Out => b.push_str("out "),
                        KmVariance::Invariant => {}
                    }
                    append_type(b, type_, s);
                }
            }
        }
        b.push('>');
    }
    if t.is_nullable() {
        b.push('?');
    }
    if t.flags.is_definitely_non_null() {
        b.push_str(" & Any");
    }
    if let Some(a) = &t.abbreviated_type {
        b.push_str(" /* = ");
        append_type(b, a, s);
        b.push_str(" */");
    }
    if let Some(u) = &t.flexible_type_upper_bound {
        b.push_str("..");
        append_type(b, &u.type_, s);
    }
}

/// `KmAnnotation.toString()` of kotlin-metadata-jvm.
fn annotation_to_string(a: &KmAnnotation) -> String {
    let args: Vec<String> = a
        .arguments
        .iter()
        .map(|(k, v)| format!("{k} = {}", argument_to_string(v)))
        .collect();
    format!("@{}({})", a.class_name, args.join(", "))
}

/// `KmAnnotationArgument.toString()` of kotlin-metadata-jvm.
fn argument_to_string(v: &KmAnnotationArgument) -> String {
    match v {
        KmAnnotationArgument::Byte(x) => format!("ByteValue({x})"),
        KmAnnotationArgument::Char(c) => format!(
            "CharValue({})",
            char::from_u32(u32::from(*c)).unwrap_or(char::REPLACEMENT_CHARACTER)
        ),
        KmAnnotationArgument::Short(x) => format!("ShortValue({x})"),
        KmAnnotationArgument::Int(x) => format!("IntValue({x})"),
        KmAnnotationArgument::Long(x) => format!("LongValue({x})"),
        KmAnnotationArgument::Float(x) => format!("FloatValue({})", java_float(*x)),
        KmAnnotationArgument::Double(x) => format!("DoubleValue({})", java_double(*x)),
        KmAnnotationArgument::Boolean(x) => format!("BooleanValue({x})"),
        KmAnnotationArgument::UByte(x) => format!("UByteValue({x})"),
        KmAnnotationArgument::UShort(x) => format!("UShortValue({x})"),
        KmAnnotationArgument::UInt(x) => format!("UIntValue({x})"),
        KmAnnotationArgument::ULong(x) => format!("ULongValue({x})"),
        KmAnnotationArgument::String(x) => format!("StringValue(\"{x}\")"),
        KmAnnotationArgument::KClass(n) => format!("KClassValue({n})"),
        KmAnnotationArgument::ArrayKClass {
            class_name,
            array_dimension_count,
        } => {
            let n = usize::try_from(*array_dimension_count).unwrap_or(0);
            format!(
                "ArrayKClassValue({}{class_name}{})",
                "kotlin/Array<".repeat(n),
                ">".repeat(n)
            )
        }
        KmAnnotationArgument::Enum {
            enum_class_name,
            enum_entry_name,
        } => format!("EnumValue({enum_class_name}.{enum_entry_name})"),
        KmAnnotationArgument::Annotation(a) => {
            format!("AnnotationValue({})", annotation_to_string(a))
        }
        KmAnnotationArgument::Array(elements) => {
            let e: Vec<String> = elements.iter().map(argument_to_string).collect();
            format!("ArrayValue([{}])", e.join(", "))
        }
    }
}

/// Java's `Double.toString`, from the shortest digits that round-trip.
pub fn java_double(d: f64) -> String {
    if d.is_nan() {
        "NaN".into()
    } else if d.is_infinite() {
        signed(d < 0.0, "Infinity")
    } else if d == 0.0 {
        signed(d.is_sign_negative(), "0.0")
    } else {
        signed(d < 0.0, &java_digits(&format!("{:e}", d.abs())))
    }
}

/// Java's `Float.toString`, from the shortest digits that round-trip.
pub fn java_float(f: f32) -> String {
    if f.is_nan() {
        "NaN".into()
    } else if f.is_infinite() {
        signed(f < 0.0, "Infinity")
    } else if f == 0.0 {
        signed(f.is_sign_negative(), "0.0")
    } else {
        signed(f < 0.0, &java_digits(&format!("{:e}", f.abs())))
    }
}

fn signed(negative: bool, s: &str) -> String {
    if negative {
        format!("-{s}")
    } else {
        s.to_owned()
    }
}

/// Java's layout of a positive number given as Rust's shortest `d[.ddd]e<exp>`: plain
/// from 10^-3 up to 10^7, else `d.dddE<exp>`, always with a fractional digit.
fn java_digits(sci: &str) -> String {
    let (mantissa, exp) = sci.split_once('e').unwrap_or((sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    if (-3..7).contains(&exp) {
        if exp >= 0 {
            let int_len = usize::try_from(exp + 1).unwrap_or(1);
            let mut int_part: String = digits.chars().take(int_len).collect();
            while int_part.len() < int_len {
                int_part.push('0');
            }
            let frac: String = digits.chars().skip(int_len).collect();
            format!("{int_part}.{}", if frac.is_empty() { "0" } else { &frac })
        } else {
            let zeros = usize::try_from(-exp - 1).unwrap_or(0);
            format!("0.{}{digits}", "0".repeat(zeros))
        }
    } else {
        let (first, rest) = digits.split_at(1.min(digits.len()));
        format!("{first}.{}E{exp}", if rest.is_empty() { "0" } else { rest })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_number_formatting() {
        assert_eq!(java_double(1.5), "1.5");
        assert_eq!(java_double(100.0), "100.0");
        assert_eq!(java_double(0.001), "0.001");
        assert_eq!(java_double(0.0001), "1.0E-4");
        assert_eq!(java_double(1e7), "1.0E7");
        assert_eq!(java_double(1_234_567.0), "1234567.0");
        assert_eq!(java_double(-0.0), "-0.0");
        assert_eq!(java_double(f64::NAN), "NaN");
        assert_eq!(java_float(f32::NEG_INFINITY), "-Infinity");
        assert_eq!(java_float(0.1), "0.1");
        assert_eq!(java_float(3.402_823_5e38), "3.4028235E38");
    }
}
