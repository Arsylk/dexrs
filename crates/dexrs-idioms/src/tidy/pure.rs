//! What the tidy passes know about evaluation: which expressions have no effect and cannot
//! throw, which values are never `null`, and the effects an expression keeps once its value
//! is no longer used. The unused pure expressions pass (`docs/DECOMPILE.md` §8.1) removes the
//! statements this finds pure, and the integral facts pass keeps the effects of the operands
//! it folds away.
//!
//! # The purity table
//!
//! [`PURE_MEMBERS`] lists the framework members whose call has no effect and cannot throw for
//! any argument (a receiver aside, which must not be `null`), each with its reason. Every
//! entry is a static method, a method of a `final` class, or a `final` method, so that the
//! member a call names is the code that runs (no override can intervene); a call through
//! another reference (R8 rebinds `Integer.intValue()` to `Number.intValue()`, a call of
//! `getClass()` may name `String`) is not in the table and counts as an effect. A class the
//! program defines itself is never taken for the framework's. Allocation (`Integer.valueOf`
//! of an uncached value, `String.valueOf(int)`) is not an effect: the object is new and
//! unreachable once the value is dropped, and a virtual machine error such as
//! `OutOfMemoryError` may occur at any point of any program (JLS §11.1.3), with or without
//! the call. Reading the clock (`System.nanoTime()`) is not an effect either.
//!
//! # Pure expressions
//!
//! An expression is pure ([`pure`]) when evaluating it has no effect and cannot throw:
//! literals, locals, `this`, class literals; a field that is not `volatile` (a volatile
//! read is a synchronization action, JLS §17.4.2) of a receiver proven non-null; such a
//! static field of the class whose code reads it (the class is initialised, or being
//! initialised by this thread, whenever its code runs, so the read starts no initialisation);
//! the length of an array proven non-null; operators over pure operands that cannot throw
//! and convert nothing that may be `null` (no integral division or remainder by anything but
//! a non-zero literal, no unboxing of a value not proven non-null, no string conversion of an
//! object other than a `String` or a box); casts between primitive types and casts proven to
//! widen; `instanceof`; array creations with literal non-negative lengths; and calls of
//! [`PURE_MEMBERS`] whose receiver is proven non-null and whose arguments are pure and
//! convert without throwing. Lambdas and method references are not counted pure (creating
//! one may link a call site or initialise a class).
//!
//! A value is proven non-null ([`non_null`]) when it is a string or class literal, `this`,
//! an instance or array creation, a string concatenation, a cast of such a value, or the
//! result of a table member that never returns `null`.

use dexrs_ast::{Expr, ExprKind, JBinOp, JType, JUnOp, Literal};
use dexrs_ir::InvokeTarget;
use dexrs_model::{MethodId, Prim, Subtype, Symbols, TypeId};
use dexrs_types::Type;

use crate::expr::cx::Cx;
use crate::walk::{self, WALK_DEPTH};

/// A framework member whose call has no effect and cannot throw (for a receiver that is
/// not `null`), an entry of [`PURE_MEMBERS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PureMember {
    /// The member: `Lclass;->name(parameters)result`.
    pub member: &'static str,
    /// Whether the call has a receiver (an instance method).
    pub instance: bool,
    /// Whether its result is never `null`.
    pub non_null: bool,
    /// Why the call has no effect and cannot throw.
    pub reason: &'static str,
}

/// The reason shared by the box classes' members.
const BOX_FINAL: &str = "the box classes are final and immutable: the method reads the boxed value \
     and computes from it, throwing nothing";
/// The reason of the `valueOf` factories of the box classes.
const BOX_VALUE_OF: &str = "returns a cached instance or a new one holding the value; nothing else is \
     changed and nothing is thrown";
/// The reason of the static helpers of the box classes over primitives.
const BOX_STATIC: &str =
    "a static computation over its primitive arguments, defined for every value";
/// The reason of `String`'s members.
const STRING_FINAL: &str = "String is final and immutable: the method reads the characters (hashCode \
     caches its result in a private field, which no caller can tell) and throws nothing for a \
     non-null receiver; a null argument compares unequal";
/// The reason of `String.valueOf` over a primitive.
const STRING_VALUE_OF: &str =
    "formats its primitive argument into a new String; defined for every value";
/// The reason of `Math`'s and `StrictMath`'s helpers.
const MATH: &str = "a static computation over its primitive arguments, defined for every value \
     (NaN and the infinities included)";

/// Shorthand for a table entry.
const fn m(
    member: &'static str,
    instance: bool,
    non_null: bool,
    reason: &'static str,
) -> PureMember {
    PureMember {
        member,
        instance,
        non_null,
        reason,
    }
}

