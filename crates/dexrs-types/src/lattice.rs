//! The type lattice of `docs/TYPES.md` §2: [`Type`], its generic arguments, the
//! primitive widening order and the candidate sets of unresolved values.

use core::fmt;
use core::fmt::Write as _;

use dexrs_model::{MethodId, Prim, Symbols, TypeId};

/// How deeply a type this crate builds may nest, counting each type argument, wildcard
/// bound and array component as one level ([`Type::depth`]): the deepest descriptor type
/// (255 array dimensions and the element) and 64 levels of type arguments. A signature
/// whose type would nest deeper is ignored, and a substitution whose result would is not
/// made (the member is used by its erasure), so the recursive operations on [`Type`],
/// its derived `Clone`, `Drop`, `PartialEq` and `Hash` included, stay within a small
/// stack.
pub const MAX_TYPE_DEPTH: usize = 320;

/// How many nodes (classes, arrays, type arguments, variables) a type built by
/// substitution may have. A chain of generic supertypes or calls that mentions a variable
/// twice doubles a type at every step; past this size the substitution is not made.
pub const MAX_TYPE_NODES: usize = 1024;

/// A type as inference assigns it to a value or a constant use.
///
/// Class types name their class by [`TypeId`]; arrays are structural, so `int[][]`
/// needs no interned `[[I`. A class that a signature names but the program never
/// interns has no id; where one occurs inside a type argument it becomes a hole, which
/// prints raw (`docs/TYPES.md` §3.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    /// An exact primitive: `Z B C S I J F D` (never `void`, except as a method's result).
    Prim(Prim),
    /// A class or interface type with its type arguments; no arguments for a raw or
    /// non-generic type.
    Class {
        /// The class.
        ty: TypeId,
        /// The type arguments of the class itself.
        args: Box<[TypeArg]>,
    },
    /// An array type with the given component type.
    Array(Box<Type>),
    /// The type of the `null` literal.
    Null,
    /// A type variable of a class or of a method.
    TypeVar(TypeVar),
    /// An unresolved type: the candidates that remain, printed as a marked best guess.
    Hole(Candidates),
    /// Conflicting constraints that no repair could express.
    Bottom,
}

/// A type argument (`docs/TYPES.md` §2): a type, or a wildcard with an optional bound.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TypeArg {
    /// A type.
    Type(Type),
    /// A wildcard: `?`, `? extends T` or `? super T`.
    Wildcard(Option<(Variance, Type)>),
}

/// The direction of a wildcard's bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Variance {
    /// `? extends T`.
    Extends,
    /// `? super T`.
    Super,
}

/// A type variable: the `index`-th type parameter of `owner`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeVar {
    /// The class or method that declares it.
    pub owner: TypeVarOwner,
    /// Its position in the owner's type parameter list.
    pub index: u16,
}

/// What declares a type variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TypeVarOwner {
    /// A generic class or interface.
    Class(TypeId),
    /// A generic method or constructor.
    Method(MethodId),
}

/// Whether a value may be `null`, tracked per value for Kotlin output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Nullability {
    /// The value is never `null`.
    NotNull,
    /// The value may be `null`.
    Nullable,
    /// Nothing is known.
    #[default]
    Unknown,
}

/// A small set over the primitive types and "any reference": the candidates of a value
/// whose type is not decided yet (`docs/TYPES.md` §2).
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Candidates(u16);

impl Candidates {
    /// The empty set.
    pub const EMPTY: Self = Self(0);
    /// `boolean`.
    pub const Z: Self = Self(1);
    /// `byte`.
    pub const B: Self = Self(1 << 1);
    /// `char`.
    pub const C: Self = Self(1 << 2);
    /// `short`.
    pub const S: Self = Self(1 << 3);
    /// `int`.
    pub const I: Self = Self(1 << 4);
    /// `long`.
    pub const J: Self = Self(1 << 5);
    /// `float`.
    pub const F: Self = Self(1 << 6);
    /// `double`.
    pub const D: Self = Self(1 << 7);
    /// Any reference type, `null` included.
    pub const REF: Self = Self(1 << 8);
    /// The types that widen to `int` without a conversion: `byte`, `short`, `char`,
    /// `int`.
    pub const INT_FAMILY: Self = Self(Self::B.0 | Self::C.0 | Self::S.0 | Self::I.0);
    /// What a 32-bit register can hold: `boolean`, `byte`, `char`, `short`, `int`,
    /// `float`.
    pub const NARROW: Self = Self(Self::INT_FAMILY.0 | Self::Z.0 | Self::F.0);
    /// What a register pair can hold: `long`, `double`.
    pub const WIDE: Self = Self(Self::J.0 | Self::D.0);
    /// Every primitive and any reference.
    pub const ALL: Self = Self(0x1FF);

