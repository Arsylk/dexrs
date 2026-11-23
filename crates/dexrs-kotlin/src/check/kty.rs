//! The checker's view of a Kotlin type: a [`JType`] with the box classes read as their
//! primitives, a nullability, and the facts Kotlin's typing needs beyond them (`docs/KOTLIN.md`
//! §3.3, §5.3).
//!
//! Kotlin has one type per primitive (`Int`) with a nullable form (`Int?`) that is the box
//! on the JVM, so a Java `java.lang.Integer` value is an `Int` that may be `null`: [`KTy`]
//! keeps `Prim(Int)` and says so in [`Null`]. A platform type (`T!`, what a Java member
//! gives) is assignable both ways: into a non-null slot and into a nullable one.

use dexrs_ast::{JType, KNull, KType};
use dexrs_model::{Prim, Program, Subtype, TypeId};
use dexrs_types::{KotlinSlot, Nullability};

/// The nullability of a Kotlin type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(
    clippy::enum_variant_names,
    reason = "NotNull/Nullable/Platform mirror dexrs_ast::KNull"
)]
pub(crate) enum Null {
    /// `T`: never `null`.
    NotNull,
    /// `T?`.
    Nullable,
    /// `T!`, a platform type: assignable to `T` and to `T?`, dereferenced without `!!`.
    Platform,
}

impl Null {
    /// The nullability of a slot of Kotlin metadata.
    pub(crate) const fn of_slot(s: &KotlinSlot) -> Self {
        if s.flexible {
            return Self::Platform;
        }
        match s.nullability {
            Nullability::NotNull => Self::NotNull,
            Nullability::Nullable => Self::Nullable,
            Nullability::Unknown => Self::Platform,
        }
    }

    /// The join of two branches' nullabilities (an `if` or `when` expression's value).
    pub(crate) const fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::NotNull, Self::NotNull) => Self::NotNull,
            (Self::Nullable, _) | (_, Self::Nullable) => Self::Nullable,
            _ => Self::Platform,
        }
    }

    /// Whether a value of this nullability may be dereferenced without `!!` or `?.`.
    pub(crate) const fn dereferenceable(self) -> bool {
        !matches!(self, Self::Nullable)
    }

    /// The nullability of an AST [`KNull`].
    pub(crate) const fn of_knull(k: KNull) -> Self {
        match k {
            KNull::NotNull => Self::NotNull,
            KNull::Nullable => Self::Nullable,
            KNull::Platform => Self::Platform,
        }
    }
}

/// The Kotlin type of a printed expression or of a slot.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct KTy {
    /// The type, boxes read as their primitives (`java.lang.Integer` is `Prim(Int)`);
    /// [`JType::Null`] for the `null` literal (`Nothing?`).
    pub(crate) ty: JType,
    /// Its nullability. A primitive that came from a box keeps the box's.
    pub(crate) null: Null,
    /// The value of an integer literal of type `Int`, which takes the type `Long`, `Short`
    /// or `Byte` where one is expected and the value fits (checked with kotlinc 2.4.21:
    /// `fun f(): Long = 5` compiles, `fun f(l: Long) = l == 1` does not).
    pub(crate) lit: Option<i64>,
    /// Whether the type is decided. An undecided type (a type variable, a wildcard, an
    /// intersection, a type the typing ran out of budget on) never fails a check.
    pub(crate) sure: bool,
}

impl KTy {
    /// A decided type.
    pub(crate) const fn new(ty: JType, null: Null) -> Self {
        Self {
            ty,
            null,
            lit: None,
            sure: true,
        }
    }

    /// A non-null primitive.
    pub(crate) const fn prim(p: Prim) -> Self {
        Self::new(JType::Prim(p), Null::NotNull)
    }

    /// A type the checks pass whatever it meets.
    pub(crate) const fn unknown(ty: JType) -> Self {
        Self {
            ty,
            null: Null::Platform,
            lit: None,
            sure: false,
        }
    }

    /// `Nothing?`, the type of `null`.
    pub(crate) const fn null_lit() -> Self {
        Self::new(JType::Null, Null::Nullable)
    }

    /// The same type with nullability `null`.
    pub(crate) const fn with_null(mut self, null: Null) -> Self {
        self.null = null;
        self
    }