/// The framework members whose call has no effect and cannot throw (a receiver proven
/// non-null aside), sorted by [`PureMember::member`] for lookup. The Java and Android
/// class libraries agree on every entry. The tidy passes read it without a plugin
/// (the unused pure expressions and integral facts passes of `docs/DECOMPILE.md` §8.1).
pub const PURE_MEMBERS: &[PureMember] = &[
    m(
        "Ljava/lang/Boolean;->booleanValue()Z",
        true,
        false,
        BOX_FINAL,
    ),
    m(
        "Ljava/lang/Boolean;->compare(ZZ)I",
        false,
        false,
        BOX_STATIC,
    ),
    m(
        "Ljava/lang/Boolean;->equals(Ljava/lang/Object;)Z",
        true,
        false,
        BOX_FINAL,
    ),
    m("Ljava/lang/Boolean;->hashCode()I", true, false, BOX_FINAL),
    m(
        "Ljava/lang/Boolean;->hashCode(Z)I",
        false,
        false,
        BOX_STATIC,
    ),
    m(
        "Ljava/lang/Boolean;->parseBoolean(Ljava/lang/String;)Z",
        false,
        false,
        "compares its argument with \"true\" ignoring case; a null argument gives false",
    ),
    m(
        "Ljava/lang/Boolean;->toString()Ljava/lang/String;",
        true,
        true,
        BOX_FINAL,
    ),
    m(
        "Ljava/lang/Boolean;->toString(Z)Ljava/lang/String;",
        false,
        true,
        "returns the literal \"true\" or \"false\"",
    ),
    m(
        "Ljava/lang/Boolean;->valueOf(Ljava/lang/String;)Ljava/lang/Boolean;",
        false,
        true,
        "returns Boolean.TRUE or Boolean.FALSE as parseBoolean decides; a null argument gives \
         Boolean.FALSE",
    ),
    m(
        "Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;",
        false,
        true,
        "returns one of the constants Boolean.TRUE and Boolean.FALSE",
    ),
    m("Ljava/lang/Byte;->byteValue()B", true, false, BOX_FINAL),
    m("Ljava/lang/Byte;->doubleValue()D", true, false, BOX_FINAL),
    m(
        "Ljava/lang/Byte;->equals(Ljava/lang/Object;)Z",
        true,
        false,
        BOX_FINAL,
    ),
    m("Ljava/lang/Byte;->floatValue()F", true, false, BOX_FINAL),
    m("Ljava/lang/Byte;->hashCode()I", true, false, BOX_FINAL),
    m("Ljava/lang/Byte;->intValue()I", true, false, BOX_FINAL),
    m("Ljava/lang/Byte;->longValue()J", true, false, BOX_FINAL),
    m("Ljava/lang/Byte;->shortValue()S", true, false, BOX_FINAL),
    m(
        "Ljava/lang/Byte;->valueOf(B)Ljava/lang/Byte;",
        false,
        true,
        BOX_VALUE_OF,
    ),
    m(
        "Ljava/lang/Character;->charValue()C",
        true,
        false,
        BOX_FINAL,
    ),
    m(
        "Ljava/lang/Character;->equals(Ljava/lang/Object;)Z",
        true,
        false,
        BOX_FINAL,
    ),
    m("Ljava/lang/Character;->hashCode()I", true, false, BOX_FINAL),
    m(
        "Ljava/lang/Character;->valueOf(C)Ljava/lang/Character;",
        false,
        true,
        BOX_VALUE_OF,
    ),
    m("Ljava/lang/Double;->doubleValue()D", true, false, BOX_FINAL),
    m("Ljava/lang/Double;->floatValue()F", true, false, BOX_FINAL),
    m("Ljava/lang/Double;->intValue()I", true, false, BOX_FINAL),
    m("Ljava/lang/Double;->isNaN(D)Z", false, false, BOX_STATIC),
    m("Ljava/lang/Double;->longValue()J", true, false, BOX_FINAL),
    m(
        "Ljava/lang/Double;->valueOf(D)Ljava/lang/Double;",
        false,
        true,
        BOX_VALUE_OF,
    ),
    m("Ljava/lang/Float;->doubleValue()D", true, false, BOX_FINAL),
    m("Ljava/lang/Float;->floatValue()F", true, false, BOX_FINAL),
    m("Ljava/lang/Float;->intValue()I", true, false, BOX_FINAL),
    m("Ljava/lang/Float;->isNaN(F)Z", false, false, BOX_STATIC),
    m("Ljava/lang/Float;->longValue()J", true, false, BOX_FINAL),
    m(
        "Ljava/lang/Float;->valueOf(F)Ljava/lang/Float;",
        false,
        true,
        BOX_VALUE_OF,
    ),
    m("Ljava/lang/Integer;->byteValue()B", true, false, BOX_FINAL),
    m(
        "Ljava/lang/Integer;->compare(II)I",
        false,
        false,
        BOX_STATIC,
    ),
    m(
        "Ljava/lang/Integer;->doubleValue()D",
        true,
        false,
        BOX_FINAL,
    ),
    m(
        "Ljava/lang/Integer;->equals(Ljava/lang/Object;)Z",
        true,
        false,
        BOX_FINAL,
    ),
    m("Ljava/lang/Integer;->floatValue()F", true, false, BOX_FINAL),
    m("Ljava/lang/Integer;->hashCode()I", true, false, BOX_FINAL),
    m(
        "Ljava/lang/Integer;->hashCode(I)I",
        false,
        false,
        BOX_STATIC,
    ),
    m("Ljava/lang/Integer;->intValue()I", true, false, BOX_FINAL),
    m("Ljava/lang/Integer;->longValue()J", true, false, BOX_FINAL),
    m("Ljava/lang/Integer;->shortValue()S", true, false, BOX_FINAL),
    m(
        "Ljava/lang/Integer;->toString()Ljava/lang/String;",
        true,
        true,
        BOX_FINAL,
    ),
    m(
        "Ljava/lang/Integer;->toString(I)Ljava/lang/String;",
        false,
        true,
        BOX_STATIC,
    ),
    m(
        "Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;",
        false,
        true,
        BOX_VALUE_OF,
    ),
    m("Ljava/lang/Long;->compare(JJ)I", false, false, BOX_STATIC),
    m("Ljava/lang/Long;->doubleValue()D", true, false, BOX_FINAL),
    m(
        "Ljava/lang/Long;->equals(Ljava/lang/Object;)Z",
        true,
        false,
        BOX_FINAL,
    ),
    m("Ljava/lang/Long;->floatValue()F", true, false, BOX_FINAL),
    m("Ljava/lang/Long;->hashCode()I", true, false, BOX_FINAL),
    m("Ljava/lang/Long;->hashCode(J)I", false, false, BOX_STATIC),
    m("Ljava/lang/Long;->intValue()I", true, false, BOX_FINAL),
    m("Ljava/lang/Long;->longValue()J", true, false, BOX_FINAL),
    m(
        "Ljava/lang/Long;->toString()Ljava/lang/String;",
        true,
        true,
        BOX_FINAL,
    ),
    m(
        "Ljava/lang/Long;->toString(J)Ljava/lang/String;",
        false,
        true,
        BOX_STATIC,
    ),
    m(
        "Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;",
        false,
        true,
        BOX_VALUE_OF,
    ),
    m("Ljava/lang/Math;->abs(D)D", false, false, MATH),
    m("Ljava/lang/Math;->abs(F)F", false, false, MATH),
    m("Ljava/lang/Math;->abs(I)I", false, false, MATH),
    m("Ljava/lang/Math;->abs(J)J", false, false, MATH),
    m("Ljava/lang/Math;->max(DD)D", false, false, MATH),
    m("Ljava/lang/Math;->max(FF)F", false, false, MATH),
    m("Ljava/lang/Math;->max(II)I", false, false, MATH),
    m("Ljava/lang/Math;->max(JJ)J", false, false, MATH),
    m("Ljava/lang/Math;->min(DD)D", false, false, MATH),
    m("Ljava/lang/Math;->min(FF)F", false, false, MATH),
    m("Ljava/lang/Math;->min(II)I", false, false, MATH),
    m("Ljava/lang/Math;->min(JJ)J", false, false, MATH),
    m(
        "Ljava/lang/Object;->getClass()Ljava/lang/Class;",
        true,
        true,
        "a final native method returning the receiver's class, which is loaded and initialised \
         no further; it throws only for a null receiver",
    ),
    m("Ljava/lang/Short;->doubleValue()D", true, false, BOX_FINAL),
    m(
        "Ljava/lang/Short;->equals(Ljava/lang/Object;)Z",
        true,
        false,
        BOX_FINAL,
    ),
    m("Ljava/lang/Short;->floatValue()F", true, false, BOX_FINAL),
    m("Ljava/lang/Short;->hashCode()I", true, false, BOX_FINAL),
    m("Ljava/lang/Short;->intValue()I", true, false, BOX_FINAL),
    m("Ljava/lang/Short;->longValue()J", true, false, BOX_FINAL),
    m("Ljava/lang/Short;->shortValue()S", true, false, BOX_FINAL),
    m(
        "Ljava/lang/Short;->valueOf(S)Ljava/lang/Short;",
        false,
        true,
        BOX_VALUE_OF,
    ),
    m("Ljava/lang/StrictMath;->abs(D)D", false, false, MATH),
    m("Ljava/lang/StrictMath;->abs(F)F", false, false, MATH),
    m("Ljava/lang/StrictMath;->abs(I)I", false, false, MATH),
    m("Ljava/lang/StrictMath;->abs(J)J", false, false, MATH),
    m("Ljava/lang/StrictMath;->max(II)I", false, false, MATH),
    m("Ljava/lang/StrictMath;->max(JJ)J", false, false, MATH),
    m("Ljava/lang/StrictMath;->min(II)I", false, false, MATH),
    m("Ljava/lang/StrictMath;->min(JJ)J", false, false, MATH),
    m(
        "Ljava/lang/String;->equals(Ljava/lang/Object;)Z",
        true,
        false,
        STRING_FINAL,
    ),
    m(
        "Ljava/lang/String;->equalsIgnoreCase(Ljava/lang/String;)Z",
        true,
        false,
        STRING_FINAL,
    ),
    m("Ljava/lang/String;->hashCode()I", true, false, STRING_FINAL),
    m("Ljava/lang/String;->isEmpty()Z", true, false, STRING_FINAL),
    m("Ljava/lang/String;->length()I", true, false, STRING_FINAL),
    m(
        "Ljava/lang/String;->toString()Ljava/lang/String;",
        true,
        true,
        "returns its receiver",
    ),
    m(
        "Ljava/lang/String;->valueOf(C)Ljava/lang/String;",
        false,
        true,
        STRING_VALUE_OF,
    ),
    m(
        "Ljava/lang/String;->valueOf(D)Ljava/lang/String;",
        false,
        true,
        STRING_VALUE_OF,
    ),
    m(
        "Ljava/lang/String;->valueOf(F)Ljava/lang/String;",
        false,
        true,
        STRING_VALUE_OF,
    ),
    m(
        "Ljava/lang/String;->valueOf(I)Ljava/lang/String;",
        false,
        true,
        STRING_VALUE_OF,
    ),
    m(
        "Ljava/lang/String;->valueOf(J)Ljava/lang/String;",
        false,
        true,
        STRING_VALUE_OF,
    ),
    m(
        "Ljava/lang/String;->valueOf(Z)Ljava/lang/String;",
        false,
        true,
        STRING_VALUE_OF,
    ),
    m(
        "Ljava/lang/System;->currentTimeMillis()J",
        false,
        false,
        "reads the clock: no effect, nothing thrown",
    ),
    m(
        "Ljava/lang/System;->identityHashCode(Ljava/lang/Object;)I",
        false,
        false,
        "reads the identity hash of its argument (0 for null), running no code of the object",
    ),
    m(
        "Ljava/lang/System;->nanoTime()J",
        false,
        false,
        "reads the clock: no effect, nothing thrown",
    ),
];

