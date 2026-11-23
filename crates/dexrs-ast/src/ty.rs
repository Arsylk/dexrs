//! Source types: [`JType`] and the type arguments of a parameterized type.
//!
//! A `JType` is a Java source type, not a type-inference type: `dexrs-structure` converts
//! the results of `dexrs-types` into it, and the printers print it. Class types name their
//! class by [`TypeId`]; the printed name comes from the alias table at print time.

use dexrs_model::{MethodId, Prim, TypeId};

/// A Java source type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum JType {
    /// A primitive type, or `void` ([`Prim::Void`]) as a method's return type.
    Prim(Prim),
    /// A class or interface type, possibly parameterized.
    Class {
        /// The class, by its descriptor's id (`Ljava/util/List;`).
        ty: TypeId,
        /// The type arguments; empty for a raw or non-generic type.
        args: Vec<JTypeArg>,
        /// The parameterized enclosing type of an inner class (`Outer<String>.Inner`), when
        /// the enclosing type carries type arguments; `None` prints the class through its
        /// nesting chain (`Outer.Inner`).
        outer: Option<Box<JType>>,
    },
    /// An array type with the given component type.
    Array(Box<JType>),
    /// A type variable of a class or of a method.
    TypeVar {
        /// The class or method that declares it.
        owner: JTypeVarOwner,
        /// Its position in the owner's type parameter list.
        index: u16,
        /// Its name, as the signature spells it.
        name: Box<str>,
    },
    /// A wildcard used as a type (a captured type argument), printed as `?`, `? extends T`
    /// or `? super T`. A wildcard is never [`JTypeArg::Type`] of this variant: type
    /// argument lists use the other [`JTypeArg`] variants for wildcards.
    Wildcard(Box<JTypeArg>),
    /// The type of `null`. It cannot be written in Java; a declaration of this type prints
    /// `Object`.
    Null,
    /// An intersection type `A & B`, written in casts (`(Comparator<T> & Serializable)`)
    /// and type-parameter bounds. Elsewhere only its first component prints.
    Intersection(Vec<JType>),
}

/// One type argument of a parameterized type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum JTypeArg {
    /// A type (`List<String>`).
    Type(JType),
    /// The unbounded wildcard `?`.
    Any,
    /// `? extends T`.
    Extends(JType),
    /// `? super T`.
    Super(JType),
}

/// What declares a type variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum JTypeVarOwner {
    /// A generic class or interface.
    Class(TypeId),
    /// A generic method or constructor.
    Method(MethodId),
    /// The synthesised method ([`SynthMethodAst`](crate::SynthMethodAst)) whose
    /// declaration or body holds the type: it has no id, and only its own code names its
    /// type parameters.
    Synth,
}

impl JType {
    /// `void`, the return type of a method that returns nothing.
    pub const VOID: Self = Self::Prim(Prim::Void);
    /// `boolean`.
    pub const BOOLEAN: Self = Self::Prim(Prim::Boolean);
    /// `byte`.
    pub const BYTE: Self = Self::Prim(Prim::Byte);
    /// `short`.
    pub const SHORT: Self = Self::Prim(Prim::Short);
    /// `char`.
    pub const CHAR: Self = Self::Prim(Prim::Char);
    /// `int`.
    pub const INT: Self = Self::Prim(Prim::Int);
    /// `long`.
    pub const LONG: Self = Self::Prim(Prim::Long);
    /// `float`.
    pub const FLOAT: Self = Self::Prim(Prim::Float);
    /// `double`.
    pub const DOUBLE: Self = Self::Prim(Prim::Double);

    /// A raw or non-generic class type.
    #[must_use]
    pub const fn class(ty: TypeId) -> Self {
        Self::Class {
            ty,
            args: Vec::new(),
            outer: None,
        }
    }

    /// A class type with type arguments.
    #[must_use]
    pub fn generic(ty: TypeId, args: Vec<JTypeArg>) -> Self {
        Self::Class {
            ty,
            args,
            outer: None,
        }
    }

    /// The array type whose component type is `self`.
    #[must_use]
    pub fn array_of(self) -> Self {
        Self::Array(Box::new(self))
    }

    /// The primitive, `void` included, when this is a primitive type.
    #[must_use]
    pub const fn prim(&self) -> Option<Prim> {
        match self {
            Self::Prim(p) => Some(*p),
            _ => None,
        }
    }

    /// Whether this is a primitive type other than `void`.
    #[must_use]
    pub const fn is_primitive(&self) -> bool {
        matches!(self, Self::Prim(p) if !matches!(p, Prim::Void))
    }

    /// Whether this is `void`.
    #[must_use]
    pub const fn is_void(&self) -> bool {
        matches!(self, Self::Prim(Prim::Void))
    }

    /// Whether this is a reference type (class, array, type variable, wildcard, null or
    /// intersection).
    #[must_use]
    pub const fn is_reference(&self) -> bool {
        !matches!(self, Self::Prim(_))
    }