    /// The primitive, when the type is one (boxes included).
    pub(crate) const fn prim_kind(&self) -> Option<Prim> {
        match self.ty {
            JType::Prim(p) if !matches!(p, Prim::Void) => Some(p),
            _ => None,
        }
    }

    /// Whether the type is a non-null primitive: what Kotlin compiles to a JVM primitive.
    pub(crate) const fn is_plain_prim(&self) -> bool {
        self.prim_kind().is_some() && matches!(self.null, Null::NotNull)
    }
}

/// The well-known classes Kotlin's typing names, looked up once per query.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Known {
    /// `java.lang.Object` (`Any`).
    pub(crate) object: TypeId,
    /// `java.lang.String`.
    pub(crate) string: Option<TypeId>,
    /// `java.lang.Throwable`.
    pub(crate) throwable: TypeId,
    /// `java.lang.Number`.
    pub(crate) number: Option<TypeId>,
    /// The box classes of `boolean`, `byte`, `char`, `short`, `int`, `long`, `float` and
    /// `double`, in that order.
    pub(crate) boxes: [Option<TypeId>; 8],
}

/// The primitives with a box class, in the order of [`Known::boxes`].
pub(crate) const BOXED: [Prim; 8] = [
    Prim::Boolean,
    Prim::Byte,
    Prim::Char,
    Prim::Short,
    Prim::Int,
    Prim::Long,
    Prim::Float,
    Prim::Double,
];

const BOX_DESCS: [&str; 8] = [
    "Ljava/lang/Boolean;",
    "Ljava/lang/Byte;",
    "Ljava/lang/Character;",
    "Ljava/lang/Short;",
    "Ljava/lang/Integer;",
    "Ljava/lang/Long;",
    "Ljava/lang/Float;",
    "Ljava/lang/Double;",
];

impl Known {
    /// The classes of `program`.
    pub(crate) fn of(program: &Program<'_>) -> Self {
        let s = program.symbols();
        Self {
            object: program.object_type(),
            string: s.lookup_type("Ljava/lang/String;"),
            throwable: program.throwable_type(),
            number: s.lookup_type("Ljava/lang/Number;"),
            boxes: BOX_DESCS.map(|d| s.lookup_type(d)),
        }
    }

    /// The primitive whose box `ty` is.
    pub(crate) fn unboxed(&self, ty: TypeId) -> Option<Prim> {
        self.boxes
            .iter()
            .position(|b| *b == Some(ty))
            .and_then(|i| BOXED.get(i).copied())
    }

    /// The box class of `p`.
    pub(crate) fn boxed(&self, p: Prim) -> Option<TypeId> {
        BOXED
            .iter()
            .position(|q| *q == p)
            .and_then(|i| self.boxes.get(i).copied().flatten())
    }

    /// Whether `t` is `java.lang.String`.
    pub(crate) fn is_string(&self, t: &JType) -> bool {
        matches!(t, JType::Class { ty, .. } if Some(*ty) == self.string)
    }
}

/// The Kotlin type of a Java type `t` with nullability `null` (for a reference) — boxes read
/// as their primitives, primitives always non-null, type variables, wildcards and
/// intersections undecided.
pub(crate) fn of_jtype(known: &Known, t: &JType, null: Null) -> KTy {
    match t {
        JType::Prim(_) => KTy::new(t.clone(), Null::NotNull),
        JType::Class { ty, .. } => match known.unboxed(*ty) {
            Some(p) => KTy::new(JType::Prim(p), null),
            None => KTy::new(t.clone(), null),
        },
        JType::Array(_) => KTy::new(t.clone(), null),
        JType::Null => KTy::null_lit(),
        JType::TypeVar { .. } | JType::Wildcard(_) | JType::Intersection(_) => {
            let mut k = KTy::unknown(t.clone());
            k.null = null;
            k
        }
    }
}

/// The checker's view of a printed Kotlin type: its nullability, a nullable primitive kept as
/// the primitive (`Int?`), and a function type undecided.
pub(crate) fn of_ktype(known: &Known, k: &KType) -> KTy {
    let null = Null::of_knull(k.null());
    if k.fun_type.is_some() {
        let mut t = KTy::unknown(k.ty.clone());
        t.null = null;
        return t;
    }
    match &k.ty {
        JType::Prim(p) if !matches!(p, Prim::Void) => KTy::new(k.ty.clone(), null),
        _ => of_jtype(known, &k.ty, null),
    }
}