/// The table entry of the member `class`, `name`, `descriptor` names (`descriptor` being
/// `(parameters)result`).
fn table_entry(class: &str, name: &str, descriptor: &str) -> Option<&'static PureMember> {
    let key_len = class.len() + 2 + name.len() + descriptor.len();
    let mut key = String::with_capacity(key_len);
    key.push_str(class);
    key.push_str("->");
    key.push_str(name);
    key.push_str(descriptor);
    PURE_MEMBERS
        .binary_search_by(|p| p.member.cmp(key.as_str()))
        .ok()
        .and_then(|i| PURE_MEMBERS.get(i))
}

/// Whether `e` is a call of a member of [`PURE_MEMBERS`], by the member it names alone (no
/// typing): the cheap test that picks the statements a pass looks at.
pub(crate) fn names_table_member(symbols: &Symbols, e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Call {
            target: InvokeTarget::Method(mid),
            ..
        } => method_descriptor(symbols, *mid).is_some_and(|(class, name, desc)| {
            symbols
                .get_type_string(class)
                .and_then(|s| symbols.get_string(s))
                .is_some_and(|c| table_entry(c, name, &desc).is_some())
        }),
        ExprKind::ExternCall {
            class,
            name,
            descriptor,
            ..
        } => symbols
            .get_type_string(*class)
            .and_then(|s| symbols.get_string(s))
            .is_some_and(|c| table_entry(c, name, descriptor).is_some()),
        _ => false,
    }
}

