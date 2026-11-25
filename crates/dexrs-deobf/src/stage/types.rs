//! Types of the values of the IR being cleaned, as descriptors, and the value-form helpers the
//! folds need: typing a 32-bit constant by its use, comparing constants, and telling which
//! values are immutable (`docs/DEOBF.md` §6.3).

use std::borrow::Cow;

use dexrs_ir::{Def, ElemKind, MethodIr, NumKind, Op, TypeHint, ValueId};
use dexrs_model::{Prim, Program, Symbols};
use dexrs_plugin::{WireArray, WireValue};

use crate::eval::arith;
use crate::value::EvalValue;

/// `java.lang.String`.
pub(crate) const STRING: &str = "Ljava/lang/String;";
/// `java.lang.Object`.
pub(crate) const OBJECT: &str = "Ljava/lang/Object;";
/// `java.lang.Class`.
pub(crate) const CLASS: &str = "Ljava/lang/Class;";

/// The descriptor of a primitive.
pub(crate) fn prim_desc(p: Prim) -> &'static str {
    match p {
        Prim::Void => "V",
        Prim::Boolean => "Z",
        Prim::Byte => "B",
        Prim::Short => "S",
        Prim::Char => "C",
        Prim::Int => "I",
        Prim::Long => "J",
        Prim::Float => "F",
        Prim::Double => "D",
    }
}

/// The descriptor of a number kind.
pub(crate) const fn num_desc(k: NumKind) -> &'static str {
    match k {
        NumKind::Int => "I",
        NumKind::Long => "J",
        NumKind::Float => "F",
        NumKind::Double => "D",
    }
}

/// The descriptor an access width reads when nothing better is known.
pub(crate) const fn elem_desc(k: ElemKind) -> &'static str {
    match k {
        ElemKind::Int => "I",
        ElemKind::Wide => "J",
        ElemKind::Object => OBJECT,
        ElemKind::Boolean => "Z",
        ElemKind::Byte => "B",
        ElemKind::Char => "C",
        ElemKind::Short => "S",
    }
}

/// Whether `desc` is a reference type (a class or an array).
pub(crate) fn is_reference(desc: &str) -> bool {
    matches!(desc.as_bytes().first(), Some(b'L' | b'['))
}

/// Whether a value of static type `desc` cannot change after it is made: a primitive, a
/// string, a class literal or a box. Every other reference may be a mutable object.
pub(crate) fn is_immutable_type(desc: &str) -> bool {
    !is_reference(desc)
        || matches!(
            desc,
            STRING
                | CLASS
                | "Ljava/lang/Integer;"
                | "Ljava/lang/Long;"
                | "Ljava/lang/Short;"
                | "Ljava/lang/Byte;"
                | "Ljava/lang/Character;"
                | "Ljava/lang/Boolean;"
                | "Ljava/lang/Float;"
                | "Ljava/lang/Double;"
        )
}

/// The descriptor a hint names, if it names one.
pub(crate) fn hint_desc(symbols: &Symbols, hint: TypeHint) -> Option<Cow<'_, str>> {
    match hint {
        TypeHint::Exact(t) => Some(Cow::Borrowed(symbols.type_desc(t))),
        TypeHint::Prim(p) => Some(Cow::Borrowed(prim_desc(p))),
        TypeHint::Wide => Some(Cow::Borrowed("J")),
        TypeHint::Int32 => Some(Cow::Borrowed("I")),
        TypeHint::Ref | TypeHint::Null => Some(Cow::Borrowed(OBJECT)),
        TypeHint::Unknown => None,
    }
}

/// The parameter descriptors of method `m` and its return descriptor.
pub(crate) fn method_types(
    symbols: &Symbols,
    m: dexrs_model::MethodId,
) -> Option<(Vec<&str>, &str)> {
    let sym = symbols.get_method(m)?;
    let proto = symbols.get_proto(sym.proto)?;
    Some((
        proto.params.iter().map(|&p| symbols.type_desc(p)).collect(),
        symbols.type_desc(proto.ret),
    ))
}