/// The AST [`KType`] of a checker type.
pub(crate) fn to_ktype(k: &KTy) -> KType {
    match k.null {
        Null::Platform => KType::platform(k.ty.clone()),
        Null::Nullable => KType::nullable(k.ty.clone()),
        Null::NotNull => KType::not_null(k.ty.clone()),
    }
}

/// JVM/DEX maximum array nesting depth.
pub(crate) const MAX_ARRAY_DIMS: usize = 255;

/// The interned id of `t`'s erasure; a primitive's box when `boxed`.
pub(crate) fn jtype_id(
    program: &Program<'_>,
    known: &Known,
    mut t: &JType,
    mut boxed: bool,
) -> Option<TypeId> {
    let s = program.symbols();
    let mut dims = 0usize;
    while let JType::Array(c) = t {
        dims += 1;
        if dims > MAX_ARRAY_DIMS {
            return None;
        }
        t = c;
        boxed = false;
    }
    let mut id = match t {
        JType::Prim(p) => {
            if boxed {
                known.boxed(*p)?
            } else {
                s.lookup_type(prim_desc(*p))?
            }
        }
        JType::Class { ty, .. } => *ty,
        _ => return None,
    };
    for _ in 0..dims {
        id = s.array_of(id)?;
    }
    Some(id)
}

/// The descriptor of primitive `p`.
pub(crate) const fn prim_desc(p: Prim) -> &'static str {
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

/// Whether `p` is one of Kotlin's number types (`Char` and `Boolean` are not).
pub(crate) const fn is_number(p: Prim) -> bool {
    matches!(
        p,
        Prim::Byte | Prim::Short | Prim::Int | Prim::Long | Prim::Float | Prim::Double
    )
}

/// Whether `p` is integral in Java's sense (`char` included).
pub(crate) const fn is_integral(p: Prim) -> bool {
    matches!(
        p,
        Prim::Byte | Prim::Short | Prim::Char | Prim::Int | Prim::Long
    )
}

/// Whether an integer literal of value `v` takes type `p` where `p` is expected.
pub(crate) fn literal_fits(v: i64, p: Prim) -> bool {
    match p {
        Prim::Int | Prim::Long => true,
        Prim::Short => i16::try_from(v).is_ok(),
        Prim::Byte => i8::try_from(v).is_ok(),
        _ => false,
    }
}

/// Java's binary numeric promotion of two primitives (JLS §5.6.2): the type both operands
/// of an arithmetic, comparison or bitwise operator convert to.
pub(crate) const fn promoted(a: Prim, b: Prim) -> Prim {
    const fn rank(p: Prim) -> u8 {
        match p {
            Prim::Double => 4,
            Prim::Float => 3,
            Prim::Long => 2,
            _ => 1,
        }
    }
    let ra = rank(a);
    let rb = rank(b);
    match if ra >= rb { ra } else { rb } {
        4 => Prim::Double,
        3 => Prim::Float,
        2 => Prim::Long,
        _ => Prim::Int,
    }
}

/// What a fit test found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    /// The value fits.
    Yes,
    /// The value is or may be `null` and the slot is not nullable.
    Null,
    /// The value's type surely does not fit.
    No,
    /// Nothing decides it.
    Unknown,
}

impl Fit {
    /// Whether the test failed.
    pub(crate) const fn fails(self) -> bool {
        matches!(self, Self::Null | Self::No)
    }
}

