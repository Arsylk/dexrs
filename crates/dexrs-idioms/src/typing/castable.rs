//! Whether javac accepts a cast between two reference types (JLS §5.5), and so the operands
//! of `instanceof` and of a reference `==`, which must be castable one to the other.
//!
//! javac rejects a cast it can prove to fail: two classes neither of which extends the
//! other, a final class and an interface it does not implement, and two types that see one
//! generic class with provably distinct arguments (JLS §4.5): `(C) c` for a `Continuation<Unit>
//! c` and a `C` that is a `Continuation<Object>`. The bytecode knows only erasures and holds
//! such casts; the caller writes them through the raw type or `Object`.

use dexrs_ast::{JType, JTypeArg};
use dexrs_model::Subtype;

use super::{Typer, convert, same_type};

/// How deep the relation follows bounds, components and type arguments.
const CAST_DEPTH: usize = 16;

/// `No` when one is, `Unknown` when one is, else `Yes`.
fn both(a: Subtype, b: impl FnOnce() -> Subtype) -> Subtype {
    match a {
        Subtype::No => Subtype::No,
        Subtype::Yes => b(),
        Subtype::Unknown => match b() {
            Subtype::No => Subtype::No,
            _ => Subtype::Unknown,
        },
    }
}

impl Typer<'_, '_> {
    /// Whether javac accepts a cast of a value of reference type `s` to `t`: `No` only when it
    /// surely rejects it.
    pub(crate) fn castable(&self, s: &JType, t: &JType) -> Subtype {
        self.castable_at(s, t, 0)
    }