/// The prefix of the descriptors of every class of [`PURE_MEMBERS`].
const TABLE_PACKAGE: &str = "Ljava/lang/";

/// The descriptor `(parameters)result` of method `m`, when its class could hold a table
/// member (the cheap test first: no string is built for any other class).
fn method_descriptor(symbols: &Symbols, m: MethodId) -> Option<(TypeId, &str, String)> {
    let sym = symbols.get_method(m)?;
    let class_desc = symbols.get_string(symbols.get_type_string(sym.class)?)?;
    if !class_desc.starts_with(TABLE_PACKAGE) {
        return None;
    }
    let name = symbols.get_string(sym.name)?;
    let proto = symbols.get_proto(sym.proto)?;
    let mut d = String::from("(");
    for p in &proto.params {
        d.push_str(symbols.get_string(symbols.get_type_string(*p)?)?);
    }
    d.push(')');
    d.push_str(symbols.get_string(symbols.get_type_string(proto.ret)?)?);
    Some((sym.class, name, d))
}

/// A call of a member of the table: the entry and the declared parameter types (primitive
/// or not) of the member.
struct TableCall<'e> {
    entry: &'static PureMember,
    params: Vec<Option<Prim>>,
    recv: Option<&'e Expr>,
    args: &'e [Expr],
}

/// The table call `e` is, when it calls a member of [`PURE_MEMBERS`] of a class the program
/// does not define, with a receiver exactly when the member is an instance method.
fn table_call<'e>(cx: &Cx<'_>, e: &'e Expr) -> Option<TableCall<'e>> {
    let symbols = cx.symbols();
    let (class, entry, recv, args, params) = match &e.kind {
        ExprKind::Call {
            recv,
            target: InvokeTarget::Method(mid),
            kind,
            type_args,
            args,
        } => {
            if !type_args.is_empty() || matches!(kind, dexrs_model::InvokeKind::Super) {
                return None;
            }
            let (class, name, desc) = method_descriptor(symbols, *mid)?;
            let class_desc = symbols.get_string(symbols.get_type_string(class)?)?;
            let entry = table_entry(class_desc, name, &desc)?;
            let proto = symbols.get_proto(symbols.get_method(*mid)?.proto)?;
            let params: Vec<Option<Prim>> = proto.params.iter().map(|p| symbols.prim(*p)).collect();
            (class, entry, recv.as_deref(), args.as_slice(), params)
        }
        ExprKind::ExternCall {
            class,
            name,
            descriptor,
            kind,
            recv,
            args,
            type_args,
        } => {
            if !type_args.is_empty() || matches!(kind, dexrs_model::InvokeKind::Super) {
                return None;
            }
            let class_desc = symbols.get_string(symbols.get_type_string(*class)?)?;
            let entry = table_entry(class_desc, name, descriptor)?;
            let params = descriptor_params(descriptor)?;
            (*class, entry, recv.as_deref(), args.as_slice(), params)
        }
        _ => return None,
    };
    if cx.program().is_defined(class) || entry.instance != recv.is_some() {
        return None;
    }
    if params.len() != args.len() {
        return None;
    }
    Some(TableCall {
        entry,
        params,
        recv,
        args,
    })
}