/// The descriptor of value `v`'s static type, from its definition: what the bytecode declares
/// or the operation fixes (`I` where a 32-bit value's kind is open).
pub(crate) fn value_desc<'a>(
    program: &'a Program<'_>,
    ir: &MethodIr,
    v: ValueId,
) -> Option<Cow<'a, str>> {
    let s = program.symbols();
    let value = ir.value(v)?;
    match value.def {
        Def::Param(k) => {
            let (params, _) = method_types(s, ir.method)?;
            let extra = ir.params.len().checked_sub(params.len())?;
            let k = usize::from(k);
            if k < extra {
                let sym = s.get_method(ir.method)?;
                return Some(Cow::Borrowed(s.type_desc(sym.class)));
            }
            params.get(k - extra).map(|p| Cow::Borrowed(*p))
        }
        Def::Exception(_) | Def::Phi(_) => hint_desc(s, value.hint),
        Def::Inst(i) => {
            let inst = ir.inst(i)?;
            let fixed: &'static str = match inst.op {
                Op::Unary { op, .. } => prim_desc(op.result()),
                Op::Binary { kind, .. } => num_desc(kind),
                Op::Compare { .. } | Op::ArrayLength { .. } => "I",
                Op::InstanceOf { .. } => "Z",
                Op::CheckCast { ty, .. } | Op::NewInstance { ty, .. } | Op::NewArray { ty, .. } => {
                    return Some(Cow::Borrowed(s.type_desc(ty)));
                }
                Op::FilledNewArray { ty, .. } => return Some(Cow::Borrowed(s.type_desc(ty))),
                Op::ArrayGet { kind, array, .. } => return aget_desc(program, ir, kind, array),
                Op::InstanceGet { field, .. }
                | Op::StaticGet {
                    field: dexrs_ir::FieldTarget::Field(field),
                    ..
                } => {
                    let f = s.get_field(field)?;
                    return Some(Cow::Borrowed(s.type_desc(f.ty)));
                }
                Op::StaticGet {
                    field: dexrs_ir::FieldTarget::Extern(x),
                    ..
                } => return Some(Cow::Owned(ir.extern_field(x)?.descriptor.to_string())),
                Op::Invoke { target, .. } => {
                    let m = target.method()?;
                    let (_, ret) = method_types(s, m)?;
                    return Some(Cow::Borrowed(ret));
                }
                _ => return hint_desc(s, value.hint),
            };
            Some(Cow::Borrowed(fixed))
        }
    }
}

/// The most `aget`s a chain of element reads may hold for [`value_desc`] to follow it to the
/// array it starts from: a descriptor has at most 255 dimensions, so a read past them is of an
/// array whose type is no longer known as an array type, and the read's own width decides.
const MAX_AGET_CHAIN: usize = 256;

/// The descriptor of the element an `aget` of width `kind` reads from `array`: the array's
/// component when it fits the width, else the width's own type. A chain of element reads
/// (`a[i][j]..`, or a hostile method's thousands of `aget-object v0, v0, v1`) is followed in a
/// loop, not by recursion, to the array it starts from (at most [`MAX_AGET_CHAIN`] reads;
/// past them the width decides), and its descriptor is then peeled once per read.
fn aget_desc<'a>(
    program: &'a Program<'_>,
    ir: &MethodIr,
    kind: ElemKind,
    array: ValueId,
) -> Option<Cow<'a, str>> {
    let mut kinds = vec![kind];
    let mut cur = array;
    let base = loop {
        let inner = match ir.value(cur).map(|v| v.def) {
            Some(Def::Inst(i)) => match ir.inst(i).map(|x| x.op) {
                Some(Op::ArrayGet { kind, array, .. }) => Some((kind, array)),
                _ => None,
            },
            _ => None,
        };
        match inner {
            Some(_) if kinds.len() >= MAX_AGET_CHAIN => {
                return Some(Cow::Borrowed(elem_desc(kind)));
            }
            Some((k, a)) => {
                kinds.push(k);
                cur = a;
            }
            // Not an element read: no recursion into this arm.
            None => break value_desc(program, ir, cur),
        }
    };
    let mut desc = base;
    for &k in kinds.iter().rev() {
        let component = desc
            .as_deref()
            .and_then(|a| a.strip_prefix('['))
            .filter(|c| elem_fits(k, c))
            .map(str::to_owned);
        desc = Some(match component {
            Some(c) => Cow::Owned(c),
            None => Cow::Borrowed(elem_desc(k)),
        });
    }
    desc
}

