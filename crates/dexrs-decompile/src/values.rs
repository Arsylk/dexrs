//! Program constants (`dexrs_model::ProgramValue`) as printed values: annotation element
//! values and the initial values of static fields.

use dexrs_ast::{Expr, ExprKind, JElementValue, JType, Literal};
use dexrs_model::{Prim, Program, ProgramValue};

use crate::annotations::string_literal;
use crate::names::jtype_of;

/// How deep element values may nest before the rest prints as a raw value.
const MAX_DEPTH: u32 = 32;

/// The printed form of an annotation element value (a method's `default`).
pub(crate) fn element_value(program: &Program<'_>, v: &ProgramValue) -> JElementValue {
    element_at(program, v, 0)
}

fn element_at(program: &Program<'_>, v: &ProgramValue, depth: u32) -> JElementValue {
    let s = program.symbols();
    if depth > MAX_DEPTH {
        return JElementValue::Raw("value nested too deep".into());
    }
    match v {
        ProgramValue::Byte(x) => JElementValue::Lit(Literal::Byte(*x)),
        ProgramValue::Short(x) => JElementValue::Lit(Literal::Short(*x)),
        ProgramValue::Char(x) => JElementValue::Lit(Literal::Char(*x)),
        ProgramValue::Int(x) => JElementValue::Lit(Literal::Int(*x)),
        ProgramValue::Long(x) => JElementValue::Lit(Literal::Long(*x)),
        ProgramValue::Float(x) => JElementValue::Lit(Literal::float(*x)),
        ProgramValue::Double(x) => JElementValue::Lit(Literal::double(*x)),
        ProgramValue::Boolean(x) => JElementValue::Lit(Literal::Bool(*x)),
        ProgramValue::String(id) => JElementValue::Lit(string_literal(s, *id)),
        ProgramValue::Type(t) => JElementValue::Class(jtype_of(s, *t)),
        ProgramValue::Enum(f) => JElementValue::Enum(*f),
        ProgramValue::Array(items) => JElementValue::Array(
            items
                .iter()
                .map(|i| element_at(program, i, depth.saturating_add(1)))
                .collect(),
        ),
        ProgramValue::Annotation(a) => {
            let elements = a
                .elements
                .iter()
                .map(|(name, v)| {
                    let n = s.get_string(*name).unwrap_or("value");
                    dexrs_ast::JAnnotationElement {
                        name: n.into(),
                        method: crate::annotations::element_method(program, a.ty, n),
                        value: element_at(program, v, depth.saturating_add(1)),
                    }
                })
                .collect();
            JElementValue::Annotation(Box::new(dexrs_ast::JAnnotation { ty: a.ty, elements }))
        }
        ProgramValue::Null => JElementValue::Raw("null".into()),
        ProgramValue::Field(_) => JElementValue::Raw("reflective field".into()),
        ProgramValue::Method(_) => JElementValue::Raw("reflective method".into()),
        ProgramValue::MethodType(_) => JElementValue::Raw("method type".into()),
        ProgramValue::MethodHandle(_) => JElementValue::Raw("method handle".into()),
    }
}

/// Whether `v` is the default value of its type (`0`, `false`, `null`, positive zero).
pub(crate) fn is_default(v: &ProgramValue) -> bool {
    match v {
        ProgramValue::Byte(x) => *x == 0,
        ProgramValue::Short(x) => *x == 0,
        ProgramValue::Char(x) => *x == 0,
        ProgramValue::Int(x) => *x == 0,
        ProgramValue::Long(x) => *x == 0,
        ProgramValue::Float(x) => x.to_bits() == 0,
        ProgramValue::Double(x) => x.to_bits() == 0,
        ProgramValue::Boolean(x) => !*x,
        ProgramValue::Null => true,
        _ => false,
    }
}

/// `v` as an expression of exactly type `ty` (a static field's initial value), `None` when
/// it has no such form.
pub(crate) fn constant_expr(program: &Program<'_>, v: &ProgramValue, ty: &JType) -> Option<Expr> {
    let s = program.symbols();
    let int_of = |v: &ProgramValue| -> Option<i64> {
        Some(match v {
            ProgramValue::Byte(x) => i64::from(*x),
            ProgramValue::Short(x) => i64::from(*x),
            ProgramValue::Char(x) => i64::from(*x),
            ProgramValue::Int(x) => i64::from(*x),
            ProgramValue::Long(x) => *x,
            ProgramValue::Boolean(x) => i64::from(*x),
            _ => return None,
        })
    };
    let lit = match ty {
        JType::Prim(p) => match p {
            Prim::Boolean => match v {
                ProgramValue::Boolean(b) => Literal::Bool(*b),
                other => Literal::Bool(int_of(other)? != 0),
            },
            Prim::Byte => Literal::Byte(i8::try_from(int_of(v)?).ok()?),
            Prim::Short => Literal::Short(i16::try_from(int_of(v)?).ok()?),
            Prim::Char => Literal::Char(u16::try_from(int_of(v)?).ok()?),
            Prim::Int => Literal::Int(i32::try_from(int_of(v)?).ok()?),
            Prim::Long => Literal::Long(int_of(v)?),
            Prim::Float => match v {
                ProgramValue::Float(f) => Literal::float(*f),
                _ => return None,
            },
            Prim::Double => match v {
                ProgramValue::Double(d) => Literal::double(*d),
                _ => return None,
            },
            Prim::Void => return None,
        },
        _ => match v {
            ProgramValue::String(id) => string_literal(s, *id),
            ProgramValue::Null => return Some(crate::names::default_value(ty)),
            ProgramValue::Type(t) => {
                let class = s
                    .lookup_type("Ljava/lang/Class;")
                    .map_or(JType::Null, JType::class);
                return Some(Expr::synth(ExprKind::ClassLit(jtype_of(s, *t)), class));
            }
            _ => return None,
        },
    };
    Some(Expr::lit(lit, ty.clone()))
}
