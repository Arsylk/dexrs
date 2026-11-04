//! Shared by the integration tests: a walk over every metadata item a file
//! holds, through the public entry points only.
//!
//! The walk follows references, as a consumer does, but decodes an item
//! that several references share once, so its item counts are comparable
//! with the per-item counts of `Dex::verify`.

// Every test binary compiles this module and each uses a different part of it.
#![allow(dead_code)]

use std::collections::HashSet;

use dexrs_format::{
    AnnotationSet, Dex, EncodedAnnotation, EncodedValue, LocalVarTable, MethodHandleTarget, Result,
    Visibility,
};

/// What [`walk_metadata`] found.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MetadataCounts {
    /// Distinct annotation items reached, and those of each visibility.
    pub annotations: usize,
    pub build: usize,
    pub runtime: usize,
    pub system: usize,
    /// Encoded values decoded in the distinct annotation items and encoded
    /// arrays (static values and call sites) reached, nested ones included.
    pub values: usize,
    /// Static values of every class, counted per class.
    pub static_values: usize,
    pub null_static_values: usize,
    /// Distinct debug info items reached, with their events and parameter
    /// names.
    pub debug_items: usize,
    pub debug_events: usize,
    pub parameter_names: usize,
    /// Local-variable ranges of every method with debug info.
    pub locals: usize,
    /// Call sites, counted per id, with their extra arguments.
    pub call_sites: usize,
    pub extra_args: usize,
    pub method_handles: usize,
    pub hiddenapi_flags: usize,
}

/// The items already decoded, by offset.
#[derive(Default)]
struct Seen {
    annotations: HashSet<u32>,
    arrays: HashSet<u32>,
    debug: HashSet<u32>,
}

/// Decodes every annotation, static value, debug info item, local-variable
/// table, call site, method handle and hidden-API flag of `dex`, resolving
/// every index each of them carries, and returns the first error.
pub fn walk_metadata(dex: &Dex<'_>) -> Result<MetadataCounts> {
    let mut c = MetadataCounts::default();
    let mut seen = Seen::default();
    let mut table = LocalVarTable::new();
    for (idx, def) in dex.class_defs().entries() {
        if let Some(dir) = dex.annotations_directory(&def)? {
            if let Some(set) = dir.class_annotations()? {
                visit_set(dex, &set, &mut seen, &mut c)?;
            }
            for entry in dir.field_annotations() {
                let (field, set) = entry?;
                dex.field(field)?;
                visit_set(dex, &set, &mut seen, &mut c)?;
            }
            for entry in dir.method_annotations() {
                let (method, set) = entry?;
                dex.method(method)?;
                visit_set(dex, &set, &mut seen, &mut c)?;
            }
            for entry in dir.parameter_annotations() {
                let (method, list) = entry?;
                dex.method(method)?;
                for set in &list {
                    if let Some(set) = set? {
                        visit_set(dex, &set, &mut seen, &mut c)?;
                    }
                }
            }
        }
        if let Some(values) = dex.static_values(&def)? {
            let first = seen.arrays.insert(values.offset().0);
            for value in &values {
                let value = value?;
                if value == EncodedValue::Null {
                    c.null_static_values += 1;
                }
                if first {
                    visit_value(dex, &value, &mut c)?;
                }
                c.static_values += 1;
            }
        }
        if let Some(data) = dex.class_data(&def)? {
            for method in data.methods() {
                let method = method?;
                let Some(off) = method.code_off else {
                    continue;
                };
                let code = dex.code(off)?;
                let Some(debug_off) = code.debug_info_off else {
                    continue;
                };
                let info = dex.debug_info(debug_off)?;
                if seen.debug.insert(debug_off.0) {
                    c.debug_items += 1;
                    c.parameter_names += info.parameter_names().count();
                    for event in info.events() {
                        event?;
                        c.debug_events += 1;
                    }
                }
                if dex.local_variables(&method, &code, &mut table)? {
                    c.locals += table.len();
                }
            }
        }
        if let Some(flags) = dex.hiddenapi_flags(idx)? {
            for flag in flags {
                flag?;
                c.hiddenapi_flags += 1;
            }
        }
    }
    for (idx, _) in dex.call_site_ids().entries() {
        let site = dex.call_site(idx)?;
        dex.method_handle(site.method_handle)?;
        dex.string(site.method_name)?;
        dex.proto(site.proto)?;
        let first = seen.arrays.insert(site.offset().0);
        if first {
            // The method handle, the name and the method type.
            c.values += 3;
        }
        for value in site.extra_args() {
            let value = value?;
            if first {
                visit_value(dex, &value, &mut c)?;
            }
            c.extra_args += 1;
        }
        c.call_sites += 1;
    }
    for handle in &dex.method_handles() {
        match handle.target() {
            MethodHandleTarget::Field(f) => {
                dex.field(f)?;
            }
            MethodHandleTarget::Method(m) => {
                dex.method(m)?;
            }
            MethodHandleTarget::Unknown(_) => {}
        }
        c.method_handles += 1;
    }
    Ok(c)
}

fn visit_set(
    dex: &Dex<'_>,
    set: &AnnotationSet<'_>,
    seen: &mut Seen,
    c: &mut MetadataCounts,
) -> Result<()> {
    for item in set {
        let item = item?;
        if !seen.annotations.insert(item.offset().0) {
            continue;
        }
        match item.visibility {
            Visibility::Build => c.build += 1,
            Visibility::Runtime => c.runtime += 1,
            Visibility::System => c.system += 1,
        }
        c.annotations += 1;
        dex.type_descriptor(item.annotation.type_idx)?;
        visit_annotation(dex, &item.annotation, c)?;
    }
    Ok(())
}

fn visit_annotation(
    dex: &Dex<'_>,
    annotation: &EncodedAnnotation<'_>,
    c: &mut MetadataCounts,
) -> Result<()> {
    for element in annotation.elements() {
        let element = element?;
        dex.string(element.name)?;
        visit_value(dex, &element.value, c)?;
    }
    Ok(())
}

fn visit_value(dex: &Dex<'_>, value: &EncodedValue<'_>, c: &mut MetadataCounts) -> Result<()> {
    c.values += 1;
    match *value {
        EncodedValue::String(s) => {
            dex.string(s)?;
        }
        EncodedValue::Type(t) => {
            dex.type_descriptor(t)?;
        }
        EncodedValue::Field(f) | EncodedValue::Enum(f) => {
            dex.field(f)?;
        }
        EncodedValue::Method(m) => {
            dex.method(m)?;
        }
        EncodedValue::MethodType(p) => {
            dex.proto(p)?;
        }
        EncodedValue::MethodHandle(h) => {
            dex.method_handle(h)?;
        }
        EncodedValue::Array(array) => {
            for element in &array {
                visit_value(dex, &element?, c)?;
            }
        }
        EncodedValue::Annotation(annotation) => visit_annotation(dex, &annotation, c)?,
        _ => {}
    }
    Ok(())
}