/// Whether an access of width `kind` reads elements of type `component`.
fn elem_fits(kind: ElemKind, component: &str) -> bool {
    match kind {
        ElemKind::Int => matches!(component, "I" | "F"),
        ElemKind::Wide => matches!(component, "J" | "D"),
        ElemKind::Object => is_reference(component),
        ElemKind::Boolean => component == "Z",
        ElemKind::Byte => component == "B",
        ElemKind::Char => component == "C",
        ElemKind::Short => component == "S",
    }
}

/// `w` typed for a position of type `desc`: a 32-bit pattern as the primitive the position
/// declares (when its value is in that type's range), a 64-bit one as a `double` for `D`,
/// and `0` as a typed `null` for a reference. Anything else is returned as it is.
pub(crate) fn retype(w: &WireValue, desc: &str) -> WireValue {
    match (w, desc) {
        (WireValue::Int(x), "Z") if matches!(x, 0 | 1) => WireValue::Boolean(*x == 1),
        (WireValue::Int(x), "B") => i8::try_from(*x).map_or(w.clone(), WireValue::Byte),
        (WireValue::Int(x), "S") => i16::try_from(*x).map_or(w.clone(), WireValue::Short),
        (WireValue::Int(x), "C") => u16::try_from(*x).map_or(w.clone(), WireValue::Char),
        (WireValue::Int(x), "F") => WireValue::Float(*x as u32),
        (WireValue::Long(x), "D") => WireValue::Double(*x as u64),
        (WireValue::Int(0), d) if is_reference(d) => WireValue::Null(d.into()),
        _ => w.clone(),
    }
}

/// The evaluator value of a primitive constant: its 32- or 64-bit pattern.
pub(crate) fn prim_value(w: &WireValue) -> Option<EvalValue> {
    Some(match w {
        WireValue::Int(x) => EvalValue::I32(*x),
        WireValue::Char(x) => EvalValue::I32(i32::from(*x)),
        WireValue::Byte(x) => EvalValue::I32(i32::from(*x)),
        WireValue::Short(x) => EvalValue::I32(i32::from(*x)),
        WireValue::Boolean(x) => EvalValue::I32(i32::from(*x)),
        WireValue::Float(x) => EvalValue::I32(*x as i32),
        WireValue::Long(x) => EvalValue::I64(*x),
        WireValue::Double(x) => EvalValue::I64(*x as i64),
        _ => return None,
    })
}

/// The constant of the evaluator pattern `v` typed by `desc`.
pub(crate) fn typed(v: &EvalValue, desc: &str) -> Option<WireValue> {
    let raw = match v {
        EvalValue::I32(x) => WireValue::Int(*x),
        EvalValue::I64(x) => WireValue::Long(*x),
        _ => return None,
    };
    Some(match (raw, desc) {
        (WireValue::Int(x), "Z") => WireValue::Boolean(x != 0),
        (WireValue::Int(x), "B") => WireValue::Byte(x as i8),
        (WireValue::Int(x), "S") => WireValue::Short(x as i16),
        (WireValue::Int(x), "C") => WireValue::Char(x as u16),
        (WireValue::Int(x), "F") => WireValue::Float(x as u32),
        (WireValue::Long(x), "D") => WireValue::Double(x as u64),
        (raw @ (WireValue::Int(_) | WireValue::Long(_)), _) => raw,
        _ => return None,
    })
}

/// Whether two constants are the same value: primitives by bit pattern and width, strings
/// by content, other values by equality.
pub(crate) fn same_constant(a: &WireValue, b: &WireValue) -> bool {
    match (prim_value(a), prim_value(b)) {
        (Some(x), Some(y)) => x == y,
        (None, None) => match (a, b) {
            (WireValue::Null(_), WireValue::Null(_)) => true,
            _ => a == b,
        },
        _ => false,
    }
}

/// Whether the constant is a primitive.
pub(crate) fn is_prim(w: &WireValue) -> bool {
    prim_value(w).is_some()
}

/// The most total elements a folded array literal materialised into the cleaned IR may hold
/// (`docs/DEOBF.md` §6.3): matches [`super::outparam::MAX_OUT_LEN`]. Larger tables remain
/// available inside `EvalFacts` and the evaluator up to `max-table-size`, so reads from them
/// still fold, while huge unpacked lookup tables (such as `JFlex`'s 1.1M-element `char[]`) are
/// not materialised into `FillArrayData` payloads that expand to millions of AST statements.
pub(crate) const MAX_FOLD_ARRAY_ELEMS: usize = 4096;

