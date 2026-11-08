//! Bodies of the listing and bytecode tiers (`docs/DECOMPILE.md` §11).
//!
//! The method's IR listing (tier 3) or its smali (tier 4; when that fails, the error and
//! the code item's code units in hex) goes into a comment, followed by a body that keeps
//! the class compilable:
//!
//! - a method throws `new UnsupportedOperationException("dex-rs: <reason>")`;
//! - a constructor (not of an enum or record) first calls an accessible `super(..)` with
//!   every argument cast to its parameter type, then `if (true) { throw ..; }`;
//! - an enum constructor and a record's canonical constructor only throw; another record
//!   constructor calls the canonical one through `this(..)` first;
//! - a static initialiser is `static { if (true) { throw ..; } }`.

use std::fmt::Write as _;

use dexrs_ast::{
    Body, CtorKind, Expr, ExprKind, JType, Literal, MethodAst, MethodKind, Stmt, Tier,
};
use dexrs_model::{MethodId, TypeId};

use crate::driver::{ClassInfo, Cx, MethodState};
use crate::names::{default_value, jtype_of, string_lit};

/// What kind of body a stub needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    /// A method: it throws.
    Method,
    /// A static initialiser: `if (true) { throw ..; }`.
    StaticInit,
    /// A constructor of an ordinary class: `super(..)`, then `if (true) { throw ..; }`.
    Ctor,
    /// An enum constructor or a record's canonical constructor: it only throws.
    ThrowOnly,
    /// A record constructor that is not canonical: `this(..)` to the canonical one with
    /// these parameter types, then `if (true) { throw ..; }`.
    RecordCtor(Option<MethodId>, Vec<JType>),
}

/// The stub shape of method `m` of class `info`.
pub(crate) fn shape_of(cx: &Cx<'_, '_>, info: &ClassInfo<'_>, m: &MethodAst) -> Shape {
    match m.kind {
        MethodKind::StaticInit => Shape::StaticInit,
        MethodKind::Instance | MethodKind::Static => Shape::Method,
        MethodKind::Constructor => {
            if info.def.access.is_enum() || cx.is_enum_base(info.def.superclass) {
                Shape::ThrowOnly
            } else if let Some(record) = &info.record {
                if record.canonical == Some(m.id) {
                    Shape::ThrowOnly
                } else {
                    Shape::RecordCtor(record.canonical, record.component_types.clone())
                }
            } else {
                Shape::Ctor
            }
        }
    }
}

/// The reason text a stub's exception carries.
fn reason_text(st: &MethodState) -> String {
    st.reasons
        .last()
        .cloned()
        .unwrap_or_else(|| "fallback".to_owned())
}

/// Fills `body` (holding the parameters already) with the stub of `shape` for method
/// `m` at the state's tier, and the listing or smali comment.
pub(crate) fn fill(
    cx: &Cx<'_, '_>,
    info: &ClassInfo<'_>,
    m: &mut MethodAst,
    body: &mut Body,
    shape: Shape,
    st: &MethodState,
) {
    let reason = reason_text(st);
    let comment = match st.tier {
        Tier::Listing => cx.listing(st.id),
        _ => cx.smali(info, st.id),
    };
    m.tier = if st.tier < Tier::Listing {
        Tier::Bytecode
    } else {
        st.tier
    };
    let throw = throw_stmt(cx, &reason);
    let guarded = Stmt::If {
        cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
        then: vec![throw.clone()],
        else_: Vec::new(),
    };
    let mut stmts = vec![Stmt::Comment(comment.into())];
    match shape {
        Shape::Method | Shape::ThrowOnly => stmts.push(throw),
        Shape::StaticInit => stmts.push(guarded),
        Shape::Ctor => {
            stmts.push(super_call(cx, info));
            stmts.push(guarded);
        }
        Shape::RecordCtor(canonical, types) => {
            let same_arity = info
                .def
                .methods
                .iter()
                .filter(|d| Some(d.id) != canonical && arity(cx, d.id) == Some(types.len()))
                .count();
            stmts.push(Stmt::CtorCall {
                kind: CtorKind::This,
                outer: None,
                ctor: canonical,
                args: default_args(&types, same_arity > 0 && is_ctor(cx, canonical)),
                implicit: false,
            });
            stmts.push(guarded);
        }
    }
    body.stmts = stmts;
}

/// `throw new UnsupportedOperationException("dex-rs: <reason>");`, or with another
/// unchecked exception class when the program interns no `UnsupportedOperationException`,
/// or `throw null;` when it interns none of them.
pub(crate) fn throw_stmt(cx: &Cx<'_, '_>, reason: &str) -> Stmt {
    let s = cx.program.symbols();
    let text = format!("dex-rs: {reason}");
    let e = match cx.known.uoe {
        Some(ty) => Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(ty),
                ctor: cx.known.uoe_ctor,
                args: vec![string_lit(s, &text)],
                body: None,
            },
            JType::class(ty),
        ),
        None => Expr::lit(Literal::Null, JType::Null),
    };
    Stmt::Throw(e)
}

/// An accessible `super(..)` call of class `info`'s superclass with cast default
/// arguments: the accessible constructor with the fewest parameters, in id or descriptor
/// order; `super()` when the superclass has no constructor the program can name.
fn super_call(cx: &Cx<'_, '_>, info: &ClassInfo<'_>) -> Stmt {
    let (ctor, params, rivals) = super_ctor(cx, info).unwrap_or((None, Vec::new(), 0));
    Stmt::CtorCall {
        kind: CtorKind::Super,
        outer: None,
        ctor,
        args: default_args(&params, rivals > 0),
        implicit: false,
    }
}

