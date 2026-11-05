//! Conversions between the types of `dexrs-types` ([`Type`]) and the source types of
//! `dexrs-ast` ([`JType`]).

use dexrs_ast::{JType, JTypeArg, JTypeVarOwner};
use dexrs_types::{Type, TypeArg, TypeVar, TypeVarOwner, UnitSignatures, Variance};

/// How deep the conversions follow a type; [`dexrs_types::MAX_TYPE_DEPTH`] bounds what
/// inference builds and [`dexrs_ast::MAX_TYPE_DEPTH`] what the printer prints, so a type
/// past this is not one the pipeline made.
const DEPTH: usize = dexrs_types::MAX_TYPE_DEPTH + 8;

/// The source type of an inferred type, naming type variables as `sigs` declares them
/// (`T<index>` when it does not describe the owner). A class type whose arguments hold a
/// hole or `Bottom` becomes raw (`docs/TYPES.md` §3.2); `None` for a hole or `Bottom`
/// itself, or a type nested past the conversion's depth.
#[must_use]
pub fn type_to_jtype(t: &Type, sigs: &UnitSignatures) -> Option<JType> {
    to_j(t, &|v| default_name(sigs, v), DEPTH)
}

/// [`type_to_jtype`] with the type variables named by `name`.
pub(crate) fn to_j(t: &Type, name: &dyn Fn(TypeVar) -> Box<str>, depth: usize) -> Option<JType> {
    let depth = depth.checked_sub(1)?;
    Some(match t {
        Type::Prim(p) => JType::Prim(*p),
        Type::Class { ty, args } => {
            let mut out = Vec::with_capacity(args.len());
            let mut raw = false;
            for a in args {
                if let Some(x) = arg_to_j(a, name, depth) {
                    out.push(x);
                } else {
                    raw = true;
                    break;
                }
            }
            if raw {
                out.clear();
            }
            JType::generic(*ty, out)
        }
        Type::Array(c) => to_j(c, name, depth)?.array_of(),
        Type::Null => JType::Null,
        Type::TypeVar(v) => JType::TypeVar {
            owner: owner_to_j(v.owner),
            index: v.index,
            name: name(*v),
        },
        Type::Hole(_) | Type::Bottom => return None,
    })
}

pub(crate) fn arg_to_j(
    a: &TypeArg,
    name: &dyn Fn(TypeVar) -> Box<str>,
    depth: usize,
) -> Option<JTypeArg> {
    Some(match a {
        TypeArg::Type(t) => JTypeArg::Type(to_j(t, name, depth)?),
        TypeArg::Wildcard(None) => JTypeArg::Any,
        TypeArg::Wildcard(Some((Variance::Extends, t))) => JTypeArg::Extends(to_j(t, name, depth)?),
        TypeArg::Wildcard(Some((Variance::Super, t))) => JTypeArg::Super(to_j(t, name, depth)?),
    })
}

/// The name `sigs` gives type variable `v`, `T<index>` when it does not describe it.
pub(crate) fn default_name(sigs: &UnitSignatures, v: TypeVar) -> Box<str> {
    sigs.type_param(v)
        .map_or_else(|| format!("T{}", v.index).into(), |p| p.name.clone())
}

/// The owner of a source type variable as `dexrs-types` names it; `None` for a
/// synthesised method's, which `dexrs-types` has no name for.
#[must_use]
pub const fn owner_from_j(o: JTypeVarOwner) -> Option<TypeVarOwner> {
    match o {
        JTypeVarOwner::Class(c) => Some(TypeVarOwner::Class(c)),
        JTypeVarOwner::Method(m) => Some(TypeVarOwner::Method(m)),
        JTypeVarOwner::Synth => None,
    }
}

/// The owner of an inferred type variable as `dexrs-ast` names it.
#[must_use]
pub const fn owner_to_j(o: TypeVarOwner) -> JTypeVarOwner {
    match o {
        TypeVarOwner::Class(c) => JTypeVarOwner::Class(c),
        TypeVarOwner::Method(m) => JTypeVarOwner::Method(m),
    }
}