    /// The singleton of primitive `p`; empty for `void`.
    #[must_use]
    pub const fn of(p: Prim) -> Self {
        match p {
            Prim::Boolean => Self::Z,
            Prim::Byte => Self::B,
            Prim::Char => Self::C,
            Prim::Short => Self::S,
            Prim::Int => Self::I,
            Prim::Long => Self::J,
            Prim::Float => Self::F,
            Prim::Double => Self::D,
            Prim::Void => Self::EMPTY,
        }
    }

    /// The raw bits.
    #[must_use]
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// Whether the set is empty.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The number of members.
    #[must_use]
    pub const fn len(self) -> u32 {
        self.0.count_ones()
    }

    /// The union.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The intersection.
    #[must_use]
    pub const fn meet(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// The members of `self` that are not in `other`.
    #[must_use]
    pub const fn minus(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Whether every member of `other` is in `self`.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether the sets share a member.
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// Whether primitive `p` is a member.
    #[must_use]
    pub const fn has(self, p: Prim) -> bool {
        let c = Self::of(p);
        !c.is_empty() && self.contains(c)
    }

    /// The only member, when there is exactly one: `Some(None)` for the reference
    /// member, `Some(Some(p))` for a primitive.
    #[must_use]
    pub fn single(self) -> Option<Option<Prim>> {
        if self.len() != 1 {
            return None;
        }
        if self == Self::REF {
            return Some(None);
        }
        PRIMS.iter().copied().find(|&p| self.has(p)).map(Some)
    }

    /// The primitive members, in the order `Z B C S I J F D`.
    pub fn prims(self) -> impl Iterator<Item = Prim> {
        PRIMS.iter().copied().filter(move |&p| self.has(p))
    }

    /// The types that may be used where `self`'s members are required: every type
    /// that widens to a member (`docs/TYPES.md` §2).
    #[must_use]
    pub fn down(self) -> Self {
        let mut out = self.meet(Self::REF);
        for p in self.prims() {
            out = out.union(Self::down_of(p));
        }
        out
    }

    /// The types every member of `self` widens to.
    #[must_use]
    pub fn up(self) -> Self {
        let mut out = self.meet(Self::REF);
        for p in self.prims() {
            out = out.union(Self::up_of(p));
        }
        out
    }

    /// The primitives that widen to `p` without a conversion: `p` itself, and for `int`
    /// also `byte`, `short` and `char`, for `short` also `byte`.
    #[must_use]
    pub const fn down_of(p: Prim) -> Self {
        match p {
            Prim::Int => Self::INT_FAMILY,
            Prim::Short => Self(Self::S.0 | Self::B.0),
            _ => Self::of(p),
        }
    }

    /// The primitives `p` widens to without a conversion.
    #[must_use]
    pub const fn up_of(p: Prim) -> Self {
        match p {
            Prim::Byte => Self(Self::B.0 | Self::S.0 | Self::I.0),
            Prim::Short => Self(Self::S.0 | Self::I.0),
            Prim::Char => Self(Self::C.0 | Self::I.0),
            _ => Self::of(p),
        }
    }
}

/// The primitive value types in candidate order.
const PRIMS: [Prim; 8] = [
    Prim::Boolean,
    Prim::Byte,
    Prim::Char,
    Prim::Short,
    Prim::Int,
    Prim::Long,
    Prim::Float,
    Prim::Double,
];

impl fmt::Debug for Candidates {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("{")?;
        let mut first = true;
        for p in self.prims() {
            if !first {
                f.write_str(",")?;
            }
            first = false;
            f.write_str(prim_name(p))?;
        }
        if self.contains(Self::REF) {
            if !first {
                f.write_str(",")?;
            }
            f.write_str("ref")?;
        }
        f.write_str("}")
    }
}

impl fmt::Display for Candidates {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// The Java name of primitive `p`.
#[must_use]
pub const fn prim_name(p: Prim) -> &'static str {
    match p {
        Prim::Boolean => "boolean",
        Prim::Byte => "byte",
        Prim::Short => "short",
        Prim::Char => "char",
        Prim::Int => "int",
        Prim::Long => "long",
        Prim::Float => "float",
        Prim::Double => "double",
        Prim::Void => "void",
    }
}

/// Whether a value of primitive type `x` can be used where `t` is required without a
/// conversion instruction: `byte ≤ short ≤ int`, `char ≤ int`, every type ≤ itself
/// (`docs/TYPES.md` §2).
#[must_use]
pub const fn widens(x: Prim, t: Prim) -> bool {
    Candidates::down_of(t).has(x)
}

/// The least primitive both `a` and `b` widen to, if any: `byte ⊔ short = short`,
/// `byte ⊔ char = int`, `boolean ⊔ int` has none.
#[must_use]
pub fn prim_lub(a: Prim, b: Prim) -> Option<Prim> {
    let common = Candidates::up_of(a).meet(Candidates::up_of(b));
    // The candidates of a common bound form a chain; the least one widens to the rest.
    common
        .prims()
        .find(|&p| common.prims().all(|q| widens(p, q)))
}

impl Type {
    /// A raw or non-generic class type.
    #[must_use]
    pub fn class(ty: TypeId) -> Self {
        Self::Class {
            ty,
            args: Box::default(),
        }
    }