/// Whether a value of type `v` fits a slot of type `slot` in Kotlin: no implicit
/// conversion between primitives (an integer literal excepted), boxing into a supertype of
/// the box, no unboxing from a non-box, `T?` not into `T`, platform types both ways, and
/// arrays invariant except into a platform slot (a Java parameter takes `Array<out T>`).
pub(crate) fn fits(program: &Program<'_>, known: &Known, v: &KTy, slot: &KTy) -> Fit {
    if v.null == Null::Nullable && slot.null == Null::NotNull {
        return Fit::Null;
    }
    if matches!(v.ty, JType::Null) {
        return Fit::Yes;
    }
    if !v.sure || !slot.sure {
        return Fit::Unknown;
    }
    match (&v.ty, &slot.ty) {
        (JType::Prim(a), JType::Prim(b)) => {
            if a == b {
                return Fit::Yes;
            }
            match v.lit {
                Some(x) if *a == Prim::Int && literal_fits(x, *b) => Fit::Yes,
                _ => Fit::No,
            }
        }
        (JType::Prim(a), _) => {
            // Boxing: the box must be a subtype of the slot's class.
            let (Some(b), Some(s)) = (known.boxed(*a), jtype_id(program, known, &slot.ty, true))
            else {
                return Fit::Unknown;
            };
            subtype_fit(program.is_subtype(b, s))
        }
        (_, JType::Prim(_)) => match v.ty {
            JType::Class { .. } | JType::Array(_) => Fit::No,
            _ => Fit::Unknown,
        },
        (JType::Array(elem_a), JType::Array(elem_b)) if slot.null != Null::Platform => {
            let ka = of_jtype(known, elem_a, Null::Platform);
            let kb = of_jtype(known, elem_b, Null::Platform);
            if !ka.sure || !kb.sure {
                return Fit::Unknown;
            }
            if ka.prim_kind().is_some() || kb.prim_kind().is_some() {
                // IntArray against Array<Int>, or two different primitive arrays.
                let same = ka.ty == kb.ty
                    && matches!(**elem_a, JType::Prim(_)) == matches!(**elem_b, JType::Prim(_));
                return if same { Fit::Yes } else { Fit::No };
            }
            // Kotlin arrays are invariant: Array<String> is not an Array<Any>.
            match (
                jtype_id(program, known, elem_a, true),
                jtype_id(program, known, elem_b, true),
            ) {
                (Some(id_a), Some(id_b)) if id_a == id_b => Fit::Yes,
                (Some(id_a), Some(id_b)) => match program.is_subtype(id_a, id_b) {
                    Subtype::Unknown => Fit::Unknown,
                    _ => Fit::No,
                },
                _ => Fit::Unknown,
            }
        }
        _ => {
            let (Some(a), Some(b)) = (
                jtype_id(program, known, &v.ty, true),
                jtype_id(program, known, &slot.ty, true),
            ) else {
                return Fit::Unknown;
            };
            subtype_fit(program.is_subtype(a, b))
        }
    }
}

const fn subtype_fit(s: Subtype) -> Fit {
    match s {
        Subtype::Yes => Fit::Yes,
        Subtype::No => Fit::No,
        Subtype::Unknown => Fit::Unknown,
    }
}

/// Whether `ty` is known to be a final class (no subclass can exist).
fn is_final_class(program: &Program<'_>, known: &Known, ty: &JType) -> bool {
    match ty {
        JType::Prim(_) | JType::Array(_) => true,
        JType::Class { ty, .. } => {
            if Some(*ty) == known.string || known.unboxed(*ty).is_some() {
                return true;
            }
            if let Some(def) = program.class(*ty) {
                return def.access.is_final() && !def.is_interface();
            }
            if let Some(fw) = program.framework() {
                let desc = program.symbols().type_desc(*ty);
                if let Some(c) = fw.find(desc) {
                    let acc = dexrs_model::AccessFlags(c.access());
                    return acc.is_final() && !acc.is_interface();
                }
            }
            false
        }
        _ => false,
    }
}

/// Whether `a === b` is allowed by kotlinc: `Some(false)` when kotlinc rejects the identity
/// comparison (neither type is a subtype of the other and at least one is final, such as
/// `String` and `Int`), `Some(true)` when allowed, `None` when undecided.
pub(crate) fn is_identity_comparable(
    program: &Program<'_>,
    known: &Known,
    a: &KTy,
    b: &KTy,
) -> Option<bool> {
    if matches!(a.ty, JType::Null) || matches!(b.ty, JType::Null) {
        return Some(true);
    }
    if !a.sure || !b.sure {
        return None;
    }
    if a.ty == b.ty {
        return Some(true);
    }
    // Well-known disjoint final JVM types (primitives/boxes, String, arrays) can never share
    // a common subtype even when the framework class set is absent.
    let a_prim = a.prim_kind();
    let b_prim = b.prim_kind();
    if let (Some(pa), Some(pb)) = (a_prim, b_prim) {
        return Some(pa == pb);
    }
    if (a_prim.is_some() && (known.is_string(&b.ty) || matches!(b.ty, JType::Array(_))))
        || (b_prim.is_some() && (known.is_string(&a.ty) || matches!(a.ty, JType::Array(_))))
        || (known.is_string(&a.ty) && matches!(b.ty, JType::Array(_)))
        || (known.is_string(&b.ty) && matches!(a.ty, JType::Array(_)))
    {
        return Some(false);
    }
    let id_a = jtype_id(program, known, &a.ty, true)?;
    let id_b = jtype_id(program, known, &b.ty, true)?;
    if id_a == id_b {
        return Some(true);
    }
    match (
        program.is_subtype(id_a, id_b),
        program.is_subtype(id_b, id_a),
    ) {
        (Subtype::Yes, _) | (_, Subtype::Yes) => Some(true),
        (Subtype::Unknown, _) | (_, Subtype::Unknown) => None,
        (Subtype::No, Subtype::No) => {
            if is_final_class(program, known, &a.ty) || is_final_class(program, known, &b.ty) {
                Some(false)
            } else {
                Some(true)
            }
        }
    }
}