/// The primitive-or-not kind of each parameter of descriptor `(parameters)result`.
fn descriptor_params(descriptor: &str) -> Option<Vec<Option<Prim>>> {
    let inner = descriptor.strip_prefix('(')?;
    let close = inner.find(')')?;
    let bytes = inner.get(..close)?.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(&b) = bytes.get(i) {
        let prim = match b {
            b'Z' => Some(Prim::Boolean),
            b'B' => Some(Prim::Byte),
            b'C' => Some(Prim::Char),
            b'S' => Some(Prim::Short),
            b'I' => Some(Prim::Int),
            b'J' => Some(Prim::Long),
            b'F' => Some(Prim::Float),
            b'D' => Some(Prim::Double),
            b'L' | b'[' => None,
            _ => return None,
        };
        if prim.is_some() {
            i += 1;
        } else {
            while bytes.get(i) == Some(&b'[') {
                i += 1;
            }
            match bytes.get(i) {
                Some(b'L') => {
                    let rest = bytes.get(i..)?;
                    let semi = rest.iter().position(|&c| c == b';')?;
                    i = i.checked_add(semi)?.checked_add(1)?;
                }
                Some(_) => i += 1,
                None => return None,
            }
        }
        out.push(prim);
    }
    Some(out)
}

/// The primitive `e` surely has, `None` when its type is not a decided primitive.
pub(crate) fn prim_of(cx: &Cx<'_>, e: &Expr) -> Option<Prim> {
    if let ExprKind::Lit(l) = &e.kind {
        return literal_prim(l);
    }
    match cx.sure_type(e)? {
        JType::Prim(p) if p != Prim::Void => Some(p),
        _ => None,
    }
}

/// The primitive type of a primitive literal.
pub(crate) const fn literal_prim(l: &Literal) -> Option<Prim> {
    Some(match l {
        Literal::Bool(_) => Prim::Boolean,
        Literal::Byte(_) => Prim::Byte,
        Literal::Short(_) => Prim::Short,
        Literal::Char(_) => Prim::Char,
        Literal::Int(_) => Prim::Int,
        Literal::Long(_) => Prim::Long,
        Literal::Float(_) => Prim::Float,
        Literal::Double(_) => Prim::Double,
        Literal::Null | Literal::Str(_) => return None,
    })
}

/// Whether `e`'s value, once computed, converts to a primitive without throwing: it is a
/// primitive, or a box proven non-null (its unboxing calls a `final` method of the box).
fn unboxes_safely(cx: &Cx<'_>, e: &Expr) -> bool {
    if prim_of(cx, e).is_some() {
        return true;
    }
    let Some(t) = cx.sure_type(e) else {
        return false;
    };
    cx.unboxed(&t).is_some() && non_null(cx, e)
}

/// The source type of descriptor type `t`, erased.
fn descriptor_type(cx: &Cx<'_>, t: dexrs_model::TypeId) -> Option<JType> {
    let ty = Type::of_descriptor(cx.symbols(), t)?;
    crate::typing::type_to_jtype(&ty, cx.facts.sigs)
}

/// The erasure the bytecode guarantees the value of `e` to have: the declared type of the
/// member, local or creation it comes from, erased. `None` when it is not known.
pub(crate) fn runtime_type(cx: &Cx<'_>, e: &Expr, depth: usize) -> Option<JType> {
    if depth > walk::WALK_DEPTH {
        return None;
    }
    let symbols = cx.symbols();
    let t = match &e.kind {
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            ..
        } => {
            let proto = symbols.get_proto(symbols.get_method(*m)?.proto)?;
            descriptor_type(cx, proto.ret)?
        }
        ExprKind::ExternCall { descriptor, .. } => {
            let ret = descriptor.rsplit_once(')')?.1;
            let ty = Type::of_descriptor_text(symbols, ret)?;
            crate::typing::type_to_jtype(&ty, cx.facts.sigs)?
        }
        ExprKind::Field { field, .. } => descriptor_type(cx, symbols.get_field(*field)?.ty)?,
        ExprKind::Local(l) => cx.local_type(*l)?.clone(),
        ExprKind::This => JType::class(cx.class.ty),
        ExprKind::OuterThis(t) => JType::class(*t),
        ExprKind::Lit(Literal::Str(_)) => cx.string_type()?,
        ExprKind::ClassLit(_) => JType::class(cx.facts.plan.known().class?),
        ExprKind::New { ty, .. } | ExprKind::NewArray { ty, .. } | ExprKind::Cast { ty, .. } => {
            ty.clone()
        }
        ExprKind::ArrayIndex { arr, .. } => {
            let a = runtime_type(cx, arr, depth + 1)?;
            cx.erasure(&a).component()?.clone()
        }
        ExprKind::Assign { target, .. } => runtime_type(cx, target, depth + 1)?,
        ExprKind::Binary { .. } if cx.sure_type(e).is_some_and(|t| cx.is_string(&t)) => {
            cx.string_type()?
        }
        _ => return None,
    };
    Some(cx.erasure(&t))
}