    /// The erasure of the type descriptor text `desc` (`I`, `[J`, `Ljava/lang/String;`), as
    /// [`of_descriptor`](Self::of_descriptor) gives it for an interned type, for a descriptor
    /// the program need not intern: a primitive or an array of primitives needs no id, a
    /// class must be interned. `None` for `void`, an invalid descriptor, more than 255
    /// dimensions, or a class the program does not intern.
    #[must_use]
    pub fn of_descriptor_text(symbols: &Symbols, desc: &str) -> Option<Self> {
        let dims = desc.bytes().take_while(|&b| b == b'[').count();
        if dims > 255 {
            return None;
        }
        let elem = desc.get(dims..)?;
        let mut out = match elem.as_bytes() {
            [b'Z'] => Self::Prim(Prim::Boolean),
            [b'B'] => Self::Prim(Prim::Byte),
            [b'S'] => Self::Prim(Prim::Short),
            [b'C'] => Self::Prim(Prim::Char),
            [b'I'] => Self::Prim(Prim::Int),
            [b'J'] => Self::Prim(Prim::Long),
            [b'F'] => Self::Prim(Prim::Float),
            [b'D'] => Self::Prim(Prim::Double),
            [b'L', .., b';'] => Self::class(symbols.lookup_type(elem)?),
            _ => return None,
        };
        for _ in 0..dims {
            out = Self::Array(Box::new(out));
        }
        Some(out)
    }

    /// The erasure of the descriptor type `ty`: a primitive, a raw class or an array of
    /// them. An array's primitive element needs no id; a class element must be interned.
    /// `None` for `void`, an invalid descriptor, or an array whose element class the
    /// program does not intern.
    #[must_use]
    pub fn of_descriptor(symbols: &Symbols, ty: TypeId) -> Option<Self> {
        if let Some(p) = symbols.prim(ty) {
            return (p != Prim::Void).then_some(Self::Prim(p));
        }
        if symbols.is_class(ty) {
            return Some(Self::class(ty));
        }
        let dims = usize::from(symbols.array_dims(ty));
        if dims == 0 {
            return None;
        }
        symbols.get_type_string(ty)?;
        let elem_desc = symbols.type_desc(ty).get(dims..)?;
        let mut out = match elem_desc.as_bytes() {
            [b'Z'] => Self::Prim(Prim::Boolean),
            [b'B'] => Self::Prim(Prim::Byte),
            [b'S'] => Self::Prim(Prim::Short),
            [b'C'] => Self::Prim(Prim::Char),
            [b'I'] => Self::Prim(Prim::Int),
            [b'J'] => Self::Prim(Prim::Long),
            [b'F'] => Self::Prim(Prim::Float),
            [b'D'] => Self::Prim(Prim::Double),
            [b'L', ..] => Self::class(symbols.lookup_type(elem_desc)?),
            _ => return None,
        };
        for _ in 0..dims {
            out = Self::Array(Box::new(out));
        }
        Some(out)
    }

    /// The primitive of a primitive type.
    #[must_use]
    pub const fn prim(&self) -> Option<Prim> {
        match self {
            Self::Prim(p) => Some(*p),
            _ => None,
        }
    }

    /// Whether this is a reference type: a class, an array, `null` or a type variable.
    #[must_use]
    pub const fn is_reference(&self) -> bool {
        matches!(
            self,
            Self::Class { .. } | Self::Array(_) | Self::Null | Self::TypeVar(_)
        )
    }

    /// Whether this is a hole.
    #[must_use]
    pub const fn is_hole(&self) -> bool {
        matches!(self, Self::Hole(_))
    }

    /// The class of a class type.
    #[must_use]
    pub const fn class_id(&self) -> Option<TypeId> {
        match self {
            Self::Class { ty, .. } => Some(*ty),
            _ => None,
        }
    }

