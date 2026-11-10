//! Conversion of `dexrs-types` results into source types (`JType`).

use std::cell::Cell;

use dexrs_ast::{JType, JTypeArg, JTypeVarOwner};
use dexrs_model::{Prim, Symbols, TypeId};
use dexrs_types::{Candidates, Type, TypeArg, TypeVar, TypeVarOwner, UnitSignatures, Variance};

/// The most nodes a converted type has: a larger one (a generic type nested past what
/// source code writes) prints raw at its outermost class, as a type holding a hole does
/// (`docs/TYPES.md` §3.2). Every expression node carries its own type, so this bounds
/// the cost of each one.
pub(crate) const MAX_TYPE_NODES: usize = 64;

/// Converts inference types into `JType`s, naming type variables through the unit's
/// signatures.
pub(crate) struct Conv<'a> {
    pub sigs: &'a UnitSignatures,
    pub symbols: &'a Symbols,
    pub object: Option<TypeId>,
    /// The type nodes visited since the budget was last charged for them.
    pub work: Cell<u64>,
}

impl Conv<'_> {
    /// The source type of `t`. A hole prints as its best guess (`int` for an int-family
    /// hole, `java.lang.Object` for a reference one); a class type that holds a hole
    /// anywhere in its arguments is raw at that class (`docs/TYPES.md` §3.2), and so is
    /// one whose source type would have more than [`MAX_TYPE_NODES`] nodes.
    pub fn jtype(&self, t: &Type) -> JType {
        let mut budget = MAX_TYPE_NODES;
        let out = self.conv(t, 0, &mut budget);
        self.work
            .set(self.work.get() + (MAX_TYPE_NODES - budget) as u64 + 1);
        out.unwrap_or_else(|| self.raw(t, 0))
    }

    /// `t` converted, `None` once it takes more than `budget` nodes.
    fn conv(&self, t: &Type, depth: usize, budget: &mut usize) -> Option<JType> {
        *budget = budget.checked_sub(1)?;
        if depth > dexrs_ast::MAX_TYPE_DEPTH {
            return Some(self.object_type());
        }
        Some(match t {
            Type::Prim(p) => JType::Prim(*p),
            Type::Class { ty, args } => {
                if args.is_empty() || args.iter().any(arg_has_hole) {
                    JType::class(*ty)
                } else {
                    let mut out = Vec::with_capacity(args.len());
                    for a in args {
                        out.push(self.arg(a, depth + 1, budget)?);
                    }
                    JType::generic(*ty, out)
                }
            }
            Type::Array(c) => self.conv(c, depth + 1, budget)?.array_of(),
            Type::Null => JType::Null,
            Type::TypeVar(v) => self.type_var(*v),
            Type::Hole(c) => self.hole(*c),
            Type::Bottom => self.object_type(),
        })
    }

    /// The erasure of `t` as a source type: classes without their arguments.
    fn raw(&self, t: &Type, depth: usize) -> JType {
        self.work.set(self.work.get() + 1);
        if depth > dexrs_ast::MAX_TYPE_DEPTH {
            return self.object_type();
        }
        match t {
            Type::Class { ty, .. } => JType::class(*ty),
            Type::Array(c) => self.raw(c, depth + 1).array_of(),
            other => {
                let mut budget = 1;
                self.conv(other, depth, &mut budget)
                    .unwrap_or_else(|| self.object_type())
            }
        }
    }

    /// Takes the count of type nodes visited since the last call.
    pub fn take_work(&self) -> u64 {
        self.work.replace(0)
    }

    fn arg(&self, a: &TypeArg, depth: usize, budget: &mut usize) -> Option<JTypeArg> {
        Some(match a {
            TypeArg::Type(t) => JTypeArg::Type(self.conv(t, depth, budget)?),
            TypeArg::Wildcard(None) => JTypeArg::Any,
            TypeArg::Wildcard(Some((Variance::Extends, t))) => {
                JTypeArg::Extends(self.conv(t, depth, budget)?)
            }
            TypeArg::Wildcard(Some((Variance::Super, t))) => {
                JTypeArg::Super(self.conv(t, depth, budget)?)
            }
        })
    }

    /// A type variable, named by the signature that declares it (`T<n>` when the unit's
    /// signatures do not know it).
    pub fn type_var(&self, v: TypeVar) -> JType {
        let owner = match v.owner {
            TypeVarOwner::Class(c) => JTypeVarOwner::Class(c),
            TypeVarOwner::Method(m) => JTypeVarOwner::Method(m),
        };
        let name: Box<str> = self
            .sigs
            .type_param(v)
            .map_or_else(|| format!("T{}", v.index).into(), |p| p.name.clone());
        JType::TypeVar {
            owner,
            index: v.index,
            name,
        }
    }

    fn hole(&self, c: Candidates) -> JType {
        if c.has(Prim::Int) || c.intersects(Candidates::INT_FAMILY) {
            JType::INT
        } else if c.has(Prim::Boolean) {
            JType::BOOLEAN
        } else if c.has(Prim::Long) {
            JType::LONG
        } else if c.has(Prim::Float) {
            JType::FLOAT
        } else if c.has(Prim::Double) {
            JType::DOUBLE
        } else {
            self.object_type()
        }
    }

    /// `java.lang.Object`, or the null type when the program does not intern it.
    pub fn object_type(&self) -> JType {
        self.object.map_or(JType::Null, JType::class)
    }

    /// The source type of a descriptor type id: primitives, classes and arrays. An
    /// array's element is read from the descriptor, so a primitive element needs no id;
    /// `None` for an array whose element class the program does not intern, which no
    /// `JType` can name.
    pub fn named_type_id(&self, ty: TypeId) -> Option<JType> {
        if let Some(p) = self.symbols.prim(ty) {
            return Some(JType::Prim(p));
        }
        let desc = self.symbols.type_desc(ty);
        let elem_desc = desc.trim_start_matches('[');
        let dims = desc.len() - elem_desc.len();
        if dims == 0 {
            return Some(JType::class(ty));
        }
        let mut t = match prim_of(elem_desc) {
            Some(p) => JType::Prim(p),
            None => JType::class(self.symbols.lookup_type(elem_desc)?),
        };
        for _ in 0..dims {
            t = t.array_of();
        }
        Some(t)
    }

    /// [`Self::named_type_id`] where only the expression's static type needs it (a field's
    /// or a return type): an array of a class the program does not intern is typed as an
    /// array of `java.lang.Object` of the same dimensions. Never for a type the code
    /// tests, casts to or allocates.
    pub fn of_type_id(&self, ty: TypeId) -> JType {
        if let Some(t) = self.named_type_id(ty) {
            return t;
        }
        let desc = self.symbols.type_desc(ty);
        let dims = desc.len() - desc.trim_start_matches('[').len();
        let mut t = self.object_type();
        for _ in 0..dims {
            t = t.array_of();
        }
        t
    }

    /// [`Self::of_type_id`] for descriptor text the program need not intern (an `Extern`
    /// call's result, `docs/DEOBF.md` §2.2): a primitive or an array of primitives needs no
    /// id; an array of a class the program does not intern is an array of
    /// `java.lang.Object` of the same dimensions, and so is the class itself. `void` for
    /// `V`; `java.lang.Object` for text that is no field descriptor (more than 255
    /// dimensions included).
    pub fn of_descriptor_text(&self, desc: &str) -> JType {
        if let Some(t) = self.symbols.lookup_type(desc) {
            return self.of_type_id(t);
        }
        let elem = desc.trim_start_matches('[');
        let dims = desc.len() - elem.len();
        if dims > 255 {
            return self.object_type();
        }
        let mut t = match prim_of(elem) {
            Some(Prim::Void) if dims == 0 => return JType::VOID,
            Some(Prim::Void) => return self.object_type(),
            Some(p) => JType::Prim(p),
            None if elem.len() > 2 && elem.starts_with('L') && elem.ends_with(';') => self
                .symbols
                .lookup_type(elem)
                .map_or_else(|| self.object_type(), JType::class),
            None => return self.object_type(),
        };
        for _ in 0..dims {
            t = t.array_of();
        }
        t
    }
}

