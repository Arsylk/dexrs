//! Small helpers over the symbols: descriptor types as source types, member names and
//! kinds, default values.

use dexrs_ast::{Expr, ExprKind, JString, JType, Literal, MethodKind};
use dexrs_model::{AccessFlags, MethodId, Prim, Program, Symbols, TypeId};

/// The erased source type of a descriptor type. A class element that the program does not
/// intern cannot occur: an array type's element is interned with it, or the array type is
/// printed as `Object` (the printer's `Null` type) as a last resort.
pub(crate) fn jtype_of(symbols: &Symbols, ty: TypeId) -> JType {
    if let Some(p) = symbols.prim(ty) {
        return JType::Prim(p);
    }
    let desc = symbols.type_desc(ty);
    let elem = desc.trim_start_matches('[');
    let dims = desc.len().saturating_sub(elem.len());
    if dims == 0 {
        return JType::class(ty);
    }
    let mut t = match elem {
        "Z" => JType::BOOLEAN,
        "B" => JType::BYTE,
        "S" => JType::SHORT,
        "C" => JType::CHAR,
        "I" => JType::INT,
        "J" => JType::LONG,
        "F" => JType::FLOAT,
        "D" => JType::DOUBLE,
        _ => symbols
            .lookup_type(elem)
            .map_or_else(|| JType::Null, JType::class),
    };
    for _ in 0..dims {
        t = t.array_of();
    }
    t
}

/// The name of method `m` in the symbols, `""` for a foreign id.
pub(crate) fn method_name(symbols: &Symbols, m: MethodId) -> &str {
    symbols
        .get_method(m)
        .and_then(|s| symbols.get_string(s.name))
        .unwrap_or("")
}

/// The binary name of a class type (`com/x/Y$Z`), the descriptor itself for anything else.
pub(crate) fn binary_name(symbols: &Symbols, ty: TypeId) -> &str {
    let d = symbols.type_desc(ty);
    d.strip_prefix('L')
        .and_then(|d| d.strip_suffix(';'))
        .unwrap_or(d)
}

/// The kind of method `m`, from its name and its declared access flags.
pub(crate) fn method_kind(program: &Program<'_>, m: MethodId, access: AccessFlags) -> MethodKind {
    MethodKind::of(method_name(program.symbols(), m), access)
}

/// The default value of a type as an expression that has exactly that type: `(T) null`,
/// `(byte) 0`, `(char) 0`, `(short) 0`, `0`, `0L`, `0f`, `0d`, `false`.
pub(crate) fn default_value(ty: &JType) -> Expr {
    let null = Expr::lit(Literal::Null, JType::Null);
    match ty {
        JType::Prim(p) => Expr::lit(zero_literal(*p), ty.clone()),
        JType::Null => null,
        other => Expr::synth(
            ExprKind::Cast {
                ty: other.clone(),
                e: Box::new(null),
            },
            other.clone(),
        ),
    }
}

/// The zero of primitive `p` as a literal of that type (`false` for `boolean`).
pub(crate) fn zero_literal(p: Prim) -> Literal {
    match p {
        Prim::Boolean => Literal::Bool(false),
        Prim::Byte => Literal::Byte(0),
        Prim::Short => Literal::Short(0),
        Prim::Char => Literal::Char(0),
        Prim::Long => Literal::Long(0),
        Prim::Float => Literal::Float(0),
        Prim::Double => Literal::Double(0),
        Prim::Int | Prim::Void => Literal::Int(0),
    }
}

/// A string literal typed `String` (`Null` when the program has no `String` type, which the
/// printer still prints as a string literal).
pub(crate) fn string_lit(symbols: &Symbols, text: &str) -> Expr {
    let ty = symbols
        .lookup_type("Ljava/lang/String;")
        .map_or(JType::Null, JType::class);
    Expr::lit(Literal::Str(JString::from(text)), ty)
}
