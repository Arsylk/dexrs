//! The line format of `tests/java/KmText.java`, printed from what dex-rs decodes.
//!
//! `KmText.java` prints what kotlin-metadata-jvm 2.4.21 reads from every
//! `kotlin.Metadata` annotation of a DEX file; its output for the fixtures is committed
//! under `tests/golden/<fixture>.kmtext`. This module prints the same lines from
//! dex-rs, so a line that differs names the field that differs. Every function here
//! mirrors the Java method of the same name.

use std::fmt::Write as _;
use std::path::Path;

use dexrs_kotlin::{
    JvmFieldSignature, JvmMethodSignature, KmAnnotation, KmAnnotationArgument, KmClass,
    KmClassifier, KmCompilerPluginData, KmConstructor, KmEffect, KmEffectExpression, KmFunction,
    KmPackage, KmProperty, KmPropertyAccessorAttributes, KmType, KmTypeAlias, KmTypeParameter,
    KmTypeProjection, KmValueParameter, KmVersionRequirement, KotlinClassMetadata, KotlinMetadata,
    read_header,
};

use super::{escape, escape_units, for_each_class};

/// The dump of every class with Kotlin metadata in the fixture at `path`.
pub fn dump(path: &Path) -> String {
    let mut out = Out(String::new());
    for_each_class(path, |class| {
        let header = match read_header(class.dex, &class.def) {
            Ok(Some(h)) => h,
            Ok(None) => return,
            Err(e) => panic!("{}: {e}", class.descriptor_lossy()),
        };
        out.line(
            0,
            &format!(
                "class {}",
                quote(&escape_units(class.descriptor.iter().copied()))
            ),
        );
        let mv = header.metadata_version.as_ref().map_or_else(
            || "-".to_owned(),
            |v| v.iter().map(i32::to_string).collect::<Vec<_>>().join("."),
        );
        out.line(
            1,
            &format!(
                "k {} mv {mv} xi {} xs {} pn {}",
                opt(header.kind),
                opt(header.extra_int),
                header.extra_string.as_deref().map_or("-".into(), q),
                header.package_name.as_deref().map_or("-".into(), q),
            ),
        );
        if !header.data1.is_empty() && header.kind() != 4 {
            out.line(1, &format!("d1 {}", hex(&header.data_bytes())));
        }
        if let Ok(m) = header.decode() {
            out.metadata(1, &m);
        } else {
            out.line(1, "error strict");
            out.line(1, "error lenient");
        }
    });
    out.0
}

fn opt(v: Option<i32>) -> String {
    v.map_or_else(|| "-".to_owned(), |v| v.to_string())
}

fn quote(escaped: &str) -> String {
    format!("\"{escaped}\"")
}