/// The number of nodes of a source type (what cloning it copies).
pub(crate) fn nodes(t: &JType) -> u64 {
    let arg = |a: &JTypeArg| match a {
        JTypeArg::Type(t) | JTypeArg::Extends(t) | JTypeArg::Super(t) => nodes(t),
        JTypeArg::Any => 1,
    };
    1 + match t {
        JType::Class { args, outer, .. } => {
            args.iter().map(arg).sum::<u64>() + outer.as_deref().map_or(0, nodes)
        }
        JType::Array(c) => nodes(c),
        JType::Wildcard(a) => arg(a),
        JType::Intersection(ts) => ts.iter().map(nodes).sum(),
        JType::Prim(_) | JType::TypeVar { .. } | JType::Null => 0,
    }
}

fn prim_of(desc: &str) -> Option<Prim> {
    Some(match desc {
        "Z" => Prim::Boolean,
        "B" => Prim::Byte,
        "S" => Prim::Short,
        "C" => Prim::Char,
        "I" => Prim::Int,
        "J" => Prim::Long,
        "F" => Prim::Float,
        "D" => Prim::Double,
        "V" => Prim::Void,
        _ => return None,
    })
}

fn arg_has_hole(a: &TypeArg) -> bool {
    match a {
        TypeArg::Type(t) | TypeArg::Wildcard(Some((_, t))) => type_has_hole(t),
        TypeArg::Wildcard(None) => false,
    }
}

fn type_has_hole(t: &Type) -> bool {
    match t {
        Type::Hole(_) | Type::Bottom => true,
        Type::Class { args, .. } => args.iter().any(arg_has_hole),
        Type::Array(c) => type_has_hole(c),
        Type::Prim(_) | Type::Null | Type::TypeVar(_) => false,
    }
}