/// Whether the value of `e` is guaranteed by the bytecode to be an instance of `t`'s
/// erasure.
pub(crate) fn guaranteed(cx: &Cx<'_>, e: &Expr, t: &JType) -> bool {
    let Some(r) = runtime_type(cx, e, 0) else {
        return false;
    };
    cx.subtype(&r, &cx.erasure(t)) == Subtype::Yes
}

/// Whether `e`'s value is never `null` once computed.
pub(crate) fn non_null(cx: &Cx<'_>, e: &Expr) -> bool {
    non_null_at(cx, e, 0)
}

fn non_null_at(cx: &Cx<'_>, e: &Expr, depth: usize) -> bool {
    if depth > WALK_DEPTH {
        return false;
    }
    match &e.kind {
        ExprKind::Lit(Literal::Str(_))
        | ExprKind::ClassLit(_)
        | ExprKind::This
        | ExprKind::OuterThis(_)
        | ExprKind::New { .. }
        | ExprKind::NewArray { .. }
        | ExprKind::ArrayLit(_) => true,
        ExprKind::Cast { e: x, .. } => non_null_at(cx, x, depth + 1),
        ExprKind::Binary {
            op: JBinOp::Add, ..
        } => cx.sure_type(e).is_some_and(|t| cx.is_string(&t)),
        ExprKind::Call { .. } | ExprKind::ExternCall { .. } => {
            table_call(cx, e).is_some_and(|c| c.entry.non_null)
        }
        _ => false,
    }
}

/// Whether evaluating `e` has no effect and cannot throw.
pub(crate) fn pure(cx: &Cx<'_>, e: &Expr) -> bool {
    cx.with_shared_types(|| {
        let mut out = Vec::new();
        effects_at(cx, e, &mut out, 0) && out.is_empty()
    })
}

/// The statement expressions (calls, creations, assignments, increments) whose evaluation in
/// order keeps every effect and exception of evaluating `e`, once `e`'s value is no longer
/// used: empty when `e` is pure, `[e]` when `e` is itself one with an effect, the effects of
/// its operands when `e` only computes over them without throwing. `None` when some effect
/// or exception has no statement form (an array read, an integral division, a field read
/// through a receiver that may be `null`, the unboxing of a value that may be `null`).
///
/// The typing queries of one call share their types ([`Cx::with_shared_types`]): `e` is
/// only read, so the walk types each node once however deep `e` is.
pub(crate) fn effects(cx: &Cx<'_>, e: &Expr) -> Option<Vec<Expr>> {
    cx.with_shared_types(|| {
        let mut out = Vec::new();
        effects_at(cx, e, &mut out, 0).then_some(out)
    })
}

/// Whether the conversion of argument `a` to a parameter of primitive kind `p` (or of
/// reference type when `None`) cannot throw.
fn arg_converts(cx: &Cx<'_>, a: &Expr, p: Option<Prim>) -> bool {
    match p {
        // Unboxing (and widening) to a primitive parameter.
        Some(_) => unboxes_safely(cx, a),
        // A reference parameter: a primitive boxes, a reference passes as it is.
        None => true,
    }
}

/// Whether `op` over operands of these primitive kinds cannot throw: everything but an
/// integral division or remainder whose right operand is not a non-zero literal.
fn operator_safe(op: JBinOp, l: Option<Prim>, r: &Expr) -> bool {
    if !matches!(op, JBinOp::Div | JBinOp::Rem) {
        return true;
    }
    if matches!(l, Some(Prim::Float | Prim::Double)) {
        return true;
    }
    match &r.kind {
        ExprKind::Lit(Literal::Float(_) | Literal::Double(_)) => true,
        ExprKind::Lit(l) => integral(l).is_some_and(|v| v != 0),
        _ => false,
    }
}

/// The value of an integral literal (`byte`, `short`, `char`, `int` or `long`).
pub(crate) const fn integral(l: &Literal) -> Option<i64> {
    Some(match *l {
        Literal::Byte(v) => v as i64,
        Literal::Short(v) => v as i64,
        Literal::Char(v) => v as i64,
        Literal::Int(v) => v as i64,
        Literal::Long(v) => v,
        _ => return None,
    })
}