/// `KmText.escape`: the escaped string in quotes.
fn q(s: &str) -> String {
    quote(&escape(s))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// The lines `KmText.java` prints for decoded metadata, from `version` on, indented
/// one level as under a class.
pub fn dump_metadata(m: &KotlinClassMetadata) -> String {
    let mut out = Out(String::new());
    out.metadata(1, m);
    out.0
}

struct Out(String);

impl Out {
    fn line(&mut self, depth: usize, s: &str) {
        for _ in 0..depth {
            self.0.push_str("  ");
        }
        self.0.push_str(s);
        self.0.push('\n');
    }

    fn metadata(&mut self, d: usize, m: &KotlinClassMetadata) {
        self.line(d, &format!("version {} flags {}", m.version, m.flags));
        match &m.metadata {
            KotlinMetadata::Class(c) => {
                self.line(d, "Class");
                self.klass(d + 1, c);
            }
            KotlinMetadata::FileFacade(p) => {
                self.line(d, "FileFacade");
                self.pkg(d + 1, p);
            }
            KotlinMetadata::SyntheticClass(lambda) => match lambda {
                Some(l) => {
                    self.line(d, "SyntheticClass lambda");
                    self.function(d + 1, &l.function);
                }
                None => self.line(d, "SyntheticClass"),
            },
            KotlinMetadata::MultiFileClassFacade(parts) => {
                self.line(d, "MultiFileClassFacade");
                for p in parts {
                    self.line(d + 1, &format!("part {}", q(p)));
                }
            }
            KotlinMetadata::MultiFileClassPart {
                package,
                facade_class_name,
            } => {
                self.line(
                    d,
                    &format!("MultiFileClassPart facade {}", q(facade_class_name)),
                );
                self.pkg(d + 1, package);
            }
            KotlinMetadata::Unknown => self.line(d, "Unknown"),
        }
    }

    fn klass(&mut self, d: usize, c: &KmClass) {
        self.line(d, &format!("name {} flags {}", q(&c.name), c.flags.bits()));
        for tp in &c.type_parameters {
            self.type_parameter(d, tp);
        }
        for t in &c.supertypes {
            self.line(d, &format!("supertype {}", ty(t)));
        }
        for k in &c.constructors {
            self.constructor(d, k);
        }
        for f in &c.functions {
            self.function(d, f);
        }
        for p in &c.properties {
            self.property(d, "property", p);
        }
        for a in &c.type_aliases {
            self.type_alias(d, a);
        }
        if let Some(companion) = &c.companion_object {
            self.line(d, &format!("companion {}", q(companion)));
        }
        for n in &c.nested_classes {
            self.line(d, &format!("nested {}", q(n)));
        }
        for e in &c.enum_entries {
            self.line(d, &format!("enumEntry {}", q(&e.name)));
            self.annotations(d + 1, "annotation", &e.annotations);
        }
        for n in &c.sealed_subclasses {
            self.line(d, &format!("sealedSubclass {}", q(n)));
        }
        if let Some(n) = &c.inline_class_underlying_property_name {
            self.line(d, &format!("inlineClassUnderlyingPropertyName {}", q(n)));
        }
        if let Some(t) = &c.inline_class_underlying_type {
            self.line(d, &format!("inlineClassUnderlyingType {}", ty(t)));
        }
        for t in &c.context_receiver_types {
            self.line(d, &format!("contextReceiverType {}", ty(t)));
        }
        self.version_requirements(d, &c.version_requirements);
        self.plugin_data(d, &c.compiler_plugin_data);
        self.annotations(d, "annotation", &c.annotations);
        self.line(d, &format!("moduleName {}", q(&c.module_name)));
        if let Some(n) = &c.anonymous_object_origin_name {
            self.line(d, &format!("anonymousObjectOriginName {}", q(n)));
        }
        for p in &c.local_delegated_properties {
            self.property(d, "localDelegatedProperty", p);
        }
        let jvm = i32::from(c.jvm_flags.has_method_bodies_in_interface())
            | i32::from(c.jvm_flags.is_compiled_in_compatibility_mode()) << 1;
        self.line(d, &format!("jvmFlags {jvm}"));
    }

    fn pkg(&mut self, d: usize, p: &KmPackage) {
        for f in &p.functions {
            self.function(d, f);
        }
        for prop in &p.properties {
            self.property(d, "property", prop);
        }
        for a in &p.type_aliases {
            self.type_alias(d, a);
        }
        self.line(d, &format!("moduleName {}", q(&p.module_name)));
        for prop in &p.local_delegated_properties {
            self.property(d, "localDelegatedProperty", prop);
        }
    }

    fn constructor(&mut self, d: usize, k: &KmConstructor) {
        self.line(
            d,
            &format!(
                "constructor flags {} signature {}",
                k.flags.bits(),
                method(k.signature.as_ref())
            ),
        );
        for p in &k.value_parameters {
            self.value_parameter(d + 1, "valueParameter", p);
        }
        self.version_requirements(d + 1, &k.version_requirements);
        self.plugin_data(d + 1, &k.compiler_plugin_data);
        self.annotations(d + 1, "annotation", &k.annotations);
    }

    fn function(&mut self, d: usize, f: &KmFunction) {
        self.line(
            d,
            &format!(
                "function {} flags {} signature {}",
                q(&f.name),
                f.flags.bits(),
                method(f.signature.as_ref())
            ),
        );
        let i = d + 1;
        for tp in &f.type_parameters {
            self.type_parameter(i, tp);
        }
        if let Some(r) = &f.receiver_parameter_type {
            self.line(i, &format!("receiver {}", ty(r)));
        }
        for p in &f.context_parameters {
            self.value_parameter(i, "contextParameter", p);
        }
        for p in &f.value_parameters {
            self.value_parameter(i, "valueParameter", p);
        }
        self.line(i, &format!("returnType {}", ty(&f.return_type)));
        if let Some(contract) = &f.contract {
            self.line(i, "contract");
            for e in &contract.effects {
                self.effect(i + 1, e);
            }
        }
        if let Some(n) = &f.lambda_class_origin_name {
            self.line(i, &format!("lambdaClassOriginName {}", q(n)));
        }
        self.version_requirements(i, &f.version_requirements);
        self.plugin_data(i, &f.compiler_plugin_data);
        self.annotations(i, "annotation", &f.annotations);
        self.annotations(
            i,
            "extensionReceiverAnnotation",
            &f.extension_receiver_parameter_annotations,
        );
    }

    fn property(&mut self, d: usize, label: &str, p: &KmProperty) {
        self.line(
            d,
            &format!("{label} {} flags {}", q(&p.name), p.flags.bits()),
        );
        let i = d + 1;
        self.accessor(i, "getter", &p.getter);
        if let Some(setter) = &p.setter {
            self.accessor(i, "setter", setter);
        }
        for tp in &p.type_parameters {
            self.type_parameter(i, tp);
        }
        if let Some(r) = &p.receiver_parameter_type {
            self.line(i, &format!("receiver {}", ty(r)));
        }
        for c in &p.context_parameters {
            self.value_parameter(i, "contextParameter", c);
        }
        if let Some(s) = &p.setter_parameter {
            self.value_parameter(i, "setterParameter", s);
        }
        self.line(i, &format!("returnType {}", ty(&p.return_type)));
        self.line(
            i,
            &format!("fieldSignature {}", field(p.field_signature.as_ref())),
        );
        self.line(
            i,
            &format!("getterSignature {}", method(p.getter_signature.as_ref())),
        );
        self.line(
            i,
            &format!("setterSignature {}", method(p.setter_signature.as_ref())),
        );
        self.line(
            i,
            &format!(
                "syntheticMethodForAnnotations {}",
                method(p.synthetic_method_for_annotations.as_ref())
            ),
        );
        self.line(
            i,
            &format!(
                "syntheticMethodForDelegate {}",
                method(p.synthetic_method_for_delegate.as_ref())
            ),
        );
        self.line(
            i,
            &format!(
                "jvmFlags {}",
                i32::from(p.jvm_flags.is_moved_from_interface_companion())
            ),
        );
        self.version_requirements(i, &p.version_requirements);
        self.plugin_data(i, &p.compiler_plugin_data);
        self.annotations(i, "annotation", &p.annotations);
        self.annotations(i, "backingFieldAnnotation", &p.backing_field_annotations);
        self.annotations(i, "delegateFieldAnnotation", &p.delegate_field_annotations);
        self.annotations(
            i,
            "extensionReceiverAnnotation",
            &p.extension_receiver_parameter_annotations,
        );
    }

    fn accessor(&mut self, d: usize, label: &str, a: &KmPropertyAccessorAttributes) {
        self.line(d, &format!("{label} flags {}", a.flags.bits()));
        self.annotations(d + 1, "annotation", &a.annotations);
    }

    fn type_alias(&mut self, d: usize, a: &KmTypeAlias) {
        self.line(
            d,
            &format!("typeAlias {} flags {}", q(&a.name), a.flags.bits()),
        );
        let i = d + 1;
        for tp in &a.type_parameters {
            self.type_parameter(i, tp);
        }
        self.line(i, &format!("underlyingType {}", ty(&a.underlying_type)));
        self.line(i, &format!("expandedType {}", ty(&a.expanded_type)));
        self.annotations(i, "annotation", &a.annotations);
        self.version_requirements(i, &a.version_requirements);
        self.plugin_data(i, &a.compiler_plugin_data);
    }

    fn value_parameter(&mut self, d: usize, label: &str, p: &KmValueParameter) {
        self.line(
            d,
            &format!(
                "{label} {} flags {} type {}",
                q(&p.name),
                p.flags.bits(),
                ty(&p.type_)
            ),
        );
        let i = d + 1;
        if let Some(t) = &p.vararg_element_type {
            self.line(i, &format!("varargElementType {}", ty(t)));
        }
        if let Some(v) = &p.annotation_parameter_default_value {
            self.line(i, &format!("default {}", argument(v)));
        }
        self.annotations(i, "annotation", &p.annotations);
    }

    fn type_parameter(&mut self, d: usize, tp: &KmTypeParameter) {
        self.line(
            d,
            &format!(
                "typeParameter {} id {} flags {} variance {}",
                q(&tp.name),
                tp.id,
                tp.flags.bits(),
                tp.variance
            ),
        );
        for t in &tp.upper_bounds {
            self.line(d + 1, &format!("upperBound {}", ty(t)));
        }
        self.annotations(d + 1, "annotation", &tp.annotations);
    }

    fn version_requirements(&mut self, d: usize, list: &[KmVersionRequirement]) {
        for v in list {
            self.line(
                d,
                &format!(
                    "versionRequirement {} kind {} level {} errorCode {} message {}",
                    v.version,
                    v.kind.map_or("UNKNOWN", |k| k.name()),
                    v.level,
                    opt(v.error_code),
                    v.message.as_deref().map_or("-".into(), q),
                ),
            );
        }
    }

    fn plugin_data(&mut self, d: usize, list: &[KmCompilerPluginData]) {
        for p in list {
            self.line(
                d,
                &format!("compilerPluginData {} {}", q(&p.plugin_id), hex(&p.data)),
            );
        }
    }

    fn annotations(&mut self, d: usize, label: &str, list: &[KmAnnotation]) {
        for a in list {
            self.line(d, &format!("{label} {}", annotation(a)));
        }
    }

    fn effect(&mut self, d: usize, e: &KmEffect) {
        self.line(
            d,
            &format!(
                "effect {} kind {}",
                e.type_,
                e.invocation_kind.map_or("-", |k| k.name())
            ),
        );
        for x in &e.constructor_arguments {
            self.expression(d + 1, "argument", x);
        }
        if let Some(x) = &e.conclusion {
            self.expression(d + 1, "conclusion", x);
        }
    }

    fn expression(&mut self, d: usize, label: &str, x: &KmEffectExpression) {
        self.line(
            d,
            &format!(
                "{label} flags {} parameterIndex {} constant {} isInstanceType {}",
                x.flags.bits(),
                opt(x.parameter_index),
                x.constant_value.map_or("-", |c| c.name()),
                x.is_instance_type.as_ref().map_or("-".into(), ty),
            ),
        );
        for y in &x.and_arguments {
            self.expression(d + 1, "and", y);
        }
        for y in &x.or_arguments {
            self.expression(d + 1, "or", y);
        }
    }
}

fn method(s: Option<&JvmMethodSignature>) -> String {
    s.map_or_else(
        || "-".to_owned(),
        |s| format!("{}{}", q(&s.name), q(&s.descriptor)),
    )
}

fn field(s: Option<&JvmFieldSignature>) -> String {
    s.map_or_else(
        || "-".to_owned(),
        |s| format!("{}:{}", q(&s.name), q(&s.descriptor)),
    )
}

/// `KmText.type`.
fn ty(t: &KmType) -> String {
    let mut s = format!("({} ", t.flags.bits());
    match &t.classifier {
        KmClassifier::Class(n) => {
            let _ = write!(s, "class {}", q(n));
        }
        KmClassifier::TypeAlias(n) => {
            let _ = write!(s, "alias {}", q(n));
        }
        KmClassifier::TypeParameter(id) => {
            let _ = write!(s, "param {id}");
        }
    }
    if !t.arguments.is_empty() {
        let args: Vec<String> = t
            .arguments
            .iter()
            .map(|p| match p {
                KmTypeProjection::Star => "*".to_owned(),
                KmTypeProjection::Type { variance, type_ } => format!("{variance} {}", ty(type_)),
            })
            .collect();
        let _ = write!(s, " <{}>", args.join(", "));
    }
    if let Some(o) = &t.outer_type {
        let _ = write!(s, " outer {}", ty(o));
    }
    if let Some(a) = &t.abbreviated_type {
        let _ = write!(s, " abbreviated {}", ty(a));
    }
    if let Some(u) = &t.flexible_type_upper_bound {
        let _ = write!(
            s,
            " upper {} {}",
            ty(&u.type_),
            u.type_flexibility_id.as_deref().map_or("-".into(), q)
        );
    }
    if t.is_raw {
        s.push_str(" raw");
    }
    for a in &t.annotations {
        let _ = write!(s, " @{}", annotation(a));
    }
    s.push(')');
    s
}

/// `KmText.annotation`.
fn annotation(a: &KmAnnotation) -> String {
    let args: Vec<String> = a
        .arguments
        .iter()
        .map(|(k, v)| format!("{}={}", q(k), argument(v)))
        .collect();
    format!("{}({})", q(&a.class_name), args.join(", "))
}

/// `KmText.argument`.
fn argument(v: &KmAnnotationArgument) -> String {
    match v {
        KmAnnotationArgument::Float(f) => format!("Float({:x})", f.to_bits()),
        KmAnnotationArgument::Double(d) => format!("Double({:x})", d.to_bits()),
        KmAnnotationArgument::String(s) => format!("String({})", q(s)),
        KmAnnotationArgument::Char(c) => format!("Char({c:x})"),
        KmAnnotationArgument::Byte(b) => format!("Byte({b})"),
        KmAnnotationArgument::Short(x) => format!("Short({x})"),
        KmAnnotationArgument::Int(x) => format!("Int({x})"),
        KmAnnotationArgument::Long(x) => format!("Long({x})"),
        KmAnnotationArgument::Boolean(x) => format!("Boolean({x})"),
        KmAnnotationArgument::UByte(x) => format!("UByte({x})"),
        KmAnnotationArgument::UShort(x) => format!("UShort({x})"),
        KmAnnotationArgument::UInt(x) => format!("UInt({x})"),
        KmAnnotationArgument::ULong(x) => format!("ULong({x})"),
        KmAnnotationArgument::KClass(n) => format!("KClass({})", q(n)),
        KmAnnotationArgument::ArrayKClass {
            class_name,
            array_dimension_count,
        } => format!("ArrayKClass({}, {array_dimension_count})", q(class_name)),
        KmAnnotationArgument::Enum {
            enum_class_name,
            enum_entry_name,
        } => format!("Enum({}, {})", q(enum_class_name), q(enum_entry_name)),
        KmAnnotationArgument::Annotation(a) => format!("Annotation({})", annotation(a)),
        KmAnnotationArgument::Array(elements) => {
            let e: Vec<String> = elements.iter().map(argument).collect();
            format!("Array[{}]", e.join(", "))
        }
    }
}
