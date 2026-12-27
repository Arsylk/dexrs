//! Subtyping with generics (JLS §4.10), containment of type arguments (§4.5.1), and
//! assignment and invocation compatibility (§5.2, §5.3).
//!
//! Every answer is a [`Subtype`]: `Yes`, `No`, or `Unknown` when the program does not
//! describe enough of the hierarchy or the declarations to decide. Callers reject only
//! `No`.
//!
//! A type variable on the left is decided through its bounds. A bound that leads back to
//! a variable whose bounds are being followed against the same type (`<N extends N>`
//! written in a signature, or `A` bounded by `B` and `B` by `A`) answers `Unknown`, and
//! every step takes a work unit of the query, so no shape of bounds makes it run long.

use dexrs_ast::{Expr, ExprKind, JBinOp, JType, JTypeArg, JTypeVarOwner, JUnOp, Literal};
use dexrs_model::{Prim, Subtype};

use super::{Typed, Typer, convert, is_numeric, same_type};

/// How deep subtyping follows type arguments and bounds.
const SUB_DEPTH: usize = 64;

/// The context a value is converted in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ctx {
    /// An assignment, a variable's initialiser, a `return` (JLS §5.2): constant narrowing
    /// allowed.
    Assign,
    /// A method or constructor argument (JLS §5.3).
    Invoke,
}

/// `Yes` when every answer is `Yes`, `No` when one is `No`, `Unknown` otherwise.
pub(crate) fn all(answers: impl IntoIterator<Item = Subtype>) -> Subtype {
    let mut out = Subtype::Yes;
    for a in answers {
        match a {
            Subtype::No => return Subtype::No,
            Subtype::Unknown => out = Subtype::Unknown,
            Subtype::Yes => {}
        }
    }
    out
}

/// `Yes` when one answer is `Yes`, `No` when every one is `No` (and there is one),
/// `Unknown` otherwise.
fn any(answers: impl IntoIterator<Item = Subtype>) -> Subtype {
    let mut out = Subtype::No;
    for a in answers {
        match a {
            Subtype::Yes => return Subtype::Yes,
            Subtype::Unknown => out = Subtype::Unknown,
            Subtype::No => {}
        }
    }
    out
}

/// Widening primitive conversion, identity included (JLS §5.1.2).
pub(crate) fn widens_prim(s: Prim, t: Prim) -> bool {
    use Prim::{Byte, Char, Double, Float, Int, Long, Short};
    s == t
        || matches!(
            (s, t),
            (Byte, Short | Int | Long | Float | Double)
                | (Short | Char, Int | Long | Float | Double)
                | (Int, Long | Float | Double)
                | (Long, Float | Double)
                | (Float, Double)
        )
}

/// Whether `v` is representable in the integral type `t`.
pub(crate) fn fits(v: i32, t: Prim) -> bool {
    match t {
        Prim::Byte => i8::try_from(v).is_ok(),
        Prim::Short => i16::try_from(v).is_ok(),
        Prim::Char => u16::try_from(v).is_ok(),
        Prim::Int => true,
        _ => false,
    }
}

/// The value of `e` when it is a constant expression of an `int`-family type (JLS §15.29):
/// literals, casts to `byte`, `short`, `char` and `int`, unary and binary operators over
/// constants, conditionals with a constant condition, and static final fields with a
/// constant value. Java's `int` arithmetic: wrapping, division by zero not constant.
pub(crate) fn int_constant(e: &Expr, t: &Typer<'_, '_>) -> Option<i32> {
    match constant(e, t, 0)? {
        Const::Int(v) => Some(v),
        Const::Bool(_) => None,
    }
}

#[derive(Clone, Copy)]
enum Const {
    Int(i32),
    Bool(bool),
}

