//! Encoded values and annotations in baksmali's syntax.
//!
//! A value is written as baksmali's `writeEncodedValue` writes it: integral
//! values in hex with `t` (byte), `s` (short) and `L` (long) suffixes,
//! characters and strings quoted, `float` and `double` as Java prints them
//! (a float with an `f` suffix), types, fields, methods, prototypes and
//! method handles as references, `.enum` and `.subannotation` blocks, and
//! arrays as `{ ... }` with one element per line. Nested values are at most
//! [`dexrs_format::encoded::MAX_NESTING`] deep, which the reader enforces,
//! so the recursion here is bounded.

use std::fmt::{self, Write as _};

use dexrs_format::{
    Annotation, AnnotationSet, Dex, EncodedAnnotation, EncodedValue, MethodHandleIdx,
    MethodHandleTarget,
};

use crate::error::{Error, Result};
use crate::number::{write_java_double, write_java_float};
use crate::out::Out;
use crate::text::{
    write_char_literal, write_field_ref, write_hex, write_method_ref, write_proto, write_quoted,
    write_simple_name, write_type, write_type_lenient,
};

/// Whether `value` is the default value of a field, as dexlib2's
/// `EncodedValueUtils.isDefaultValue` decides it: zero (either sign of a
/// floating-point zero), `false` or `null`.
pub(crate) fn is_default(value: &EncodedValue<'_>) -> bool {
    match *value {
        EncodedValue::Float(v) => v == 0.0,
        EncodedValue::Double(v) => v == 0.0,
        EncodedValue::Byte(v) => v == 0,
        EncodedValue::Short(v) => v == 0,
        EncodedValue::Char(v) => v == 0,
        EncodedValue::Int(v) => v == 0,
        EncodedValue::Long(v) => v == 0,
        EncodedValue::Null | EncodedValue::Boolean(false) => true,
        _ => false,
    }
}

/// Writes method handle `h` as `kind@member`.
pub(crate) fn write_method_handle(
    out: &mut dyn fmt::Write,
    dex: &Dex<'_>,
    h: MethodHandleIdx,
) -> Result<()> {
    let handle = dex.method_handle(h)?;
    let at = dex
        .method_handles()
        .record_offset(h)
        .unwrap_or(dexrs_format::Offset(0));
    let Some(kind) = handle.kind.name() else {
        return Err(Error::Malformed {
            at,
            what: "method handle of an undefined kind",
        });
    };
    out.write_str(kind)?;
    out.write_char('@')?;
    match handle.target() {
        MethodHandleTarget::Field(f) => write_field_ref(out, dex, f),
        MethodHandleTarget::Method(m) => write_method_ref(out, dex, m),
        MethodHandleTarget::Unknown(_) => Err(Error::Malformed {
            at,
            what: "method handle of an undefined kind",
        }),
    }
}

/// Writes one encoded value. Multi-line values (arrays, subannotations)
/// are indented relative to the line they start on.
pub(crate) fn write_value(
    out: &mut Out<'_>,
    dex: &Dex<'_>,
    value: &EncodedValue<'_>,
) -> Result<()> {
    match *value {
        EncodedValue::Byte(v) => write_hex(out, i64::from(v), "t")?,
        EncodedValue::Short(v) => write_hex(out, i64::from(v), "s")?,
        EncodedValue::Char(v) => write_char_literal(out, v)?,
        EncodedValue::Int(v) => write_hex(out, i64::from(v), "")?,
        EncodedValue::Long(v) => write_hex(out, v, "L")?,
        EncodedValue::Float(v) => {
            write_java_float(out, v)?;
            out.write_char('f')?;
        }
        EncodedValue::Double(v) => write_java_double(out, v)?,
        EncodedValue::MethodType(p) => write_proto(out, dex, p)?,
        EncodedValue::MethodHandle(h) => write_method_handle(out, dex, h)?,
        EncodedValue::String(s) => write_quoted(out, &dex.string(s)?)?,
        EncodedValue::Type(t) => write_type(out, dex, t)?,
        EncodedValue::Field(f) => write_field_ref(out, dex, f)?,
        EncodedValue::Method(m) => write_method_ref(out, dex, m)?,
        EncodedValue::Enum(f) => {
            out.write_str(".enum ")?;
            write_field_ref(out, dex, f)?;
        }
        EncodedValue::Array(array) => {
            out.write_char('{')?;
            if array.is_empty() {
                out.write_char('}')?;
                return Ok(());
            }
            out.write_char('\n')?;
            out.indent(4);
            for (i, element) in array.iter().enumerate() {
                if i > 0 {
                    out.write_str(",\n")?;
                }
                write_value(out, dex, &element?)?;
            }
            out.deindent(4);
            out.write_str("\n}")?;
        }
        EncodedValue::Annotation(a) => {
            out.write_str(".subannotation ")?;
            write_type(out, dex, a.type_idx)?;
            out.write_char('\n')?;
            write_elements(out, dex, &a)?;
            out.write_str(".end subannotation")?;
        }
        EncodedValue::Null => out.write_str("null")?,
        EncodedValue::Boolean(b) => out.write_str(if b { "true" } else { "false" })?,
    }
    Ok(())
}

/// Writes the `name = value` lines of an annotation, indented by four.
fn write_elements(out: &mut Out<'_>, dex: &Dex<'_>, a: &EncodedAnnotation<'_>) -> Result<()> {
    out.indent(4);
    for element in a.elements() {
        let element = element?;
        write_simple_name(out, &dex.string(element.name)?)?;
        out.write_str(" = ")?;
        write_value(out, dex, &element.value)?;
        out.write_char('\n')?;
    }
    out.deindent(4);
    Ok(())
}

/// Writes one `.annotation` block, ending with a newline.
pub(crate) fn write_annotation(out: &mut Out<'_>, dex: &Dex<'_>, a: &Annotation<'_>) -> Result<()> {
    out.write_str(".annotation ")?;
    out.write_str(a.visibility.name())?;
    out.write_char(' ')?;
    // baksmali's AnnotationFormatter writes the type as it is.
    write_type_lenient(out, dex, a.annotation.type_idx)?;
    out.write_char('\n')?;
    write_elements(out, dex, &a.annotation)?;
    out.write_str(".end annotation\n")?;
    Ok(())
}

/// Writes the annotations of a set, separated by empty lines.
pub(crate) fn write_annotation_set(
    out: &mut Out<'_>,
    dex: &Dex<'_>,
    set: &AnnotationSet<'_>,
) -> Result<()> {
    for (i, a) in set.iter().enumerate() {
        if i > 0 {
            out.write_char('\n')?;
        }
        write_annotation(out, dex, &a?)?;
    }
    Ok(())
}