    /// The class of a class type, also through an intersection's first component.
    #[must_use]
    pub fn class_id(&self) -> Option<TypeId> {
        match self {
            Self::Class { ty, .. } => Some(*ty),
            Self::Intersection(parts) => parts.first().and_then(Self::class_id),
            _ => None,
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

    /// The number of array dimensions (`0` for a non-array type).
    #[must_use]
    pub fn array_dims(&self) -> usize {
        let mut n = 0;
        let mut t = self;
        while let Self::Array(c) = t {
            n += 1;
            t = c;
        }
        n
    }

    /// The innermost component type of an array type, or `self` for a non-array type.
    #[must_use]
    pub fn element(&self) -> &Self {
        let mut t = self;
        while let Self::Array(c) = t {
            t = c;
        }
        t
    }

    /// Whether the type nests at most `limit` levels as the printer counts them: one level
    /// for the type, one more for each type argument, wildcard bound, enclosing type or
    /// intersection component inside it, and an array with all its dimensions one level
    /// above its element type. The walk stops at `limit`, so a hostile type cannot exhaust
    /// the stack here.
    #[must_use]
    pub fn fits_depth(&self, limit: usize) -> bool {
        let Some(rest) = limit.checked_sub(1) else {
            return false;
        };
        match self {
            Self::Prim(_) | Self::TypeVar { .. } | Self::Null => true,
            Self::Class { args, outer, .. } => {
                outer.as_deref().is_none_or(|o| o.fits_depth(rest))
                    && args
                        .iter()
                        .all(|a| a.ty().is_none_or(|t| t.fits_depth(rest)))
            }
            Self::Array(_) => self.element().fits_depth(rest),
            Self::Wildcard(a) => a.ty().is_none_or(|t| t.fits_depth(rest)),
            Self::Intersection(parts) => parts.iter().all(|p| p.fits_depth(rest)),
        }
    }

    /// Whether the type nests at most `limit` levels as the Kotlin printer counts them:
    /// unlike Java's flat `T[][]`, Kotlin writes each non-primitive array dimension as a
    /// nested `Array<...>`, so each non-primitive array layer consumes one level.
    #[must_use]
    pub(crate) fn fits_kotlin_depth(&self, limit: usize) -> bool {
        let Some(rest) = limit.checked_sub(1) else {
            return false;
        };
        match self {
            Self::Prim(_) | Self::TypeVar { .. } | Self::Null => true,
            Self::Class { args, outer, .. } => {
                outer.as_deref().is_none_or(|o| o.fits_kotlin_depth(rest))
                    && args
                        .iter()
                        .all(|a| a.ty().is_none_or(|t| t.fits_kotlin_depth(rest)))
            }
            Self::Array(elem) => match &**elem {
                Self::Prim(_) => true,
                e => e.fits_kotlin_depth(rest),
            },
            Self::Wildcard(a) => a.ty().is_none_or(|t| t.fits_kotlin_depth(rest)),
            Self::Intersection(parts) => parts.iter().all(|p| p.fits_kotlin_depth(rest)),
        }
    }

    /// The same type without type arguments: classes raw, arrays of raw components, and
    /// an intersection reduced to its first component. Type variables and the other
    /// non-class types are kept, since erasing them needs their bounds.
    #[must_use]
    pub fn raw(&self) -> Self {
        match self {
            Self::Class { ty, .. } => Self::class(*ty),
            Self::Array(c) => c.raw().array_of(),
            Self::Intersection(parts) => parts.first().map_or(Self::Null, Self::raw),
            other => other.clone(),
        }
    }
}

impl From<Prim> for JType {
    fn from(p: Prim) -> Self {
        Self::Prim(p)
    }
}

impl JTypeArg {
    /// The bound or the type of this argument, `None` for `?`.
    #[must_use]
    pub const fn ty(&self) -> Option<&JType> {
        match self {
            Self::Type(t) | Self::Extends(t) | Self::Super(t) => Some(t),
            Self::Any => None,
        }
    }

    /// Whether this argument is a wildcard.
    #[must_use]
    pub const fn is_wildcard(&self) -> bool {
        !matches!(self, Self::Type(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dims_and_element_of_nested_arrays() {
        let t = JType::INT.array_of().array_of();
        assert_eq!(t.array_dims(), 2);
        assert_eq!(t.element(), &JType::INT);
        assert_eq!(t.component(), Some(&JType::INT.array_of()));
        assert!(t.is_reference());
        assert!(!JType::VOID.is_primitive());
        assert!(JType::VOID.is_void());
        assert!(JType::LONG.is_primitive());
    }

    #[test]
    fn raw_drops_arguments_everywhere() {
        let list = TypeId(3);
        let string = TypeId(4);
        let t = JType::generic(list, vec![JTypeArg::Type(JType::class(string))]).array_of();
        assert_eq!(t.raw(), JType::class(list).array_of());
        let i = JType::Intersection(vec![JType::class(string), JType::class(list)]);
        assert_eq!(i.raw(), JType::class(string));
        assert_eq!(i.class_id(), Some(string));
    }
}