/// The common Kotlin type of two expression branches (`if`, `when`, `try`, `?:`):
/// `null` joins with `T` to `T?`, an integer literal adapts to the other branch's integral
/// primitive, two distinct non-literal numbers join to `Number` (not the wider primitive,
/// matching kotlinc), and two classes join to the supertype when one is a subtype of the
/// other.
pub(crate) fn join_types(
    program: &Program<'_>,
    known: &Known,
    a: &KTy,
    b: &KTy,
    fallback: &JType,
) -> KTy {
    if matches!(a.ty, JType::Null) {
        return b.clone().with_null(Null::Nullable);
    }
    if matches!(b.ty, JType::Null) {
        return a.clone().with_null(Null::Nullable);
    }
    let null = a.null.join(b.null);
    if !a.sure || !b.sure {
        return KTy::unknown(fallback.clone()).with_null(null);
    }
    if a.ty == b.ty {
        let mut k = KTy::new(a.ty.clone(), null);
        if a.lit.is_some() && a.lit == b.lit {
            k.lit = a.lit;
        }
        return k;
    }
    if let (JType::Prim(p), JType::Prim(q)) = (&a.ty, &b.ty) {
        if let Some(x) = a.lit {
            if *p == Prim::Int && literal_fits(x, *q) {
                return KTy::new(JType::Prim(*q), null);
            }
        }
        if let Some(y) = b.lit {
            if *q == Prim::Int && literal_fits(y, *p) {
                return KTy::new(JType::Prim(*p), null);
            }
        }
        let sup = if is_number(*p) && is_number(*q) {
            known.number.unwrap_or(known.object)
        } else {
            known.object
        };
        return KTy::new(JType::class(sup), null);
    }
    if let (Some(id_a), Some(id_b)) = (
        jtype_id(program, known, &a.ty, true),
        jtype_id(program, known, &b.ty, true),
    ) {
        if program.is_subtype(id_a, id_b) == Subtype::Yes {
            return KTy::new(b.ty.clone(), null);
        }
        if program.is_subtype(id_b, id_a) == Subtype::Yes {
            return KTy::new(a.ty.clone(), null);
        }
    }
    KTy::unknown(fallback.clone()).with_null(null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_take_the_expected_integral_type_when_they_fit() {
        assert!(literal_fits(5, Prim::Long));
        assert!(literal_fits(-1, Prim::Byte));
        assert!(!literal_fits(200, Prim::Byte));
        assert!(literal_fits(-32768, Prim::Short));
        assert!(!literal_fits(5, Prim::Double));
        assert!(!literal_fits(97, Prim::Char));
    }

    #[test]
    fn promotion_follows_java() {
        assert_eq!(promoted(Prim::Byte, Prim::Char), Prim::Int);
        assert_eq!(promoted(Prim::Int, Prim::Long), Prim::Long);
        assert_eq!(promoted(Prim::Float, Prim::Long), Prim::Float);
        assert_eq!(promoted(Prim::Float, Prim::Double), Prim::Double);
    }

    #[test]
    fn nullability_joins_like_branches() {
        assert_eq!(Null::NotNull.join(Null::NotNull), Null::NotNull);
        assert_eq!(Null::NotNull.join(Null::Platform), Null::Platform);
        assert_eq!(Null::Platform.join(Null::Nullable), Null::Nullable);
        assert!(Null::Platform.dereferenceable());
        assert!(!Null::Nullable.dereferenceable());
    }
}