#[allow(
    clippy::many_single_char_names,
    reason = "the JLS's names: S and T for the types compared, a and b for the operands"
)]
fn constant(e: &Expr, t: &Typer<'_, '_>, depth: usize) -> Option<Const> {
    if depth > 32 {
        return None;
    }
    let d = depth + 1;
    let int = |x: &Expr| match constant(x, t, d)? {
        Const::Int(v) => Some(v),
        Const::Bool(_) => None,
    };
    Some(match &e.kind {
        ExprKind::Lit(l) => match l {
            Literal::Bool(b) => Const::Bool(*b),
            Literal::Byte(v) => Const::Int(i32::from(*v)),
            Literal::Short(v) => Const::Int(i32::from(*v)),
            Literal::Char(v) => Const::Int(i32::from(*v)),
            Literal::Int(v) => Const::Int(*v),
            _ => return None,
        },
        ExprKind::Cast {
            ty: JType::Prim(p),
            e: x,
        } => {
            let v = int(x)?;
            Const::Int(match p {
                Prim::Byte => i32::from(v as i8),
                Prim::Short => i32::from(v as i16),
                Prim::Char => i32::from(v as u16),
                Prim::Int => v,
                _ => return None,
            })
        }
        ExprKind::Unary { op, e: x } => match op {
            JUnOp::Neg => Const::Int(int(x)?.wrapping_neg()),
            JUnOp::Plus => Const::Int(int(x)?),
            JUnOp::BitNot => Const::Int(!int(x)?),
            JUnOp::Not => match constant(x, t, d)? {
                Const::Bool(b) => Const::Bool(!b),
                Const::Int(_) => return None,
            },
            JUnOp::PreInc | JUnOp::PreDec | JUnOp::PostInc | JUnOp::PostDec => return None,
        },
        ExprKind::Binary { op, l, r } => {
            let (a, b) = (int(l)?, int(r)?);
            Const::Int(match op {
                JBinOp::Add => a.wrapping_add(b),
                JBinOp::Sub => a.wrapping_sub(b),
                JBinOp::Mul => a.wrapping_mul(b),
                JBinOp::Div => a.checked_div(b).or_else(|| (b == -1).then_some(a))?,
                JBinOp::Rem => a.checked_rem(b).or_else(|| (b == -1).then_some(0))?,
                JBinOp::And => a & b,
                JBinOp::Or => a | b,
                JBinOp::Xor => a ^ b,
                JBinOp::Shl => a.wrapping_shl(b as u32),
                JBinOp::Shr => a.wrapping_shr(b as u32),
                JBinOp::Ushr => (a as u32).wrapping_shr(b as u32) as i32,
                _ => return None,
            })
        }
        ExprKind::Cond { c, t: x, e: y } => match constant(c, t, d)? {
            Const::Bool(true) => constant(x, t, d)?,
            Const::Bool(false) => constant(y, t, d)?,
            Const::Int(_) => return None,
        },
        ExprKind::Field { obj: None, field } => {
            let (_, decl) = t.program().resolve_field_decl(*field)?;
            if !(decl.access.is_static() && decl.access.is_final()) {
                return None;
            }
            match decl.constant? {
                dexrs_model::ProgramValue::Int(v) => Const::Int(v),
                dexrs_model::ProgramValue::Short(v) => Const::Int(i32::from(v)),
                dexrs_model::ProgramValue::Byte(v) => Const::Int(i32::from(v)),
                dexrs_model::ProgramValue::Char(v) => Const::Int(i32::from(v)),
                dexrs_model::ProgramValue::Boolean(b) => Const::Bool(b),
                _ => return None,
            }
        }
        _ => return None,
    })
}

/// The type variables whose bounds are being followed against one type, innermost first.
#[derive(Clone, Copy)]
struct VarChain<'c> {
    owner: JTypeVarOwner,
    index: u16,
    up: Option<&'c VarChain<'c>>,
}

/// Whether variable `(owner, index)` is on `chain`.
fn on_chain(chain: Option<&VarChain<'_>>, owner: JTypeVarOwner, index: u16) -> bool {
    let mut cur = chain;
    let mut n = 0;
    while let Some(c) = cur {
        if (c.owner, c.index) == (owner, index) || n > SUB_DEPTH {
            return true;
        }
        n += 1;
        cur = c.up;
    }
    false
}

impl Typer<'_, '_> {
    /// Whether `s` is a subtype of `t` (JLS §4.10), generics included.
    pub(crate) fn subtype(&self, s: &JType, t: &JType) -> Subtype {
        self.sub(s, t, false, 0, None)
    }