#[allow(
    clippy::too_many_lines,
    reason = "one arm per expression kind, each stating its own condition"
)]
fn effects_at(cx: &Cx<'_>, e: &Expr, out: &mut Vec<Expr>, depth: usize) -> bool {
    if depth > WALK_DEPTH || !cx.charge(1) {
        return false;
    }
    let d = depth + 1;
    let whole = |out: &mut Vec<Expr>| {
        if e.is_statement_expression() && e.kind.raw_name().is_none() {
            out.push(e.clone());
            true
        } else {
            false
        }
    };
    match &e.kind {
        ExprKind::Lit(_)
        | ExprKind::Local(_)
        | ExprKind::This
        | ExprKind::OuterThis(_)
        | ExprKind::ClassLit(_) => true,
        ExprKind::Field {
            obj: Some(o),
            field,
        } => plain_field(cx, *field).is_some() && non_null(cx, o) && effects_at(cx, o, out, d),
        ExprKind::Field { obj: None, field } => {
            // A static field of the class whose code this is, declared there.
            plain_field(cx, *field) == Some(cx.class.ty)
                && cx
                    .symbols()
                    .get_field(*field)
                    .is_some_and(|f| f.class == cx.class.ty)
        }
        ExprKind::ArrayLength(a) => non_null(cx, a) && effects_at(cx, a, out, d),
        ExprKind::Unary { op, e: x } => {
            if op.is_increment() {
                return whole(out);
            }
            if matches!(op, JUnOp::Not) {
                prim_of(cx, x) == Some(Prim::Boolean) && effects_at(cx, x, out, d)
            } else {
                unboxes_safely(cx, x) && effects_at(cx, x, out, d)
            }
        }
        ExprKind::Binary { op, l, r } => {
            let op = *op;
            if matches!(op, JBinOp::CondAnd | JBinOp::CondOr) {
                // The right operand runs only on one outcome: it must be pure.
                return prim_of(cx, l) == Some(Prim::Boolean)
                    && prim_of(cx, r) == Some(Prim::Boolean)
                    && pure(cx, r)
                    && effects_at(cx, l, out, d);
            }
            let concat = op == JBinOp::Add && {
                let t = cx.typed(e);
                !t.sure || cx.is_string(&t.ty)
            };
            if concat {
                // String conversion of a primitive, a String, a box or null runs no code of
                // the program and cannot throw.
                let plain = |x: &Expr| {
                    cx.sure_type(x).is_some_and(|t| match &t {
                        JType::Prim(_) | JType::Null => true,
                        _ => cx.is_string(&t) || cx.unboxed(&t).is_some(),
                    })
                };
                if !cx.sure_type(e).is_some_and(|t| cx.is_string(&t)) || !plain(l) || !plain(r) {
                    return false;
                }
                return effects_at(cx, l, out, d) && effects_at(cx, r, out, d);
            }
            if matches!(op, JBinOp::Eq | JBinOp::Ne) {
                let lp = prim_of(cx, l);
                let rp = prim_of(cx, r);
                let refs = |x: &Expr| {
                    matches!(x.kind, ExprKind::Lit(Literal::Null))
                        || cx.sure_type(x).is_some_and(|t| t.is_reference())
                };
                let ok = match (lp, rp) {
                    (Some(_), Some(_)) => true,
                    (None, None) => refs(l) && refs(r),
                    // One side unboxes.
                    (Some(_), None) => unboxes_safely(cx, r),
                    (None, Some(_)) => unboxes_safely(cx, l),
                };
                return ok && effects_at(cx, l, out, d) && effects_at(cx, r, out, d);
            }
            let lp = prim_of(cx, l);
            unboxes_safely(cx, l)
                && unboxes_safely(cx, r)
                && operator_safe(op, lp, r)
                && effects_at(cx, l, out, d)
                && effects_at(cx, r, out, d)
        }
        ExprKind::Cast { ty, e: x } => {
            // A reference cast cannot throw when the value is `null` or one the bytecode
            // guarantees to be an instance of the type: not a generic value, whose erasure
            // the cast checks (heap pollution).
            let ok = match ty {
                JType::Prim(_) => prim_of(cx, x).is_some(),
                _ => {
                    matches!(x.kind, ExprKind::Lit(Literal::Null))
                        || (cx.sure_type(x).is_some_and(|s| {
                            s.is_reference() && cx.subtype(&s, ty) == Subtype::Yes
                        }) && guaranteed(cx, x, ty))
                }
            };
            ok && effects_at(cx, x, out, d)
        }
        ExprKind::InstanceOf { e: x, .. } => effects_at(cx, x, out, d),
        ExprKind::Cond { c, t, e: f } => {
            // Only one branch runs: both must be pure, and the conditional's own conversion
            // (unboxing a branch) must not throw. Two reference branches convert nothing
            // unless they are boxes of two different numeric types (`Integer` and `Long`,
            // `Byte` and `Short`, `Integer` and `Character`): JLS §15.25 then makes the
            // conditional numeric, and binary numeric promotion unboxes the branch that is
            // taken, which throws when it is `null`.
            let both_prim = prim_of(cx, t).is_some() && prim_of(cx, f).is_some();
            let refs = cx
                .sure_type(t)
                .filter(JType::is_reference)
                .zip(cx.sure_type(f).filter(JType::is_reference));
            let both_ref = refs.is_some_and(|(a, b)| {
                let numeric = |x: &JType| cx.unboxed(x).is_some_and(|p| p != Prim::Boolean);
                crate::typing::same_type(&a, &b)
                    || !(numeric(&a) && numeric(&b))
                    || (unboxes_safely(cx, t) && unboxes_safely(cx, f))
            });
            prim_of(cx, c) == Some(Prim::Boolean)
                && (both_prim || both_ref)
                && pure(cx, t)
                && pure(cx, f)
                && effects_at(cx, c, out, d)
        }
        ExprKind::NewArray { ty, dims, init } => {
            let lengths_ok = dims.iter().all(|x| match &x.kind {
                ExprKind::Lit(l) => integral(l).is_some_and(|v| v >= 0),
                _ => false,
            });
            lengths_ok && elements_effects(cx, ty.component(), init.as_deref(), out, d)
        }
        ExprKind::ArrayLit(elems) => {
            elements_effects(cx, e.ty.component(), Some(elems.as_slice()), out, d)
        }
        ExprKind::Call { .. } | ExprKind::ExternCall { .. } => {
            let Some(call) = table_call(cx, e) else {
                return whole(out);
            };
            if let Some(r) = call.recv {
                if !non_null(cx, r) {
                    return whole(out);
                }
            }
            if !call
                .args
                .iter()
                .zip(&call.params)
                .all(|(a, p)| arg_converts(cx, a, *p))
            {
                return whole(out);
            }
            // The member itself has no effect: what remains are its operands' effects, in
            // order. When one of them has no statement form the call stays whole.
            let mark = out.len();
            let ok = call.recv.is_none_or(|r| effects_at(cx, r, out, d))
                && call.args.iter().all(|a| effects_at(cx, a, out, d));
            if ok {
                true
            } else {
                out.truncate(mark);
                whole(out)
            }
        }
        ExprKind::New { .. } | ExprKind::Assign { .. } | ExprKind::SynthCall { .. } => whole(out),
        // A read of a framework static field initialises its class, which may run code.
        ExprKind::ArrayIndex { .. }
        | ExprKind::ExternField { .. }
        | ExprKind::Lambda { .. }
        | ExprKind::MethodRef { .. }
        | ExprKind::Super
        | ExprKind::OuterSuper(_)
        | ExprKind::CallSite { .. }
        | ExprKind::MethodHandleConst(_)
        | ExprKind::MethodTypeConst(_) => false,
    }
}