    #[allow(
        clippy::many_single_char_names,
        reason = "the JLS's names: S and T for the types compared, a and b for their parts"
    )]
    fn castable_at(&self, s: &JType, t: &JType, depth: usize) -> Subtype {
        if depth > CAST_DEPTH || !self.step() {
            return Subtype::Unknown;
        }
        let d = depth + 1;
        let object = self.program().object_type();
        let is_object = |x: &JType| matches!(x, JType::Class { ty, .. } if *ty == object);
        if same_type(s, t) || is_object(s) || is_object(t) {
            return Subtype::Yes;
        }
        match (s, t) {
            (JType::Prim(_), _) | (_, JType::Prim(_)) => Subtype::Unknown,
            (JType::Null, _) | (_, JType::Null) => Subtype::Yes,
            (JType::Intersection(parts), o) | (o, JType::Intersection(parts)) => {
                parts.iter().fold(Subtype::Yes, |acc, p| {
                    both(acc, || self.castable_at(p, o, d))
                })
            }
            (JType::Wildcard(a), o) | (o, JType::Wildcard(a)) => match &**a {
                JTypeArg::Type(x) | JTypeArg::Extends(x) => self.castable_at(x, o, d),
                JTypeArg::Any | JTypeArg::Super(_) => Subtype::Unknown,
            },
            (JType::TypeVar { owner, index, .. }, o) | (o, JType::TypeVar { owner, index, .. }) => {
                match self.var_bounds(*owner, *index) {
                    None => Subtype::Unknown,
                    Some(bounds) => bounds.iter().fold(Subtype::Yes, |acc, b| {
                        both(acc, || self.castable_at(b, o, d))
                    }),
                }
            }
            (JType::Array(a), JType::Array(b)) => {
                if a.is_primitive() || b.is_primitive() {
                    // Identical ones were found equal above.
                    Subtype::No
                } else {
                    self.castable_at(a, b, d)
                }
            }
            (JType::Array(_), JType::Class { ty, .. })
            | (JType::Class { ty, .. }, JType::Array(_)) => {
                let k = self.known();
                match (k.cloneable, k.serializable) {
                    (Some(c), Some(z)) if *ty != c && *ty != z => Subtype::No,
                    (Some(_), Some(_)) => Subtype::Yes,
                    _ => Subtype::Unknown,
                }
            }
            (JType::Class { ty: a, .. }, JType::Class { ty: b, .. }) => {
                let down = self.program().is_subtype(*a, *b);
                if down == Subtype::Yes {
                    return self.arguments_meet(s, t, d);
                }
                let up = self.program().is_subtype(*b, *a);
                if up == Subtype::Yes {
                    return self.arguments_meet(t, s, d);
                }
                if down != Subtype::No || up != Subtype::No {
                    return Subtype::Unknown;
                }
                match (self.is_interface(*a), self.is_interface(*b)) {
                    (Some(false), Some(false)) => Subtype::No,
                    (Some(true), Some(false)) if self.is_final_class(*b) => Subtype::No,
                    (Some(false), Some(true)) if self.is_final_class(*a) => Subtype::No,
                    // Unrelated types may still see one generic interface apart; which ones
                    // they share is not followed.
                    _ => Subtype::Unknown,
                }
            }
        }
    }

    /// For `low`, a subclass of `high` by erasure: `No` when the arguments with which `low`
    /// sees `high`'s class are provably distinct from `high`'s.
    fn arguments_meet(&self, low: &JType, high: &JType, depth: usize) -> Subtype {
        let JType::Class { ty, args, .. } = high else {
            return Subtype::Unknown;
        };
        if args.is_empty() {
            return Subtype::Yes;
        }
        // A subclass's own arguments are free where the source leaves them out, so a raw view
        // meets every parameterization.
        let view = convert::jtype_to_type(low).and_then(|x| self.sigs().as_super(&x, *ty));
        let Some(view) = view.filter(|v| v.len() == args.len()) else {
            return Subtype::Yes;
        };
        for (l, h) in view.iter().zip(args) {
            let Some(l) = self.arg_to_j(l) else {
                return Subtype::Unknown;
            };
            if self.provably_distinct(&l, h, depth) {
                return Subtype::No;
            }
        }
        Subtype::Yes
    }

    /// Whether two type arguments are provably distinct (JLS §4.5.1), as javac's
    /// `Types.disjointType` decides.
    fn provably_distinct(&self, a: &JTypeArg, b: &JTypeArg, depth: usize) -> bool {
        use JTypeArg::{Any, Extends, Super, Type};
        match (a, b) {
            (Any, _) | (_, Any) | (Super(_), Super(_)) => false,
            (Type(x), Type(y)) => {
                self.never_subtype(x, y, depth) || self.never_subtype(y, x, depth)
            }
            (Extends(x), Type(y) | Super(y)) | (Type(y) | Super(y), Extends(x)) => {
                self.never_subtype(y, x, depth)
            }
            (Super(x), Type(y)) | (Type(y), Super(x)) => self.never_subtype(x, y, depth),
            (Extends(x), Extends(y)) => self.castable_at(x, y, depth + 1) == Subtype::No,
        }
    }

    /// Whether `s` is a subtype of `t` for no instantiation of the type variables it names at
    /// its top level (javac's `notSoftSubtype`).
    fn never_subtype(&self, s: &JType, t: &JType, depth: usize) -> bool {
        if same_type(s, t) {
            return false;
        }
        let relaxed;
        let t = if let JType::TypeVar { .. } = t {
            relaxed = self.erasure(t);
            &relaxed
        } else {
            t
        };
        if let JType::TypeVar { .. } = s {
            return self.castable_at(s, t, depth + 1) == Subtype::No;
        }
        self.subtype(s, t) == Subtype::No
    }

    /// Whether class `ty` is final as it prints.
    fn is_final_class(&self, ty: dexrs_model::TypeId) -> bool {
        if let Some(c) = self.unit_class(ty) {
            return c.access.is_final();
        }
        let program = self.program();
        match program.class(ty) {
            Some(def) => def.access.is_final(),
            None => program
                .class_decl(ty)
                .is_some_and(|d| d.class_access.is_final()),
        }
    }
}