    /// [`subtype`](Self::subtype), with unchecked conversion (JLS §5.1.9) allowed: a raw
    /// type converts to any parameterization of a supertype.
    pub(crate) fn subtype_unchecked(&self, s: &JType, t: &JType) -> Subtype {
        self.sub(s, t, true, 0, None)
    }

    /// `chain` holds the variables whose bounds are being followed against `t` itself; it
    /// starts afresh where the comparison moves into type arguments, which are smaller.
    #[allow(
        clippy::many_single_char_names,
        reason = "the JLS's names: S and T for the types compared, a and b for the operands"
    )]
    fn sub(
        &self,
        s: &JType,
        t: &JType,
        unchecked: bool,
        depth: usize,
        chain: Option<&VarChain<'_>>,
    ) -> Subtype {
        if depth > SUB_DEPTH || !self.step() {
            return Subtype::Unknown;
        }
        let d = depth + 1;
        let object = self.program().object_type();
        if matches!(t, JType::Class { ty, .. } if *ty == object) {
            return if s.is_reference() {
                Subtype::Yes
            } else {
                Subtype::No
            };
        }
        if same_type(s, t) {
            return Subtype::Yes;
        }
        match (s, t) {
            (JType::Prim(_), _) | (_, JType::Prim(_)) => Subtype::No,
            (JType::Null, _) => Subtype::Yes,
            (_, JType::Intersection(parts)) => {
                all(parts.iter().map(|p| self.sub(s, p, unchecked, d, None)))
            }
            (JType::Intersection(parts), _) => {
                any(parts.iter().map(|p| self.sub(p, t, unchecked, d, chain)))
            }
            (JType::Wildcard(a), _) => match &**a {
                JTypeArg::Type(x) | JTypeArg::Extends(x) => self.sub(x, t, unchecked, d, chain),
                JTypeArg::Any | JTypeArg::Super(_) => Subtype::Unknown,
            },
            // The capture of a wildcard argument: only null converts to it, and below a lower
            // bound a subtype of that bound; javac allows no unchecked conversion there (a raw
            // `Map` is no `? super Map<K, V>`).
            (_, JType::Wildcard(a)) => match &**a {
                JTypeArg::Super(l) => self.sub(s, l, false, d, None),
                JTypeArg::Type(x) => self.sub(s, x, unchecked, d, None),
                JTypeArg::Any | JTypeArg::Extends(_) => Subtype::No,
            },
            (JType::TypeVar { owner, index, .. }, _) => {
                if on_chain(chain, *owner, *index) {
                    // A bound leading back to a variable being followed: a cycle the
                    // signature should not have.
                    return Subtype::Unknown;
                }
                let link = VarChain {
                    owner: *owner,
                    index: *index,
                    up: chain,
                };
                match self.var_bounds(*owner, *index) {
                    None => Subtype::Unknown,
                    Some(bounds) if bounds.is_empty() => Subtype::No,
                    Some(bounds) => any(bounds
                        .iter()
                        .map(|b| self.sub(b, t, unchecked, d, Some(&link)))),
                }
            }
            (JType::Array(sc), JType::Array(tc)) => {
                if sc.is_primitive() || tc.is_primitive() {
                    // Identical primitive arrays were found equal above.
                    Subtype::No
                } else {
                    self.sub(sc, tc, unchecked, d, None)
                }
            }
            (JType::Array(_), JType::Class { ty, .. }) => {
                let k = self.known();
                if Some(*ty) == k.cloneable || Some(*ty) == k.serializable {
                    Subtype::Yes
                } else {
                    Subtype::No
                }
            }
            (JType::Array(_), _)
            | (JType::Class { .. }, JType::Array(_))
            | (_, JType::TypeVar { .. }) => Subtype::No,
            (
                JType::Class {
                    ty: c, args: sargs, ..
                },
                JType::Class {
                    ty: dd,
                    args: targs,
                    ..
                },
            ) => {
                let erased = if c == dd {
                    Subtype::Yes
                } else {
                    self.program().is_subtype(*c, *dd)
                };
                if erased != Subtype::Yes || targs.is_empty() {
                    return erased;
                }
                let raw = self.sees_raw(s, *dd);
                let view = if raw {
                    None
                } else {
                    convert::jtype_to_type(s).and_then(|x| self.sigs().as_super(&x, *dd))
                };
                let Some(args) = view else {
                    // A raw type converts to a parameterization unchecked, and is no subtype of
                    // it (JLS §4.10.2).
                    return if sargs.is_empty() && unchecked {
                        Subtype::Yes
                    } else if raw {
                        Subtype::No
                    } else {
                        Subtype::Unknown
                    };
                };
                let sargs_j: Option<Vec<JTypeArg>> =
                    args.iter().map(|a| self.arg_to_j(a)).collect();
                match sargs_j {
                    Some(sargs_j) if sargs_j.len() == targs.len() => {
                        all(targs.iter().zip(&sargs_j).enumerate().map(|(i, (ta, sa))| {
                            match (ta, sa) {
                                // The capture of `?` has the bound of its parameter alone.
                                (JTypeArg::Extends(_), JTypeArg::Any | JTypeArg::Super(_))
                                    if self.contains(ta, sa, d) == Subtype::Unknown
                                        && self.unbounded(*dd, i) =>
                                {
                                    Subtype::No
                                }
                                _ => self.contains(ta, sa, d),
                            }
                        }))
                    }
                    _ => Subtype::Unknown,
                }
            }
            _ => Subtype::Unknown,
        }
    }

    /// Whether the signatures declare type parameter `i` of class `ty` without a bound.
    fn unbounded(&self, ty: dexrs_model::TypeId, i: usize) -> bool {
        self.sigs()
            .class(ty)
            .and_then(|c| c.type_params.get(i))
            .is_some_and(|p| {
                p.bounds
                    .iter()
                    .all(|b| b.class_id() == Some(self.program().object_type()))
            })
    }

    /// Whether type argument `t` contains `s` (JLS §4.5.1).
    pub(crate) fn contains(&self, t: &JTypeArg, s: &JTypeArg, depth: usize) -> Subtype {
        if !self.step() {
            return Subtype::Unknown;
        }
        let object = self.program().object_type();
        let is_object = |x: &JType| matches!(x, JType::Class { ty, .. } if *ty == object);
        match t {
            JTypeArg::Any => Subtype::Yes,
            JTypeArg::Extends(u) => match s {
                JTypeArg::Type(x) | JTypeArg::Extends(x) => self.sub(x, u, false, depth, None),
                JTypeArg::Any | JTypeArg::Super(_) => {
                    if is_object(u) {
                        Subtype::Yes
                    } else {
                        Subtype::Unknown
                    }
                }
            },
            JTypeArg::Super(l) => match s {
                JTypeArg::Type(x) | JTypeArg::Super(x) => self.sub(l, x, false, depth, None),
                JTypeArg::Any | JTypeArg::Extends(_) => Subtype::No,
            },
            JTypeArg::Type(u) => match s {
                JTypeArg::Type(x) => {
                    if same_type(x, u) {
                        Subtype::Yes
                    } else {
                        Subtype::No
                    }
                }
                JTypeArg::Any | JTypeArg::Extends(_) | JTypeArg::Super(_) => Subtype::No,
            },
        }
    }

    /// Whether a value of type `s` converts to `t` in context `ctx`; `constant` is the
    /// value of an `int`-family constant expression, for the narrowing of JLS §5.2.
    pub(crate) fn type_compatible(
        &self,
        s: &JType,
        t: &JType,
        constant: Option<i32>,
        ctx: Ctx,
    ) -> Subtype {
        let object;
        let t = if matches!(t, JType::Null) {
            object = self.object();
            &object
        } else {
            t
        };
        if same_type(s, t) {
            return Subtype::Yes;
        }
        let narrowing = |target: Prim, from: Prim| {
            ctx == Ctx::Assign
                && matches!(target, Prim::Byte | Prim::Short | Prim::Char)
                && matches!(from, Prim::Byte | Prim::Short | Prim::Char | Prim::Int)
                && constant.is_some_and(|v| fits(v, target))
        };
        match (s, t) {
            (JType::Prim(Prim::Void), _)
            | (_, JType::Prim(Prim::Void))
            | (JType::Null, JType::Prim(_)) => Subtype::No,
            (JType::Prim(sp), JType::Prim(tp)) => {
                if widens_prim(*sp, *tp) || narrowing(*tp, *sp) {
                    Subtype::Yes
                } else {
                    Subtype::No
                }
            }
            (_, JType::Prim(tp)) => match self.unboxed(s) {
                Some(p) if widens_prim(p, *tp) => Subtype::Yes,
                Some(_) => Subtype::No,
                None => match s {
                    JType::TypeVar { owner, index, .. }
                        if self.var_bounds(*owner, *index).is_none() =>
                    {
                        Subtype::Unknown
                    }
                    JType::Wildcard(_) => Subtype::Unknown,
                    _ => Subtype::No,
                },
            },
            (JType::Prim(sp), _) => {
                if let Some(tp) = t.class_id().and_then(|c| self.known().unbox(c)) {
                    if narrowing(tp, *sp) {
                        return Subtype::Yes;
                    }
                }
                match self.boxed(*sp) {
                    Some(b) => self.subtype_unchecked(&b, t),
                    None => Subtype::Unknown,
                }
            }
            _ => self.subtype_unchecked(s, t),
        }
    }

    /// Whether expression `e` is compatible with `target` in context `ctx`. A reference
    /// conditional checks each operand against the target (JLS §15.25.3), a lambda or
    /// method reference is not checked (its type is its target's), an array initialiser
    /// checks its elements, and a type the rules could not decide makes a `No` `Unknown`.
    pub(crate) fn compatible(&self, e: &Expr, target: &JType, ctx: Ctx) -> Subtype {
        self.compatible_at(e, target, ctx, 0)
    }

    #[allow(
        clippy::many_single_char_names,
        reason = "the JLS's names: S and T for the types compared, a and b for the operands"
    )]
    fn compatible_at(&self, e: &Expr, target: &JType, ctx: Ctx, depth: usize) -> Subtype {
        if depth > SUB_DEPTH || !self.step() {
            return Subtype::Unknown;
        }
        match &e.kind {
            ExprKind::Lambda { .. } | ExprKind::MethodRef { .. } => return Subtype::Unknown,
            ExprKind::ArrayLit(items) => {
                return match target {
                    JType::Array(c) => all(items
                        .iter()
                        .map(|x| self.compatible_at(x, c, Ctx::Assign, depth + 1))),
                    _ => Subtype::Unknown,
                };
            }
            ExprKind::Cond { t, e: f, .. } => {
                let (a, b) = (self.ty(t), self.ty(f));
                let (pa, pb) = (self.unboxed(&a.ty), self.unboxed(&b.ty));
                // javac also counts the null literal as either kind (Attr.isBooleanOrNumeric):
                // `c ? 1 : null` is a standalone `Integer`.
                let null = |x: &Expr| matches!(x.kind, ExprKind::Lit(Literal::Null));
                let prim_or_null =
                    |p: Option<Prim>, x: &Expr, ok: fn(Prim) -> bool| p.is_some_and(ok) || null(x);
                let both = |ok: fn(Prim) -> bool| {
                    prim_or_null(pa, t, ok)
                        && prim_or_null(pb, f, ok)
                        && (pa.is_some_and(ok) || pb.is_some_and(ok))
                };
                let standalone = both(|p| p == Prim::Boolean) || both(is_numeric);
                if !standalone {
                    return all([
                        self.compatible_at(t, target, ctx, depth + 1),
                        self.compatible_at(f, target, ctx, depth + 1),
                    ]);
                }
            }
            _ => {}
        }
        let s: Typed = self.ty(e);
        let constant = if ctx == Ctx::Assign {
            int_constant(e, self)
        } else {
            None
        };
        let r = self.type_compatible(&s.ty, target, constant, ctx);
        if r == Subtype::No && !s.sure {
            Subtype::Unknown
        } else {
            r
        }
    }
}