/// Total array elements a `WireValue::Array` would materialise into the cleaned IR, summing
/// nested reference arrays saturatingly. Returns `0` for non-arrays.
pub(crate) fn array_fold_elements(w: &WireValue) -> usize {
    match w {
        WireValue::Array(WireArray::Ref { items, .. }) => {
            items.iter().fold(items.len(), |acc, i| {
                acc.saturating_add(array_fold_elements(i))
            })
        }
        WireValue::Array(a) => a.len(),
        _ => 0,
    }
}

/// Whether `w` is a value the cleaned IR can hold as a constant (`docs/DEOBF.md` §6.3): a
/// primitive, a string, a class literal, a typed `null`, or a one-dimensional or nested
/// array of those. Boxes are not materialised in this stage, opaque values and JDK objects
/// never are.
pub(crate) fn materialisable(w: &WireValue) -> bool {
    match w {
        WireValue::Unknown { .. } | WireValue::Object { .. } => false,
        WireValue::Array(WireArray::Ref { items, .. }) => items.iter().all(|i| match i {
            WireValue::String(_) | WireValue::Class(_) | WireValue::Null(_) => true,
            WireValue::Array(_) => materialisable(i),
            _ => false,
        }),
        _ => true,
    }
}

/// Whether a value of `have`'s kind may stand where type `want` is expected, as far as
/// the descriptors decide without the program's hierarchy: the same type, a string,
/// class or array where `Object` or one of their framework supertypes is expected, `null`
/// where any reference is.
pub(crate) fn fits(w: &WireValue, want: &str) -> bool {
    if !is_reference(want) {
        return is_prim(w);
    }
    match w {
        WireValue::Null(_) => true,
        WireValue::String(_) => matches!(
            want,
            STRING
                | OBJECT
                | "Ljava/lang/CharSequence;"
                | "Ljava/lang/Comparable;"
                | "Ljava/io/Serializable;"
        ),
        WireValue::Class(_) => matches!(
            want,
            CLASS
                | OBJECT
                | "Ljava/io/Serializable;"
                | "Ljava/lang/reflect/Type;"
                | "Ljava/lang/reflect/GenericDeclaration;"
                | "Ljava/lang/reflect/AnnotatedElement;"
        ),
        WireValue::Array(a) => {
            let d = a.descriptor();
            *d == *want
                || matches!(
                    want,
                    OBJECT | "Ljava/lang/Cloneable;" | "Ljava/io/Serializable;"
                )
        }
        // A box: its class, or a supertype every box class has (`Number` for the numeric
        // ones).
        WireValue::Object { ty, .. }
            if is_immutable_type(ty) && &**ty != STRING && &**ty != CLASS =>
        {
            &**ty == want
                || matches!(
                    want,
                    OBJECT | "Ljava/lang/Comparable;" | "Ljava/io/Serializable;"
                )
                || (want == "Ljava/lang/Number;"
                    && !matches!(&**ty, "Ljava/lang/Boolean;" | "Ljava/lang/Character;"))
        }
        _ => false,
    }
}

/// The result of unary operation `op` over constant `x`.
pub(crate) fn fold_unary(op: dexrs_ir::UnOp, x: &WireValue) -> Option<WireValue> {
    let v = arith::unary(op, &prim_value(x)?).ok()?;
    typed(&v, prim_desc(op.result()))
}

/// The result of `lhs op rhs` over numbers of `kind`, `None` where the operation would throw
/// or the operands are not numbers.
pub(crate) fn fold_binary(
    op: dexrs_ir::BinOp,
    kind: NumKind,
    lhs: &WireValue,
    rhs: &WireValue,
) -> Option<WireValue> {
    let v = arith::binary(op, kind, &prim_value(lhs)?, &prim_value(rhs)?).ok()?;
    typed(&v, num_desc(kind))
}

/// The result of comparison `op` over two constant numbers.
pub(crate) fn fold_compare(
    op: dexrs_ir::CmpOp,
    lhs: &WireValue,
    rhs: &WireValue,
) -> Option<WireValue> {
    let v = arith::compare(op, &prim_value(lhs)?, &prim_value(rhs)?).ok()?;
    Some(WireValue::Int(v))
}

/// The UTF-16 code units of a string constant.
pub(crate) fn string_units(w: &WireValue) -> Option<&[u16]> {
    match w {
        WireValue::String(u) => Some(u),
        _ => None,
    }
}