    /// The type arguments of a class type; empty for every other type.
    #[must_use]
    pub fn args(&self) -> &[TypeArg] {
        match self {
            Self::Class { args, .. } => args,
            _ => &[],
        }
    }

    /// The component type of an array type.
    #[must_use]
    pub fn component(&self) -> Option<&Self> {
        match self {
            Self::Array(c) => Some(c),
            _ => None,
        }
    }

    /// The candidate set this type belongs to: its primitive, the reference member for
    /// references, the candidates of a hole, nothing for `Bottom`.
    #[must_use]
    pub const fn candidates(&self) -> Candidates {
        match self {
            Self::Prim(p) => Candidates::of(*p),
            Self::Class { .. } | Self::Array(_) | Self::Null | Self::TypeVar(_) => Candidates::REF,
            Self::Hole(c) => *c,
            Self::Bottom => Candidates::EMPTY,
        }
    }

    /// The same type without generic arguments at the top level and in array
    /// components; type variables are kept (their erasure needs their bounds, see
    /// [`UnitSignatures::erasure`](crate::UnitSignatures::erasure)).
    #[must_use]
    pub fn raw(&self) -> Self {
        match self {
            Self::Class { ty, .. } => Self::class(*ty),
            Self::Array(c) => Self::Array(Box::new(c.raw())),
            other => other.clone(),
        }
    }

    /// Whether the type is generic anywhere: it has type arguments or is or contains a
    /// type variable.
    #[must_use]
    pub fn is_generic(&self) -> bool {
        match self {
            Self::Class { args, .. } => !args.is_empty(),
            Self::Array(c) => c.is_generic(),
            Self::TypeVar(_) => true,
            _ => false,
        }
    }

    /// The nesting depth of the type, counting each type argument, wildcard bound and
    /// array component as one level.
    #[must_use]
    pub fn depth(&self) -> usize {
        match self {
            Self::Class { args, .. } => {
                1 + args
                    .iter()
                    .map(|a| match a {
                        TypeArg::Type(t) | TypeArg::Wildcard(Some((_, t))) => t.depth(),
                        TypeArg::Wildcard(None) => 0,
                    })
                    .max()
                    .unwrap_or(0)
            }
            Self::Array(c) => 1 + c.depth(),
            _ => 1,
        }
    }

    /// Whether the type nests deeper than `max` levels (as [`depth`](Self::depth) counts
    /// them). The walk stops at `max` levels, so it is safe on a type of any depth.
    #[must_use]
    pub fn deeper_than(&self, max: usize) -> bool {
        let Some(below) = max.checked_sub(1) else {
            return true;
        };
        match self {
            Self::Class { args, .. } => args.iter().any(|a| match a {
                TypeArg::Type(t) | TypeArg::Wildcard(Some((_, t))) => t.deeper_than(below),
                TypeArg::Wildcard(None) => false,
            }),
            Self::Array(c) => c.deeper_than(below),
            _ => false,
        }
    }

    /// Writes the type as Java source would spell it, with class names from `symbols`
    /// (`java.util.List<java.lang.String>`, `int[]`, `T0@m12` for a method's type
    /// variable). For diagnostics and test output.
    pub fn write_java(&self, symbols: &Symbols, out: &mut String) {
        match self {
            Self::Prim(p) => out.push_str(prim_name(*p)),
            Self::Class { ty, args } => {
                out.push_str(
                    &symbols
                        .get_type_string(*ty)
                        .map_or_else(|| format!("<type {}>", ty.0), |_| symbols.java_name(*ty)),
                );
                if !args.is_empty() {
                    out.push('<');
                    for (i, a) in args.iter().enumerate() {
                        if i > 0 {
                            out.push_str(", ");
                        }
                        match a {
                            TypeArg::Type(t) => t.write_java(symbols, out),
                            TypeArg::Wildcard(None) => out.push('?'),
                            TypeArg::Wildcard(Some((v, t))) => {
                                out.push_str(match v {
                                    Variance::Extends => "? extends ",
                                    Variance::Super => "? super ",
                                });
                                t.write_java(symbols, out);
                            }
                        }
                    }
                    out.push('>');
                }
            }
            Self::Array(c) => {
                c.write_java(symbols, out);
                out.push_str("[]");
            }
            Self::Null => out.push_str("null"),
            Self::TypeVar(v) => match v.owner {
                TypeVarOwner::Class(c) => {
                    let _ = write!(out, "T{}@", v.index);
                    out.push_str(
                        &symbols
                            .get_type_string(c)
                            .map_or_else(|| format!("<type {}>", c.0), |_| symbols.java_name(c)),
                    );
                }
                TypeVarOwner::Method(m) => {
                    let _ = write!(out, "T{}@m{}", v.index, m.0);
                }
            },
            Self::Hole(c) => {
                let _ = write!(out, "hole{c}");
            }
            Self::Bottom => out.push_str("bottom"),
        }
    }