/// Default arguments for parameters of `types`: primitives always cast (`(byte) 0`), a
/// reference cast to its erased type only when another constructor of the same arity
/// makes the call ambiguous (a plain `null` fits a generic parameter, which a cast to the
/// erasure would not).
fn default_args(types: &[JType], ambiguous: bool) -> Vec<Expr> {
    types
        .iter()
        .map(|t| {
            if t.is_primitive() || ambiguous {
                default_value(t)
            } else {
                Expr::lit(Literal::Null, JType::Null)
            }
        })
        .collect()
}

/// The parameter count of method `m`.
fn arity(cx: &Cx<'_, '_>, m: MethodId) -> Option<usize> {
    let s = cx.program.symbols();
    let sym = s.get_method(m)?;
    if s.get_string(sym.name) != Some("<init>") {
        return None;
    }
    s.get_proto(sym.proto).map(|p| p.params.len())
}

/// Whether `m` is a constructor (a canonical constructor may be missing).
fn is_ctor(cx: &Cx<'_, '_>, m: Option<MethodId>) -> bool {
    m.and_then(|m| arity(cx, m)).is_some()
}

/// The constructor of the superclass a stub calls, with its parameter types and how many
/// other candidate constructors have its arity.
fn super_ctor(
    cx: &Cx<'_, '_>,
    info: &ClassInfo<'_>,
) -> Option<(Option<MethodId>, Vec<JType>, usize)> {
    let p = cx.program;
    let s = p.symbols();
    let sup = info.def.superclass?;
    let own_pkg = package_of(s.type_desc(info.def.ty));
    let mut best: Option<(u8, usize, Option<MethodId>, Vec<JType>)> = None;
    let mut arities: Vec<usize> = Vec::new();
    let mut consider = |rank: u8, id: Option<MethodId>, params: Vec<JType>| {
        arities.push(params.len());
        let key = (rank, params.len());
        if best.as_ref().is_none_or(|b| key < (b.0, b.1)) {
            best = Some((rank, params.len(), id, params));
        }
    };
    if let Some(def) = p.class(sup) {
        let same_unit = cx.plan.unit_of(def.id) == Some(cx.unit);
        let same_pkg = package_of(s.type_desc(sup)) == own_pkg;
        for m in &def.methods {
            let Some(sym) = s.get_method(m.id) else {
                continue;
            };
            if s.get_string(sym.name) != Some("<init>") {
                continue;
            }
            let a = m.access;
            let rank = if a.is_public() || a.is_protected() {
                0
            } else if a.is_private() {
                if same_unit { 1 } else { 3 }
            } else if same_pkg {
                1
            } else {
                3
            };
            let params = s
                .get_proto(sym.proto)
                .map(|pr| pr.params.iter().map(|&t| jtype_of(s, t)).collect())
                .unwrap_or_default();
            consider(rank, Some(m.id), params);
        }
    } else {
        for f in p.framework_methods(sup, "<init>") {
            let a = f.decl.access;
            if !(a.is_public() || a.is_protected()) {
                continue;
            }
            let Some(params) = descriptor_params(s, &f.descriptor) else {
                continue;
            };
            consider(0, f.id, params);
        }
    }
    best.map(|(_, n, id, params)| {
        let rivals = arities
            .iter()
            .filter(|&&a| a == n)
            .count()
            .saturating_sub(1);
        (id, params, rivals)
    })
}

/// The package part of a class descriptor.
fn package_of(desc: &str) -> &str {
    desc.rsplit_once('/').map_or("", |(p, _)| p)
}

/// The parameter types of a method descriptor, `None` when one names a class the program
/// does not intern.
fn descriptor_params(s: &dexrs_model::Symbols, desc: &str) -> Option<Vec<JType>> {
    let inner = desc.strip_prefix('(')?.split_once(')')?.0;
    let mut out = Vec::new();
    let mut rest = inner;
    while !rest.is_empty() {
        let dims = rest.len() - rest.trim_start_matches('[').len();
        let after = rest.get(dims..)?;
        let len = if after.starts_with('L') {
            after.find(';')? + 1
        } else {
            1
        };
        let one = rest.get(..dims + len)?;
        let ty: TypeId = s.lookup_type(one)?;
        out.push(jtype_of(s, ty));
        rest = rest.get(dims + len..)?;
    }
    Some(out)
}

/// The hex code units of a code item, for a bytecode-tier comment whose smali failed.
pub(crate) fn hex_units(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (i, pair) in bytes.chunks(2).enumerate() {
        if i > 0 {
            out.push(if i % 16 == 0 { '\n' } else { ' ' });
        }
        let lo = pair.first().copied().unwrap_or(0);
        let hi = pair.get(1).copied().unwrap_or(0);
        let _ = write!(out, "{:04x}", u16::from_le_bytes([lo, hi]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_units_are_little_endian_sixteen_per_line() {
        assert_eq!(hex_units(&[0x12, 0x00, 0x0e, 0x00]), "0012 000e");
        let long: Vec<u8> = (0..34).collect();
        assert_eq!(hex_units(&long).lines().count(), 2);
    }
}