/// The class declaring field `f` when the field resolves (in the program or the class set)
/// and is not `volatile`: a volatile read is a synchronization action (JLS §17.4.2), which
/// orders the thread's later reads even when its value is unused, so it is an effect. An
/// unresolved field counts as one too.
fn plain_field(cx: &Cx<'_>, f: dexrs_model::FieldId) -> Option<TypeId> {
    let (ty, decl) = cx.program().resolve_field_decl(f)?;
    (!decl.access.is_volatile()).then_some(ty)
}

/// The effects of the elements of an array initialiser whose component type is `component`:
/// each element converts to the component without throwing (no unboxing of a value that may
/// be `null`).
fn elements_effects(
    cx: &Cx<'_>,
    component: Option<&JType>,
    elems: Option<&[Expr]>,
    out: &mut Vec<Expr>,
    depth: usize,
) -> bool {
    let Some(elems) = elems else {
        return true;
    };
    let Some(component) = component else {
        return false;
    };
    elems.iter().all(|x| {
        let converts = match component {
            JType::Prim(_) => unboxes_safely(cx, x),
            _ => true,
        };
        converts && effects_at(cx, x, out, depth)
    })
}

#[cfg(test)]
mod tests {
    use super::{PURE_MEMBERS, descriptor_params, table_entry};
    use dexrs_model::Prim;

    #[test]
    fn the_table_is_sorted_unique_and_reasoned() {
        for w in PURE_MEMBERS.windows(2) {
            if let [a, b] = w {
                assert!(a.member < b.member, "{} before {}", a.member, b.member);
            }
        }
        for p in PURE_MEMBERS {
            assert!(!p.reason.is_empty(), "{}", p.member);
            assert!(p.member.starts_with(super::TABLE_PACKAGE), "{}", p.member);
            // An instance member's class is final (or the method is): the table's classes.
            let class = p.member.split("->").next().unwrap_or_default();
            if p.instance {
                assert!(
                    [
                        "Ljava/lang/Boolean;",
                        "Ljava/lang/Byte;",
                        "Ljava/lang/Character;",
                        "Ljava/lang/Double;",
                        "Ljava/lang/Float;",
                        "Ljava/lang/Integer;",
                        "Ljava/lang/Long;",
                        "Ljava/lang/Short;",
                        "Ljava/lang/String;",
                        "Ljava/lang/Object;",
                    ]
                    .contains(&class),
                    "{}",
                    p.member
                );
            }
        }
        assert!(table_entry("Ljava/lang/Boolean;", "valueOf", "(Z)Ljava/lang/Boolean;").is_some());
        assert!(table_entry("Ljava/lang/Integer;", "parseInt", "(Ljava/lang/String;)I").is_none());
        assert!(table_entry("Ljava/lang/String;", "charAt", "(I)C").is_none());
        assert!(
            table_entry(
                "Ljava/lang/String;",
                "valueOf",
                "(Ljava/lang/Object;)Ljava/lang/String;"
            )
            .is_none()
        );
    }

    #[test]
    fn descriptors_split_into_parameters() {
        assert_eq!(
            descriptor_params("(ZLjava/lang/String;[I[[Ljava/lang/Object;J)V"),
            Some(vec![
                Some(Prim::Boolean),
                None,
                None,
                None,
                Some(Prim::Long)
            ])
        );
        assert_eq!(descriptor_params("()I"), Some(vec![]));
        assert_eq!(descriptor_params("(Q)V"), None);
        assert_eq!(descriptor_params("(Ljava/lang/String"), None);
    }
}