    /// [`write_java`](Self::write_java) into a new string.
    #[must_use]
    pub fn java(&self, symbols: &Symbols) -> String {
        let mut out = String::new();
        self.write_java(symbols, &mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widening_follows_the_dalvik_order() {
        assert!(widens(Prim::Byte, Prim::Short));
        assert!(widens(Prim::Byte, Prim::Int));
        assert!(widens(Prim::Short, Prim::Int));
        assert!(widens(Prim::Char, Prim::Int));
        assert!(!widens(Prim::Char, Prim::Short));
        assert!(!widens(Prim::Short, Prim::Char));
        assert!(!widens(Prim::Boolean, Prim::Int));
        assert!(!widens(Prim::Int, Prim::Long), "a conversion instruction");
        assert!(!widens(Prim::Int, Prim::Float));
        assert!(!widens(Prim::Float, Prim::Double));
        for p in PRIMS {
            assert!(widens(p, p));
        }
    }

    #[test]
    fn primitive_lubs_are_least() {
        assert_eq!(prim_lub(Prim::Byte, Prim::Byte), Some(Prim::Byte));
        assert_eq!(prim_lub(Prim::Byte, Prim::Short), Some(Prim::Short));
        assert_eq!(prim_lub(Prim::Short, Prim::Byte), Some(Prim::Short));
        assert_eq!(prim_lub(Prim::Byte, Prim::Char), Some(Prim::Int));
        assert_eq!(prim_lub(Prim::Char, Prim::Short), Some(Prim::Int));
        assert_eq!(prim_lub(Prim::Char, Prim::Int), Some(Prim::Int));
        assert_eq!(prim_lub(Prim::Boolean, Prim::Int), None);
        assert_eq!(prim_lub(Prim::Long, Prim::Double), None);
        assert_eq!(prim_lub(Prim::Float, Prim::Int), None);
        assert_eq!(prim_lub(Prim::Double, Prim::Double), Some(Prim::Double));
    }

    #[test]
    fn candidate_sets_meet_and_widen() {
        let c = Candidates::NARROW;
        assert_eq!(c.len(), 6);
        assert!(c.has(Prim::Float) && !c.has(Prim::Long));
        assert_eq!(
            Candidates::of(Prim::Short).down(),
            Candidates::B.union(Candidates::S)
        );
        assert_eq!(
            Candidates::of(Prim::Byte).up(),
            Candidates::B.union(Candidates::S).union(Candidates::I)
        );
        assert_eq!(Candidates::I.down(), Candidates::INT_FAMILY);
        assert_eq!(Candidates::REF.down(), Candidates::REF);
        assert_eq!(Candidates::Z.single(), Some(Some(Prim::Boolean)));
        assert_eq!(Candidates::REF.single(), Some(None));
        assert_eq!(Candidates::WIDE.single(), None);
        assert_eq!(
            format!("{:?}", Candidates::NARROW.union(Candidates::REF)),
            "{boolean,byte,char,short,int,float,ref}"
        );
        assert!(Candidates::ALL.contains(Candidates::REF));
        assert!(Candidates::of(Prim::Void).is_empty());
        assert_eq!(Candidates::ALL.minus(Candidates::REF).len(), 8);
        assert!(!Candidates::Z.intersects(Candidates::INT_FAMILY));
    }

    #[test]
    fn types_classify_themselves() {
        assert!(Type::Null.is_reference());
        assert!(
            Type::TypeVar(TypeVar {
                owner: TypeVarOwner::Method(MethodId(1)),
                index: 0
            })
            .is_generic()
        );
        assert!(!Type::Prim(Prim::Int).is_reference());
        assert_eq!(Type::Prim(Prim::Int).candidates(), Candidates::I);
        assert_eq!(Type::Bottom.candidates(), Candidates::EMPTY);
        let arr = Type::Array(Box::new(Type::Class {
            ty: TypeId(3),
            args: vec![TypeArg::Wildcard(None)].into(),
        }));
        assert!(arr.is_generic());
        assert_eq!(arr.raw(), Type::Array(Box::new(Type::class(TypeId(3)))));
        assert_eq!(arr.depth(), 2);
        assert_eq!(arr.component().and_then(Type::class_id), Some(TypeId(3)));
    }
}