/// The inferred-type form of a source type, for the queries of `dexrs-types`
/// ([`UnitSignatures::as_super`], substitution, erasure). A wildcard used as a type becomes
/// its upper bound (`None` for `?` and `? super T`, whose bound is the variable's); an
/// intersection its first component; `void` stays `Prim(Void)`. `None` for a type naming a
/// synthesised method's type variable, and past the conversion's depth.
#[must_use]
pub fn jtype_to_type(t: &JType) -> Option<Type> {
    from_j(t, DEPTH)
}

fn from_j(t: &JType, depth: usize) -> Option<Type> {
    let depth = depth.checked_sub(1)?;
    Some(match t {
        JType::Prim(p) => Type::Prim(*p),
        JType::Class { ty, args, .. } => Type::Class {
            ty: *ty,
            args: args
                .iter()
                .map(|a| arg_from_j(a, depth))
                .collect::<Option<Vec<_>>>()?
                .into_boxed_slice(),
        },
        JType::Array(c) => Type::Array(Box::new(from_j(c, depth)?)),
        JType::TypeVar { owner, index, .. } => Type::TypeVar(TypeVar {
            owner: owner_from_j(*owner)?,
            index: *index,
        }),
        JType::Wildcard(a) => match &**a {
            JTypeArg::Type(x) | JTypeArg::Extends(x) => from_j(x, depth)?,
            JTypeArg::Any | JTypeArg::Super(_) => return None,
        },
        JType::Null => Type::Null,
        JType::Intersection(parts) => from_j(parts.first()?, depth)?,
    })
}

fn arg_from_j(a: &JTypeArg, depth: usize) -> Option<TypeArg> {
    Some(match a {
        JTypeArg::Type(t) => TypeArg::Type(from_j(t, depth)?),
        JTypeArg::Any => TypeArg::Wildcard(None),
        JTypeArg::Extends(t) => TypeArg::Wildcard(Some((Variance::Extends, from_j(t, depth)?))),
        JTypeArg::Super(t) => TypeArg::Wildcard(Some((Variance::Super, from_j(t, depth)?))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_model::{MethodId, Prim, TypeId};
    use dexrs_types::Candidates;

    #[test]
    fn round_trips_and_raw_on_holes() {
        let sigs = UnitSignatures::new();
        let v = TypeVar {
            owner: TypeVarOwner::Method(MethodId(3)),
            index: 1,
        };
        let t = Type::Class {
            ty: TypeId(5),
            args: vec![
                TypeArg::Type(Type::TypeVar(v)),
                TypeArg::Wildcard(Some((Variance::Extends, Type::class(TypeId(6))))),
                TypeArg::Wildcard(None),
            ]
            .into_boxed_slice(),
        };
        let j = type_to_jtype(&t, &sigs).unwrap();
        let JType::Class { args, .. } = &j else {
            panic!("class");
        };
        assert_eq!(args.len(), 3);
        assert!(
            matches!(&args[0], JTypeArg::Type(JType::TypeVar { name, index: 1, .. }) if &**name == "T1")
        );
        assert_eq!(jtype_to_type(&j).unwrap(), t);
        let holed = Type::Class {
            ty: TypeId(5),
            args: vec![TypeArg::Type(Type::Hole(Candidates::REF))].into_boxed_slice(),
        };
        assert_eq!(type_to_jtype(&holed, &sigs), Some(JType::class(TypeId(5))));
        assert_eq!(type_to_jtype(&Type::Bottom, &sigs), None);
        let arr = Type::Array(Box::new(Type::Prim(Prim::Int)));
        assert_eq!(type_to_jtype(&arr, &sigs), Some(JType::INT.array_of()));
        let w = JType::Wildcard(Box::new(JTypeArg::Extends(JType::class(TypeId(9)))));
        assert_eq!(jtype_to_type(&w), Some(Type::class(TypeId(9))));
        assert_eq!(
            jtype_to_type(&JType::Wildcard(Box::new(JTypeArg::Any))),
            None
        );
    }
}
