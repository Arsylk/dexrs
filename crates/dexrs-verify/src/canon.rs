//! Canonical IR representation and exact canonicalisation rules (`docs/VERIFY.md` §3).
//!
//! Every rule here is exact: the two forms it equates behave identically in every execution.
//! Both the re-lowered IR and the reference IR pass through [`canonicalise`] before the
//! simulation of [`crate::sim`] compares them.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::rc::Rc;

use dexrs_ast::Provenance;
use dexrs_ir::{
    ArrayData, BinOp, BlockId, CallSiteId, CmpOp, Cond, ConstValue, ElemKind, FieldTarget, Fuel,
    InvokeKind, InvokeTarget, MethodHandleId, MethodIr, NumKind, Op, Terminator, TypeHint, UnOp,
    ValueId,
};
use dexrs_model::{AccessFlags, FieldId, MethodId, Program, ProtoId, Subtype, TypeId};

/// Compact, `Copy` provenance tag carried on [`CanonInst`] and [`CanonBlock`] so canonicalisation
/// never allocates formatted provenance strings unless a [`crate::Rejection`] is actually emitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CanonProv {
    /// Source-AST provenance (`m<method>@<at:04x>`).
    Prov(Provenance),
    /// Fallback block + bytecode offset (`b<block>@<at:04x>`).
    BlockAt(BlockId, dexrs_model::CodeUnit),
    /// Empty fallback (used when a block index is missing during rejection formatting).
    Empty,
    /// Static label used only by unit tests in `canon.rs` and `sim.rs`.
    #[cfg(test)]
    Static(&'static str),
}

impl CanonProv {
    #[inline]
    pub(crate) const fn from_opt(
        prov: Option<Provenance>,
        fallback_block: BlockId,
        fallback_at: dexrs_model::CodeUnit,
    ) -> Self {
        match prov {
            Some(p) => Self::Prov(p),
            None => Self::BlockAt(fallback_block, fallback_at),
        }
    }
}

#[cfg(test)]
impl From<&'static str> for CanonProv {
    fn from(s: &'static str) -> Self {
        Self::Static(s)
    }
}

impl std::fmt::Display for CanonProv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Prov(p) => write!(f, "m{}@{:04x}", p.method.0, p.at.0),
            Self::BlockAt(b, at) => write!(f, "b{}@{:04x}", b.0, at.0),
            Self::Empty => Ok(()),
            #[cfg(test)]
            Self::Static(s) => f.write_str(s),
        }
    }
}

/// A block id inside [`CanonIr`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct CanonBlockId(pub(crate) u32);

impl CanonBlockId {
    #[inline]
    pub(crate) const fn index(self) -> usize {
        self.0 as usize
    }
}

/// A value id inside [`CanonIr`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct CanonValueId(pub(crate) u32);

impl CanonValueId {
    #[inline]
    pub(crate) const fn index(self) -> usize {
        self.0 as usize
    }
}

/// A constant operand inlined by §3.4.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum CanonConst {
    /// 32-bit bits (`int`, `float`, `boolean`, `byte`, `char`, `short`, and `null` as 0).
    I32(i32),
    /// 64-bit bits (`long`, `double`).
    I64(i64),
    /// String constant by UTF-16 code units (unifying `String` and `Text`).
    Str(Rc<[u16]>),
    /// Class literal by `TypeId`.
    Class(TypeId),
    /// Method handle constant.
    MethodHandle(MethodHandleId),
    /// Method type constant.
    MethodType(ProtoId),
}

/// An operand of a canonical instruction, phi or terminator.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum CanonOperand {
    /// An SSA value.
    Val(CanonValueId),
    /// An inlined constant (§3.4).
    Const(CanonConst),
}

/// Canonical invoke kind (§3.8 unifies `Direct` and `Virtual` for private methods of the calling
/// class).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum CanonInvokeKind {
    Virtual,
    Super,
    Direct,
    Static,
    Interface,
    Polymorphic,
    Custom,
    /// `invoke-direct` or `invoke-virtual` targeting a private method of the calling class.
    PrivateSelf,
}

/// Canonical resolved method target (§3.8).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum CanonMethod {
    /// Resolved to a defined program method.
    Defined(MethodId),
    /// Resolved to an external (framework or library) declaration.
    External {
        class: TypeId,
        name: Rc<str>,
        desc: Rc<str>,
        /// True only when `(class, name, desc)` is one of the six JLS §5.1.7 cached primitive
        /// boxing `java.lang.{Boolean,Byte,Short,Integer,Character,Long}.valueOf` methods.
        is_std_box_value_of: bool,
    },
    /// Unresolved method reference, kept by id.
    Raw(MethodId),
    /// Polymorphic invoke target.
    Polymorphic {
        method: Box<CanonMethod>,
        proto: ProtoId,
    },
    /// Call site (`invoke-custom`).
    CallSite(CallSiteId),
}

/// Checks whether `(class, name, desc)` is a standard JLS §5.1.7 cached box `valueOf` method.
fn is_std_box_value_of(
    symbols: &dexrs_model::Symbols,
    class: TypeId,
    name: &str,
    desc: &str,
) -> bool {
    if name != "valueOf" {
        return false;
    }
    matches!(
        (symbols.type_desc(class), desc),
        ("Ljava/lang/Boolean;", "(Z)Ljava/lang/Boolean;")
            | ("Ljava/lang/Byte;", "(B)Ljava/lang/Byte;")
            | ("Ljava/lang/Short;", "(S)Ljava/lang/Short;")
            | ("Ljava/lang/Integer;", "(I)Ljava/lang/Integer;")
            | ("Ljava/lang/Character;", "(C)Ljava/lang/Character;")
            | ("Ljava/lang/Long;", "(J)Ljava/lang/Long;")
    )
}

/// Canonical resolved field target (§3.8).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum CanonField {
    /// Resolved to a defined program field.
    Defined(FieldId),
    /// Resolved to an external declaration.
    External {
        class: TypeId,
        name: Rc<str>,
        desc: Rc<str>,
    },
    /// Unresolved field reference.
    Raw(FieldId),
}

/// Float precision for IEEE-754 branch predicates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum FloatKind {
    Float,
    Double,
}

/// Exact IEEE-754 floating-point predicate represented as a 4-bit truth table over
/// `(lt, eq, gt, nan)` (`docs/VERIFY.md` §3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct FloatPred(u8);

impl FloatPred {
    pub(crate) const LT: u8 = 0b0001;
    pub(crate) const EQ: u8 = 0b0010;
    pub(crate) const GT: u8 = 0b0100;
    pub(crate) const NAN: u8 = 0b1000;

    /// Constructs from a Dalvik `CmpOp` (float or double) paired with an `If` against `rhs_const`
    /// (`-1`, `0`, or `1`).
    pub(crate) fn from_cmp(op: CmpOp, cond: Cond, rhs_const: i32) -> Option<(FloatKind, Self)> {
        let (kind, nan_val) = match op {
            CmpOp::CmplFloat => (FloatKind::Float, -1i32),
            CmpOp::CmpgFloat => (FloatKind::Float, 1i32),
            CmpOp::CmplDouble => (FloatKind::Double, -1i32),
            CmpOp::CmpgDouble => (FloatKind::Double, 1i32),
            CmpOp::CmpLong => return None,
        };
        let eval = |v: i32| match cond {
            Cond::Eq => v == rhs_const,
            Cond::Ne => v != rhs_const,
            Cond::Lt => v < rhs_const,
            Cond::Ge => v >= rhs_const,
            Cond::Gt => v > rhs_const,
            Cond::Le => v <= rhs_const,
        };
        let mut mask = 0u8;
        if eval(-1) {
            mask |= Self::LT;
        }
        if eval(0) {
            mask |= Self::EQ;
        }
        if eval(1) {
            mask |= Self::GT;
        }
        if eval(nan_val) {
            mask |= Self::NAN;
        }
        Some((kind, Self(mask)))
    }

    /// Whether NaN satisfies this predicate.
    #[inline]
    pub(crate) const fn on_nan(self) -> bool {
        (self.0 & Self::NAN) != 0
    }

    /// Exact logical negation (flips all 4 outcomes including NaN).
    #[inline]
    pub(crate) const fn negated_exact(self) -> Self {
        Self((!self.0) & 0x0F)
    }

    /// Mirror predicate for swapped operands (`lhs <-> rhs`).
    #[inline]
    pub(crate) const fn swapped(self) -> Self {
        let lt = (self.0 & Self::LT) != 0;
        let gt = (self.0 & Self::GT) != 0;
        let mut m = self.0 & (Self::EQ | Self::NAN);
        if lt {
            m |= Self::GT;
        }
        if gt {
            m |= Self::LT;
        }
        Self(m)
    }

    /// Always true regardless of operand values.
    #[inline]
    pub(crate) const fn is_always_true(self) -> bool {
        self.0 == 0x0F
    }

    /// Always false regardless of operand values.
    #[inline]
    pub(crate) const fn is_always_false(self) -> bool {
        self.0 == 0x00
    }
}

/// Canonical branch predicate (§3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CanonPred {
    /// 32-bit integer or reference comparison.
    Int(Cond),
    /// 64-bit integer comparison (`cmp-long` fused with `if`).
    Long(Cond),
    /// Exact IEEE-754 floating-point comparison (NaN outcome preserved).
    Float { kind: FloatKind, pred: FloatPred },
}

impl CanonPred {
    /// Mirror predicate for swapped operands.
    pub(crate) const fn swapped(self) -> Self {
        match self {
            Self::Int(c) => Self::Int(c.swapped()),
            Self::Long(c) => Self::Long(c.swapped()),
            Self::Float { kind, pred } => Self::Float {
                kind,
                pred: pred.swapped(),
            },
        }
    }

    /// Exact negation (flips NaN outcome for floats).
    pub(crate) const fn negated_exact(self) -> Self {
        match self {
            Self::Int(c) => Self::Int(c.negated()),
            Self::Long(c) => Self::Long(c.negated()),
            Self::Float { kind, pred } => Self::Float {
                kind,
                pred: pred.negated_exact(),
            },
        }
    }
}

/// Canonical operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CanonOp {
    Unary {
        dst: CanonValueId,
        op: UnOp,
        src: CanonOperand,
    },
    Binary {
        dst: CanonValueId,
        op: BinOp,
        kind: NumKind,
        lhs: CanonOperand,
        rhs: CanonOperand,
    },
    Compare {
        dst: CanonValueId,
        op: CmpOp,
        lhs: CanonOperand,
        rhs: CanonOperand,
    },
    InstanceOf {
        dst: CanonValueId,
        obj: CanonOperand,
        ty: TypeId,
    },
    CheckCast {
        dst: CanonValueId,
        obj: CanonOperand,
        ty: TypeId,
    },
    ArrayLength {
        dst: CanonValueId,
        array: CanonOperand,
    },
    NewInstance {
        dst: CanonValueId,
        ty: TypeId,
    },
    NewArray {
        dst: CanonValueId,
        ty: TypeId,
        len: CanonOperand,
    },
    FilledNewArray {
        dst: Option<CanonValueId>,
        ty: TypeId,
        elems: Vec<CanonOperand>,
    },
    FillArrayData {
        array: CanonOperand,
        data: ArrayData,
    },
    ArrayGet {
        dst: CanonValueId,
        kind: ElemKind,
        array: CanonOperand,
        index: CanonOperand,
    },
    ArrayPut {
        kind: ElemKind,
        array: CanonOperand,
        index: CanonOperand,
        value: CanonOperand,
    },
    InstanceGet {
        dst: CanonValueId,
        kind: ElemKind,
        obj: CanonOperand,
        field: CanonField,
    },
    InstancePut {
        kind: ElemKind,
        obj: CanonOperand,
        field: CanonField,
        value: CanonOperand,
    },
    StaticGet {
        dst: CanonValueId,
        kind: ElemKind,
        field: CanonField,
    },
    StaticPut {
        kind: ElemKind,
        field: CanonField,
        value: CanonOperand,
    },
    Invoke {
        dst: Option<CanonValueId>,
        kind: CanonInvokeKind,
        target: CanonMethod,
        args: Vec<CanonOperand>,
    },
    MonitorEnter {
        obj: CanonOperand,
    },
    MonitorExit {
        obj: CanonOperand,
    },
    /// Canonical null check (§3.10): unused `Objects.requireNonNull(x)`, `x.getClass()`, or a
    /// Kotlin null-check runtime role call.
    NullCheck {
        obj: CanonOperand,
    },
    /// §6.1: Canonical coroutine continuation placeholder `CONT = ContinuationOf(completion)`.
    ContinuationOf {
        dst: CanonValueId,
        completion: CanonOperand,
    },
    /// §6.1 item 4: Canonical `COROUTINE_SUSPENDED` sentinel (unifying `sget` and
    /// `getCOROUTINE_SUSPENDED()`).
    CoroutineSuspended {
        dst: CanonValueId,
    },
    /// §6.3: Canonical Compose placeholder `COMPOSE` for Composer and `$changed` arguments.
    ComposeMarker {
        dst: CanonValueId,
    },
    /// §6.3: Canonical `remember(k_1, .., k_n)` key sequence.
    RememberKeys {
        keys: Vec<CanonOperand>,
    },
    /// §6.3: Canonical `key(k_1, .., k_n)` movable-group key sequence.
    MovableKeys {
        keys: Vec<CanonOperand>,
    },
    /// §6.3: Canonical `@Composable` lambda wrapper `ComposableLambda(class, captures..)`.
    ComposableLambda {
        dst: Option<CanonValueId>,
        class: TypeId,
        captures: Vec<CanonOperand>,
    },
}

impl CanonOp {
    pub(crate) fn dst(&self) -> Option<CanonValueId> {
        match *self {
            Self::Unary { dst, .. }
            | Self::Binary { dst, .. }
            | Self::Compare { dst, .. }
            | Self::InstanceOf { dst, .. }
            | Self::CheckCast { dst, .. }
            | Self::ArrayLength { dst, .. }
            | Self::NewInstance { dst, .. }
            | Self::NewArray { dst, .. }
            | Self::ArrayGet { dst, .. }
            | Self::InstanceGet { dst, .. }
            | Self::StaticGet { dst, .. }
            | Self::ContinuationOf { dst, .. }
            | Self::CoroutineSuspended { dst }
            | Self::ComposeMarker { dst } => Some(dst),
            Self::FilledNewArray { dst, .. }
            | Self::Invoke { dst, .. }
            | Self::ComposableLambda { dst, .. } => dst,
            Self::FillArrayData { .. }
            | Self::ArrayPut { .. }
            | Self::InstancePut { .. }
            | Self::StaticPut { .. }
            | Self::MonitorEnter { .. }
            | Self::MonitorExit { .. }
            | Self::NullCheck { .. }
            | Self::RememberKeys { .. }
            | Self::MovableKeys { .. } => None,
        }
    }

    pub(crate) fn can_throw(&self) -> bool {
        match self {
            Self::Unary { .. }
            | Self::Compare { .. }
            | Self::ContinuationOf { .. }
            | Self::CoroutineSuspended { .. }
            | Self::ComposeMarker { .. }
            | Self::RememberKeys { .. }
            | Self::MovableKeys { .. }
            | Self::ComposableLambda { .. } => false,
            Self::Binary { op, kind, rhs, .. } => {
                if matches!(op, BinOp::Div | BinOp::Rem)
                    && matches!(kind, NumKind::Int | NumKind::Long)
                {
                    // Division/remainder by a non-zero constant never throws ArithmeticException.
                    !matches!(
                        rhs,
                        CanonOperand::Const(CanonConst::I32(k)) if *k != 0
                    ) && !matches!(
                        rhs,
                        CanonOperand::Const(CanonConst::I64(k)) if *k != 0
                    )
                } else {
                    false
                }
            }
            Self::Invoke {
                kind: CanonInvokeKind::Static,
                target:
                    CanonMethod::External {
                        name,
                        desc,
                        is_std_box_value_of: true,
                        ..
                    },
                args,
                ..
            } if &**name == "valueOf" && args.len() == 1 => {
                // JLS §5.1.7: boxing singletons on `java.lang.{Boolean,Byte,Short,Integer,Character,Long}`
                // are guaranteed cached, side-effect-free, and non-throwing, so d8 CSE of
                // `Integer.valueOf(1)` etc. is 100% exact.
                let is_cached = match (&**desc, args.first()) {
                    ("(Z)Ljava/lang/Boolean;", Some(_))
                    | ("(B)Ljava/lang/Byte;", Some(CanonOperand::Const(CanonConst::I32(_)))) => {
                        true
                    }
                    (
                        "(S)Ljava/lang/Short;" | "(I)Ljava/lang/Integer;",
                        Some(CanonOperand::Const(CanonConst::I32(k))),
                    ) => (-128..=127).contains(k),
                    ("(C)Ljava/lang/Character;", Some(CanonOperand::Const(CanonConst::I32(k)))) => {
                        (0..=127).contains(k)
                    }
                    ("(J)Ljava/lang/Long;", Some(CanonOperand::Const(CanonConst::I64(k)))) => {
                        (-128..=127).contains(k)
                    }
                    _ => false,
                };
                !is_cached
            }
            Self::InstanceOf { .. }
            | Self::CheckCast { .. }
            | Self::ArrayLength { .. }
            | Self::NewInstance { .. }
            | Self::NewArray { .. }
            | Self::FilledNewArray { .. }
            | Self::FillArrayData { .. }
            | Self::ArrayGet { .. }
            | Self::ArrayPut { .. }
            | Self::InstanceGet { .. }
            | Self::InstancePut { .. }
            | Self::StaticGet { .. }
            | Self::StaticPut { .. }
            | Self::Invoke { .. }
            | Self::MonitorEnter { .. }
            | Self::MonitorExit { .. }
            | Self::NullCheck { .. } => true,
        }
    }

    /// Whether this instruction has no observable side effect and cannot throw (eligible for §3.6
    /// dead-code removal when its result is unused).
    pub(crate) fn is_pure(&self) -> bool {
        !self.can_throw()
            && !matches!(
                self,
                Self::RememberKeys { .. }
                    | Self::MovableKeys { .. }
                    | Self::ComposableLambda { .. }
            )
    }

    /// Whether this instruction immediately dereferences `x` (throwing `NullPointerException`
    /// if `x == null` before any other effect, §3.10).
    pub(crate) fn dereferences(&self, x: &CanonOperand) -> bool {
        match self {
            Self::ArrayLength { array, .. }
            | Self::ArrayGet { array, .. }
            | Self::ArrayPut { array, .. }
            | Self::FillArrayData { array, .. } => array == x,
            Self::InstanceGet { obj, .. }
            | Self::InstancePut { obj, .. }
            | Self::MonitorEnter { obj }
            | Self::MonitorExit { obj }
            | Self::NullCheck { obj } => obj == x,
            Self::Invoke { kind, args, .. } => {
                !matches!(kind, CanonInvokeKind::Static | CanonInvokeKind::Custom)
                    && args.first() == Some(x)
            }
            _ => false,
        }
    }

    /// Whether this binary operation is commutative under §3.5 (integral Add/Mul/And/Or/Xor).
    pub(crate) fn is_commutative_binary(&self) -> bool {
        matches!(
            self,
            Self::Binary {
                op: BinOp::Add | BinOp::Mul | BinOp::And | BinOp::Or | BinOp::Xor,
                kind: NumKind::Int | NumKind::Long,
                ..
            }
        )
    }

    pub(crate) fn for_each_operand(&self, mut f: impl FnMut(&CanonOperand)) {
        match self {
            Self::Unary { src: a, .. }
            | Self::InstanceOf { obj: a, .. }
            | Self::CheckCast { obj: a, .. }
            | Self::ArrayLength { array: a, .. }
            | Self::NewArray { len: a, .. }
            | Self::FillArrayData { array: a, .. }
            | Self::InstanceGet { obj: a, .. }
            | Self::StaticPut { value: a, .. }
            | Self::MonitorEnter { obj: a }
            | Self::MonitorExit { obj: a }
            | Self::NullCheck { obj: a }
            | Self::ContinuationOf { completion: a, .. } => f(a),
            Self::Binary { lhs, rhs, .. } | Self::Compare { lhs, rhs, .. } => {
                f(lhs);
                f(rhs);
            }
            Self::ArrayGet { array, index, .. } => {
                f(array);
                f(index);
            }
            Self::InstancePut { obj, value, .. } => {
                f(obj);
                f(value);
            }
            Self::ArrayPut {
                array,
                index,
                value,
                ..
            } => {
                f(array);
                f(index);
                f(value);
            }
            Self::FilledNewArray { elems, .. }
            | Self::Invoke { args: elems, .. }
            | Self::RememberKeys { keys: elems }
            | Self::MovableKeys { keys: elems }
            | Self::ComposableLambda {
                captures: elems, ..
            } => {
                for e in elems {
                    f(e);
                }
            }
            Self::NewInstance { .. }
            | Self::StaticGet { .. }
            | Self::CoroutineSuspended { .. }
            | Self::ComposeMarker { .. } => {}
        }
    }

    pub(crate) fn for_each_operand_mut(&mut self, mut f: impl FnMut(&mut CanonOperand)) {
        match self {
            Self::Unary { src: a, .. }
            | Self::InstanceOf { obj: a, .. }
            | Self::CheckCast { obj: a, .. }
            | Self::ArrayLength { array: a, .. }
            | Self::NewArray { len: a, .. }
            | Self::FillArrayData { array: a, .. }
            | Self::InstanceGet { obj: a, .. }
            | Self::StaticPut { value: a, .. }
            | Self::MonitorEnter { obj: a }
            | Self::MonitorExit { obj: a }
            | Self::NullCheck { obj: a }
            | Self::ContinuationOf { completion: a, .. } => f(a),
            Self::Binary { lhs, rhs, .. } | Self::Compare { lhs, rhs, .. } => {
                f(lhs);
                f(rhs);
            }
            Self::ArrayGet { array, index, .. } => {
                f(array);
                f(index);
            }
            Self::InstancePut { obj, value, .. } => {
                f(obj);
                f(value);
            }
            Self::ArrayPut {
                array,
                index,
                value,
                ..
            } => {
                f(array);
                f(index);
                f(value);
            }
            Self::FilledNewArray { elems, .. }
            | Self::Invoke { args: elems, .. }
            | Self::RememberKeys { keys: elems }
            | Self::MovableKeys { keys: elems }
            | Self::ComposableLambda {
                captures: elems, ..
            } => {
                for e in elems {
                    f(e);
                }
            }
            Self::NewInstance { .. }
            | Self::StaticGet { .. }
            | Self::CoroutineSuspended { .. }
            | Self::ComposeMarker { .. } => {}
        }
    }
}

/// One instruction in a [`CanonBlock`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CanonInst {
    pub(crate) op: CanonOp,
    pub(crate) prov: CanonProv,
}

/// One phi node in a [`CanonBlock`], operands aligned with `block.preds`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CanonPhi {
    pub(crate) dst: CanonValueId,
    pub(crate) args: Vec<CanonOperand>,
}

/// One predecessor entry of a [`CanonBlock`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct CanonPredEdge {
    pub(crate) block: CanonBlockId,
    pub(crate) is_catch: bool,
}

/// One catch handler of a [`CanonBlock`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct CanonCatch {
    /// Caught exception type, `None` for catch-all (or `java.lang.Throwable`).
    pub(crate) ty: Option<TypeId>,
    pub(crate) handler: CanonBlockId,
}

/// Canonical terminator (§3.1, §3.2, §3.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CanonTerm {
    Goto(CanonBlockId),
    If {
        pred: CanonPred,
        lhs: CanonOperand,
        rhs: CanonOperand,
        then_: CanonBlockId,
        else_: CanonBlockId,
    },
    Switch {
        key: CanonOperand,
        cases: BTreeMap<i32, CanonBlockId>,
        default: CanonBlockId,
    },
    Return(Option<CanonOperand>),
    Throw(CanonOperand),
}

impl CanonTerm {
    pub(crate) fn for_each_operand(&self, mut f: impl FnMut(&CanonOperand)) {
        match self {
            Self::If { lhs, rhs, .. } => {
                f(lhs);
                f(rhs);
            }
            Self::Switch { key, .. } | Self::Throw(key) => f(key),
            Self::Return(Some(v)) => f(v),
            Self::Return(None) | Self::Goto(_) => {}
        }
    }

    pub(crate) fn for_each_operand_mut(&mut self, mut f: impl FnMut(&mut CanonOperand)) {
        match self {
            Self::If { lhs, rhs, .. } => {
                f(lhs);
                f(rhs);
            }
            Self::Switch { key, .. } | Self::Throw(key) => f(key),
            Self::Return(Some(v)) => f(v),
            Self::Return(None) | Self::Goto(_) => {}
        }
    }

    pub(crate) fn for_each_target_mut(&mut self, mut f: impl FnMut(&mut CanonBlockId)) {
        match self {
            Self::Goto(t) => f(t),
            Self::If { then_, else_, .. } => {
                f(then_);
                f(else_);
            }
            Self::Switch { cases, default, .. } => {
                for t in cases.values_mut() {
                    f(t);
                }
                f(default);
            }
            Self::Return(_) | Self::Throw(_) => {}
        }
    }

    #[inline]
    pub(crate) fn for_each_target(&self, mut f: impl FnMut(CanonBlockId)) {
        match self {
            Self::Goto(t) => f(*t),
            Self::If { then_, else_, .. } => {
                f(*then_);
                f(*else_);
            }
            Self::Switch { cases, default, .. } => {
                for &t in cases.values() {
                    f(t);
                }
                f(*default);
            }
            Self::Return(_) | Self::Throw(_) => {}
        }
    }

    #[inline]
    pub(crate) fn target_count(&self) -> usize {
        match self {
            Self::Goto(_) => 1,
            Self::If { .. } => 2,
            Self::Switch { cases, .. } => cases.len() + 1,
            Self::Return(_) | Self::Throw(_) => 0,
        }
    }

    pub(crate) fn targets(&self) -> Vec<CanonBlockId> {
        match self {
            Self::Goto(t) => vec![*t],
            Self::If { then_, else_, .. } => vec![*then_, *else_],
            Self::Switch { cases, default, .. } => {
                let mut v: Vec<CanonBlockId> = cases.values().copied().collect();
                v.push(*default);
                v
            }
            Self::Return(_) | Self::Throw(_) => Vec::new(),
        }
    }
}

/// One basic block of [`CanonIr`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CanonBlock {
    pub(crate) phis: Vec<CanonPhi>,
    pub(crate) exception: Option<CanonValueId>,
    pub(crate) insts: Vec<CanonInst>,
    pub(crate) term: CanonTerm,
    pub(crate) term_prov: CanonProv,
    pub(crate) catches: Vec<CanonCatch>,
    pub(crate) preds: Vec<CanonPredEdge>,
}

/// Canonicalised SSA IR ready for [`crate::sim::compare`].
#[derive(Clone, Debug)]
pub(crate) struct CanonIr {
    pub(crate) entry: CanonBlockId,
    pub(crate) params: Vec<CanonValueId>,
    pub(crate) blocks: Vec<CanonBlock>,
    /// Number of allocated `CanonValueId`s.
    pub(crate) value_count: usize,
    /// Defining block of each `CanonValueId` (`None` for parameters).
    pub(crate) def_block: Vec<Option<CanonBlockId>>,
    /// True for values defined at `entry_of(b)` (parameters, phis, `Exception`).
    pub(crate) def_is_entry: Vec<bool>,
    /// Known erased JVM type for each value (for §3.7 cast elimination).
    pub(crate) value_types: Vec<Option<TypeId>>,
}

impl CanonIr {
    /// Compact one-line-per-instruction text dump for diagnostics.
    #[allow(
        dead_code,
        reason = "diagnostic dump helper retained for debugging canonical IR mismatches"
    )]
    pub(crate) fn debug_fmt(&self) -> String {
        use std::fmt::Write as _;
        let mut s = String::new();
        let _ = writeln!(s, "entry=b{} params={:?}", self.entry.0, self.params);
        for (i, b) in self.blocks.iter().enumerate() {
            let _ = write!(s, "  b{i} catches={:?}:", b.catches);
            if let Some(e) = b.exception {
                let _ = write!(s, " exc=v{}", e.0);
            }
            let _ = writeln!(s);
            for p in &b.phis {
                let _ = writeln!(s, "    v{} = phi {:?}", p.dst.0, p.args);
            }
            for inst in &b.insts {
                let _ = writeln!(s, "    {:?}  [{}]", inst.op, inst.prov);
            }
            let _ = writeln!(s, "    term: {:?}  [{}]", b.term, b.term_prov);
        }
        s
    }

    /// Recomputes `preds`, `def_block`, and `def_is_entry` from scratch, charging `fuel`.
    pub(crate) fn rebuild_indices_fueled(&mut self, fuel: &mut Fuel) -> Option<()> {
        let cost = 1u64
            .saturating_add(self.blocks.len() as u64)
            .saturating_add(self.value_count as u64);
        fuel.consume(cost).ok()?;
        self.rebuild_indices();
        Some(())
    }

    /// Rebuilds indices only when `*clean` is `false`, then marks `*clean = true`.
    #[inline]
    fn ensure_indices(&mut self, clean: &mut bool, fuel: &mut Fuel) -> Option<()> {
        if !*clean {
            self.rebuild_indices_fueled(fuel)?;
            *clean = true;
        }
        Some(())
    }

    /// Recomputes `preds`, `def_block`, and `def_is_entry` from scratch.
    pub(crate) fn rebuild_indices(&mut self) {
        for b in &mut self.blocks {
            b.preds.clear();
        }
        let n = self.blocks.len();
        let mut targets: Vec<CanonBlockId> = Vec::new();
        let mut catch_handlers: Vec<CanonBlockId> = Vec::new();
        for i in 0..n {
            let src = CanonBlockId(i as u32);
            if let Some(b) = self.blocks.get(i) {
                match &b.term {
                    CanonTerm::Goto(t) => {
                        let t = *t;
                        if let Some(tb) = self.blocks.get_mut(t.index()) {
                            tb.preds.push(CanonPredEdge {
                                block: src,
                                is_catch: false,
                            });
                        }
                    }
                    CanonTerm::If { then_, else_, .. } => {
                        let (t1, t2) = (*then_, *else_);
                        if let Some(tb) = self.blocks.get_mut(t1.index()) {
                            tb.preds.push(CanonPredEdge {
                                block: src,
                                is_catch: false,
                            });
                        }
                        if let Some(tb) = self.blocks.get_mut(t2.index()) {
                            tb.preds.push(CanonPredEdge {
                                block: src,
                                is_catch: false,
                            });
                        }
                    }
                    CanonTerm::Switch { .. } => {
                        targets.clear();
                        b.term.for_each_target(|t| targets.push(t));
                        for &t in &targets {
                            if let Some(tb) = self.blocks.get_mut(t.index()) {
                                tb.preds.push(CanonPredEdge {
                                    block: src,
                                    is_catch: false,
                                });
                            }
                        }
                    }
                    CanonTerm::Return(_) | CanonTerm::Throw(_) => {}
                }
            }
            if let Some(b) = self.blocks.get(i) {
                if b.catches.len() == 1 {
                    if let Some(c) = b.catches.first() {
                        let h = c.handler;
                        if let Some(hb) = self.blocks.get_mut(h.index()) {
                            hb.preds.push(CanonPredEdge {
                                block: src,
                                is_catch: true,
                            });
                        }
                    }
                } else if b.catches.len() > 1 {
                    catch_handlers.clear();
                    catch_handlers.extend(b.catches.iter().map(|c| c.handler));
                    for &h in &catch_handlers {
                        if let Some(hb) = self.blocks.get_mut(h.index()) {
                            hb.preds.push(CanonPredEdge {
                                block: src,
                                is_catch: true,
                            });
                        }
                    }
                }
            }
        }
        self.def_block.clear();
        self.def_block.resize(self.value_count, None);
        self.def_is_entry.clear();
        self.def_is_entry.resize(self.value_count, false);
        for &p in &self.params {
            if let Some(slot) = self.def_is_entry.get_mut(p.index()) {
                *slot = true;
            }
        }
        for (i, blk) in self.blocks.iter().enumerate() {
            let bid = CanonBlockId(i as u32);
            for phi in &blk.phis {
                if let Some(slot) = self.def_block.get_mut(phi.dst.index()) {
                    *slot = Some(bid);
                }
                if let Some(slot) = self.def_is_entry.get_mut(phi.dst.index()) {
                    *slot = true;
                }
            }
            if let Some(exc) = blk.exception {
                if let Some(slot) = self.def_block.get_mut(exc.index()) {
                    *slot = Some(bid);
                }
                if let Some(slot) = self.def_is_entry.get_mut(exc.index()) {
                    *slot = true;
                }
            }
            for inst in &blk.insts {
                if let Some(dst) = inst.op.dst() {
                    if let Some(slot) = self.def_block.get_mut(dst.index()) {
                        *slot = Some(bid);
                    }
                    if let Some(slot) = self.def_is_entry.get_mut(dst.index()) {
                        *slot = false;
                    }
                }
            }
        }
    }

    fn alloc_val(&mut self, ty: Option<TypeId>) -> CanonValueId {
        let id = CanonValueId(self.value_count as u32);
        self.value_count += 1;
        self.value_types.push(ty);
        self.def_block.push(None);
        self.def_is_entry.push(false);
        id
    }
}

type PureSuperCtorKey = (Option<TypeId>, MethodId, u8);

/// Per-unit cache of reference-IR-derived facts shared across all methods verified within one
/// `verify_unit` call (where `input.reference` is one fixed closure).
#[derive(Default)]
pub(crate) struct UnitCanonCache {
    /// Whether accesses of objects surely not null count as code that cannot throw
    /// (§3.13): the second attempt at a method the first rejects.
    pub(crate) non_null: std::cell::Cell<bool>,
    accessors: RefCell<HashMap<MethodId, Option<AccessorBody>, FxBuildHasher>>,
    callee_null_check: RefCell<HashMap<(MethodId, usize), bool, FxBuildHasher>>,
    pure_super_ctor: RefCell<HashMap<PureSuperCtorKey, bool, FxBuildHasher>>,
    this_keeping_ctor: RefCell<HashMap<PureSuperCtorKey, bool, FxBuildHasher>>,
    no_finalizer: RefCell<HashMap<TypeId, bool, FxBuildHasher>>,
    ctors_init_owner: RefCell<HashMap<(TypeId, TypeId), bool, FxBuildHasher>>,
    non_null_capture_field: RefCell<HashMap<(TypeId, FieldId), bool, FxBuildHasher>>,
}

/// Optional extra metadata passed alongside a [`MethodIr`] to [`canonicalise`].
pub(crate) struct CanonCtx<'a> {
    pub(crate) program: &'a Program<'a>,
    pub(crate) calling_class: Option<TypeId>,
    pub(crate) is_instance_method: bool,
    pub(crate) is_clinit: bool,
    pub(crate) reference: &'a (dyn Fn(MethodId) -> Option<MethodIr> + Sync),
    pub(crate) value_types: Option<&'a [Option<TypeId>]>,
    pub(crate) inst_provs: Option<&'a [Option<Provenance>]>,
    pub(crate) term_provs: Option<&'a [Option<Provenance>]>,
    pub(crate) kotlin: Option<&'a dexrs_kotlin::KotlinProgram>,
    pub(crate) unit_cache: Option<&'a UnitCanonCache>,
}

/// Reserved extern method names on `java.lang.Object` for verifier pseudo-instructions lowered
/// through [`MethodIr`].
pub(crate) const PSEUDO_CONT_OF: &str = "dexrs$verify$continuationOf";
pub(crate) const PSEUDO_COROUTINE_SUSPENDED: &str = "dexrs$verify$coroutineSuspended";
pub(crate) const PSEUDO_COMPOSE_MARKER: &str = "dexrs$verify$composeMarker";
pub(crate) const PSEUDO_REMEMBER_KEYS: &str = "dexrs$verify$rememberKeys";
pub(crate) const PSEUDO_MOVABLE_KEYS: &str = "dexrs$verify$movableKeys";
pub(crate) const PSEUDO_COMPOSABLE_LAMBDA: &str = "dexrs$verify$composableLambda";

/// Failure reason from [`canonicalise`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CanonError {
    /// Verification fuel ran out.
    Budget,
    /// Input `MethodIr` failed structural validation (empty blocks or out-of-bounds target).
    InvalidIr(&'static str),
}

/// Fast non-cryptographic hasher (`FxHash`) for per-program canonicalisation caches.
#[derive(Default)]
pub(crate) struct FxHasher(u64);

const FX_K: u64 = 0x517c_c1b7_2722_0a95;

impl std::hash::Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ u64::from(b)).wrapping_mul(FX_K);
        }
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(i)).wrapping_mul(FX_K);
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(i)).wrapping_mul(FX_K);
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(FX_K);
    }

    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct FxBuildHasher;

impl std::hash::BuildHasher for FxBuildHasher {
    type Hasher = FxHasher;

    #[inline]
    fn build_hasher(&self) -> Self::Hasher {
        FxHasher(0)
    }
}

/// Hard cap on combined per-thread resolution cache entries (`methods + fields + class_init_free`)
/// so memory stays strictly bounded on huge APKs.
const MAX_CACHE_ENTRIES: usize = 262_144;

/// Fingerprint identifying a [`Program`] state for thread-local cache reuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ProgramKey {
    instance_id: u64,
    is_finished: bool,
    dex_count: usize,
    framework_ptr: usize,
}

impl ProgramKey {
    fn of(program: &Program<'_>) -> Self {
        Self {
            instance_id: program.instance_id(),
            is_finished: program.is_finished(),
            dex_count: program.dex_count(),
            framework_ptr: program
                .framework()
                .map(std::ptr::from_ref)
                .map_or(0, |p| p as usize),
        }
    }
}

#[inline]
const fn invoke_kind_key(kind: InvokeKind) -> u8 {
    match kind {
        InvokeKind::Virtual => 0,
        InvokeKind::Super => 1,
        InvokeKind::Direct => 2,
        InvokeKind::Static => 3,
        InvokeKind::Interface => 4,
        InvokeKind::Polymorphic => 5,
        InvokeKind::Custom => 6,
    }
}

type MethodCacheMap = HashMap<(MethodId, u8), (CanonMethod, CanonInvokeKind), FxBuildHasher>;

/// Per-program (thread-local) cache of well-known `TypeId`s, `StringBuilder`/`String` targets,
/// and resolved method/field ids used during canonicalisation.
struct CanonCache {
    sb_ty: Option<TypeId>,
    sbuf_ty: Option<TypeId>,
    str_ty: Option<TypeId>,
    obj_ty: TypeId,
    enum_ty: Option<TypeId>,
    class_ty: Option<TypeId>,
    coll_ty: Option<TypeId>,
    serializable_ty: Option<TypeId>,
    z_ty: Option<TypeId>,
    objects_ty: Option<TypeId>,
    intrinsics_ty: Option<TypeId>,
    arrays_ty: Option<TypeId>,
    collections_kt_ty: Option<TypeId>,
    boxing_ty: Option<TypeId>,
    pair_ty: Option<TypeId>,
    triple_ty: Option<TypeId>,
    unit_ty: Option<TypeId>,
    result_ty: Option<TypeId>,
    record_ty: Option<TypeId>,
    kt_lambda_ty: Option<TypeId>,
    lambda_metafactory_ty: Option<TypeId>,
    knve_ty: Option<TypeId>,
    maps_kt_ty: Option<TypeId>,
    prog_util_ty: Option<TypeId>,
    close_kt_ty: Option<TypeId>,
    closeable_ty: Option<TypeId>,
    result_kt_ty: Option<TypeId>,
    ae_ty: Option<TypeId>,
    math_ty: Option<TypeId>,
    int_ty: Option<TypeId>,
    float_ty: Option<TypeId>,
    // Lazy StringBuilder / String method targets.
    sb_init_def: OnceCell<Option<MethodId>>,
    sb_resolved_init_str: OnceCell<CanonMethod>,
    sb_resolved_init_empty: OnceCell<CanonMethod>,
    sb_resolved_app_str: OnceCell<CanonMethod>,
    sb_ext_init_empty: OnceCell<CanonMethod>,
    sb_ext_app_str: OnceCell<CanonMethod>,
    sb_ext_app_char: OnceCell<CanonMethod>,
    sb_ext_app_obj: OnceCell<CanonMethod>,
    sb_ext_to_str: OnceCell<CanonMethod>,
    str_resolved_value_of_obj: OnceCell<Option<CanonMethod>>,
    // Resolution caches.
    methods: RefCell<MethodCacheMap>,
    fields: RefCell<HashMap<FieldId, CanonField, FxBuildHasher>>,
    class_init_free: RefCell<HashMap<TypeId, bool, FxBuildHasher>>,
    enum_entries_keeps_array: RefCell<HashMap<MethodId, bool, FxBuildHasher>>,
}

fn ctor_is_strictly_pure(
    program: &Program<'_>,
    reference: &dyn Fn(MethodId) -> Option<MethodIr>,
    init_m: MethodId,
    depth: u8,
) -> bool {
    if depth == 0 {
        return false;
    }
    let symbols = program.symbols();
    let Some(ms) = symbols.get_method(init_m) else {
        return false;
    };
    if symbols.get_string(ms.name) != Some("<init>") {
        return false;
    }
    if symbols.type_desc(ms.class) == "Ljava/lang/Object;"
        && symbols
            .get_proto(ms.proto)
            .is_some_and(|p| p.params.is_empty())
    {
        return true;
    }
    let Some(ir) = reference(init_m) else {
        return false;
    };
    if ir.blocks.len() != 1 {
        return false;
    }
    let Some(b) = ir.blocks.first() else {
        return false;
    };
    if !b.catches.is_empty() || b.term != Terminator::Return(None) {
        return false;
    }
    let Some(&this_v) = ir.params.first() else {
        return false;
    };
    let mut pure_vals: BTreeSet<dexrs_ir::ValueId> = ir.params.iter().skip(1).copied().collect();
    let mut saw_delegate_init = false;
    for &iid in &b.insts {
        let Some(inst) = ir.inst(iid) else {
            return false;
        };
        match &inst.op {
            Op::Const { dst, value } => {
                if matches!(
                    value,
                    ConstValue::Class(_) | ConstValue::MethodHandle(_) | ConstValue::MethodType(_)
                ) {
                    return false;
                }
                pure_vals.insert(*dst);
            }
            Op::Unary { dst, src, .. } if pure_vals.contains(src) => {
                pure_vals.insert(*dst);
            }
            Op::Binary {
                dst, op, lhs, rhs, ..
            } if !matches!(op, BinOp::Div | BinOp::Rem)
                && pure_vals.contains(lhs)
                && pure_vals.contains(rhs) =>
            {
                pure_vals.insert(*dst);
            }
            Op::InstancePut { obj, value, .. } if *obj == this_v && pure_vals.contains(value) => {}
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(sub_init),
                args,
            } if !saw_delegate_init
                && *sub_init != init_m
                && ir.operands_of(*args).first() == Some(&this_v)
                && ir
                    .operands_of(*args)
                    .iter()
                    .skip(1)
                    .all(|a| pure_vals.contains(a))
                && ctor_is_strictly_pure(program, reference, *sub_init, depth - 1) =>
            {
                saw_delegate_init = true;
            }
            _ => return false,
        }
    }
    saw_delegate_init
}

impl CanonCache {
    fn new(program: &Program<'_>) -> Self {
        let s = program.symbols();
        Self {
            sb_ty: s.lookup_type("Ljava/lang/StringBuilder;"),
            sbuf_ty: s.lookup_type("Ljava/lang/StringBuffer;"),
            str_ty: s.lookup_type("Ljava/lang/String;"),
            obj_ty: program.object_type(),
            enum_ty: s.lookup_type("Ljava/lang/Enum;"),
            class_ty: s.lookup_type("Ljava/lang/Class;"),
            coll_ty: s.lookup_type("Ljava/util/Collection;"),
            serializable_ty: s.lookup_type("Ljava/io/Serializable;"),
            z_ty: s.lookup_type("Z"),
            objects_ty: s.lookup_type("Ljava/util/Objects;"),
            intrinsics_ty: s.lookup_type("Lkotlin/jvm/internal/Intrinsics;"),
            arrays_ty: s.lookup_type("Ljava/util/Arrays;"),
            collections_kt_ty: s.lookup_type("Lkotlin/collections/CollectionsKt;"),
            boxing_ty: s.lookup_type("Lkotlin/coroutines/jvm/internal/Boxing;"),
            pair_ty: s.lookup_type("Lkotlin/Pair;"),
            triple_ty: s.lookup_type("Lkotlin/Triple;"),
            unit_ty: s.lookup_type("Lkotlin/Unit;"),
            result_ty: s.lookup_type("Lkotlin/Result;"),
            record_ty: s.lookup_type("Ljava/lang/Record;"),
            kt_lambda_ty: s.lookup_type("Lkotlin/jvm/internal/Lambda;"),
            lambda_metafactory_ty: s.lookup_type("Ljava/lang/invoke/LambdaMetafactory;"),
            knve_ty: s.lookup_type("Lkotlin/KotlinNothingValueException;"),
            maps_kt_ty: s.lookup_type("Lkotlin/collections/MapsKt;"),
            prog_util_ty: s.lookup_type("Lkotlin/internal/ProgressionUtilKt;"),
            close_kt_ty: s.lookup_type("Lkotlin/io/CloseableKt;"),
            closeable_ty: s.lookup_type("Ljava/io/Closeable;"),
            result_kt_ty: s.lookup_type("Lkotlin/ResultKt;"),
            ae_ty: s.lookup_type("Ljava/lang/ArithmeticException;"),
            math_ty: s.lookup_type("Ljava/lang/Math;"),
            int_ty: s.lookup_type("I"),
            float_ty: s.lookup_type("F"),
            sb_init_def: OnceCell::new(),
            sb_resolved_init_str: OnceCell::new(),
            sb_resolved_init_empty: OnceCell::new(),
            sb_resolved_app_str: OnceCell::new(),
            sb_ext_init_empty: OnceCell::new(),
            sb_ext_app_str: OnceCell::new(),
            sb_ext_app_char: OnceCell::new(),
            sb_ext_app_obj: OnceCell::new(),
            sb_ext_to_str: OnceCell::new(),
            str_resolved_value_of_obj: OnceCell::new(),
            methods: RefCell::new(HashMap::with_hasher(FxBuildHasher)),
            fields: RefCell::new(HashMap::with_hasher(FxBuildHasher)),
            class_init_free: RefCell::new(HashMap::with_hasher(FxBuildHasher)),
            enum_entries_keeps_array: RefCell::new(HashMap::with_hasher(FxBuildHasher)),
        }
    }

    fn resolve_method_id(
        &self,
        program: &Program<'_>,
        m: MethodId,
        kind: InvokeKind,
    ) -> (CanonMethod, CanonInvokeKind) {
        let key = (m, invoke_kind_key(kind));
        if let Some(hit) = self.methods.borrow().get(&key) {
            return hit.clone();
        }
        let mut c_kind = match kind {
            InvokeKind::Virtual => CanonInvokeKind::Virtual,
            InvokeKind::Super => CanonInvokeKind::Super,
            InvokeKind::Direct => CanonInvokeKind::Direct,
            InvokeKind::Static => CanonInvokeKind::Static,
            InvokeKind::Interface => CanonInvokeKind::Interface,
            InvokeKind::Polymorphic => CanonInvokeKind::Polymorphic,
            InvokeKind::Custom => CanonInvokeKind::Custom,
        };
        let c_method = resolve_method_id_uncached(program, m, kind, &mut c_kind);
        let res = (c_method, c_kind);
        let mut map = self.methods.borrow_mut();
        let total = map
            .len()
            .saturating_add(self.fields.borrow().len())
            .saturating_add(self.class_init_free.borrow().len());
        if total < MAX_CACHE_ENTRIES {
            map.insert(key, res.clone());
        }
        res
    }

    fn resolve_field_id(&self, program: &Program<'_>, f: FieldId) -> CanonField {
        if let Some(hit) = self.fields.borrow().get(&f) {
            return hit.clone();
        }
        let res = resolve_field_id_uncached(program, f);
        let mut map = self.fields.borrow_mut();
        let total = self
            .methods
            .borrow()
            .len()
            .saturating_add(map.len())
            .saturating_add(self.class_init_free.borrow().len());
        if total < MAX_CACHE_ENTRIES {
            map.insert(f, res.clone());
        }
        res
    }

    fn class_is_init_free(
        &self,
        program: &Program<'_>,
        reference: &dyn Fn(MethodId) -> Option<MethodIr>,
        ty: TypeId,
    ) -> bool {
        let mut visiting: BTreeSet<TypeId> = BTreeSet::new();
        self.class_is_init_free_depth(program, reference, ty, 4, &mut visiting)
    }

    fn class_is_init_free_depth(
        &self,
        program: &Program<'_>,
        reference: &dyn Fn(MethodId) -> Option<MethodIr>,
        ty: TypeId,
        depth: u8,
        visiting: &mut BTreeSet<TypeId>,
    ) -> bool {
        let symbols = program.symbols();
        let is_known_init_free_desc = |desc: &str| -> bool {
            matches!(
                desc,
                "Ljava/lang/Object;"
                    | "Lkotlin/Pair;"
                    | "Lkotlin/Triple;"
                    | "Ljava/lang/StringBuilder;"
                    | "Ljava/lang/StringBuffer;"
                    | "Ljava/lang/String;"
                    | "Ljava/lang/Throwable;"
                    | "Ljava/lang/Exception;"
                    | "Ljava/lang/RuntimeException;"
                    | "Ljava/lang/Error;"
                    | "Ljava/lang/AssertionError;"
                    | "Ljava/lang/IllegalArgumentException;"
                    | "Ljava/lang/IllegalStateException;"
                    | "Ljava/lang/NullPointerException;"
                    | "Ljava/lang/UnsupportedOperationException;"
                    | "Ljava/lang/IndexOutOfBoundsException;"
                    | "Ljava/lang/ArrayIndexOutOfBoundsException;"
                    | "Ljava/lang/StringIndexOutOfBoundsException;"
                    | "Ljava/lang/ClassCastException;"
                    | "Ljava/lang/ArithmeticException;"
                    | "Ljava/lang/NumberFormatException;"
                    | "Ljava/lang/SecurityException;"
                    | "Ljava/lang/IllegalMonitorStateException;"
                    | "Ljava/util/NoSuchElementException;"
                    | "Ljava/io/IOException;"
                    | "Ljava/util/ArrayList;"
                    | "Ljava/util/HashMap;"
                    | "Ljava/util/LinkedHashMap;"
                    | "Ljava/util/HashSet;"
                    | "Ljava/util/LinkedHashSet;"
                    | "Ljava/util/ArrayDeque;"
            )
        };
        let is_known_init_free = |t: TypeId| -> bool {
            t == self.obj_ty
                || Some(t) == self.pair_ty
                || Some(t) == self.triple_ty
                || Some(t) == self.sb_ty
                || is_known_init_free_desc(symbols.type_desc(t))
        };
        if is_known_init_free(ty) {
            return true;
        }
        if let Some(&hit) = self.class_init_free.borrow().get(&ty) {
            return hit;
        }
        if depth == 0 || !visiting.insert(ty) {
            return false;
        }

        let mut saw_unreferenced_clinit = false;
        let mut hit_cycle_or_depth = false;
        let mut has_clinit =
            |cd: &dexrs_model::ClassDef, visiting: &mut BTreeSet<TypeId>| -> bool {
                cd.methods.iter().any(|m| {
                    if symbols
                        .get_method(m.id)
                        .and_then(|s| symbols.get_string(s.name))
                        != Some("<clinit>")
                    {
                        return false;
                    }
                    // Treat an empty `<clinit>()` or one that only stores compile-time constants,
                    // pure constant-sized arrays, or fresh instances of init-free classes constructed
                    // with strictly pure `<init>` (e.g. Kotlin `Companion`, `object INSTANCE`, Compose
                    // `$stable`) into static fields of `cd.ty` in a single catch-free block as
                    // side-effect-free: any read of `cd`'s static fields triggers `cd.<clinit>()`
                    // anyway, and these operations cannot throw or mutate external state.
                    let Some(ir) = reference(m.id) else {
                        saw_unreferenced_clinit = true;
                        return true;
                    };
                    if ir.blocks.len() != 1 {
                        return true;
                    }
                    let Some(b) = ir.blocks.first() else {
                        return true;
                    };
                    if !b.catches.is_empty() || b.term != Terminator::Return(None) {
                        return true;
                    }
                    let mut pure_consts: BTreeSet<dexrs_ir::ValueId> = BTreeSet::new();
                    let mut const_i32: BTreeMap<dexrs_ir::ValueId, i32> = BTreeMap::new();
                    let mut fresh_objs: BTreeMap<dexrs_ir::ValueId, TypeId> = BTreeMap::new();
                    let mut fresh_arrs: BTreeMap<dexrs_ir::ValueId, (i32, bool)> = BTreeMap::new();
                    let mut is_pure_own_clinit = true;
                    for &iid in &b.insts {
                        let Some(inst) = ir.inst(iid) else {
                            is_pure_own_clinit = false;
                            break;
                        };
                        match &inst.op {
                            Op::Const { dst, value } => {
                                if matches!(
                                    value,
                                    ConstValue::Class(_)
                                        | ConstValue::MethodHandle(_)
                                        | ConstValue::MethodType(_)
                                ) {
                                    is_pure_own_clinit = false;
                                    break;
                                }
                                pure_consts.insert(*dst);
                                if let ConstValue::I32(n) = value {
                                    const_i32.insert(*dst, *n);
                                }
                            }
                            Op::NewInstance { dst, ty: k_ty } => {
                                let ok = *k_ty == cd.ty || {
                                    if depth <= 1 || visiting.contains(k_ty) {
                                        hit_cycle_or_depth = true;
                                        false
                                    } else {
                                        self.class_is_init_free_depth(
                                            program,
                                            reference,
                                            *k_ty,
                                            depth - 1,
                                            visiting,
                                        )
                                    }
                                };
                                if !ok {
                                    is_pure_own_clinit = false;
                                    break;
                                }
                                fresh_objs.insert(*dst, *k_ty);
                            }
                            Op::Invoke {
                                dst: None,
                                kind: InvokeKind::Direct,
                                target: InvokeTarget::Method(init_m),
                                args,
                            } => {
                                let arg_slice = ir.operands_of(*args);
                                let ok = arg_slice
                                    .first()
                                    .and_then(|a0| fresh_objs.get(a0).copied())
                                    .is_some_and(|k_ty| {
                                        symbols.get_method(*init_m).map(|ms| ms.class) == Some(k_ty)
                                            && arg_slice.iter().skip(1).all(|a| {
                                                pure_consts.contains(a)
                                                    || fresh_objs.contains_key(a)
                                            })
                                            && ctor_is_strictly_pure(
                                                program,
                                                reference,
                                                *init_m,
                                                depth.saturating_sub(1),
                                            )
                                    });
                                if !ok {
                                    is_pure_own_clinit = false;
                                    break;
                                }
                            }
                            Op::NewArray {
                                dst,
                                ty: arr_ty,
                                len,
                            } => {
                                if let Some(&n) = const_i32.get(len) {
                                    if n >= 0 {
                                        let is_prim = symbols
                                            .type_desc(*arr_ty)
                                            .strip_prefix('[')
                                            .is_some_and(|c| c.len() == 1);
                                        fresh_arrs.insert(*dst, (n, is_prim));
                                        continue;
                                    }
                                }
                                is_pure_own_clinit = false;
                                break;
                            }
                            Op::ArrayPut {
                                kind,
                                array,
                                index,
                                value,
                            } => {
                                let ok = const_i32.get(index).copied().is_some_and(|idx| {
                                    idx >= 0
                                        && fresh_arrs.get(array).is_some_and(|&(n, is_prim)| {
                                            idx < n
                                                && (is_prim && *kind != ElemKind::Object
                                                    || const_i32.get(value) == Some(&0))
                                        })
                                });
                                if !ok {
                                    is_pure_own_clinit = false;
                                    break;
                                }
                            }
                            Op::StaticGet {
                                dst,
                                field: FieldTarget::Field(fid),
                                ..
                            } => {
                                let ok = symbols.get_field(*fid).map(|fs| fs.class).is_some_and(
                                    |f_cls| {
                                        f_cls == cd.ty || {
                                            if depth <= 1 || visiting.contains(&f_cls) {
                                                hit_cycle_or_depth = true;
                                                false
                                            } else {
                                                self.class_is_init_free_depth(
                                                    program,
                                                    reference,
                                                    f_cls,
                                                    depth - 1,
                                                    visiting,
                                                )
                                            }
                                        }
                                    },
                                );
                                if !ok {
                                    is_pure_own_clinit = false;
                                    break;
                                }
                                pure_consts.insert(*dst);
                            }
                            Op::StaticPut { field, value, .. } => {
                                let own_field =
                                    symbols.get_field(*field).map(|fs| fs.class) == Some(cd.ty);
                                let pure_val = pure_consts.contains(value)
                                    || fresh_objs.contains_key(value)
                                    || fresh_arrs.contains_key(value);
                                if !own_field || !pure_val {
                                    is_pure_own_clinit = false;
                                    break;
                                }
                            }
                            _ => {
                                is_pure_own_clinit = false;
                                break;
                            }
                        }
                    }
                    !is_pure_own_clinit
                })
            };

        let mut res = true;
        let mut iface_queue: VecDeque<TypeId> = VecDeque::new();
        let mut seen_ifaces: BTreeSet<TypeId> = BTreeSet::new();

        // Walk the superclass chain up to `java.lang.Object` (bounded + cycle-safe).
        // Fail closed if any superclass before `Object` is unresolved or declares `<clinit>`.
        let mut seen_supers: BTreeSet<TypeId> = BTreeSet::new();
        let mut cur = ty;
        let mut hops = 0u16;
        loop {
            if is_known_init_free(cur) {
                break;
            }
            if hops >= 64 || !seen_supers.insert(cur) {
                res = false;
                break;
            }
            hops += 1;
            let Some(cd) = program.class(cur) else {
                res = false;
                break;
            };
            if has_clinit(cd, visiting) {
                res = false;
                break;
            }
            for &iface in &*cd.interfaces {
                if seen_ifaces.insert(iface) {
                    iface_queue.push_back(iface);
                }
            }
            let Some(sup) = cd.superclass.or_else(|| program.superclass(cur)) else {
                res = false;
                break;
            };
            cur = sup;
        }

        // Also check all direct and transitive superinterfaces for `<clinit>` (bounded +
        // cycle-safe, fail-closed on unresolved external interfaces).
        if res {
            let is_pure_kotlin_function_iface = |desc: &str| -> bool {
                if matches!(
                    desc,
                    "Lkotlin/Function;"
                        | "Lkotlin/jvm/internal/FunctionBase;"
                        | "Lkotlin/jvm/functions/FunctionN;"
                ) {
                    return true;
                }
                desc.strip_prefix("Lkotlin/jvm/functions/Function")
                    .and_then(|rest| rest.strip_suffix(';'))
                    .is_some_and(|digits| {
                        !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
                    })
            };
            let mut fw_queue: VecDeque<&str> = VecDeque::new();
            let mut seen_fw: BTreeSet<&str> = BTreeSet::new();
            let mut iface_steps = 0u16;
            while iface_queue.front().is_some() || fw_queue.front().is_some() {
                if iface_steps >= 128 {
                    res = false;
                    break;
                }
                iface_steps += 1;
                if let Some(iface) = iface_queue.pop_front() {
                    if is_known_init_free(iface) {
                        continue;
                    }
                    if let Some(icd) = program.class(iface) {
                        // By JVM §5.5 step 7, an interface is only initialized on class
                        // initialization if it declares at least one non-abstract, non-static
                        // (default) method.
                        let has_default_method = icd
                            .methods
                            .iter()
                            .any(|m| !m.access.is_abstract() && !m.access.is_static());
                        if has_default_method && has_clinit(icd, visiting) {
                            res = false;
                            break;
                        }
                        for &super_iface in &*icd.interfaces {
                            if seen_ifaces.insert(super_iface) {
                                iface_queue.push_back(super_iface);
                            }
                        }
                        continue;
                    }
                    let desc = symbols.type_desc(iface);
                    if seen_fw.insert(desc) {
                        fw_queue.push_back(desc);
                    }
                } else if let Some(desc) = fw_queue.pop_front() {
                    if is_pure_kotlin_function_iface(desc) || is_known_init_free_desc(desc) {
                        continue;
                    }
                    // Framework interface: by JVM §5.5 step 7, an interface is ONLY initialized
                    // on class initialization if it declares a non-abstract, non-static (default)
                    // method. Fail closed if it declares any default method (framework stubs may
                    // omit `<clinit>`); otherwise it is never initialized, and we still walk all
                    // of its superinterfaces via `framework`.
                    let Some(sc) = program.framework().and_then(|fw| fw.find(desc)) else {
                        res = false;
                        break;
                    };
                    let has_default_method = sc.methods().any(|m| {
                        let acc = AccessFlags(m.access());
                        !acc.is_abstract() && !acc.is_static()
                    });
                    if has_default_method {
                        res = false;
                        break;
                    }
                    for super_desc in sc.interfaces() {
                        if let Some(super_tid) = symbols.lookup_type(super_desc) {
                            if seen_ifaces.insert(super_tid) {
                                iface_queue.push_back(super_tid);
                            }
                        } else if seen_fw.insert(super_desc) {
                            fw_queue.push_back(super_desc);
                        }
                    }
                }
            }
        }

        visiting.remove(&ty);
        if (res || !saw_unreferenced_clinit) && !hit_cycle_or_depth {
            let mut map = self.class_init_free.borrow_mut();
            let total = self
                .methods
                .borrow()
                .len()
                .saturating_add(self.fields.borrow().len())
                .saturating_add(map.len());
            if total < MAX_CACHE_ENTRIES {
                map.insert(ty, res);
            }
        }
        res
    }

    fn sb_init_def(&self, program: &Program<'_>) -> Option<MethodId> {
        *self.sb_init_def.get_or_init(|| {
            let symbols = program.symbols();
            self.sb_ty.and_then(|ty| {
                program
                    .class(ty)
                    .and_then(|d| {
                        d.methods.iter().find(|m| {
                            symbols.get_method(m.id).is_some_and(|ms| {
                                symbols.get_string(ms.name) == Some("<init>")
                                    && symbols
                                        .get_proto(ms.proto)
                                        .is_some_and(|p| p.params.is_empty())
                            })
                        })
                    })
                    .map(|m| m.id)
            })
        })
    }

    fn sb_ext_init_empty(&self, sb_t: TypeId) -> CanonMethod {
        self.sb_ext_init_empty
            .get_or_init(|| CanonMethod::External {
                class: sb_t,
                name: Rc::from("<init>"),
                desc: Rc::from("()V"),
                is_std_box_value_of: false,
            })
            .clone()
    }

    fn sb_ext_app_str(&self, sb_t: TypeId) -> CanonMethod {
        self.sb_ext_app_str
            .get_or_init(|| CanonMethod::External {
                class: sb_t,
                name: Rc::from("append"),
                desc: Rc::from("(Ljava/lang/String;)Ljava/lang/StringBuilder;"),
                is_std_box_value_of: false,
            })
            .clone()
    }

    fn sb_ext_app_char(&self, sb_t: TypeId) -> CanonMethod {
        self.sb_ext_app_char
            .get_or_init(|| CanonMethod::External {
                class: sb_t,
                name: Rc::from("append"),
                desc: Rc::from("(C)Ljava/lang/StringBuilder;"),
                is_std_box_value_of: false,
            })
            .clone()
    }

    fn sb_ext_app_obj(&self, sb_t: TypeId) -> CanonMethod {
        self.sb_ext_app_obj
            .get_or_init(|| CanonMethod::External {
                class: sb_t,
                name: Rc::from("append"),
                desc: Rc::from("(Ljava/lang/Object;)Ljava/lang/StringBuilder;"),
                is_std_box_value_of: false,
            })
            .clone()
    }

    fn sb_ext_to_str(&self, sb_t: TypeId) -> CanonMethod {
        self.sb_ext_to_str
            .get_or_init(|| CanonMethod::External {
                class: sb_t,
                name: Rc::from("toString"),
                desc: Rc::from("()Ljava/lang/String;"),
                is_std_box_value_of: false,
            })
            .clone()
    }

    fn sb_resolved_init_str(&self, program: &Program<'_>, sb_ty: TypeId) -> CanonMethod {
        self.sb_resolved_init_str
            .get_or_init(|| {
                program
                    .symbols()
                    .lookup_proto_desc("(Ljava/lang/String;)V")
                    .and_then(|p| program.symbols().lookup_method(sb_ty, "<init>", p))
                    .map_or_else(
                        || CanonMethod::External {
                            class: sb_ty,
                            name: Rc::from("<init>"),
                            desc: Rc::from("(Ljava/lang/String;)V"),
                            is_std_box_value_of: false,
                        },
                        |mid| self.resolve_method_id(program, mid, InvokeKind::Direct).0,
                    )
            })
            .clone()
    }

    fn sb_resolved_init_empty(&self, program: &Program<'_>, sb_ty: TypeId) -> CanonMethod {
        self.sb_resolved_init_empty
            .get_or_init(|| {
                program
                    .symbols()
                    .lookup_proto_desc("()V")
                    .and_then(|p| program.symbols().lookup_method(sb_ty, "<init>", p))
                    .map_or_else(
                        || self.sb_ext_init_empty(sb_ty),
                        |mid| self.resolve_method_id(program, mid, InvokeKind::Direct).0,
                    )
            })
            .clone()
    }

    fn sb_resolved_app_str(&self, program: &Program<'_>, sb_ty: TypeId) -> CanonMethod {
        self.sb_resolved_app_str
            .get_or_init(|| {
                program
                    .symbols()
                    .lookup_proto_desc("(Ljava/lang/String;)Ljava/lang/StringBuilder;")
                    .and_then(|p| program.symbols().lookup_method(sb_ty, "append", p))
                    .map_or_else(
                        || self.sb_ext_app_str(sb_ty),
                        |mid| self.resolve_method_id(program, mid, InvokeKind::Virtual).0,
                    )
            })
            .clone()
    }

    fn str_resolved_value_of_obj(&self, program: &Program<'_>) -> Option<CanonMethod> {
        self.str_resolved_value_of_obj
            .get_or_init(|| {
                self.str_ty.map(|st| {
                    program
                        .symbols()
                        .lookup_proto_desc("(Ljava/lang/Object;)Ljava/lang/String;")
                        .and_then(|p| program.symbols().lookup_method(st, "valueOf", p))
                        .map_or_else(
                            || CanonMethod::External {
                                class: st,
                                name: Rc::from("valueOf"),
                                desc: Rc::from("(Ljava/lang/Object;)Ljava/lang/String;"),
                                is_std_box_value_of: false,
                            },
                            |mid| self.resolve_method_id(program, mid, InvokeKind::Static).0,
                        )
                })
            })
            .clone()
    }
}

thread_local! {
    static CANON_CACHE: RefCell<Option<(ProgramKey, CanonCache)>> = const { RefCell::new(None) };
}

/// Clears the current thread's canonicalisation resolution cache.
#[allow(
    dead_code,
    reason = "exposed for clean teardown of the thread-local canonicalisation cache"
)]
pub fn clear_canon_cache() {
    CANON_CACHE.with(|cell| {
        if let Ok(mut slot) = cell.try_borrow_mut() {
            *slot = None;
        }
    });
    crate::kotlin::expr::clear_kotlin_method_index();
}

fn with_canon_cache<R>(program: &Program<'_>, f: impl FnOnce(&CanonCache) -> R) -> R {
    let key = ProgramKey::of(program);
    CANON_CACHE.with(|cell| {
        let Ok(mut slot) = cell.try_borrow_mut() else {
            let local = CanonCache::new(program);
            return f(&local);
        };
        let need_reset = slot.as_ref().is_none_or(|(k, _)| *k != key);
        if need_reset {
            *slot = Some((key, CanonCache::new(program)));
        }
        if let Some((_, cache)) = slot.as_ref() {
            f(cache)
        } else {
            let local = CanonCache::new(program);
            f(&local)
        }
    })
}

/// Canonicalises `ir` under all exact rules of `docs/VERIFY.md` §3.
pub(crate) fn canonicalise(
    ir: &MethodIr,
    ctx: &CanonCtx<'_>,
    fuel: &mut Fuel,
) -> Result<CanonIr, CanonError> {
    with_canon_cache(ctx.program, |cache| {
        let mut c = lower_to_canon(ir, ctx, cache, fuel)?;
        let mut indices_clean = true;
        if ctx.is_clinit
            && canonicalise_enum_entries_values_copy(&mut c, ctx, cache, fuel)
                .ok_or(CanonError::Budget)?
        {
            indices_clean = false;
        }
        let is_ctor = ctx
            .program
            .symbols()
            .get_method(ir.method)
            .and_then(|ms| ctx.program.symbols().get_string(ms.name))
            == Some("<init>");
        // Accessor / forwarder inlining up to depth 8 (§3.9).
        if inline_accessors(&mut c, ctx, cache, is_ctor, fuel).ok_or(CanonError::Budget)? {
            indices_clean = false;
        }
        for _round in 0..64 {
            fuel.consume(1).map_err(|_| CanonError::Budget)?;
            let mut changed = false;
            if expand_array_ops(&mut c, ctx, cache, fuel).ok_or(CanonError::Budget)? {
                changed = true;
                indices_clean = false;
            }
            if sink_pure_new_instances(&mut c, ctx, cache, &mut indices_clean, fuel)
                .ok_or(CanonError::Budget)?
            {
                changed = true;
                indices_clean = false;
            }
            if canonicalise_string_builders(&mut c, ctx, cache, fuel).ok_or(CanonError::Budget)? {
                changed = true;
                indices_clean = false;
            }
            if canonicalise_kotlin_roles(&mut c, ctx, cache, &mut indices_clean, fuel)
                .ok_or(CanonError::Budget)?
            {
                changed = true;
                indices_clean = false;
            }
            if canonicalise_null_checks(&mut c, ctx, cache, &mut indices_clean, fuel)
                .ok_or(CanonError::Budget)?
            {
                changed = true;
                indices_clean = false;
            }
            if eliminate_safe_casts(&mut c, ctx, cache, &mut indices_clean, fuel)
                .ok_or(CanonError::Budget)?
            {
                changed = true;
                indices_clean = false;
            }
            if canonicalise_arithmetic(&mut c, fuel).ok_or(CanonError::Budget)? {
                changed = true;
                indices_clean = false;
            }
            if canonicalise_conditions(&mut c, ctx, cache, &mut indices_clean, fuel)
                .ok_or(CanonError::Budget)?
            {
                changed = true;
                indices_clean = false;
            }
            if canonicalise_switches(&mut c, ctx, &mut indices_clean, fuel)
                .ok_or(CanonError::Budget)?
            {
                changed = true;
                indices_clean = false;
            }
            if canonicalise_field_accesses(&mut c, ctx, cache, is_ctor, &mut indices_clean, fuel)
                .ok_or(CanonError::Budget)?
            {
                changed = true;
                indices_clean = false;
            }
            if canonicalise_catches_and_monitors(&mut c, ctx, &mut indices_clean, fuel)
                .ok_or(CanonError::Budget)?
            {
                changed = true;
                indices_clean = false;
            }
            if eliminate_dead_code(&mut c, fuel).ok_or(CanonError::Budget)? {
                changed = true;
                indices_clean = false;
            }
            if simplify_cfg(&mut c, &mut indices_clean, fuel).ok_or(CanonError::Budget)? {
                changed = true;
                indices_clean = false;
            }
            if !changed {
                break;
            }
        }
        if split_try_blocks(&mut c, fuel).ok_or(CanonError::Budget)? {
            indices_clean = false;
            for _round in 0..64 {
                if !simplify_cfg(&mut c, &mut indices_clean, fuel).ok_or(CanonError::Budget)? {
                    break;
                }
                indices_clean = false;
            }
        }
        c.ensure_indices(&mut indices_clean, fuel)
            .ok_or(CanonError::Budget)?;
        Ok(c)
    })
}

/// Runs the control-flow rules of [`canonicalise`] again until nothing changes: the Kotlin
/// comparison removes checks and casts after it (§3.7, §3.10), which can leave a block empty or
/// a block of a `try` with nothing that can throw.
pub(crate) fn settle_cfg(c: &mut CanonIr, ctx: &CanonCtx<'_>, fuel: &mut Fuel) -> Option<()> {
    let mut indices_clean = false;
    for _round in 0..64 {
        fuel.consume(1).ok()?;
        let mut changed = canonicalise_catches_and_monitors(c, ctx, &mut indices_clean, fuel)?;
        indices_clean &= !changed;
        if eliminate_dead_code(c, fuel)? {
            changed = true;
            indices_clean = false;
        }
        if simplify_cfg(c, &mut indices_clean, fuel)? {
            changed = true;
            indices_clean = false;
        }
        if !changed {
            break;
        }
    }
    c.ensure_indices(&mut indices_clean, fuel)
}

/// Resolves a method target under §3.8 using `cache`.
fn resolve_method_target_cached(
    program: &Program<'_>,
    cache: &CanonCache,
    target: InvokeTarget,
    kind: InvokeKind,
    ir: &MethodIr,
) -> (CanonMethod, CanonInvokeKind) {
    match target {
        InvokeTarget::Method(m) => cache.resolve_method_id(program, m, kind),
        InvokeTarget::Polymorphic { method, proto } => {
            let (inner, c_kind) = cache.resolve_method_id(program, method, kind);
            (
                CanonMethod::Polymorphic {
                    method: Box::new(inner),
                    proto,
                },
                c_kind,
            )
        }
        InvokeTarget::CallSite(cs) => (
            CanonMethod::CallSite(cs),
            match kind {
                InvokeKind::Virtual => CanonInvokeKind::Virtual,
                InvokeKind::Super => CanonInvokeKind::Super,
                InvokeKind::Direct => CanonInvokeKind::Direct,
                InvokeKind::Static => CanonInvokeKind::Static,
                InvokeKind::Interface => CanonInvokeKind::Interface,
                InvokeKind::Polymorphic => CanonInvokeKind::Polymorphic,
                InvokeKind::Custom => CanonInvokeKind::Custom,
            },
        ),
        InvokeTarget::Extern(eid) => {
            let c_kind = match kind {
                InvokeKind::Virtual => CanonInvokeKind::Virtual,
                InvokeKind::Super => CanonInvokeKind::Super,
                InvokeKind::Direct => CanonInvokeKind::Direct,
                InvokeKind::Static => CanonInvokeKind::Static,
                InvokeKind::Interface => CanonInvokeKind::Interface,
                InvokeKind::Polymorphic => CanonInvokeKind::Polymorphic,
                InvokeKind::Custom => CanonInvokeKind::Custom,
            };
            let c_method = if let Some(em) = ir.extern_method(eid) {
                let is_box =
                    is_std_box_value_of(program.symbols(), em.class, &em.name, &em.descriptor);
                CanonMethod::External {
                    class: if kind == InvokeKind::Interface {
                        root_super_interface_decl(program, em.class, &em.name, &em.descriptor)
                    } else {
                        em.class
                    },
                    name: Rc::from(&*em.name),
                    desc: Rc::from(&*em.descriptor),
                    is_std_box_value_of: is_box,
                }
            } else {
                CanonMethod::Raw(MethodId(u32::MAX))
            };
            (c_method, c_kind)
        }
    }
}

/// §3.8: For an `invoke-interface` targeting an interface `decl_ty`, walk its super-interfaces
/// to find a unique highest super-interface declaring `(name, desc)` (e.g. `List.iterator()` and
/// `Set.iterator()` both canonicalise to `Iterable.iterator()`). Dynamic dispatch on any receiver
/// implementing `decl_ty` is identical.
fn root_super_interface_decl(
    program: &Program<'_>,
    decl_ty: TypeId,
    name: &str,
    desc: &str,
) -> TypeId {
    let symbols = program.symbols();
    let Some(start) = program.class_decl(decl_ty) else {
        return decl_ty;
    };
    if !start.access.is_interface() {
        return decl_ty;
    }
    let has_method = |ty: TypeId| -> bool {
        if let Some(cls) = program.class(ty) {
            return cls.methods.iter().any(|md| {
                symbols.get_method(md.id).is_some_and(|ms| {
                    symbols.get_string(ms.name) == Some(name)
                        && symbols.proto_descriptor(ms.proto) == desc
                })
            });
        }
        program
            .framework_methods(ty, name)
            .iter()
            .any(|fm| &*fm.descriptor == desc)
    };
    let mut visited = BTreeSet::new();
    let mut stack = vec![decl_ty];
    let mut matching = Vec::new();
    while let Some(ty) = stack.pop() {
        if !visited.insert(ty) {
            continue;
        }
        if has_method(ty) {
            matching.push(ty);
        }
        if let Some(cls) = program.class_decl(ty) {
            for &iface in &cls.interfaces {
                stack.push(iface);
            }
        }
    }
    // Find maximal (highest) interfaces in `matching`: those with no strict super-interface in `matching`.
    let roots: Vec<TypeId> = matching
        .iter()
        .copied()
        .filter(|&cand| {
            !matching
                .iter()
                .any(|&other| other != cand && program.is_subtype(cand, other) == Subtype::Yes)
        })
        .collect();
    if let [only] = roots.as_slice() {
        *only
    } else {
        decl_ty
    }
}

fn resolve_method_id_uncached(
    program: &Program<'_>,
    m: MethodId,
    kind: InvokeKind,
    c_kind: &mut CanonInvokeKind,
) -> CanonMethod {
    let symbols = program.symbols();
    if let Some((cid, def_idx)) = program.resolve_method_def(m, kind) {
        let cls = program.class_by_id(cid);
        if let Some(md) = cls.methods.get(def_idx) {
            if md.access.is_private()
                && !md.access.is_constructor()
                && matches!(kind, InvokeKind::Direct | InvokeKind::Virtual)
            {
                *c_kind = CanonInvokeKind::PrivateSelf;
            }
            return CanonMethod::Defined(md.id);
        }
    }
    if let Some((decl_ty, decl)) = program.resolve_method_decl(m, kind) {
        if decl.access.is_private()
            && !decl.access.is_constructor()
            && matches!(kind, InvokeKind::Direct | InvokeKind::Virtual)
        {
            *c_kind = CanonInvokeKind::PrivateSelf;
        }
        if let Some(msym) = symbols.get_method(m) {
            let name = symbols.get_string(msym.name).unwrap_or("");
            let desc = symbols.proto_descriptor(msym.proto);
            let canon_ty = if kind == InvokeKind::Interface {
                root_super_interface_decl(program, decl_ty, name, &desc)
            } else {
                decl_ty
            };
            let is_box = is_std_box_value_of(symbols, canon_ty, name, &desc);
            return CanonMethod::External {
                class: canon_ty,
                name: Rc::from(name),
                desc: Rc::from(desc),
                is_std_box_value_of: is_box,
            };
        }
    }
    if let Some(msym) = symbols.get_method(m) {
        let name = symbols.get_string(msym.name).unwrap_or("");
        let desc = symbols.proto_descriptor(msym.proto);
        let is_box = is_std_box_value_of(symbols, msym.class, name, &desc);
        return CanonMethod::External {
            class: msym.class,
            name: Rc::from(name),
            desc: Rc::from(desc),
            is_std_box_value_of: is_box,
        };
    }
    CanonMethod::Raw(m)
}

/// Resolves a field target under §3.8 using `cache`.
fn resolve_field_target_cached(
    program: &Program<'_>,
    cache: &CanonCache,
    target: FieldTarget,
    ir: &MethodIr,
) -> CanonField {
    match target {
        FieldTarget::Field(f) => cache.resolve_field_id(program, f),
        FieldTarget::Extern(efid) => {
            if let Some(ef) = ir.extern_field(efid) {
                CanonField::External {
                    class: ef.class,
                    name: Rc::from(&*ef.name),
                    desc: Rc::from(&*ef.descriptor),
                }
            } else {
                CanonField::Raw(FieldId(u32::MAX))
            }
        }
    }
}

fn resolve_field_id_uncached(program: &Program<'_>, f: FieldId) -> CanonField {
    let symbols = program.symbols();
    if let Some((cid, def_idx)) = program.resolve_field_def(f) {
        if let Some(fd) = program.class_by_id(cid).fields.get(def_idx) {
            return CanonField::Defined(fd.id);
        }
    }
    if let Some((decl_ty, _decl)) = program.resolve_field_decl(f) {
        if let Some(fsym) = symbols.get_field(f) {
            let name = symbols.get_string(fsym.name).unwrap_or("");
            return CanonField::External {
                class: decl_ty,
                name: Rc::from(name),
                desc: Rc::from(symbols.type_desc(fsym.ty)),
            };
        }
    }
    if let Some(fsym) = symbols.get_field(f) {
        let name = symbols.get_string(fsym.name).unwrap_or("");
        return CanonField::External {
            class: fsym.class,
            name: Rc::from(name),
            desc: Rc::from(symbols.type_desc(fsym.ty)),
        };
    }
    CanonField::Raw(f)
}

/// Translates a [`MethodIr`] into an initial [`CanonIr`], inlining constants (§3.4) and
/// resolving member ids (§3.8).
fn lower_to_canon(
    ir: &MethodIr,
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    fuel: &mut Fuel,
) -> Result<CanonIr, CanonError> {
    if ir.blocks.is_empty() {
        return Err(CanonError::InvalidIr("empty MethodIr blocks"));
    }
    if ir.entry.index() >= ir.blocks.len() {
        return Err(CanonError::InvalidIr("entry block out of range"));
    }
    let n_blocks = ir.blocks.len();
    for blk in &ir.blocks {
        fuel.consume(1).map_err(|_| CanonError::Budget)?;
        match blk.term {
            Terminator::Goto(t) if t.index() >= n_blocks => {
                return Err(CanonError::InvalidIr("goto target out of range"));
            }
            Terminator::If { then_, else_, .. }
                if then_.index() >= n_blocks || else_.index() >= n_blocks =>
            {
                return Err(CanonError::InvalidIr("if target out of range"));
            }
            Terminator::Switch { table, default, .. } => {
                if default.index() >= n_blocks {
                    return Err(CanonError::InvalidIr("switch default out of range"));
                }
                if let Some(st) = ir.switch_table(table) {
                    if st.cases.iter().any(|sc| sc.target.index() >= n_blocks) {
                        return Err(CanonError::InvalidIr("switch case target out of range"));
                    }
                }
            }
            _ => {}
        }
        if blk.catches.iter().any(|c| c.handler.index() >= n_blocks) {
            return Err(CanonError::InvalidIr("catch handler out of range"));
        }
    }
    let symbols = ctx.program.symbols();
    let throwable = ctx.program.throwable_type();
    let n_vals = ir.values.len();
    fuel.consume(n_vals as u64 + ir.insts.len() as u64)
        .map_err(|_| CanonError::Budget)?;

    // Collect constant definitions (§3.4).
    let mut consts: Vec<Option<CanonConst>> = vec![None; n_vals];
    for inst in &ir.insts {
        if let Op::Const { dst, value } = inst.op {
            let cc = match value {
                ConstValue::I32(x) => CanonConst::I32(x),
                ConstValue::I64(x) => CanonConst::I64(x),
                ConstValue::String(_) | ConstValue::Text(_) => {
                    let units: Rc<[u16]> = ir
                        .const_string(symbols, dst)
                        .map_or_else(|| Rc::from([]), |c| Rc::from(c.as_ref()));
                    CanonConst::Str(units)
                }
                ConstValue::Class(ty) => CanonConst::Class(ty),
                ConstValue::MethodHandle(mh) => CanonConst::MethodHandle(mh),
                ConstValue::MethodType(p) => CanonConst::MethodType(p),
            };
            if let Some(slot) = consts.get_mut(dst.index()) {
                *slot = Some(cc);
            }
        }
    }

    let op_of = |v: ValueId| -> CanonOperand {
        if let Some(Some(c)) = consts.get(v.index()) {
            CanonOperand::Const(c.clone())
        } else {
            CanonOperand::Val(CanonValueId(v.0))
        }
    };

    // Determine value types for §3.7.
    let mut value_types: Vec<Option<TypeId>> = vec![None; n_vals];
    if let Some(vt) = ctx.value_types {
        for (i, &t) in vt.iter().enumerate() {
            if let Some(slot) = value_types.get_mut(i) {
                *slot = t;
            }
        }
    } else {
        for (i, v) in ir.values.iter().enumerate() {
            if let TypeHint::Exact(ty) = v.hint {
                if let Some(slot) = value_types.get_mut(i) {
                    *slot = Some(ty);
                }
            }
        }
        // If there is a CheckCast on a non-Exact ref, lazily run `dexrs_types::infer`.
        let needs_infer = ir.insts.iter().any(|inst| {
            if let Op::CheckCast { obj, ty, .. } = inst.op {
                if consts.get(obj.index()).and_then(|c| c.as_ref()).is_some() {
                    return false;
                }
                match value_types.get(obj.index()).copied().flatten() {
                    Some(t) if t == ty || ctx.program.is_subtype(t, ty) == Subtype::Yes => false,
                    Some(_) => false,
                    None => true,
                }
            } else {
                false
            }
        });
        if needs_infer {
            let sigs = dexrs_types::UnitSignatures::new();
            let decl = dexrs_types::DeclaredTypes::of_method(ir, ctx.program, &sigs);
            let table = dexrs_types::infer(ir, ctx.program, &decl, &sigs, fuel);
            if !table.budget_exhausted() {
                for (i, slot) in value_types.iter_mut().enumerate().take(n_vals) {
                    if slot.is_none() {
                        if let Some(erased) =
                            erase_inferred_type(symbols, table.value(ValueId(i as u32)))
                        {
                            *slot = Some(erased);
                        }
                    }
                }
            }
        }
    }

    let mut blocks = Vec::with_capacity(ir.blocks.len());
    for (bi, blk) in ir.blocks.iter().enumerate() {
        let bid = BlockId(bi as u32);
        let mut phis = Vec::new();
        let mut exception = None;
        let mut insts = Vec::new();
        for &iid in &blk.insts {
            let Some(inst) = ir.inst(iid) else { continue };
            let prov_opt = ctx
                .inst_provs
                .and_then(|p| p.get(iid.index()).copied().flatten());
            let prov = CanonProv::from_opt(prov_opt, bid, inst.at);
            match inst.op {
                Op::Const { .. } => {}
                Op::Phi { dst, args } => {
                    let c_args = ir.operands_of(args).iter().map(|&v| op_of(v)).collect();
                    phis.push(CanonPhi {
                        dst: CanonValueId(dst.0),
                        args: c_args,
                    });
                }
                Op::Exception { dst } => {
                    exception = Some(CanonValueId(dst.0));
                }
                Op::Unary { dst, op, src } => {
                    insts.push(CanonInst {
                        op: CanonOp::Unary {
                            dst: CanonValueId(dst.0),
                            op,
                            src: op_of(src),
                        },
                        prov,
                    });
                }
                Op::Binary {
                    dst,
                    op,
                    kind,
                    lhs,
                    rhs,
                } => {
                    insts.push(CanonInst {
                        op: CanonOp::Binary {
                            dst: CanonValueId(dst.0),
                            op,
                            kind,
                            lhs: op_of(lhs),
                            rhs: op_of(rhs),
                        },
                        prov,
                    });
                }
                Op::Compare { dst, op, lhs, rhs } => {
                    insts.push(CanonInst {
                        op: CanonOp::Compare {
                            dst: CanonValueId(dst.0),
                            op,
                            lhs: op_of(lhs),
                            rhs: op_of(rhs),
                        },
                        prov,
                    });
                }
                Op::InstanceOf { dst, obj, ty } => {
                    insts.push(CanonInst {
                        op: CanonOp::InstanceOf {
                            dst: CanonValueId(dst.0),
                            obj: op_of(obj),
                            ty,
                        },
                        prov,
                    });
                }
                Op::CheckCast { dst, obj, ty } => {
                    insts.push(CanonInst {
                        op: CanonOp::CheckCast {
                            dst: CanonValueId(dst.0),
                            obj: op_of(obj),
                            ty,
                        },
                        prov,
                    });
                }
                Op::ArrayLength { dst, array } => {
                    insts.push(CanonInst {
                        op: CanonOp::ArrayLength {
                            dst: CanonValueId(dst.0),
                            array: op_of(array),
                        },
                        prov,
                    });
                }
                Op::NewInstance { dst, ty } => {
                    insts.push(CanonInst {
                        op: CanonOp::NewInstance {
                            dst: CanonValueId(dst.0),
                            ty,
                        },
                        prov,
                    });
                }
                Op::NewArray { dst, ty, len } => {
                    insts.push(CanonInst {
                        op: CanonOp::NewArray {
                            dst: CanonValueId(dst.0),
                            ty,
                            len: op_of(len),
                        },
                        prov,
                    });
                }
                Op::FilledNewArray { dst, ty, elems } => {
                    let c_elems = ir.operands_of(elems).iter().map(|&v| op_of(v)).collect();
                    insts.push(CanonInst {
                        op: CanonOp::FilledNewArray {
                            dst: dst.map(|d| CanonValueId(d.0)),
                            ty,
                            elems: c_elems,
                        },
                        prov,
                    });
                }
                Op::FillArrayData { array, data } => {
                    if let Some(ad) = ir.array_data_at(data) {
                        insts.push(CanonInst {
                            op: CanonOp::FillArrayData {
                                array: op_of(array),
                                data: ad.clone(),
                            },
                            prov,
                        });
                    }
                }
                Op::ArrayGet {
                    dst,
                    kind,
                    array,
                    index,
                } => {
                    insts.push(CanonInst {
                        op: CanonOp::ArrayGet {
                            dst: CanonValueId(dst.0),
                            kind,
                            array: op_of(array),
                            index: op_of(index),
                        },
                        prov,
                    });
                }
                Op::ArrayPut {
                    kind,
                    array,
                    index,
                    value,
                } => {
                    insts.push(CanonInst {
                        op: CanonOp::ArrayPut {
                            kind,
                            array: op_of(array),
                            index: op_of(index),
                            value: op_of(value),
                        },
                        prov,
                    });
                }
                Op::InstanceGet {
                    dst,
                    kind,
                    obj,
                    field,
                } => {
                    insts.push(CanonInst {
                        op: CanonOp::InstanceGet {
                            dst: CanonValueId(dst.0),
                            kind,
                            obj: op_of(obj),
                            field: cache.resolve_field_id(ctx.program, field),
                        },
                        prov,
                    });
                }
                Op::InstancePut {
                    kind,
                    obj,
                    field,
                    value,
                } => {
                    insts.push(CanonInst {
                        op: CanonOp::InstancePut {
                            kind,
                            obj: op_of(obj),
                            field: cache.resolve_field_id(ctx.program, field),
                            value: op_of(value),
                        },
                        prov,
                    });
                }
                Op::StaticGet { dst, kind, field } => {
                    insts.push(CanonInst {
                        op: CanonOp::StaticGet {
                            dst: CanonValueId(dst.0),
                            kind,
                            field: resolve_field_target_cached(ctx.program, cache, field, ir),
                        },
                        prov,
                    });
                }
                Op::StaticPut { kind, field, value } => {
                    insts.push(CanonInst {
                        op: CanonOp::StaticPut {
                            kind,
                            field: cache.resolve_field_id(ctx.program, field),
                            value: op_of(value),
                        },
                        prov,
                    });
                }
                Op::Invoke {
                    dst,
                    kind,
                    target,
                    args,
                } => {
                    let c_args: Vec<CanonOperand> =
                        ir.operands_of(args).iter().map(|&v| op_of(v)).collect();
                    if let InvokeTarget::Extern(eid) = target {
                        if let Some(em) = ir.extern_method(eid) {
                            if em.name.starts_with("dexrs$verify$") {
                                let pseudo_op = match &*em.name {
                                    PSEUDO_CONT_OF => dst.and_then(|d| {
                                        if let Some(cont_ty) = ctx.kotlin.and_then(|kp| {
                                            kp.runtime()
                                                .types(dexrs_kotlin::RuntimeRole::Continuation)
                                                .first()
                                                .copied()
                                        }) {
                                            if let Some(slot) = value_types.get_mut(d.0 as usize) {
                                                *slot = Some(cont_ty);
                                            }
                                        }
                                        c_args.first().cloned().map(|completion| {
                                            CanonOp::ContinuationOf {
                                                dst: CanonValueId(d.0),
                                                completion,
                                            }
                                        })
                                    }),
                                    PSEUDO_COROUTINE_SUSPENDED => {
                                        dst.map(|d| CanonOp::CoroutineSuspended {
                                            dst: CanonValueId(d.0),
                                        })
                                    }
                                    PSEUDO_COMPOSE_MARKER => dst.map(|d| CanonOp::ComposeMarker {
                                        dst: CanonValueId(d.0),
                                    }),
                                    PSEUDO_REMEMBER_KEYS => Some(CanonOp::RememberKeys {
                                        keys: c_args.clone(),
                                    }),
                                    PSEUDO_MOVABLE_KEYS => Some(CanonOp::MovableKeys {
                                        keys: c_args.clone(),
                                    }),
                                    PSEUDO_COMPOSABLE_LAMBDA => {
                                        // First arg is `CanonConst::Class(ty)`, remaining are captures.
                                        if let Some(CanonOperand::Const(CanonConst::Class(class))) =
                                            c_args.first()
                                        {
                                            Some(CanonOp::ComposableLambda {
                                                dst: dst.map(|d| CanonValueId(d.0)),
                                                class: *class,
                                                captures: c_args
                                                    .get(1..)
                                                    .unwrap_or_default()
                                                    .to_vec(),
                                            })
                                        } else {
                                            None
                                        }
                                    }
                                    _ => None,
                                };
                                if let Some(op) = pseudo_op {
                                    insts.push(CanonInst { op, prov });
                                    continue;
                                }
                            }
                        }
                    }
                    let (c_target, c_kind) =
                        resolve_method_target_cached(ctx.program, cache, target, kind, ir);
                    insts.push(CanonInst {
                        op: CanonOp::Invoke {
                            dst: dst.map(|d| CanonValueId(d.0)),
                            kind: c_kind,
                            target: c_target,
                            args: c_args,
                        },
                        prov,
                    });
                }
                Op::MonitorEnter { obj } => {
                    insts.push(CanonInst {
                        op: CanonOp::MonitorEnter { obj: op_of(obj) },
                        prov,
                    });
                }
                Op::MonitorExit { obj } => {
                    insts.push(CanonInst {
                        op: CanonOp::MonitorExit { obj: op_of(obj) },
                        prov,
                    });
                }
            }
        }
        let term = match blk.term {
            Terminator::Goto(t) => CanonTerm::Goto(CanonBlockId(t.0)),
            Terminator::If {
                cond,
                lhs,
                rhs,
                then_,
                else_,
            } => CanonTerm::If {
                pred: CanonPred::Int(cond),
                lhs: op_of(lhs),
                rhs: match rhs {
                    Some(r) => op_of(r),
                    None => CanonOperand::Const(CanonConst::I32(0)),
                },
                then_: CanonBlockId(then_.0),
                else_: CanonBlockId(else_.0),
            },
            Terminator::Switch {
                key,
                table,
                default,
            } => {
                let mut cases = BTreeMap::new();
                if let Some(st) = ir.switch_table(table) {
                    for sc in &st.cases {
                        cases.insert(sc.key, CanonBlockId(sc.target.0));
                    }
                }
                CanonTerm::Switch {
                    key: op_of(key),
                    cases,
                    default: CanonBlockId(default.0),
                }
            }
            Terminator::Return(v) => CanonTerm::Return(v.map(op_of)),
            Terminator::Throw(v) => CanonTerm::Throw(op_of(v)),
            Terminator::Unreachable => CanonTerm::Return(None),
        };
        let catches = blk
            .catches
            .iter()
            .map(|c| CanonCatch {
                ty: c.ty.filter(|&t| t != throwable),
                handler: CanonBlockId(c.handler.0),
            })
            .collect();
        let preds = blk
            .preds
            .iter()
            .map(|p| CanonPredEdge {
                block: CanonBlockId(p.block.0),
                is_catch: p.edge.is_catch(),
            })
            .collect();
        let term_prov_opt = ctx.term_provs.and_then(|p| p.get(bi).copied().flatten());
        let term_prov = CanonProv::from_opt(term_prov_opt, bid, blk.term_at.unwrap_or(blk.start));
        blocks.push(CanonBlock {
            phis,
            exception,
            insts,
            term,
            term_prov,
            catches,
            preds,
        });
    }

    let params = ir.params.iter().map(|v| CanonValueId(v.0)).collect();
    let mut c = CanonIr {
        entry: CanonBlockId(ir.entry.0),
        params,
        blocks,
        value_count: n_vals,
        def_block: Vec::new(),
        def_is_entry: Vec::new(),
        value_types,
    };
    c.rebuild_indices_fueled(fuel).ok_or(CanonError::Budget)?;
    Ok(c)
}

fn erase_inferred_type(symbols: &dexrs_model::Symbols, ty: &dexrs_types::Type) -> Option<TypeId> {
    match ty {
        dexrs_types::Type::Class { ty, .. } => Some(*ty),
        dexrs_types::Type::Array(inner) => {
            let elem = erase_inferred_type(symbols, inner)?;
            symbols.array_of(elem).or_else(|| {
                let d = format!("[{}", symbols.type_desc(elem));
                symbols.lookup_type(&d)
            })
        }
        dexrs_types::Type::Prim(p) => symbols.lookup_type(crate::java::prim_desc(*p)),
        _ => None,
    }
}

/// Replaces every occurrence of `Val(from)` with `to` throughout `c`.
fn replace_all_uses(
    c: &mut CanonIr,
    from: CanonValueId,
    to: &CanonOperand,
    fuel: &mut Fuel,
) -> Option<()> {
    let replace = |op: &mut CanonOperand| {
        if matches!(op, CanonOperand::Val(v) if *v == from) {
            *op = to.clone();
        }
    };
    for blk in &mut c.blocks {
        fuel.consume(1u64.saturating_add(blk.insts.len() as u64))
            .ok()?;
        for phi in &mut blk.phis {
            for a in &mut phi.args {
                replace(a);
            }
        }
        for inst in &mut blk.insts {
            inst.op.for_each_operand_mut(replace);
        }
        blk.term.for_each_operand_mut(replace);
    }
    Some(())
}

/// Resolves transitive chains in `raw_map` and applies all replacements in a single fueled pass
/// over `c`.
fn replace_uses_map(
    c: &mut CanonIr,
    raw_map: &BTreeMap<CanonValueId, CanonOperand>,
    fuel: &mut Fuel,
) -> Option<()> {
    if raw_map.is_empty() {
        return Some(());
    }
    let mut resolved: BTreeMap<CanonValueId, CanonOperand> = BTreeMap::new();
    let max_hops = raw_map.len();
    for (&from, init_to) in raw_map {
        fuel.consume(1).ok()?;
        let mut cur = init_to.clone();
        let mut hops = 0usize;
        while let CanonOperand::Val(v) = &cur {
            if hops >= max_hops {
                break;
            }
            if let Some(next) = raw_map.get(v) {
                fuel.consume(1).ok()?;
                cur = next.clone();
                hops += 1;
            } else {
                break;
            }
        }
        resolved.insert(from, cur);
    }
    let replace = |op: &mut CanonOperand| {
        if let CanonOperand::Val(v) = op {
            if let Some(target) = resolved.get(v) {
                *op = target.clone();
            }
        }
    };
    for blk in &mut c.blocks {
        fuel.consume(1u64.saturating_add(blk.insts.len() as u64))
            .ok()?;
        for phi in &mut blk.phis {
            for a in &mut phi.args {
                replace(a);
            }
        }
        for inst in &mut blk.insts {
            inst.op.for_each_operand_mut(replace);
        }
        blk.term.for_each_operand_mut(replace);
    }
    Some(())
}

/// Counts uses of every `CanonValueId` across `c`, charging `fuel`.
fn count_uses(c: &CanonIr, fuel: &mut Fuel) -> Option<Vec<u32>> {
    let mut uses = vec![0u32; c.value_count];
    let mut bump = |op: &CanonOperand| {
        if let CanonOperand::Val(v) = op {
            if let Some(slot) = uses.get_mut(v.index()) {
                *slot = slot.saturating_add(1);
            }
        }
    };
    for blk in &c.blocks {
        fuel.consume(1u64.saturating_add(blk.insts.len() as u64))
            .ok()?;
        for phi in &blk.phis {
            for a in &phi.args {
                bump(a);
            }
        }
        for inst in &blk.insts {
            inst.op.for_each_operand(&mut bump);
        }
        blk.term.for_each_operand(&mut bump);
    }
    Some(uses)
}

/// Offset distinguishing instruction-defined template values from parameter template values
/// (`0..param_count` are parameters; `ACCESSOR_LOCAL_BASE + j` is `ops[j]`'s destination).
const ACCESSOR_LOCAL_BASE: u32 = 1 << 30;

/// Maximum number of instructions in a single-block synthetic accessor/forwarder template (§3.9).
const MAX_ACCESSOR_INSTS: usize = 8;

/// Maximum total instructions inlined by [`inline_accessors`] across all depth rounds per method.
const MAX_TOTAL_INLINE_INSTS: usize = 256;

/// Accessor body shape eligible for §3.9 inlining.
#[derive(Clone)]
enum AccessorBody {
    /// Single-block sequence of `1..=MAX_ACCESSOR_INSTS` ops plus optional return value mapping.
    Seq {
        owner_ty: TypeId,
        is_static: bool,
        /// `true` iff inlining from another class cannot drop `owner_ty.<clinit>()` (either not
        /// static, `owner_ty` is init-free, or an instruction in `ops` accesses a static member
        /// or allocates `owner_ty`).
        preserves_owner_clinit: bool,
        param_count: usize,
        ops: Vec<CanonOp>,
        op_types: Vec<Option<TypeId>>,
        /// Maps parameter index `i` -> `CanonValueId(i)` and `ops[j]`'s dst ->
        /// `CanonValueId(ACCESSOR_LOCAL_BASE + j)`.
        ret: Option<CanonOperand>,
    },
}

/// Checks whether an `Invoke` is a standard primitive boxing (`Box.valueOf`) or unboxing
/// (`Box.<prim>Value` / `Number.<prim>Value`) helper.
fn is_std_box_or_unbox_invoke(
    symbols: &dexrs_model::Symbols,
    kind: CanonInvokeKind,
    target: &CanonMethod,
    args: &[CanonOperand],
) -> bool {
    if args.len() != 1 {
        return false;
    }
    let (cls_desc, name, desc_owned): (&str, &str, String) = match target {
        CanonMethod::External {
            class, name, desc, ..
        } => (symbols.type_desc(*class), name, desc.to_string()),
        CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
            let Some(ms) = symbols.get_method(*mid) else {
                return false;
            };
            let Some(mname) = symbols.get_string(ms.name) else {
                return false;
            };
            (
                symbols.type_desc(ms.class),
                mname,
                symbols.proto_descriptor(ms.proto),
            )
        }
        _ => return false,
    };
    let desc = desc_owned.as_str();
    match kind {
        CanonInvokeKind::Static => matches!(
            (cls_desc, name, desc),
            ("Ljava/lang/Boolean;", "valueOf", "(Z)Ljava/lang/Boolean;")
                | ("Ljava/lang/Byte;", "valueOf", "(B)Ljava/lang/Byte;")
                | ("Ljava/lang/Short;", "valueOf", "(S)Ljava/lang/Short;")
                | (
                    "Ljava/lang/Character;",
                    "valueOf",
                    "(C)Ljava/lang/Character;"
                )
                | ("Ljava/lang/Integer;", "valueOf", "(I)Ljava/lang/Integer;")
                | ("Ljava/lang/Long;", "valueOf", "(J)Ljava/lang/Long;")
                | ("Ljava/lang/Float;", "valueOf", "(F)Ljava/lang/Float;")
                | ("Ljava/lang/Double;", "valueOf", "(D)Ljava/lang/Double;")
        ),
        CanonInvokeKind::Virtual => matches!(
            (cls_desc, name, desc),
            ("Ljava/lang/Boolean;", "booleanValue", "()Z")
                | (
                    "Ljava/lang/Byte;" | "Ljava/lang/Number;",
                    "byteValue",
                    "()B"
                )
                | (
                    "Ljava/lang/Short;" | "Ljava/lang/Number;",
                    "shortValue",
                    "()S"
                )
                | ("Ljava/lang/Character;", "charValue", "()C")
                | (
                    "Ljava/lang/Integer;" | "Ljava/lang/Number;",
                    "intValue",
                    "()I"
                )
                | (
                    "Ljava/lang/Long;" | "Ljava/lang/Number;",
                    "longValue",
                    "()J"
                )
                | (
                    "Ljava/lang/Float;" | "Ljava/lang/Number;",
                    "floatValue",
                    "()F"
                )
                | (
                    "Ljava/lang/Double;" | "Ljava/lang/Number;",
                    "doubleValue",
                    "()D"
                )
        ),
        _ => false,
    }
}

/// Returns `true` iff `op` directly triggers JVM §5.5 class initialization of `owner_ty`
/// (static field read/write, static method call, or `new-instance` of `owner_ty`).
fn op_triggers_class_init(symbols: &dexrs_model::Symbols, op: &CanonOp, owner_ty: TypeId) -> bool {
    match op {
        CanonOp::NewInstance { ty, .. } => *ty == owner_ty,
        CanonOp::StaticGet { field, .. } | CanonOp::StaticPut { field, .. } => match field {
            CanonField::Defined(fid) | CanonField::Raw(fid) => {
                symbols.get_field(*fid).map(|fs| fs.class) == Some(owner_ty)
            }
            CanonField::External { class, .. } => *class == owner_ty,
        },
        CanonOp::Invoke {
            kind: CanonInvokeKind::Static,
            target,
            ..
        } => match target {
            CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
                symbols.get_method(*mid).map(|ms| ms.class) == Some(owner_ty)
            }
            CanonMethod::External { class, .. } => *class == owner_ty,
            _ => false,
        },
        _ => false,
    }
}

/// Whether `op` defines a value the bytecode types `boolean`: an `instance-of`, or a call or
/// field read whose declared type is `Z`.
fn op_yields_boolean(symbols: &dexrs_model::Symbols, op: &CanonOp) -> bool {
    match op {
        CanonOp::InstanceOf { .. } => true,
        CanonOp::Invoke { target, .. } => match target {
            CanonMethod::Defined(m) | CanonMethod::Raw(m) => symbols
                .get_method(*m)
                .and_then(|ms| symbols.get_proto(ms.proto))
                .is_some_and(|p| symbols.prim(p.ret) == Some(dexrs_model::Prim::Boolean)),
            CanonMethod::External { desc, .. } => desc.ends_with(")Z"),
            CanonMethod::Polymorphic { .. } | CanonMethod::CallSite(_) => false,
        },
        CanonOp::InstanceGet { field, .. } | CanonOp::StaticGet { field, .. } => match field {
            CanonField::Defined(f) | CanonField::Raw(f) => symbols
                .get_field(*f)
                .is_some_and(|fs| symbols.prim(fs.ty) == Some(dexrs_model::Prim::Boolean)),
            CanonField::External { desc, .. } => &**desc == "Z",
        },
        _ => false,
    }
}

/// Returns `true` iff `op` reads, writes or calls an instance member that `owner_ty` itself
/// declares `private`.
///
/// In a Kotlin unit such an access from another class *is* a call of a static accessor of
/// `owner_ty`: kotlinc emits no nest-mate access, so the printed `outer.f = v` compiles to
/// `Owner.access$setF$p(outer, v)`, which evaluates the operands, initialises `owner_ty`, then
/// makes the access and throws there when the receiver is `null`. An accessor whose first
/// effect is one therefore loses nothing when §3.9 inlines it: the inlined access still stands
/// for the initialisation, on both sides.
fn op_is_private_instance_access(program: &Program<'_>, op: &CanonOp, owner_ty: TypeId) -> bool {
    match op {
        CanonOp::InstanceGet {
            field: CanonField::Defined(fid),
            ..
        }
        | CanonOp::InstancePut {
            field: CanonField::Defined(fid),
            ..
        } => program
            .field_def(*fid)
            .and_then(|(cls, i)| (cls.ty == owner_ty).then(|| cls.fields.get(i))?)
            .is_some_and(|fd| !fd.is_static && fd.access.is_private()),
        CanonOp::Invoke {
            kind: CanonInvokeKind::PrivateSelf,
            target: CanonMethod::Defined(mid),
            ..
        } => program
            .method_def(*mid)
            .and_then(|(cls, i)| (cls.ty == owner_ty).then(|| cls.methods.get(i))?)
            .is_some_and(|md| !md.access.is_static() && md.access.is_private()),
        _ => false,
    }
}

/// Returns `true` iff every `<init>` constructor of `cls_ty` either delegates to another `<init>`
/// of `cls_ty` or unconditionally assigns `fid` on `this` from a non-`this` parameter before
/// invoking `super.<init>` in its entry block (with at least one direct initialising constructor).
fn field_assigned_before_super_init(
    cls_ty: TypeId,
    fid: FieldId,
    ctx: &CanonCtx<'_>,
    fuel: &mut Fuel,
) -> Option<bool> {
    let Some(cls_def) = ctx.program.class(cls_ty) else {
        return Some(false);
    };
    let symbols = ctx.program.symbols();
    let mut saw_ctor = false;
    let mut direct_inits = 0usize;
    for md in &cls_def.methods {
        if !md.access.is_constructor() || md.access.is_static() {
            continue;
        }
        saw_ctor = true;
        let Some(cir) = (ctx.reference)(md.id) else {
            return Some(false);
        };
        fuel.consume(cir.insts.len() as u64 + 1).ok()?;
        let Some(&this_v) = cir.params.first() else {
            return Some(false);
        };
        let Some(entry) = cir.blocks.get(cir.entry.index()) else {
            return Some(false);
        };
        let mut param_vals: BTreeSet<dexrs_ir::ValueId> =
            cir.params.iter().skip(1).copied().collect();
        let mut assigned = false;
        let mut saw_init_call = false;
        for &id in &entry.insts {
            let Some(inst) = cir.inst(id) else {
                return Some(false);
            };
            match &inst.op {
                Op::CheckCast { dst, obj, .. } if param_vals.contains(obj) => {
                    param_vals.insert(*dst);
                }
                Op::InstancePut {
                    obj, field, value, ..
                } if *obj == this_v && *field == fid && param_vals.contains(value) => {
                    assigned = true;
                }
                Op::Invoke {
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(target_mid),
                    args,
                    ..
                } if cir.operands_of(*args).first() == Some(&this_v)
                    && symbols
                        .get_method(*target_mid)
                        .and_then(|ms| symbols.get_string(ms.name))
                        == Some("<init>") =>
                {
                    if symbols.get_method(*target_mid).map(|ms| ms.class) == Some(cls_ty) {
                        saw_init_call = true;
                        break;
                    }
                    if !assigned {
                        return Some(false);
                    }
                    direct_inits += 1;
                    saw_init_call = true;
                    break;
                }
                _ => {}
            }
        }
        if !saw_init_call {
            return Some(false);
        }
    }
    Some(saw_ctor && direct_inits > 0)
}

/// Returns `Ok(true)` iff concrete class `cls_ty` has at least one constructor and EVERY
/// constructor of `cls_ty` unconditionally triggers `owner_ty.<clinit>()` in its entry block
/// before any instruction that invokes a method on or escapes `this` (e.g. protobuf
/// `GeneratedMessageLite.Builder` constructors calling `super(Outer.DEFAULT_INSTANCE)`).
///
/// Under JVM §5.5, any live instance `this` of `cls_ty` inside a non-`<init>` instance method
/// therefore guarantees `owner_ty.<clinit>()` has already executed.
fn class_ctors_always_init_owner(
    cls_ty: TypeId,
    owner_ty: TypeId,
    ctx: &CanonCtx<'_>,
    fuel: &mut Fuel,
) -> Result<bool, ()> {
    if let Some(uc) = ctx.unit_cache {
        if let Some(&hit) = uc.ctors_init_owner.borrow().get(&(cls_ty, owner_ty)) {
            fuel.consume(1).map_err(|_| ())?;
            return Ok(hit);
        }
    }
    let res = class_ctors_always_init_owner_uncached(cls_ty, owner_ty, ctx, fuel)?;
    if let Some(uc) = ctx.unit_cache {
        uc.ctors_init_owner
            .borrow_mut()
            .insert((cls_ty, owner_ty), res);
    }
    Ok(res)
}

fn class_ctors_always_init_owner_uncached(
    cls_ty: TypeId,
    owner_ty: TypeId,
    ctx: &CanonCtx<'_>,
    fuel: &mut Fuel,
) -> Result<bool, ()> {
    let symbols = ctx.program.symbols();
    let Some(cd) = ctx.program.class(cls_ty) else {
        return Ok(false);
    };
    if cd.access.is_interface() || cd.access.is_abstract() {
        return Ok(false);
    }
    let ctors: Vec<MethodId> = cd
        .methods
        .iter()
        .filter(|m| {
            symbols
                .get_method(m.id)
                .and_then(|ms| symbols.get_string(ms.name))
                == Some("<init>")
        })
        .map(|m| m.id)
        .collect();
    if ctors.is_empty() || ctors.len() > 16 {
        return Ok(false);
    }
    // Classify each constructor's entry block before any escaping op: either it directly triggers
    // `owner_ty.<clinit>()`, or it delegates via `this(...)` to another constructor of `cls_ty`.
    let mut direct_init: BTreeSet<MethodId> = BTreeSet::new();
    let mut delegates_to: BTreeMap<MethodId, MethodId> = BTreeMap::new();
    for &ctor in &ctors {
        fuel.consume(1).map_err(|_| ())?;
        let Some(ir) = (ctx.reference)(ctor) else {
            return Ok(false);
        };
        let Some(entry) = ir.block(ir.entry) else {
            return Ok(false);
        };
        let Some(&this_v) = ir.params.first() else {
            return Ok(false);
        };
        let mut classified = false;
        for &iid in &entry.insts {
            fuel.consume(1).map_err(|_| ())?;
            let Some(inst) = ir.inst(iid) else {
                break;
            };
            match &inst.op {
                Op::Const { .. }
                | Op::Unary { .. }
                | Op::Binary { .. }
                | Op::Compare { .. }
                | Op::CheckCast { .. }
                | Op::InstanceOf { .. } => {}
                Op::StaticGet {
                    field: FieldTarget::Field(fid),
                    ..
                } => {
                    if symbols.get_field(*fid).map(|fs| fs.class) == Some(owner_ty) {
                        direct_init.insert(ctor);
                        classified = true;
                        break;
                    }
                    // Unrelated static op before `this` escapes cannot leak `this`.
                }
                Op::StaticPut { field, .. } => {
                    if symbols.get_field(*field).map(|fs| fs.class) == Some(owner_ty) {
                        direct_init.insert(ctor);
                        classified = true;
                        break;
                    }
                }
                Op::NewInstance { ty, .. } => {
                    if *ty == owner_ty {
                        direct_init.insert(ctor);
                        classified = true;
                        break;
                    }
                }
                Op::Invoke {
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } => {
                    if symbols.get_method(*m).map(|ms| ms.class) == Some(owner_ty) {
                        direct_init.insert(ctor);
                        classified = true;
                        break;
                    }
                    if ir.operands_of(*args).contains(&this_v) {
                        break;
                    }
                }
                Op::Invoke {
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } if ir.operands_of(*args).first() == Some(&this_v)
                    && symbols.get_method(*m).is_some_and(|ms| {
                        ms.class == cls_ty && symbols.get_string(ms.name) == Some("<init>")
                    }) =>
                {
                    delegates_to.insert(ctor, *m);
                    classified = true;
                    break;
                }
                // Any other invoke / heap write could escape `this` before `owner_ty.<clinit>()`.
                _ => break,
            }
        }
        if !classified {
            return Ok(false);
        }
    }
    // Every delegating constructor must transitively reach `direct_init` without cycling.
    for &ctor in &ctors {
        let mut cur = ctor;
        let mut hops = 0usize;
        while !direct_init.contains(&cur) {
            if hops >= ctors.len() {
                return Ok(false);
            }
            let Some(&next) = delegates_to.get(&cur) else {
                return Ok(false);
            };
            cur = next;
            hops += 1;
        }
    }
    Ok(true)
}

/// Coinductively proves that `final` instance field `fid` (declared on `cls_ty`, with type
/// `fs.ty`) is ALWAYS initialized to a non-null instance of `fs.ty` across every constructor
/// call site of `cls_ty` in `program`.
///
/// Soundness requirements (all fail-closed):
/// 1. `fid` is `!static && final` on `cls_ty`.
/// 2. `cls_ty` has 1..=8 constructors, and every constructor is non-public/non-protected (or
///    `cls_ty` itself is non-public) so external code cannot invoke it with `null`.
/// 3. Every constructor of `cls_ty` stores a constructor parameter into `this.fid` in its entry
///    block (with no other write to `fid` in that constructor).
/// 4. Every call site in `program.xrefs_to_method(ctor)` (1..=32 sites total) passes either:
///    - `this` of an instance method of a subtype of `fs.ty` (base site),
///    - a fresh `NewInstance` of a subtype of `fs.ty` (base site),
///    - `this.fid` on `cls_ty` itself (recursive copy, e.g. Kotlin coroutine `create()`), or
///    - `this.outer_fid` on an enclosing class where `outer_fid` is recursively proven non-null
///      of a subtype of `fs.ty` (base site).
/// 5. At least one base site exists (well-founded induction).
fn field_proven_non_null_owner_capture(
    cls_ty: TypeId,
    fid: FieldId,
    ctx: &CanonCtx<'_>,
    depth: u8,
    visiting: &mut BTreeSet<(TypeId, FieldId)>,
    fuel: &mut Fuel,
) -> Result<bool, ()> {
    if depth == 0 {
        return Ok(false);
    }
    if let Some(uc) = ctx.unit_cache {
        if let Some(&hit) = uc.non_null_capture_field.borrow().get(&(cls_ty, fid)) {
            fuel.consume(1).map_err(|_| ())?;
            return Ok(hit);
        }
    }
    if !visiting.insert((cls_ty, fid)) {
        return Ok(false);
    }
    let res =
        field_proven_non_null_owner_capture_uncached(cls_ty, fid, ctx, depth, visiting, fuel)?;
    visiting.remove(&(cls_ty, fid));
    if visiting.is_empty() {
        if let Some(uc) = ctx.unit_cache {
            uc.non_null_capture_field
                .borrow_mut()
                .insert((cls_ty, fid), res);
        }
    }
    Ok(res)
}

fn field_proven_non_null_owner_capture_uncached(
    cls_ty: TypeId,
    fid: FieldId,
    ctx: &CanonCtx<'_>,
    depth: u8,
    visiting: &mut BTreeSet<(TypeId, FieldId)>,
    fuel: &mut Fuel,
) -> Result<bool, ()> {
    let symbols = ctx.program.symbols();
    let Some(fs) = symbols.get_field(fid) else {
        return Ok(false);
    };
    if fs.class != cls_ty || symbols.prim(fs.ty).is_some() {
        return Ok(false);
    }
    let Some(cd) = ctx.program.class(cls_ty) else {
        return Ok(false);
    };
    let is_final_inst = cd
        .fields
        .iter()
        .find(|f| f.id == fid)
        .is_some_and(|f| !f.is_static && f.access.is_final());
    if !is_final_inst {
        return Ok(false);
    }
    let target_ty = fs.ty;
    let ctors: Vec<&dexrs_model::MethodDef> = cd
        .methods
        .iter()
        .filter(|m| {
            symbols
                .get_method(m.id)
                .and_then(|ms| symbols.get_string(ms.name))
                == Some("<init>")
        })
        .collect();
    if ctors.is_empty() || ctors.len() > 8 {
        return Ok(false);
    }
    // Closed-world check: external code outside `program` must not be able to construct `cls_ty`
    // directly or via subclassing with a `null` argument.
    for md in &ctors {
        if cd.access.is_public() && (md.access.is_public() || md.access.is_protected()) {
            return Ok(false);
        }
    }
    // Map each constructor to the `args` index (1-based, since args[0] is `this`) it writes into
    // `this.fid` in its entry block.
    let mut ctor_param_idx: Vec<(MethodId, usize)> = Vec::with_capacity(ctors.len());
    for md in &ctors {
        fuel.consume(1).map_err(|_| ())?;
        let Some(ir) = (ctx.reference)(md.id) else {
            return Ok(false);
        };
        let Some(entry) = ir.block(ir.entry) else {
            return Ok(false);
        };
        let Some(&this_v) = ir.params.first() else {
            return Ok(false);
        };
        let mut found_idx: Option<usize> = None;
        for &iid in &entry.insts {
            let Some(inst) = ir.inst(iid) else {
                continue;
            };
            if let Op::InstancePut {
                obj, field, value, ..
            } = inst.op
            {
                if field == fid {
                    if obj != this_v || found_idx.is_some() {
                        return Ok(false);
                    }
                    let Some(pidx) = ir.params.iter().position(|&p| p == value) else {
                        return Ok(false);
                    };
                    if pidx == 0 {
                        return Ok(false);
                    }
                    found_idx = Some(pidx);
                }
            }
        }
        // Fail closed if any other block in the constructor also writes `fid`.
        for (bi, blk) in ir.blocks.iter().enumerate() {
            if bi == ir.entry.index() {
                continue;
            }
            for &iid in &blk.insts {
                if let Some(inst) = ir.inst(iid) {
                    if matches!(inst.op, Op::InstancePut { field, .. } if field == fid) {
                        return Ok(false);
                    }
                }
            }
        }
        let Some(pidx) = found_idx else {
            return Ok(false);
        };
        ctor_param_idx.push((md.id, pidx));
    }

    let mut total_sites = 0usize;
    let mut has_base_site = false;
    for (ctor, pidx) in ctor_param_idx {
        let sites = ctx.program.xrefs_to_method(ctor);
        total_sites = total_sites.saturating_add(sites.len());
        if total_sites > 32 {
            return Ok(false);
        }
        let mut caller_methods: BTreeSet<MethodId> = BTreeSet::new();
        for site in sites {
            caller_methods.insert(site.method);
        }
        for caller_mid in caller_methods {
            fuel.consume(1).map_err(|_| ())?;
            let Some((caller_cd, caller_idx)) = ctx.program.method_def(caller_mid) else {
                return Ok(false);
            };
            let Some(caller_md) = caller_cd.methods.get(caller_idx) else {
                return Ok(false);
            };
            let caller_is_instance = !caller_md.access.is_static();
            let Some(caller_ir) = (ctx.reference)(caller_mid) else {
                return Ok(false);
            };
            let mut saw_call = false;
            for blk in &caller_ir.blocks {
                for &iid in &blk.insts {
                    fuel.consume(1).map_err(|_| ())?;
                    let Some(inst) = caller_ir.inst(iid) else {
                        continue;
                    };
                    let Op::Invoke {
                        kind: InvokeKind::Direct,
                        target: InvokeTarget::Method(target_m),
                        args,
                        ..
                    } = &inst.op
                    else {
                        continue;
                    };
                    if *target_m != ctor {
                        continue;
                    }
                    saw_call = true;
                    let Some(&arg_v) = caller_ir.operands_of(*args).get(pidx) else {
                        return Ok(false);
                    };
                    // 1. `this` of an instance method of `target_ty` (or subtype).
                    if caller_is_instance
                        && caller_ir.params.first() == Some(&arg_v)
                        && ctx.program.is_subtype(caller_cd.ty, target_ty) == Subtype::Yes
                    {
                        has_base_site = true;
                        continue;
                    }
                    // Find defining op of `arg_v` in `caller_ir`.
                    let def_op = caller_ir.insts.iter().find_map(|ci| match &ci.op {
                        Op::NewInstance { dst, .. }
                        | Op::InstanceGet { dst, .. }
                        | Op::CheckCast { dst, .. }
                            if *dst == arg_v =>
                        {
                            Some(&ci.op)
                        }
                        _ => None,
                    });
                    match def_op {
                        Some(Op::NewInstance { ty: nt, .. })
                            if ctx.program.is_subtype(*nt, target_ty) == Subtype::Yes =>
                        {
                            has_base_site = true;
                        }
                        Some(Op::InstanceGet {
                            obj: base_obj,
                            field: f2,
                            ..
                        }) if caller_is_instance && caller_ir.params.first() == Some(base_obj) => {
                            if *f2 == fid && caller_cd.ty == cls_ty {
                                // Coinductive self-copy (e.g. coroutine `create()` cloning `this.g`).
                                continue;
                            }
                            let f2_ty_ok = symbols.get_field(*f2).is_some_and(|s| {
                                ctx.program.is_subtype(s.ty, target_ty) == Subtype::Yes
                            });
                            if !f2_ty_ok
                                || !field_proven_non_null_owner_capture(
                                    caller_cd.ty,
                                    *f2,
                                    ctx,
                                    depth - 1,
                                    visiting,
                                    fuel,
                                )?
                            {
                                return Ok(false);
                            }
                            has_base_site = true;
                        }
                        _ => return Ok(false),
                    }
                }
            }
            if !saw_call {
                return Ok(false);
            }
        }
    }
    Ok(total_sites > 0 && has_base_site)
}

/// Returns `Some(true)` iff `arg` at `(bi, ii)` is proven to be a non-null instance of `owner_ty`
/// (or a subtype), which under JVM §5.5 guarantees `owner_ty.<clinit>()` has already run before
/// this call site. Returns `None` on fuel exhaustion.
fn arg_proves_owner_initialized(
    c: &CanonIr,
    ctx: &CanonCtx<'_>,
    bi: usize,
    ii: usize,
    arg: &CanonOperand,
    owner_ty: TypeId,
    fuel: &mut Fuel,
) -> Option<bool> {
    fn is_non_null_enclosing_chain(
        c: &CanonIr,
        ctx: &CanonCtx<'_>,
        bi: usize,
        ii: usize,
        val: CanonValueId,
        depth: u8,
        fuel: &mut Fuel,
    ) -> Result<Option<TypeId>, ()> {
        if depth == 0 {
            return Ok(None);
        }
        if ctx.is_instance_method && c.params.first() == Some(&val) {
            return Ok(ctx.calling_class);
        }
        let find_def = |v: CanonValueId| -> Option<&CanonOp> {
            if let Some(blk) = c.blocks.get(bi) {
                if let Some(prefix) = blk.insts.get(..ii) {
                    if let Some(inst) = prefix.iter().rev().find(|inst| inst.op.dst() == Some(v)) {
                        return Some(&inst.op);
                    }
                }
            }
            let entry_idx = c.entry.index();
            if bi != entry_idx {
                if let Some(eblk) = c.blocks.get(entry_idx) {
                    if let Some(inst) = eblk
                        .insts
                        .iter()
                        .rev()
                        .find(|inst| inst.op.dst() == Some(v))
                    {
                        return Some(&inst.op);
                    }
                }
            }
            None
        };
        let Some(def) = find_def(val) else {
            return Ok(None);
        };
        match def {
            CanonOp::NewInstance { ty, .. } => Ok(Some(*ty)),
            CanonOp::InstanceGet {
                obj: CanonOperand::Val(base_v),
                field: CanonField::Defined(fid),
                ..
            } => {
                let symbols = ctx.program.symbols();
                let Some(fs) = symbols.get_field(*fid) else {
                    return Ok(None);
                };
                let Some(fname) = symbols.get_string(fs.name) else {
                    return Ok(None);
                };
                let Some((is_final, is_synthetic)) = ctx
                    .program
                    .field_def(*fid)
                    .and_then(|(cls, fidx)| cls.fields.get(fidx))
                    .map(|fd| {
                        (
                            !fd.is_static && fd.access.is_final(),
                            fd.access.is_synthetic(),
                        )
                    })
                else {
                    return Ok(None);
                };
                if !is_final {
                    return Ok(None);
                }
                let enclosing_is_non_static_method = |decl: &dexrs_model::ClassDecl| {
                    matches!(decl.enclosing, dexrs_model::Enclosing::Method(m)
                        if ctx
                            .program
                            .method_def(m)
                            .and_then(|(cd, idx)| cd.methods.get(idx))
                            .is_some_and(|md| !md.access.is_static()))
                };
                let is_enclosing_this_field = if is_synthetic && fname.starts_with("this$") {
                    // Reject static member classes even if a synthetic field is named `this$*`
                    // (while allowing kotlinc anonymous classes in instance methods).
                    ctx.program.class_decl(fs.class).is_none_or(|decl| {
                        !decl.access.is_static() || enclosing_is_non_static_method(&decl)
                    })
                } else if is_synthetic && !fname.starts_with("val$") && !fname.starts_with("arg$") {
                    let heuristic_ok = ctx.program.class_decl(fs.class).is_some_and(|decl| {
                        if !decl.nested || decl.access.is_static() {
                            return false;
                        }
                        let matches_enclosing = match decl.enclosing {
                            dexrs_model::Enclosing::Class(t) => t == fs.ty,
                            dexrs_model::Enclosing::Method(m) => {
                                symbols.get_method(m).map(|ms| ms.class) == Some(fs.ty)
                                    && ctx
                                        .program
                                        .method_def(m)
                                        .and_then(|(cd, idx)| cd.methods.get(idx))
                                        .is_some_and(|md| !md.access.is_static())
                            }
                            dexrs_model::Enclosing::None => false,
                        };
                        if !matches_enclosing {
                            return false;
                        }
                        let Some(cls_def) = ctx.program.class(fs.class) else {
                            return false;
                        };
                        let matching_synth_fields = cls_def
                            .fields
                            .iter()
                            .filter(|f| {
                                !f.is_static
                                    && f.access.is_final()
                                    && f.access.is_synthetic()
                                    && symbols.get_field(f.id).map(|s| s.ty) == Some(fs.ty)
                            })
                            .count();
                        matching_synth_fields == 1
                    });
                    if heuristic_ok
                        && field_assigned_before_super_init(fs.class, *fid, ctx, fuel).ok_or(())?
                    {
                        true
                    } else {
                        let mut visiting = BTreeSet::new();
                        field_proven_non_null_owner_capture(
                            fs.class,
                            *fid,
                            ctx,
                            3,
                            &mut visiting,
                            fuel,
                        )?
                    }
                } else {
                    let mut visiting = BTreeSet::new();
                    field_proven_non_null_owner_capture(
                        fs.class,
                        *fid,
                        ctx,
                        3,
                        &mut visiting,
                        fuel,
                    )?
                };
                if !is_enclosing_this_field {
                    return Ok(None);
                }
                // Receiver of `this$N` must itself be `this` or an enclosing `this$*` chain.
                if is_non_null_enclosing_chain(c, ctx, bi, ii, *base_v, depth - 1, fuel)?.is_none()
                {
                    return Ok(None);
                }
                Ok(Some(fs.ty))
            }
            _ => Ok(None),
        }
    }

    let CanonOperand::Val(v) = arg else {
        return Some(false);
    };
    let ty_opt = is_non_null_enclosing_chain(c, ctx, bi, ii, *v, 4, fuel).ok()?;
    Some(ty_opt.is_some_and(|ty| ctx.program.is_subtype(ty, owner_ty) == Subtype::Yes))
}

/// Returns `true` iff `target` names a constructor (`<init>`).
fn method_is_init(symbols: &dexrs_model::Symbols, target: &CanonMethod) -> bool {
    match target {
        CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
            symbols
                .get_method(*mid)
                .and_then(|ms| symbols.get_string(ms.name))
                == Some("<init>")
        }
        CanonMethod::External { name, .. } => &**name == "<init>",
        _ => false,
    }
}

/// Recognises whether defined method `m` is an accessor/forwarder of §3.9 (`docs/DECOMPILE.md`
/// §8 accessors row) and returns its template body.
///
/// Returns `Err(())` strictly on fuel exhaustion; non-accessor or invalid bodies return `Ok(None)`.
fn accessor_body(
    m: MethodId,
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    fuel: &mut Fuel,
) -> Result<Option<AccessorBody>, ()> {
    let Some((cls, def_idx)) = ctx.program.method_def(m) else {
        return Ok(None);
    };
    let Some(md) = cls.methods.get(def_idx) else {
        return Ok(None);
    };
    // Accessors, lambda forwarders, and Kotlin synthetic marker constructors
    // (`<init>(.., DefaultConstructorMarker)`). Never inline synchronized methods.
    if !(md.access.is_synthetic() && (md.access.is_static() || md.access.is_constructor()))
        || md.access.is_synchronized()
        || md.access.is_declared_synchronized()
    {
        return Ok(None);
    }
    let Some(ref_ir) = (ctx.reference)(m) else {
        return Ok(None);
    };
    let sub_ctx = CanonCtx {
        program: ctx.program,
        calling_class: Some(cls.ty),
        is_instance_method: !md.access.is_static(),
        is_clinit: false,
        reference: ctx.reference,
        value_types: None,
        inst_provs: None,
        term_provs: None,
        kotlin: ctx.kotlin,
        unit_cache: ctx.unit_cache,
    };
    let mut sub = match lower_to_canon(&ref_ir, &sub_ctx, cache, fuel) {
        Ok(s) => s,
        Err(CanonError::Budget) => return Err(()),
        Err(CanonError::InvalidIr(_)) => return Ok(None),
    };
    // Light local cleanup (safe casts, boolean branch folding, dead code, empty gotos) without
    // recursing into accessor inlining.
    let mut sub_clean = true;
    for _ in 0..2 {
        let mut changed = false;
        if eliminate_safe_casts(&mut sub, &sub_ctx, cache, &mut sub_clean, fuel).ok_or(())? {
            changed = true;
            sub_clean = false;
        }
        if canonicalise_conditions(&mut sub, &sub_ctx, cache, &mut sub_clean, fuel).ok_or(())? {
            changed = true;
            sub_clean = false;
        }
        if eliminate_dead_code(&mut sub, fuel).ok_or(())? {
            changed = true;
            sub_clean = false;
        }
        if simplify_cfg(&mut sub, &mut sub_clean, fuel).ok_or(())? {
            changed = true;
            sub_clean = false;
        }
        if !changed {
            break;
        }
    }
    if sub.blocks.len() != 1 {
        return Ok(None);
    }
    let Some(blk) = sub.blocks.first() else {
        return Ok(None);
    };
    if !blk.catches.is_empty() || !blk.phis.is_empty() || blk.exception.is_some() {
        return Ok(None);
    }
    if blk.insts.is_empty() || blk.insts.len() > MAX_ACCESSOR_INSTS {
        return Ok(None);
    }
    let CanonTerm::Return(ret_op) = &blk.term else {
        return Ok(None);
    };
    // Only accept genuine synthetic accessor sequences: at most 1 side-effecting `Invoke` (or
    // `NewInstance` paired with its direct `<init>`) or field read/write (`InstanceGet`,
    // `InstancePut`, `StaticGet`, `StaticPut`), plus pure conversions/casts/boxing/unboxing.
    // Never accept monitors, direct self-recursion, or arbitrary multi-call side-effecting bodies.
    let symbols = ctx.program.symbols();
    let mut primary_ops = 0usize;
    let mut pending_new: Option<CanonValueId> = None;
    for inst in &blk.insts {
        match &inst.op {
            CanonOp::Unary { .. }
            | CanonOp::Compare { .. }
            | CanonOp::InstanceOf { .. }
            | CanonOp::CheckCast { .. } => {}
            CanonOp::Binary { .. } if inst.op.is_pure() => {}
            CanonOp::Invoke {
                target: CanonMethod::Defined(t),
                ..
            } if *t == m => return Ok(None),
            CanonOp::Invoke {
                kind, target, args, ..
            } if is_std_box_or_unbox_invoke(symbols, *kind, target, args) => {}
            CanonOp::NewInstance { dst, .. } => {
                if pending_new.is_some() {
                    return Ok(None);
                }
                pending_new = Some(*dst);
            }
            CanonOp::Invoke {
                kind, target, args, ..
            } => {
                if let Some(new_dst) = pending_new.take() {
                    if *kind != CanonInvokeKind::Direct
                        || !method_is_init(symbols, target)
                        || args.first() != Some(&CanonOperand::Val(new_dst))
                    {
                        return Ok(None);
                    }
                }
                primary_ops += 1;
            }
            CanonOp::InstanceGet { .. }
            | CanonOp::InstancePut { .. }
            | CanonOp::StaticGet { .. }
            | CanonOp::StaticPut { .. } => {
                if pending_new.is_some() {
                    return Ok(None);
                }
                primary_ops += 1;
            }
            _ => return Ok(None),
        }
        if primary_ops > 3 {
            return Ok(None);
        }
    }
    if pending_new.is_some() {
        return Ok(None);
    }
    // Map sub's param values to `CanonValueId(param_idx)` and instruction `j`'s dst (if any) to
    // `CanonValueId(ACCESSOR_LOCAL_BASE + j)`.
    let mut val_map: BTreeMap<CanonValueId, CanonValueId> = BTreeMap::new();
    for (idx, &pv) in sub.params.iter().enumerate() {
        val_map.insert(pv, CanonValueId(idx as u32));
    }
    let mut template_ops = Vec::with_capacity(blk.insts.len());
    let mut op_types = Vec::with_capacity(blk.insts.len());
    for (j, inst) in blk.insts.iter().enumerate() {
        let mut op = inst.op.clone();
        let mut ok = true;
        op.for_each_operand_mut(|a| match a {
            CanonOperand::Const(_) => {}
            CanonOperand::Val(v) => {
                if let Some(&mapped) = val_map.get(v) {
                    *a = CanonOperand::Val(mapped);
                } else {
                    ok = false;
                }
            }
        });
        if !ok {
            return Ok(None);
        }
        let dst_ty = op
            .dst()
            .and_then(|d| sub.value_types.get(d.index()).copied().flatten());
        if let Some(d) = op.dst() {
            val_map.insert(d, CanonValueId(ACCESSOR_LOCAL_BASE + j as u32));
        }
        template_ops.push(op);
        op_types.push(dst_ty);
    }
    let mapped_ret = match ret_op {
        None => None,
        Some(CanonOperand::Const(k)) => Some(CanonOperand::Const(k.clone())),
        Some(CanonOperand::Val(v)) => match val_map.get(v).copied() {
            Some(mapped) => Some(CanonOperand::Val(mapped)),
            None => return Ok(None),
        },
    };
    let is_static = md.access.is_static();
    let first_eff_triggers_clinit = {
        let mut triggers = false;
        for op in &template_ops {
            if op_triggers_class_init(symbols, op, cls.ty)
                || (ctx.kotlin.is_some() && op_is_private_instance_access(ctx.program, op, cls.ty))
            {
                triggers = true;
                break;
            }
            if !op.is_pure() {
                break;
            }
        }
        triggers
    };
    let preserves_owner_clinit = !is_static
        || cache.class_is_init_free(ctx.program, ctx.reference, cls.ty)
        || first_eff_triggers_clinit;
    Ok(Some(AccessorBody::Seq {
        owner_ty: cls.ty,
        is_static,
        preserves_owner_clinit,
        param_count: sub.params.len(),
        ops: template_ops,
        op_types,
        ret: mapped_ret,
    }))
}

/// Returns `Ok(true)` iff defined method `m` matches the §3.9 accessor/forwarder shape.
/// Returns `Err(())` strictly on fuel exhaustion.
pub(crate) fn is_accessor_shape(
    m: MethodId,
    ctx: &CanonCtx<'_>,
    fuel: &mut Fuel,
) -> Result<bool, ()> {
    if let Some(uc) = ctx.unit_cache {
        if let Some(cached) = uc.accessors.borrow().get(&m) {
            fuel.consume(1).map_err(|_| ())?;
            return Ok(cached.is_some());
        }
    }
    with_canon_cache(ctx.program, |cache| {
        let body = accessor_body(m, ctx, cache, fuel)?;
        let res = body.is_some();
        if let Some(uc) = ctx.unit_cache {
            uc.accessors.borrow_mut().insert(m, body);
        }
        Ok(res)
    })
}

/// Verifies that every value derived from `seeds` in `mir` (through `CheckCast` and `Phi`) is
/// strictly read-only and non-escaping: only `ArrayGet`, `ArrayLength`, `IfNull`/`IfNonNull`,
/// dead null checks, or bounded static read-only helpers (such as Kotlin's `ArraysKt.getOrNull`)
/// may consume it. Returns `None` on fuel exhaustion.
fn values_are_readonly_non_escaping(
    mir: &MethodIr,
    seeds: BTreeSet<dexrs_ir::ValueId>,
    ctx: &CanonCtx<'_>,
    fuel: &mut Fuel,
    depth: u8,
) -> Option<bool> {
    let symbols = ctx.program.symbols();
    let mut loaded = seeds;
    if loaded.is_empty() {
        return Some(true);
    }
    loop {
        let mut grew = false;
        for blk in &mir.blocks {
            for &id in &blk.insts {
                if let Some(inst) = mir.inst(id) {
                    match &inst.op {
                        Op::CheckCast { dst, obj, .. } if loaded.contains(obj) => {
                            grew |= loaded.insert(*dst);
                        }
                        Op::Phi { dst, args }
                            if mir.operands_of(*args).iter().any(|u| loaded.contains(u)) =>
                        {
                            grew |= loaded.insert(*dst);
                        }
                        _ => {}
                    }
                }
            }
        }
        if !grew {
            break;
        }
    }
    for blk in &mir.blocks {
        if blk.term.uses().iter().flatten().any(|u| loaded.contains(u))
            && !matches!(blk.term, Terminator::If { rhs: None, .. })
        {
            return Some(false);
        }
        for &id in &blk.insts {
            let Some(inst) = mir.inst(id) else {
                return Some(false);
            };
            if !mir.uses_of(inst).any(|u| loaded.contains(&u)) {
                continue;
            }
            match &inst.op {
                Op::CheckCast { .. } | Op::Phi { .. } => {}
                Op::ArrayLength { array, .. } if loaded.contains(array) => {}
                Op::ArrayGet { array, index, .. }
                    if loaded.contains(array) && !loaded.contains(index) => {}
                Op::Invoke {
                    dst: None,
                    kind,
                    target: InvokeTarget::Method(mid),
                    args,
                } if {
                    let op_args = mir.operands_of(*args);
                    op_args.first().is_some_and(|v| loaded.contains(v))
                        && op_args.iter().skip(1).all(|v| !loaded.contains(v))
                        && is_framework_null_check(symbols, *kind, *mid, op_args.len(), false)
                } => {}
                Op::Invoke {
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(mid),
                    args,
                    ..
                } if depth > 0 => {
                    let Some((cid, midx)) =
                        ctx.program.resolve_method_def(*mid, InvokeKind::Static)
                    else {
                        return Some(false);
                    };
                    let Some(md) = ctx.program.class_by_id(cid).methods.get(midx) else {
                        return Some(false);
                    };
                    if md.access.is_native() || md.code.is_none() {
                        return Some(false);
                    }
                    let Some(sub_ir) = (ctx.reference)(md.id) else {
                        return Some(false);
                    };
                    fuel.consume(sub_ir.insts.len() as u64 + sub_ir.blocks.len() as u64 + 1)
                        .ok()?;
                    let op_args = mir.operands_of(*args);
                    let mut sub_seeds = BTreeSet::new();
                    for (pos, v) in op_args.iter().enumerate() {
                        if loaded.contains(v) {
                            let Some(&param_v) = sub_ir.params.get(pos) else {
                                return Some(false);
                            };
                            sub_seeds.insert(param_v);
                        }
                    }
                    if !values_are_readonly_non_escaping(&sub_ir, sub_seeds, ctx, fuel, depth - 1)?
                    {
                        return Some(false);
                    }
                }
                _ => return Some(false),
            }
        }
    }
    Some(true)
}

/// How many calls deep [`param_keeps_array`] follows the array of the constants.
const ENUM_ENTRIES_DEPTH: u8 = 4;

/// Returns `true` iff `callee`, a static method (`EnumEntriesKt.enumEntries(E[])`, renamed or
/// not) or the constructor of a fresh wrapper R8 inlined it to, only keeps the array it is
/// given in fields whose every use is strictly read-only and non-escaping (matching Kotlin's
/// read-only `EnumEntriesList`), so that a copy of the array cannot be told from it.
fn enum_entries_keeps_array(
    callee: MethodId,
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    fuel: &mut Fuel,
) -> Option<bool> {
    if let Some(&hit) = cache.enum_entries_keeps_array.borrow().get(&callee) {
        return Some(hit);
    }
    if zz('B') { return zz_old_keeps(callee, ctx, cache, fuel); }
    let symbols = ctx.program.symbols();
    let is_ctor = is_ctor_method(symbols, callee);
    let mut kept_fields: BTreeSet<FieldId> = BTreeSet::new();
    let check = param_keeps_array(
        callee,
        usize::from(is_ctor),
        ctx,
        fuel,
        ENUM_ENTRIES_DEPTH,
        &mut kept_fields,
    )? && !kept_fields.is_empty()
        && kept_fields.iter().try_fold(true, |ok, f| {
            Some(ok && kept_field_is_readonly(*f, ctx, fuel)?)
        })?;
    let mut map = cache.enum_entries_keeps_array.borrow_mut();
    if map.len() < MAX_CACHE_ENTRIES {
        map.insert(callee, check);
    }
    Some(check)
}

/// Whether `m` is a constructor.
fn is_ctor_method(symbols: &dexrs_model::Symbols, m: MethodId) -> bool {
    symbols
        .get_method(m)
        .and_then(|ms| symbols.get_string(ms.name))
        == Some("<init>")
}

/// Returns `true` iff method `m` uses its IR parameter `k` only to test it for null, to read
/// its length and elements, to store it (in a constructor) into a final field of its own
/// instance, which joins `fields`, and to pass it to a static method, or to a constructor on
/// a fresh instance or its own, that does no more. Returns `None` on fuel exhaustion.
fn param_keeps_array(
    m: MethodId,
    k: usize,
    ctx: &CanonCtx<'_>,
    fuel: &mut Fuel,
    depth: u8,
    fields: &mut BTreeSet<FieldId>,
) -> Option<bool> {
    let symbols = ctx.program.symbols();
    let Some(ir) = (ctx.reference)(m) else {
        return Some(false);
    };
    fuel.consume(ir.insts.len() as u64 + ir.blocks.len() as u64 + 1)
        .ok()?;
    let Some(&param) = ir.params.get(k) else {
        return Some(false);
    };
    let this = ir
        .params
        .first()
        .copied()
        .filter(|_| is_ctor_method(symbols, m));
    let mut vals = BTreeSet::from([param]);
    loop {
        let mut grew = false;
        for inst in ir
            .blocks
            .iter()
            .flat_map(|b| &b.insts)
            .filter_map(|i| ir.inst(*i))
        {
            if let Op::CheckCast { dst, obj, .. } = &inst.op {
                if vals.contains(obj) {
                    grew |= vals.insert(*dst);
                }
            }
        }
        if !grew {
            break;
        }
    }
    for blk in &ir.blocks {
        if blk.term.uses().iter().flatten().any(|u| vals.contains(u))
            && !matches!(blk.term, Terminator::If { rhs: None, .. })
        {
            return Some(false);
        }
        for &id in &blk.insts {
            let Some(inst) = ir.inst(id) else {
                return Some(false);
            };
            if !ir.uses_of(inst).any(|u| vals.contains(&u)) {
                continue;
            }
            match &inst.op {
                Op::CheckCast { .. } | Op::ArrayLength { .. } | Op::ArrayGet { .. } => {}
                Op::InstancePut {
                    obj, field, value, ..
                } if this == Some(*obj) && vals.contains(value) => {
                    fields.insert(*field);
                }
                Op::Invoke {
                    kind,
                    target: InvokeTarget::Method(t),
                    args,
                    dst,
                } => {
                    let op_args = ir.operands_of(*args);
                    if op_args.first().is_some_and(|v| vals.contains(v))
                        && op_args.iter().skip(1).all(|v| !vals.contains(v))
                        && is_framework_null_check(symbols, *kind, *t, op_args.len(), dst.is_some())
                    {
                        continue;
                    }
                    let fresh_ctor = *kind == InvokeKind::Direct
                        && is_ctor_method(symbols, *t)
                        && op_args.first().is_some_and(|r| {
                            !vals.contains(r)
                                && (this == Some(*r)
                                    || ir.value(*r).is_some_and(|r| {
                                        matches!(r.def, dexrs_ir::Def::Inst(d)
                                            if matches!(ir.inst(d).map(|x| &x.op),
                                                Some(Op::NewInstance { .. })))
                                    }))
                        });
                    if depth == 0 || !(fresh_ctor || *kind == InvokeKind::Static) {
                        return Some(false);
                    }
                    for (pos, v) in op_args.iter().enumerate() {
                        if vals.contains(v)
                            && !param_keeps_array(*t, pos, ctx, fuel, depth - 1, fields)?
                        {
                            return Some(false);
                        }
                    }
                }
                _ => return Some(false),
            }
        }
    }
    Some(true)
}

/// Returns `true` iff field `f`, which its class's constructors (its static initialiser, for
/// a static field) store the array of an enum's constants into, is read only by code that
/// neither changes, returns nor leaks it ([`values_are_readonly_non_escaping`]): every
/// method of its class when it is private, every method of the program that names it
/// otherwise. A copy of the array in the field cannot then be told from it.
pub(crate) fn kept_field_is_readonly(f: FieldId, ctx: &CanonCtx<'_>, fuel: &mut Fuel) -> Option<bool> {
    let program = ctx.program;
    let Some((cd, fi)) = program.field_def(f) else {
        return Some(false);
    };
    let Some(fd) = cd.fields.get(fi) else {
        return Some(false);
    };
    if !(fd.is_static || fd.access.is_final()) || cd.methods.iter().any(|m| m.access.is_native()) {
        return Some(false);
    }
    let mut readers: BTreeSet<MethodId> = cd
        .methods
        .iter()
        .filter(|m| m.code.is_some())
        .map(|m| m.id)
        .collect();
    if !fd.access.is_private() {
        if !program.has_xrefs()
            || program.xref_stats().is_some_and(|s| s.truncated)
            || !program.handle_refs_to_field(f).is_empty()
        {
            return Some(false);
        }
        readers.extend(program.xrefs_to_field(f).iter().map(|x| x.method));
    }
    let symbols = program.symbols();
    for m in readers {
        let Some(ir) = (ctx.reference)(m) else {
            return Some(false);
        };
        fuel.consume(ir.insts.len() as u64 + ir.blocks.len() as u64 + 1)
            .ok()?;
        let own_init = symbols.get_method(m).is_some_and(|ms| {
            let name = if fd.is_static { "<clinit>" } else { "<init>" };
            ms.class == cd.ty && symbols.get_string(ms.name) == Some(name)
        });
        let mut loaded: BTreeSet<dexrs_ir::ValueId> = BTreeSet::new();
        for inst in ir
            .blocks
            .iter()
            .flat_map(|b| &b.insts)
            .filter_map(|i| ir.inst(*i))
        {
            match &inst.op {
                Op::InstancePut { field, .. } | Op::StaticPut { field, .. }
                    if *field == f && !own_init =>
                {
                    return Some(false);
                }
                Op::InstanceGet { dst, field, .. }
                | Op::StaticGet {
                    dst,
                    field: FieldTarget::Field(field),
                    ..
                } if *field == f => {
                    loaded.insert(*dst);
                }
                _ => {}
            }
        }
        if !values_are_readonly_non_escaping(&ir, loaded, ctx, fuel, 2)? {
            return Some(false);
        }
    }
    Some(true)
}

/// Whether a call of `mid` with `arg_count` arguments only checks its first argument for
/// null: `Object.getClass()` and the framework's and Kotlin's checks, the result unused.
fn is_framework_null_check(
    symbols: &dexrs_model::Symbols,
    kind: InvokeKind,
    mid: MethodId,
    arg_count: usize,
    result_used: bool,
) -> bool {
    let Some(ms) = symbols.get_method(mid) else {
        return false;
    };
    let cdesc = symbols.type_desc(ms.class);
    let Some(mname) = symbols.get_string(ms.name) else {
        return false;
    };
    if result_used {
        return false;
    }
    match kind {
        InvokeKind::Virtual => {
            arg_count == 1 && cdesc == "Ljava/lang/Object;" && mname == "getClass"
        }
        InvokeKind::Static => {
            (cdesc == "Ljava/util/Objects;" && mname == "requireNonNull")
                || (cdesc == "Lkotlin/jvm/internal/Intrinsics;"
                    && mname.starts_with("checkNotNull"))
        }
        _ => false,
    }
}

/// Returns `true` iff `m_val` is `enum_ty.values()` returning `(E[]) values_fid.clone()`.
fn is_enum_values_clone_method(
    m_val: MethodId,
    enum_ty: TypeId,
    arr_ty: TypeId,
    values_fid: FieldId,
    ctx: &CanonCtx<'_>,
    fuel: &mut Fuel,
) -> Option<bool> {
    let symbols = ctx.program.symbols();
    let Some(ms) = symbols.get_method(m_val) else {
        return Some(false);
    };
    if ms.class != enum_ty {
        return Some(false);
    }
    let Some(pr) = symbols.get_proto(ms.proto) else {
        return Some(false);
    };
    if !pr.params.is_empty() || pr.ret != arr_ty {
        return Some(false);
    }
    let Some(ir) = (ctx.reference)(m_val) else {
        return Some(false);
    };
    fuel.consume(ir.insts.len() as u64 + 1).ok()?;
    if ir.blocks.len() != 1 {
        return Some(false);
    }
    let Some(blk) = ir.blocks.first() else {
        return Some(false);
    };
    if !blk.catches.is_empty() {
        return Some(false);
    }
    let Terminator::Return(Some(ret_v)) = blk.term else {
        return Some(false);
    };
    let mut get_v = None;
    let mut clone_v = None;
    let mut cast_v = None;
    for &id in &blk.insts {
        let Some(inst) = ir.inst(id) else {
            return Some(false);
        };
        match &inst.op {
            Op::StaticGet {
                dst,
                field: dexrs_ir::FieldTarget::Field(fid),
                ..
            } if *fid == values_fid && get_v.is_none() => {
                get_v = Some(*dst);
            }
            Op::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Virtual,
                target,
                args,
                ..
            } if clone_v.is_none() && get_v.is_some() => {
                let is_clone = match *target {
                    InvokeTarget::Method(cm) => {
                        symbols
                            .get_method(cm)
                            .and_then(|cms| symbols.get_string(cms.name))
                            == Some("clone")
                    }
                    InvokeTarget::Extern(em) => ir
                        .extern_method(em)
                        .is_some_and(|e| e.name.as_ref() == "clone"),
                    _ => false,
                };
                if !is_clone || ir.operands_of(*args) != [get_v.unwrap_or(*dst)] {
                    return Some(false);
                }
                clone_v = Some(*dst);
            }
            Op::CheckCast { dst, obj, ty }
                if cast_v.is_none() && Some(*obj) == clone_v && *ty == arr_ty =>
            {
                cast_v = Some(*dst);
            }
            _ => return Some(false),
        }
    }
    Some(cast_v == Some(ret_v) || (cast_v.is_none() && clone_v == Some(ret_v)))
}

/// Returns `Some(true)` iff `m_vals` is a static helper on `enum_ty` (such as Kotlin/Java
/// `$values()`) that unconditionally returns a freshly allocated, unescaped `NewArray` /
/// `FilledNewArray` of type `arr_ty`. Returns `None` on fuel exhaustion.
fn is_fresh_nonnull_array_helper(
    m_vals: MethodId,
    enum_ty: TypeId,
    arr_ty: TypeId,
    ctx: &CanonCtx<'_>,
    fuel: &mut Fuel,
) -> Option<bool> {
    let symbols = ctx.program.symbols();
    let Some(ms) = symbols.get_method(m_vals) else {
        return Some(false);
    };
    if ms.class != enum_ty {
        return Some(false);
    }
    let Some(pr) = symbols.get_proto(ms.proto) else {
        return Some(false);
    };
    if pr.ret != arr_ty {
        return Some(false);
    }
    let Some(ir) = (ctx.reference)(m_vals) else {
        return Some(false);
    };
    fuel.consume(ir.insts.len() as u64 + ir.blocks.len() as u64 + 1)
        .ok()?;
    let mut returned: BTreeSet<dexrs_ir::ValueId> = BTreeSet::new();
    for blk in &ir.blocks {
        if let Terminator::Return(ret) = blk.term {
            let Some(rv) = ret else {
                return Some(false);
            };
            let is_fresh = ir.value(rv).is_some_and(|v| {
                matches!(
                    v.def,
                    dexrs_ir::Def::Inst(def_id)
                        if matches!(
                            ir.inst(def_id).map(|x| &x.op),
                            Some(Op::NewArray { .. } | Op::FilledNewArray { .. })
                        )
                )
            });
            if !is_fresh {
                return Some(false);
            }
            returned.insert(rv);
        }
    }
    if returned.is_empty() {
        return Some(false);
    }
    // Verify none of the freshly allocated returned arrays escape inside `m_vals`.
    for blk in &ir.blocks {
        if blk
            .term
            .uses()
            .iter()
            .flatten()
            .any(|u| returned.contains(u))
            && !matches!(blk.term, Terminator::Return(Some(v)) if returned.contains(&v))
        {
            return Some(false);
        }
        for &id in &blk.insts {
            let Some(inst) = ir.inst(id) else {
                return Some(false);
            };
            if !ir.uses_of(inst).any(|u| returned.contains(&u)) {
                continue;
            }
            match &inst.op {
                Op::ArrayPut {
                    array,
                    index,
                    value,
                    ..
                } if returned.contains(array)
                    && !returned.contains(index)
                    && !returned.contains(value) => {}
                Op::FillArrayData { array, .. } if returned.contains(array) => {}
                Op::ArrayLength { array, .. } if returned.contains(array) => {}
                Op::ArrayGet { array, index, .. }
                    if returned.contains(array) && !returned.contains(index) => {}
                _ => return Some(false),
            }
        }
    }
    Some(true)
}

/// Returns `Some(true)` iff `arr_v` stored into `values_fid` at `(bi, store_idx)` is:
/// 1. Proven non-null and freshly allocated (`NewArray`, `FilledNewArray`, or a static helper on
///    `enum_ty` proven by [`is_fresh_nonnull_array_helper`]),
/// 2. Never escaped anywhere in `c` (other than the `StaticPut` at `(bi, store_idx)` itself), and
/// 3. Never mutated (`ArrayPut` / `FillArrayData`) after `(bi, store_idx)` or in any other block.
#[allow(
    clippy::too_many_arguments,
    reason = "verifies provenance, freshness, and whole-method non-escape/non-mutation of `$VALUES`"
)]
fn arr_val_is_fresh_nonnull_and_unmutated(
    c: &CanonIr,
    bi: usize,
    store_idx: usize,
    arr_v: CanonValueId,
    enum_ty: TypeId,
    arr_ty: TypeId,
    ctx: &CanonCtx<'_>,
    fuel: &mut Fuel,
) -> Option<bool> {
    let find_def = |v: CanonValueId| -> Option<&CanonOp> {
        if let Some(blk) = c.blocks.get(bi) {
            if let Some(prefix) = blk.insts.get(..store_idx) {
                if let Some(inst) = prefix.iter().rev().find(|inst| inst.op.dst() == Some(v)) {
                    return Some(&inst.op);
                }
            }
        }
        let entry_idx = c.entry.index();
        if bi != entry_idx {
            if let Some(eblk) = c.blocks.get(entry_idx) {
                if let Some(inst) = eblk
                    .insts
                    .iter()
                    .rev()
                    .find(|inst| inst.op.dst() == Some(v))
                {
                    return Some(&inst.op);
                }
            }
        }
        None
    };
    let is_fresh_nonnull = match find_def(arr_v) {
        Some(CanonOp::NewArray { .. } | CanonOp::FilledNewArray { .. }) => true,
        Some(CanonOp::Invoke {
            kind: CanonInvokeKind::Static,
            target: CanonMethod::Defined(m_vals),
            ..
        }) => is_fresh_nonnull_array_helper(*m_vals, enum_ty, arr_ty, ctx, fuel)?,
        _ => false,
    };
    if !is_fresh_nonnull {
        return Some(false);
    }

    let target = CanonOperand::Val(arr_v);
    for (b2, blk2) in c.blocks.iter().enumerate() {
        fuel.consume(blk2.insts.len() as u64 + 1).ok()?;
        for p in &blk2.phis {
            if p.args.contains(&target) {
                return Some(false);
            }
        }
        let mut term_uses_arr = false;
        blk2.term.for_each_operand(|a| {
            if *a == target {
                term_uses_arr = true;
            }
        });
        if term_uses_arr
            && !matches!(
                &blk2.term,
                CanonTerm::If { lhs, rhs, .. }
                    if (*lhs == target && matches!(rhs, CanonOperand::Const(CanonConst::I32(0))))
                        || (*rhs == target
                            && matches!(lhs, CanonOperand::Const(CanonConst::I32(0))))
            )
        {
            return Some(false);
        }
        for (i2, inst2) in blk2.insts.iter().enumerate() {
            let mut uses_arr = false;
            inst2.op.for_each_operand(|a| {
                if *a == target {
                    uses_arr = true;
                }
            });
            if !uses_arr {
                continue;
            }
            if b2 == bi && i2 == store_idx {
                continue;
            }
            let before_store = b2 == bi && i2 < store_idx;
            match &inst2.op {
                CanonOp::ArrayPut {
                    array,
                    index,
                    value,
                    ..
                } if before_store && *array == target && *index != target && *value != target => {}
                CanonOp::FillArrayData { array, .. } if before_store && *array == target => {}
                CanonOp::ArrayGet { array, index, .. } if *array == target && *index != target => {}
                CanonOp::ArrayLength { array, .. } if *array == target => {}
                CanonOp::NullCheck { obj } if *obj == target => {}
                _ => return Some(false),
            }
        }
    }
    Some(true)
}

/// Whether nothing but the enum's own `<clinit>` and its `values()` can reach the array in
/// `$VALUES`: the field is private, or (R8 publishes it) nothing else in the program names it.
fn values_field_is_unshared(
    fid: FieldId,
    enum_ty: TypeId,
    arr_ty: TypeId,
    ctx: &CanonCtx<'_>,
    fuel: &mut Fuel,
) -> Option<bool> {
    let program = ctx.program;
    let private = program
        .field_def(fid)
        .and_then(|(cd, fi)| cd.fields.get(fi))
        .is_some_and(|fd| fd.access.is_private());
    if private {
        return Some(true);
    }
    if !program.has_xrefs()
        || program.xref_stats().is_some_and(|s| s.truncated)
        || !program.handle_refs_to_field(fid).is_empty()
    {
        return Some(false);
    }
    let symbols = program.symbols();
    for site in program.xrefs_to_field(fid) {
        fuel.consume(1).ok()?;
        let own_init = symbols.get_method(site.method).is_some_and(|ms| {
            ms.class == enum_ty && symbols.get_string(ms.name) == Some("<clinit>")
        });
        if !own_init
            && !is_enum_values_clone_method(site.method, enum_ty, arr_ty, fid, ctx, fuel)?
        {
            return Some(false);
        }
    }
    Some(true)
}

/// In an enum `<clinit>()`, Kotlin 1.9+ initialises `$ENTRIES = EnumEntriesKt.enumEntries($VALUES)`
/// using the private `$VALUES` array directly; Java source cannot name synthetic `$VALUES` and
/// passes `values()` (a clone). When `s` is proven by [`enum_entries_keeps_array`] to store the
/// array solely into read-only `private final` field(s) of a fresh wrapper, canonicalise
/// `s(values())` (or `s((E[]) $VALUES.clone())`) to `s($VALUES)`.
fn canonicalise_enum_entries_values_copy(
    c: &mut CanonIr,
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    fuel: &mut Fuel,
) -> Option<bool> {
    let Some(enum_ty) = ctx.calling_class else {
        return Some(false);
    };
    if !ctx
        .program
        .class(enum_ty)
        .is_some_and(|cd| cd.access.is_enum())
    {
        return Some(false);
    }
    let symbols = ctx.program.symbols();
    let Some(arr_ty) = symbols.array_of(enum_ty) else {
        return Some(false);
    };
    let mut use_counts: Vec<u32> = vec![0; c.value_count];
    for blk in &c.blocks {
        for p in &blk.phis {
            for a in &p.args {
                if let CanonOperand::Val(v) = a {
                    if let Some(slot) = use_counts.get_mut(v.index()) {
                        *slot = slot.saturating_add(1);
                    }
                }
            }
        }
        for inst in &blk.insts {
            inst.op.for_each_operand(|a| {
                if let CanonOperand::Val(v) = a {
                    if let Some(slot) = use_counts.get_mut(v.index()) {
                        *slot = slot.saturating_add(1);
                    }
                }
            });
        }
        blk.term.for_each_operand(|a| {
            if let CanonOperand::Val(v) = a {
                if let Some(slot) = use_counts.get_mut(v.index()) {
                    *slot = slot.saturating_add(1);
                }
            }
        });
    }

    let mut changed = false;
    for bi in 0..c.blocks.len() {
        let n_insts = c.blocks.get(bi).map_or(0, |b| b.insts.len());
        fuel.consume(n_insts as u64 + 1).ok()?;
        let mut values_store: Option<(FieldId, CanonValueId)> = None;
        // Maps `v_copy` -> `(arr_v, inst_indices_to_drop)`.
        let mut copy_defs: BTreeMap<CanonValueId, (CanonValueId, Vec<usize>)> = BTreeMap::new();
        // Track inline `StaticGet(values_fid)` -> `(idx, arr_v)` and `Object.clone(v_get)` -> `(idx_get, idx_clone, arr_v)`.
        let mut gets: BTreeMap<CanonValueId, (usize, CanonValueId)> = BTreeMap::new();
        let mut clones: BTreeMap<CanonValueId, (usize, usize, CanonValueId)> = BTreeMap::new();
        let mut replacements: Vec<(usize, CanonValueId, Vec<usize>)> = Vec::new();

        for idx in 0..n_insts {
            let Some(op) = c
                .blocks
                .get(bi)
                .and_then(|b| b.insts.get(idx))
                .map(|i| &i.op)
            else {
                continue;
            };
            match op {
                CanonOp::StaticPut { field, value, .. } => {
                    let fid_opt = match field {
                        CanonField::Defined(fid) | CanonField::Raw(fid) => Some(*fid),
                        CanonField::External { .. } => None,
                    };
                    if values_store.is_some_and(|(vf, _)| fid_opt == Some(vf)) {
                        values_store = None;
                        gets.clear();
                        clones.clear();
                        copy_defs.clear();
                    }
                    if let (CanonField::Defined(fid), CanonOperand::Val(arr_v)) = (field, value) {
                        let matches_enum_field = symbols
                            .get_field(*fid)
                            .is_some_and(|fs| fs.class == enum_ty && fs.ty == arr_ty);
                        let is_private_static = matches_enum_field
                            && ctx
                                .program
                                .field_def(*fid)
                                .and_then(|(cd, fi)| cd.fields.get(fi))
                                .is_some_and(|fd| fd.is_static)
                            && values_field_is_unshared(*fid, enum_ty, arr_ty, ctx, fuel)?;
                        if is_private_static
                            && arr_val_is_fresh_nonnull_and_unmutated(
                                c, bi, idx, *arr_v, enum_ty, arr_ty, ctx, fuel,
                            )?
                        {
                            values_store = Some((*fid, *arr_v));
                            gets.clear();
                            clones.clear();
                            copy_defs.clear();
                        }
                    }
                }
                CanonOp::Invoke {
                    dst: Some(dst),
                    kind: CanonInvokeKind::Static,
                    target: CanonMethod::Defined(m_val),
                    args,
                } if args.is_empty() => {
                    let mut recognized = false;
                    if let Some((vf, arr_v)) = values_store {
                        if use_counts.get(dst.index()).copied() == Some(1)
                            && is_enum_values_clone_method(*m_val, enum_ty, arr_ty, vf, ctx, fuel)?
                        {
                            copy_defs.insert(*dst, (arr_v, vec![idx]));
                            recognized = true;
                        }
                    }
                    if !recognized {
                        values_store = None;
                        gets.clear();
                        clones.clear();
                        copy_defs.clear();
                    }
                }
                CanonOp::StaticGet {
                    dst,
                    field: CanonField::Defined(fid),
                    ..
                } => {
                    if let Some((vf, arr_v)) = values_store {
                        if *fid == vf && use_counts.get(dst.index()).copied() == Some(1) {
                            gets.insert(*dst, (idx, arr_v));
                        }
                    }
                }
                CanonOp::Invoke {
                    dst: Some(dst),
                    kind: CanonInvokeKind::Virtual,
                    target,
                    args,
                } if args.len() == 1 => {
                    let is_clone = match target {
                        CanonMethod::Defined(cm) | CanonMethod::Raw(cm) => {
                            symbols
                                .get_method(*cm)
                                .and_then(|ms| symbols.get_string(ms.name))
                                == Some("clone")
                        }
                        CanonMethod::External { name, .. } => name.as_ref() == "clone",
                        _ => false,
                    };
                    let mut recognized = false;
                    if is_clone && use_counts.get(dst.index()).copied() == Some(1) {
                        if let Some(CanonOperand::Val(gv)) = args.first() {
                            if let Some(&(g_idx, arr_v)) = gets.get(gv) {
                                clones.insert(*dst, (g_idx, idx, arr_v));
                                recognized = true;
                            }
                        }
                    }
                    if !recognized {
                        values_store = None;
                        gets.clear();
                        clones.clear();
                        copy_defs.clear();
                    }
                }
                CanonOp::CheckCast {
                    dst,
                    obj: CanonOperand::Val(cv),
                    ty,
                } if *ty == arr_ty && use_counts.get(dst.index()).copied() == Some(1) => {
                    if let Some(&(g_idx, c_idx, arr_v)) = clones.get(cv) {
                        copy_defs.insert(*dst, (arr_v, vec![g_idx, c_idx, idx]));
                    }
                }
                CanonOp::Invoke {
                    kind,
                    target: CanonMethod::Defined(s_mid),
                    args,
                    ..
                } if *kind == CanonInvokeKind::Static && args.len() == 1
                    || !zz('C') && *kind == CanonInvokeKind::Direct
                        && args.len() == 2
                        && is_ctor_method(symbols, *s_mid) =>
                {
                    if let (Some((vf, _)), Some(CanonOperand::Val(av))) =
                        (values_store, args.last())
                    {
                        if let Some((arr_v, to_drop)) = copy_defs.get(av).cloned() {
                            let no_other_static_get =
                                c.blocks.iter().enumerate().all(|(b2, blk2)| {
                                    blk2.insts.iter().enumerate().all(|(i2, inst2)| {
                                        if b2 == bi && to_drop.contains(&i2) {
                                            return true;
                                        }
                                        !matches!(
                                            &inst2.op,
                                            CanonOp::StaticGet {
                                                field: CanonField::Defined(fid)
                                                    | CanonField::Raw(fid),
                                                ..
                                            } if *fid == vf
                                        )
                                    })
                                });
                            if no_other_static_get
                                && enum_entries_keeps_array(*s_mid, ctx, cache, fuel)?
                            {
                                replacements.push((idx, arr_v, to_drop));
                            }
                        }
                    }
                    values_store = None;
                    gets.clear();
                    clones.clear();
                    copy_defs.clear();
                }
                CanonOp::Invoke { .. }
                | CanonOp::ArrayPut { .. }
                | CanonOp::FillArrayData { .. } => {
                    values_store = None;
                    gets.clear();
                    clones.clear();
                    copy_defs.clear();
                }
                _ => {}
            }
        }
        if !replacements.is_empty() {
            let mut drop_indices: BTreeSet<usize> = BTreeSet::new();
            if let Some(blk) = c.blocks.get_mut(bi) {
                for (call_idx, arr_v, to_drop) in replacements {
                    if let Some(CanonInst {
                        op: CanonOp::Invoke { args, .. },
                        ..
                    }) = blk.insts.get_mut(call_idx)
                    {
                        if let Some(slot) = args.last_mut() {
                            *slot = CanonOperand::Val(arr_v);
                            for di in to_drop {
                                drop_indices.insert(di);
                            }
                            changed = true;
                        }
                    }
                }
                if !drop_indices.is_empty() {
                    let mut keep_idx = 0usize;
                    blk.insts.retain(|_| {
                        let keep = !drop_indices.contains(&keep_idx);
                        keep_idx += 1;
                        keep
                    });
                }
            }
        }
    }
    Some(changed)
}

/// §3.9: Inline calls to synthetic accessors and forwarders up to depth 8 (capped at
/// [`MAX_TOTAL_INLINE_INSTS`] total inlined instructions per method).
/// Returns `Some(true)` if any call was inlined, `Some(false)` if unchanged, `None` on budget.
fn inline_accessors(
    c: &mut CanonIr,
    ctx: &CanonCtx<'_>,
    canon_cache: &CanonCache,
    is_ctor: bool,
    fuel: &mut Fuel,
) -> Option<bool> {
    let mut local_cache: Option<HashMap<MethodId, Option<AccessorBody>, FxBuildHasher>> = None;
    let mut changed_any = false;
    let mut total_inlined_insts = 0usize;
    for _depth in 0..8 {
        if total_inlined_insts >= MAX_TOTAL_INLINE_INSTS {
            break;
        }
        let mut any_inlined = false;
        let mut replacements: BTreeMap<CanonValueId, CanonOperand> = BTreeMap::new();
        for bi in 0..c.blocks.len() {
            if total_inlined_insts >= MAX_TOTAL_INLINE_INSTS {
                break;
            }
            let inst_len = c.blocks.get(bi).map_or(0, |b| b.insts.len());
            let mut rebuilt: Option<Vec<CanonInst>> = None;
            for ii in 0..inst_len {
                fuel.consume(1).ok()?;
                if total_inlined_insts >= MAX_TOTAL_INLINE_INSTS {
                    if let Some(out) = rebuilt.as_mut() {
                        if let Some(tail) = c.blocks.get(bi).and_then(|b| b.insts.get(ii..)) {
                            out.extend(tail.iter().cloned());
                        }
                    }
                    break;
                }
                let inlined_opt = (|| -> Option<Option<Vec<CanonInst>>> {
                    let Some(CanonInst {
                        op:
                            CanonOp::Invoke {
                                dst,
                                target: CanonMethod::Defined(m),
                                ..
                            },
                        prov,
                    }) = c.blocks.get(bi).and_then(|b| b.insts.get(ii))
                    else {
                        return Some(None);
                    };
                    let (call_dst, target_mid, call_prov) = (*dst, *m, *prov);
                    // Fast O(1) precheck: skip non-synthetic, non-(static|ctor), or synchronized
                    // callees without touching any map or lifting IR.
                    let is_synth_candidate = ctx
                        .program
                        .method_def(target_mid)
                        .and_then(|(cls, def_idx)| cls.methods.get(def_idx))
                        .is_some_and(|md| {
                            md.access.is_synthetic()
                                && (md.access.is_static() || md.access.is_constructor())
                                && !md.access.is_synchronized()
                                && !md.access.is_declared_synchronized()
                        });
                    if !is_synth_candidate {
                        return Some(None);
                    }
                    let body_opt: Option<AccessorBody> = if let Some(uc) = ctx.unit_cache {
                        if let Some(cached) = uc.accessors.borrow().get(&target_mid) {
                            cached.clone()
                        } else {
                            let body = accessor_body(target_mid, ctx, canon_cache, fuel).ok()?;
                            uc.accessors.borrow_mut().insert(target_mid, body.clone());
                            body
                        }
                    } else {
                        let map =
                            local_cache.get_or_insert_with(|| HashMap::with_hasher(FxBuildHasher));
                        if let Some(cached) = map.get(&target_mid) {
                            cached.clone()
                        } else {
                            let body = accessor_body(target_mid, ctx, canon_cache, fuel).ok()?;
                            map.insert(target_mid, body.clone());
                            body
                        }
                    };
                    let Some(AccessorBody::Seq {
                        owner_ty,
                        is_static,
                        preserves_owner_clinit,
                        param_count,
                        ops,
                        op_types,
                        ret,
                    }) = body_opt
                    else {
                        return Some(None);
                    };
                    let call_args = match c
                        .blocks
                        .get(bi)
                        .and_then(|b| b.insts.get(ii))
                        .map(|x| &x.op)
                    {
                        Some(CanonOp::Invoke { args, .. }) if args.len() == param_count => {
                            args.clone()
                        }
                        _ => return Some(None),
                    };
                    // Cross-class static synthetic inlining must not drop `owner_ty.<clinit>()`:
                    // allowed only when `owner_ty` is init-free, the body triggers `owner_ty`'s
                    // init before any throwing op, a call argument proves an instance of
                    // `owner_ty` already exists, or `calling_class` is a concrete class whose
                    // every `<init>` unconditionally triggers `owner_ty.<clinit>()` before `this`
                    // escapes (and we are in a non-`<init>` instance method).
                    if is_static && ctx.calling_class != Some(owner_ty) && !preserves_owner_clinit {
                        let mut proven = false;
                        for a in &call_args {
                            if arg_proves_owner_initialized(c, ctx, bi, ii, a, owner_ty, fuel)? {
                                proven = true;
                                break;
                            }
                        }
                        if !proven && ctx.is_instance_method && !is_ctor {
                            if let Some(calling_ty) = ctx.calling_class {
                                if class_ctors_always_init_owner(calling_ty, owner_ty, ctx, fuel)
                                    .ok()?
                                {
                                    proven = true;
                                }
                            }
                        }
                        if !proven {
                            return Some(None);
                        }
                    }
                    if total_inlined_insts.saturating_add(ops.len()) > MAX_TOTAL_INLINE_INSTS {
                        return Some(None);
                    }
                    // Allocate fresh dsts for template ops that produce values, preserving known
                    // types.
                    let mut local_dsts: Vec<Option<CanonValueId>> = Vec::with_capacity(ops.len());
                    for (op, &ty) in ops.iter().zip(&op_types) {
                        local_dsts.push(op.dst().map(|_| c.alloc_val(ty)));
                    }
                    let subst = |operand: &CanonOperand| -> Option<CanonOperand> {
                        match operand {
                            CanonOperand::Const(k) => Some(CanonOperand::Const(k.clone())),
                            CanonOperand::Val(v) if v.0 >= ACCESSOR_LOCAL_BASE => {
                                let idx = (v.0 - ACCESSOR_LOCAL_BASE) as usize;
                                local_dsts
                                    .get(idx)
                                    .copied()
                                    .flatten()
                                    .map(CanonOperand::Val)
                            }
                            CanonOperand::Val(v) => call_args.get(v.index()).cloned(),
                        }
                    };
                    let mut instantiated_insts = Vec::with_capacity(ops.len());
                    let mut ok = true;
                    for (mut op, &new_dst) in ops.into_iter().zip(&local_dsts) {
                        op.for_each_operand_mut(|a| {
                            if let Some(s) = subst(a) {
                                *a = s;
                            } else {
                                ok = false;
                            }
                        });
                        if !ok {
                            break;
                        }
                        set_op_dst(&mut op, new_dst);
                        instantiated_insts.push(CanonInst {
                            op,
                            prov: call_prov,
                        });
                    }
                    if !ok {
                        return Some(None);
                    }
                    if let Some(cd) = call_dst {
                        let Some(ret_val) = ret.as_ref().and_then(subst) else {
                            return Some(None);
                        };
                        replacements.insert(cd, ret_val);
                    }
                    Some(Some(instantiated_insts))
                })()?;

                if let Some(instantiated_insts) = inlined_opt {
                    let added = instantiated_insts.len();
                    let out = rebuilt.get_or_insert_with(|| {
                        let mut v = Vec::with_capacity(inst_len.saturating_add(added));
                        if let Some(prefix) = c.blocks.get(bi).and_then(|b| b.insts.get(..ii)) {
                            v.extend(prefix.iter().cloned());
                        }
                        v
                    });
                    out.extend(instantiated_insts);
                    total_inlined_insts = total_inlined_insts.saturating_add(added);
                    any_inlined = true;
                    changed_any = true;
                } else if let Some(out) = rebuilt.as_mut() {
                    if let Some(orig) = c.blocks.get(bi).and_then(|b| b.insts.get(ii)) {
                        out.push(orig.clone());
                    }
                }
            }
            if let Some(out) = rebuilt {
                if let Some(blk) = c.blocks.get_mut(bi) {
                    blk.insts = out;
                }
            }
        }
        replace_uses_map(c, &replacements, fuel)?;
        if !any_inlined {
            break;
        }
    }
    Some(changed_any)
}

fn set_op_dst(op: &mut CanonOp, new_dst: Option<CanonValueId>) {
    match op {
        CanonOp::Unary { dst, .. }
        | CanonOp::Binary { dst, .. }
        | CanonOp::Compare { dst, .. }
        | CanonOp::InstanceOf { dst, .. }
        | CanonOp::CheckCast { dst, .. }
        | CanonOp::ArrayLength { dst, .. }
        | CanonOp::NewInstance { dst, .. }
        | CanonOp::NewArray { dst, .. }
        | CanonOp::ArrayGet { dst, .. }
        | CanonOp::InstanceGet { dst, .. }
        | CanonOp::StaticGet { dst, .. }
        | CanonOp::ContinuationOf { dst, .. }
        | CanonOp::CoroutineSuspended { dst }
        | CanonOp::ComposeMarker { dst } => {
            if let Some(d) = new_dst {
                *dst = d;
            }
        }
        CanonOp::FilledNewArray { dst, .. }
        | CanonOp::Invoke { dst, .. }
        | CanonOp::ComposableLambda { dst, .. } => {
            *dst = new_dst;
        }
        _ => {}
    }
}

/// Expands `FillArrayData` into `ArrayPut`s (matching Java array initialiser lowering) and
/// `FilledNewArray` into `NewArray` + `ArrayPut`s when small.
fn expand_array_ops(
    c: &mut CanonIr,
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    fuel: &mut Fuel,
) -> Option<bool> {
    let symbols = ctx.program.symbols();
    let mut changed = false;
    for bi in 0..c.blocks.len() {
        let mut i = 0;
        while let Some(cur_inst) = c.blocks.get(bi).and_then(|b| b.insts.get(i)) {
            fuel.consume(1).ok()?;
            match &cur_inst.op {
                CanonOp::FillArrayData { array, data }
                    if data.element_width > 0
                        && data.data.len() / usize::from(data.element_width) <= 4096 =>
                {
                    let array = array.clone();
                    let data = data.clone();
                    let count = data.data.len() / usize::from(data.element_width);
                    let prov = cur_inst.prov;
                    let kind = match data.element_width {
                        1 => ElemKind::Byte,
                        2 => ElemKind::Short,
                        4 => ElemKind::Int,
                        8 => ElemKind::Wide,
                        _ => {
                            i += 1;
                            continue;
                        }
                    };
                    // Check element kind from array's known type if available (e.g. char[] vs short[], boolean[] vs byte[]).
                    let kind = if let CanonOperand::Val(av) = &array {
                        c.value_types
                            .get(av.index())
                            .copied()
                            .flatten()
                            .and_then(|ty| symbols.component_type(ty))
                            .and_then(|ct| symbols.prim(ct))
                            .map_or(kind, elem_kind_of_prim)
                    } else {
                        kind
                    };
                    let mut expanded = Vec::with_capacity(count);
                    for idx in 0..count {
                        fuel.consume(1).ok()?;
                        let val_const = read_array_data_elem(&data, idx, kind);
                        expanded.push(CanonInst {
                            op: CanonOp::ArrayPut {
                                kind,
                                array: array.clone(),
                                index: CanonOperand::Const(CanonConst::I32(idx as i32)),
                                value: CanonOperand::Const(val_const),
                            },
                            prov,
                        });
                    }
                    if let Some(blk) = c.blocks.get_mut(bi) {
                        blk.insts.splice(i..=i, expanded);
                    }
                    changed = true;
                    i += count;
                }
                CanonOp::FilledNewArray { dst, ty, elems } if elems.len() <= 4096 => {
                    let dst = *dst;
                    let ty = *ty;
                    let elems = elems.clone();
                    let prov = cur_inst.prov;
                    let arr_val = dst.unwrap_or_else(|| c.alloc_val(Some(ty)));
                    let kind = symbols
                        .component_type(ty)
                        .and_then(|ct| symbols.prim(ct))
                        .map_or(ElemKind::Object, elem_kind_of_prim);
                    let mut expanded = Vec::with_capacity(1 + elems.len());
                    expanded.push(CanonInst {
                        op: CanonOp::NewArray {
                            dst: arr_val,
                            ty,
                            len: CanonOperand::Const(CanonConst::I32(elems.len() as i32)),
                        },
                        prov,
                    });
                    for (idx, val) in elems.into_iter().enumerate() {
                        fuel.consume(1).ok()?;
                        expanded.push(CanonInst {
                            op: CanonOp::ArrayPut {
                                kind,
                                array: CanonOperand::Val(arr_val),
                                index: CanonOperand::Const(CanonConst::I32(idx as i32)),
                                value: val,
                            },
                            prov,
                        });
                    }
                    let added = expanded.len();
                    if let Some(blk) = c.blocks.get_mut(bi) {
                        blk.insts.splice(i..=i, expanded);
                    }
                    changed = true;
                    i += added;
                }
                _ => i += 1,
            }
        }
    }

    // Normalize fresh constant-length `NewArray(ty, Const(k >= 0))` + unescaped in-bounds
    // constant-index `ArrayPut`s within a single non-try block: sink `NewArray` and its
    // `ArrayPut`s (sorted by ascending index) right after the last element evaluation, unifying
    // `filled-new-array`, `fill-array-data`, `new-array` + interleaved `aput`, and reverse-order
    // `multianewarray` dimension fills.
    for bi in 0..c.blocks.len() {
        if c.blocks.get(bi).is_none_or(|b| !b.catches.is_empty()) {
            continue;
        }
        let mut pos = 0usize;
        while let Some(pos_inst) = c.blocks.get(bi).and_then(|b| b.insts.get(pos)) {
            fuel.consume(1).ok()?;
            let (arr_val, arr_ty, arr_len) = match pos_inst.op {
                CanonOp::NewArray {
                    dst,
                    ty,
                    len: CanonOperand::Const(CanonConst::I32(k)),
                } if k >= 0 => (dst, ty, k),
                _ => {
                    pos += 1;
                    continue;
                }
            };
            let comp_ty = ctx
                .program
                .symbols()
                .type_desc(arr_ty)
                .strip_prefix('[')
                .and_then(|rest| ctx.program.symbols().lookup_type(rest));
            let insts_len = c.blocks.get(bi).map_or(0, |b| b.insts.len());
            // First drop initial zero/null `ArrayPut`s on unwritten in-bounds indices of this
            // fresh unescaped `NewArray`.
            let mut written_idx: BTreeSet<i32> = BTreeSet::new();
            let mut zero_puts: Vec<usize> = Vec::new();
            for j in (pos + 1)..insts_len {
                fuel.consume(1).ok()?;
                let Some(inst) = c.blocks.get(bi).and_then(|b| b.insts.get(j)) else {
                    break;
                };
                if let CanonOp::ArrayPut {
                    array: CanonOperand::Val(av),
                    index: CanonOperand::Const(CanonConst::I32(idx)),
                    value,
                    ..
                } = &inst.op
                {
                    if *av == arr_val && *idx >= 0 && *idx < arr_len {
                        let is_zero = matches!(
                            value,
                            CanonOperand::Const(CanonConst::I32(0) | CanonConst::I64(0))
                        );
                        if is_zero && !written_idx.contains(idx) {
                            zero_puts.push(j);
                            continue;
                        }
                        written_idx.insert(*idx);
                        continue;
                    }
                }
                let mut uses_arr = false;
                inst.op.for_each_operand(|op| {
                    if matches!(op, CanonOperand::Val(v) if *v == arr_val) {
                        uses_arr = true;
                    }
                });
                if uses_arr {
                    break;
                }
            }
            if !zero_puts.is_empty() {
                if let Some(blk) = c.blocks.get_mut(bi) {
                    for &z in zero_puts.iter().rev() {
                        if z < blk.insts.len() {
                            blk.insts.remove(z);
                        }
                    }
                }
                changed = true;
                continue;
            }
            let mut seen_idx: BTreeSet<i32> = BTreeSet::new();
            let mut put_positions: Vec<(i32, usize)> = Vec::new();
            for j in (pos + 1)..insts_len {
                fuel.consume(1).ok()?;
                let Some(inst) = c.blocks.get(bi).and_then(|b| b.insts.get(j)) else {
                    break;
                };
                if let CanonOp::ArrayPut {
                    kind,
                    array: CanonOperand::Val(av),
                    index: CanonOperand::Const(CanonConst::I32(idx)),
                    value,
                } = &inst.op
                {
                    if *av == arr_val
                        && *idx >= 0
                        && *idx < arr_len
                        && !matches!(value, CanonOperand::Val(vv) if *vv == arr_val)
                        && array_put_cannot_throw_store_exc(*kind, value, comp_ty, c, ctx, cache)
                        && seen_idx.insert(*idx)
                    {
                        put_positions.push((*idx, j));
                        continue;
                    }
                }
                let mut uses_arr = false;
                inst.op.for_each_operand(|op| {
                    if matches!(op, CanonOperand::Val(v) if *v == arr_val) {
                        uses_arr = true;
                    }
                });
                if uses_arr {
                    break;
                }
            }
            if put_positions.is_empty() {
                pos += 1;
                continue;
            }
            let last_put = put_positions.last().map_or(pos, |&(_, j)| j);
            let expected_start = last_put.saturating_sub(put_positions.len());
            let already_canonical = pos == expected_start
                && put_positions.iter().enumerate().all(|(k, &(idx, j))| {
                    j == pos + 1 + k
                        && (k == 0
                            || put_positions
                                .get(k - 1)
                                .is_some_and(|&(prev, _)| prev < idx))
                });
            if already_canonical {
                pos = last_put + 1;
                continue;
            }
            let put_set: BTreeSet<usize> = put_positions.iter().map(|&(_, j)| j).collect();
            let mut other_insts: Vec<CanonInst> = Vec::new();
            let mut put_insts: Vec<(i32, CanonInst)> = Vec::with_capacity(put_positions.len());
            let Some(new_arr_inst) = c.blocks.get(bi).and_then(|b| b.insts.get(pos)).cloned()
            else {
                break;
            };
            for j in (pos + 1)..=last_put {
                let Some(inst) = c.blocks.get(bi).and_then(|b| b.insts.get(j)) else {
                    break;
                };
                if put_set.contains(&j) {
                    if let CanonOp::ArrayPut {
                        index: CanonOperand::Const(CanonConst::I32(idx)),
                        ..
                    } = inst.op
                    {
                        put_insts.push((idx, inst.clone()));
                    }
                } else {
                    other_insts.push(inst.clone());
                }
            }
            put_insts.sort_by_key(|(idx, _)| *idx);
            let mut rebuilt = Vec::with_capacity(last_put - pos + 1);
            rebuilt.extend(other_insts);
            rebuilt.push(new_arr_inst);
            rebuilt.extend(put_insts.into_iter().map(|(_, inst)| inst));
            if let Some(blk) = c.blocks.get_mut(bi) {
                blk.insts.splice(pos..=last_put, rebuilt);
            }
            changed = true;
            pos = last_put + 1;
        }
    }
    Some(changed)
}

/// Returns `true` iff storing `value` into a fresh `NewArray` of element kind `kind` and
/// component type `comp_ty` is guaranteed never to throw `ArrayStoreException`.
fn array_put_cannot_throw_store_exc(
    kind: ElemKind,
    value: &CanonOperand,
    comp_ty: Option<TypeId>,
    c: &CanonIr,
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
) -> bool {
    if kind != ElemKind::Object {
        return true;
    }
    let Some(ct) = comp_ty else {
        return false;
    };
    if ct == cache.obj_ty {
        return true;
    }
    match value {
        CanonOperand::Const(CanonConst::I32(0)) => true, // null
        CanonOperand::Const(CanonConst::Str(_)) => cache
            .str_ty
            .is_some_and(|st| st == ct || ctx.program.is_subtype(st, ct) == Subtype::Yes),
        CanonOperand::Const(CanonConst::Class(_)) => cache
            .class_ty
            .is_some_and(|cl| cl == ct || ctx.program.is_subtype(cl, ct) == Subtype::Yes),
        CanonOperand::Val(v) => {
            c.value_types
                .get(v.index())
                .copied()
                .flatten()
                .is_some_and(|src_ty| {
                    src_ty == ct || ctx.program.is_subtype(src_ty, ct) == Subtype::Yes
                })
        }
        CanonOperand::Const(_) => false,
    }
}

/// Checks whether `target` is an allowlisted immutable/primitive `StringBuilder.append` overload
/// that reads no mutable reference contents and cannot escape its receiver.
fn is_pure_sb_append(symbols: &dexrs_model::Symbols, sb_ty: TypeId, target: &CanonMethod) -> bool {
    match target {
        CanonMethod::External {
            class, name, desc, ..
        } => {
            *class == sb_ty
                && &**name == "append"
                && matches!(
                    &**desc,
                    "(Z)Ljava/lang/StringBuilder;"
                        | "(C)Ljava/lang/StringBuilder;"
                        | "(I)Ljava/lang/StringBuilder;"
                        | "(J)Ljava/lang/StringBuilder;"
                        | "(F)Ljava/lang/StringBuilder;"
                        | "(D)Ljava/lang/StringBuilder;"
                        | "(Ljava/lang/String;)Ljava/lang/StringBuilder;"
                )
        }
        CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
            let Some(ms) = symbols.get_method(*mid) else {
                return false;
            };
            if ms.class != sb_ty || symbols.get_string(ms.name) != Some("append") {
                return false;
            }
            matches!(
                symbols.proto_descriptor(ms.proto).as_str(),
                "(Z)Ljava/lang/StringBuilder;"
                    | "(C)Ljava/lang/StringBuilder;"
                    | "(I)Ljava/lang/StringBuilder;"
                    | "(J)Ljava/lang/StringBuilder;"
                    | "(F)Ljava/lang/StringBuilder;"
                    | "(D)Ljava/lang/StringBuilder;"
                    | "(Ljava/lang/String;)Ljava/lang/StringBuilder;"
            )
        }
        _ => false,
    }
}

fn elem_kind_of_prim(p: dexrs_model::Prim) -> ElemKind {
    match p {
        dexrs_model::Prim::Boolean => ElemKind::Boolean,
        dexrs_model::Prim::Byte => ElemKind::Byte,
        dexrs_model::Prim::Char => ElemKind::Char,
        dexrs_model::Prim::Short => ElemKind::Short,
        dexrs_model::Prim::Int | dexrs_model::Prim::Float | dexrs_model::Prim::Void => {
            ElemKind::Int
        }
        dexrs_model::Prim::Long | dexrs_model::Prim::Double => ElemKind::Wide,
    }
}

fn read_array_data_elem(data: &ArrayData, idx: usize, kind: ElemKind) -> CanonConst {
    let w = usize::from(data.element_width);
    let off = idx.saturating_mul(w);
    let slice = data.data.get(off..off + w).unwrap_or(&[]);
    match w {
        1 => {
            let b = slice.first().copied().unwrap_or(0);
            if matches!(kind, ElemKind::Boolean) {
                CanonConst::I32(i32::from(b))
            } else {
                CanonConst::I32(i32::from(b as i8))
            }
        }
        2 => {
            let mut arr = [0u8; 2];
            if slice.len() == 2 {
                arr.copy_from_slice(slice);
            }
            let u = u16::from_le_bytes(arr);
            if matches!(kind, ElemKind::Char) {
                CanonConst::I32(i32::from(u))
            } else {
                CanonConst::I32(i32::from(u as i16))
            }
        }
        4 => {
            let mut arr = [0u8; 4];
            if slice.len() == 4 {
                arr.copy_from_slice(slice);
            }
            CanonConst::I32(i32::from_le_bytes(arr))
        }
        8 => {
            let mut arr = [0u8; 8];
            if slice.len() == 8 {
                arr.copy_from_slice(slice);
            }
            CanonConst::I64(i64::from_le_bytes(arr))
        }
        _ => CanonConst::I32(0),
    }
}

/// Returns whether `NewInstance(ty)` cannot trigger any `<clinit>` side effect: either `ty` is
/// defined in the program with no `<clinit>`, or `ty` is the calling class itself, or `ty` is a
/// well-known side-effect-free value holder (`kotlin.Pair`, `kotlin.Triple`).
#[inline]
fn new_instance_is_init_free(ctx: &CanonCtx<'_>, cache: &CanonCache, ty: TypeId) -> bool {
    ctx.calling_class == Some(ty) || cache.class_is_init_free(ctx.program, ctx.reference, ty)
}

/// Sinks `<clinit>`-free `NewInstance(ty)` instructions right before their `<init>` call inside
/// a non-try block (when nothing between uses the uninitialised reference), and splits a
/// `<clinit>`-free `NewInstance` before an `If` into its two arms when both arms call `<init>`
/// on it (unifying javac's `new C(cond ? a : b)` with `dexrs-structure`'s constructor fusion).
fn sink_pure_new_instances(
    c: &mut CanonIr,
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    indices_clean: &mut bool,
    fuel: &mut Fuel,
) -> Option<bool> {
    if !c.blocks.iter().any(|b| {
        b.insts
            .iter()
            .any(|i| matches!(i.op, CanonOp::NewInstance { .. } | CanonOp::NewArray { .. }))
    }) {
        return Some(false);
    }
    let symbols = ctx.program.symbols();
    let mut changed = false;

    // 0. Within a single non-try block: sink constant non-negative-length `NewArray(T[], n >= 0)`
    //    right before its first use in the block. Sound because `n >= 0` cannot throw
    //    `NegativeArraySizeException`, JVMS §5.5 `anewarray`/`newarray` never triggers `T.<clinit>()`,
    //    and the fresh array reference cannot be observed before its first use.
    for blk in &mut c.blocks {
        if !blk.catches.is_empty() {
            continue;
        }
        let mut pos = 0usize;
        while let Some(cur_op) = blk.insts.get(pos).map(|x| &x.op) {
            fuel.consume(1).ok()?;
            let CanonOp::NewArray {
                dst: arr_v,
                len: CanonOperand::Const(CanonConst::I32(n)),
                ..
            } = *cur_op
            else {
                pos += 1;
                continue;
            };
            if n < 0 {
                pos += 1;
                continue;
            }
            let mut first_use: Option<usize> = None;
            for j in (pos + 1)..blk.insts.len() {
                fuel.consume(1).ok()?;
                let Some(inst_j) = blk.insts.get(j) else {
                    break;
                };
                let mut uses = false;
                inst_j.op.for_each_operand(|op| {
                    if matches!(op, CanonOperand::Val(v) if *v == arr_v) {
                        uses = true;
                    }
                });
                if uses {
                    first_use = Some(j);
                    break;
                }
            }
            if let Some(u) = first_use {
                // Place `NewArray` right before any `NewInstance`/`NewArray` allocations
                // immediately preceding `u` so Step 0 (`NewArray`) and Step 1 (`NewInstance`)
                // never ping-pong across the fixpoint loop on `new Foo(new T[n])` or
                // `call(new A[n], new B[m])`.
                let mut target = u;
                while target > pos + 1
                    && blk.insts.get(target - 1).is_some_and(|prev| {
                        matches!(
                            prev.op,
                            CanonOp::NewInstance { .. } | CanonOp::NewArray { .. }
                        )
                    })
                {
                    target -= 1;
                }
                if target > pos + 1 {
                    let inst = blk.insts.remove(pos);
                    blk.insts.insert(target - 1, inst);
                    changed = true;
                    continue;
                }
            }
            pos += 1;
        }
    }

    // 1. Within a single non-try block: sink `NewInstance` right before its `<init>`.
    for blk in &mut c.blocks {
        if !blk.catches.is_empty() {
            continue;
        }
        let mut pos = 0usize;
        while let Some(cur_op) = blk.insts.get(pos).map(|x| &x.op) {
            fuel.consume(1).ok()?;
            let CanonOp::NewInstance { dst: obj_v, ty } = *cur_op else {
                pos += 1;
                continue;
            };
            let is_init_free = new_instance_is_init_free(ctx, cache, ty);
            // Find the first instruction after `pos` that references `obj_v`.
            let mut first_use: Option<usize> = None;
            for j in (pos + 1)..blk.insts.len() {
                fuel.consume(1).ok()?;
                let Some(inst_j) = blk.insts.get(j) else {
                    break;
                };
                let mut uses = false;
                inst_j.op.for_each_operand(|op| {
                    if matches!(op, CanonOperand::Val(v) if *v == obj_v) {
                        uses = true;
                    }
                });
                if uses {
                    first_use = Some(j);
                    break;
                }
            }
            if let Some(u) = first_use {
                let is_init_call = match blk.insts.get(u).map(|x| &x.op) {
                    Some(CanonOp::Invoke {
                        kind: CanonInvokeKind::Direct,
                        target,
                        args,
                        ..
                    }) if args.first() == Some(&CanonOperand::Val(obj_v)) => match target {
                        CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
                            symbols
                                .get_method(*mid)
                                .and_then(|ms| symbols.get_string(ms.name))
                                == Some("<init>")
                        }
                        CanonMethod::External { name, .. } => &**name == "<init>",
                        _ => false,
                    },
                    _ => false,
                };
                if is_init_call && u > pos + 1 {
                    // When `ty` is not proven `<clinit>`-free, we may still sink `NewInstance(ty)`
                    // past strictly pure, non-throwing instructions (including constant-sized
                    // primitive/null-filled `NewArray` + in-bounds `ArrayPut` initialisers) because
                    // those cannot throw or observe/trigger any class initialisation.
                    let can_sink = is_init_free || {
                        let mut fresh_arrs: BTreeMap<CanonValueId, (i32, bool)> = BTreeMap::new();
                        let mut all_pure = true;
                        for k in (pos + 1)..u {
                            let Some(op_k) = blk.insts.get(k).map(|x| &x.op) else {
                                all_pure = false;
                                break;
                            };
                            match op_k {
                                CanonOp::Unary { .. } | CanonOp::Compare { .. } => {}
                                CanonOp::Binary { .. } if op_k.is_pure() => {}
                                CanonOp::NewArray {
                                    dst,
                                    ty: arr_ty,
                                    len: CanonOperand::Const(CanonConst::I32(n)),
                                } if *n >= 0 => {
                                    let is_prim_arr = symbols
                                        .type_desc(*arr_ty)
                                        .strip_prefix('[')
                                        .is_some_and(|c| c.len() == 1);
                                    fresh_arrs.insert(*dst, (*n, is_prim_arr));
                                }
                                CanonOp::ArrayPut {
                                    kind,
                                    array: CanonOperand::Val(av),
                                    index: CanonOperand::Const(CanonConst::I32(idx)),
                                    value,
                                } if *idx >= 0 => {
                                    let ok = fresh_arrs.get(av).is_some_and(|&(n, is_prim)| {
                                        *idx < n
                                            && (is_prim && *kind != ElemKind::Object
                                                || matches!(
                                                    value,
                                                    CanonOperand::Const(CanonConst::I32(0))
                                                ))
                                    });
                                    if !ok {
                                        all_pure = false;
                                        break;
                                    }
                                }
                                _ => {
                                    all_pure = false;
                                    break;
                                }
                            }
                        }
                        all_pure
                    };
                    if can_sink {
                        let inst = blk.insts.remove(pos);
                        blk.insts.insert(u - 1, inst);
                        changed = true;
                        continue;
                    }
                }
            }
            pos += 1;
        }
    }

    // 2. Across an `If`: `b0: v = NewInstance(C); if cond -> b1 else b2` where `b1` and `b2`
    //    each have `b0` as sole pred, call `v.<init>(..)` and jump to the same join `J`
    //    (`Records.localRecord`): sink `NewInstance(C)` into `b1` and `b2` with a phi in `J`!
    if c.blocks.len() <= 1 {
        return Some(changed);
    }
    c.ensure_indices(indices_clean, fuel)?;
    for bi in 0..c.blocks.len() {
        fuel.consume(1).ok()?;
        let Some(blk_bi) = c.blocks.get(bi) else {
            continue;
        };
        if !blk_bi.catches.is_empty() || blk_bi.insts.is_empty() {
            continue;
        }
        let CanonTerm::If { then_, else_, .. } = blk_bi.term else {
            continue;
        };
        if then_ == else_ || then_.index() == bi || else_.index() == bi {
            continue;
        }
        let last_idx = blk_bi.insts.len() - 1;
        let (obj_v, ty) = match blk_bi.insts.get(last_idx).map(|x| &x.op) {
            Some(CanonOp::NewInstance { dst, ty })
                if new_instance_is_init_free(ctx, cache, *ty) =>
            {
                (*dst, *ty)
            }
            _ => continue,
        };
        let b1 = then_;
        let b2 = else_;
        let (Some(blk1), Some(blk2)) = (c.blocks.get(b1.index()), c.blocks.get(b2.index())) else {
            continue;
        };
        let arms_ok = blk1.preds.len() == 1
            && blk2.preds.len() == 1
            && blk1.phis.is_empty()
            && blk2.phis.is_empty()
            && blk1.catches.is_empty()
            && blk2.catches.is_empty();
        if !arms_ok {
            continue;
        }
        let (CanonTerm::Goto(j1), CanonTerm::Goto(j2)) = (&blk1.term, &blk2.term) else {
            continue;
        };
        if j1 != j2 {
            continue;
        }
        let join = *j1;
        if c.blocks
            .get(join.index())
            .is_none_or(|jb| jb.preds.len() != 2)
        {
            continue;
        }
        let arm_inits_obj = |blk: &CanonBlock| -> bool {
            blk.insts.iter().any(|inst| match &inst.op {
                CanonOp::Invoke {
                    kind: CanonInvokeKind::Direct,
                    target,
                    args,
                    ..
                } if args.first() == Some(&CanonOperand::Val(obj_v)) => match target {
                    CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
                        symbols
                            .get_method(*mid)
                            .and_then(|ms| symbols.get_string(ms.name))
                            == Some("<init>")
                    }
                    CanonMethod::External { name, .. } => &**name == "<init>",
                    _ => false,
                },
                _ => false,
            })
        };
        if !arm_inits_obj(blk1) || !arm_inits_obj(blk2) {
            continue;
        }
        // Sink `NewInstance` into `b1` (fresh `v1`) and `b2` (fresh `v2`), add `obj_v = phi` in `join`!
        let Some(orig_inst) = c.blocks.get_mut(bi).map(|b| b.insts.remove(last_idx)) else {
            continue;
        };
        let v1 = c.alloc_val(Some(ty));
        let v2 = c.alloc_val(Some(ty));
        let replace_in_blk = |blk: &mut CanonBlock, from: CanonValueId, to: CanonValueId| {
            for inst in &mut blk.insts {
                inst.op.for_each_operand_mut(|op| {
                    if matches!(op, CanonOperand::Val(v) if *v == from) {
                        *op = CanonOperand::Val(to);
                    }
                });
            }
            blk.term.for_each_operand_mut(|op| {
                if matches!(op, CanonOperand::Val(v) if *v == from) {
                    *op = CanonOperand::Val(to);
                }
            });
        };
        if let Some(blk1_m) = c.blocks.get_mut(b1.index()) {
            replace_in_blk(blk1_m, obj_v, v1);
            blk1_m.insts.insert(
                0,
                CanonInst {
                    op: CanonOp::NewInstance { dst: v1, ty },
                    prov: orig_inst.prov,
                },
            );
        }
        if let Some(blk2_m) = c.blocks.get_mut(b2.index()) {
            replace_in_blk(blk2_m, obj_v, v2);
            blk2_m.insts.insert(
                0,
                CanonInst {
                    op: CanonOp::NewInstance { dst: v2, ty },
                    prov: orig_inst.prov,
                },
            );
        }
        if let Some(jblk) = c.blocks.get_mut(join.index()) {
            let phi_args: Vec<CanonOperand> = jblk
                .preds
                .iter()
                .map(|p| {
                    if p.block == b1 {
                        CanonOperand::Val(v1)
                    } else {
                        CanonOperand::Val(v2)
                    }
                })
                .collect();
            jblk.phis.push(CanonPhi {
                dst: obj_v,
                args: phi_args,
            });
        }
        c.rebuild_indices_fueled(fuel)?;
        *indices_clean = true;
        changed = true;
        break;
    }

    // 3. Across a single-entry diamond / forward sub-CFG: `b0` contains `v = NewInstance(C)`
    //    (`new_instance_is_init_free`), `v` is unused in `b0` after `NewInstance`, and `v`'s
    //    unique `<init>` call sits in a post-merge block `join != b0` (with matching catches)
    //    strictly dominated by `b0` (executed at most once per `b0`), while every other use of
    //    `v` is strictly dominated by `rest_of(join)` (never via catch edge out of `join`).
    //    Sink `NewInstance(C)` into `join` immediately before `v.<init>(..)`!
    let is_direct_init_of = |op: &CanonOp, obj_v: CanonValueId| -> bool {
        match op {
            CanonOp::Invoke {
                kind: CanonInvokeKind::Direct,
                target,
                args,
                ..
            } if args.first() == Some(&CanonOperand::Val(obj_v)) => match target {
                CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
                    symbols
                        .get_method(*mid)
                        .and_then(|ms| symbols.get_string(ms.name))
                        == Some("<init>")
                }
                CanonMethod::External { name, .. } => &**name == "<init>",
                _ => false,
            },
            _ => false,
        }
    };
    let op_mentions = |op: &CanonOp, v: CanonValueId| -> bool {
        let mut hit = false;
        op.for_each_operand(|o| {
            if matches!(o, CanonOperand::Val(x) if *x == v) {
                hit = true;
            }
        });
        hit
    };
    let term_mentions = |term: &CanonTerm, v: CanonValueId| -> bool {
        let mut hit = false;
        term.for_each_operand(|o| {
            if matches!(o, CanonOperand::Val(x) if *x == v) {
                hit = true;
            }
        });
        hit
    };
    let entry_idx = c.entry.index();
    let mut bi = 0usize;
    while bi < c.blocks.len() {
        let mut pos = 0usize;
        while let Some(cur_op) = c
            .blocks
            .get(bi)
            .and_then(|b| b.insts.get(pos))
            .map(|x| &x.op)
        {
            fuel.consume(1).ok()?;
            let obj_v = match *cur_op {
                CanonOp::NewInstance { dst, ty } if new_instance_is_init_free(ctx, cache, ty) => {
                    dst
                }
                _ => {
                    pos += 1;
                    continue;
                }
            };
            // `obj_v` must not be used later in `b0` (instructions or terminator).
            let used_in_b0 = c.blocks.get(bi).is_none_or(|b0| {
                b0.insts
                    .get((pos + 1)..)
                    .is_some_and(|rest| rest.iter().any(|x| op_mentions(&x.op, obj_v)))
                    || term_mentions(&b0.term, obj_v)
            });
            if used_in_b0 {
                pos += 1;
                continue;
            }
            // Locate the unique `v.<init>(..)` across all other blocks and all blocks using `v`.
            let mut init_site: Option<(usize, usize)> = None;
            let mut multi_init = false;
            let mut use_blocks: Vec<usize> = Vec::new();
            for (oi, oblk) in c.blocks.iter().enumerate() {
                if oi == bi {
                    continue;
                }
                fuel.consume(1).ok()?;
                let mut used_here = oblk
                    .phis
                    .iter()
                    .any(|p| p.args.contains(&CanonOperand::Val(obj_v)))
                    || term_mentions(&oblk.term, obj_v);
                for (ii, inst) in oblk.insts.iter().enumerate() {
                    if op_mentions(&inst.op, obj_v) {
                        used_here = true;
                        if is_direct_init_of(&inst.op, obj_v) {
                            if init_site.is_some() {
                                multi_init = true;
                            } else {
                                init_site = Some((oi, ii));
                            }
                        }
                    }
                }
                if used_here {
                    use_blocks.push(oi);
                }
            }
            let Some((join_bi, init_idx)) = init_site.filter(|_| !multi_init) else {
                pos += 1;
                continue;
            };
            // Require catch-free `b0`, `join`, and all intermediate diamond blocks so sinking
            // `NewInstance` cannot alter catch-handler phis on `OutOfMemoryError`/`Error`, and
            // require no use of `obj_v` in `join` before `init_idx`.
            let join_ok = match (c.blocks.get(bi), c.blocks.get(join_bi)) {
                (Some(b0), Some(jblk)) => {
                    b0.catches.is_empty()
                        && jblk.catches.is_empty()
                        && !jblk.preds.is_empty()
                        && !jblk
                            .phis
                            .iter()
                            .any(|p| p.args.contains(&CanonOperand::Val(obj_v)))
                        && jblk
                            .insts
                            .get(..init_idx)
                            .is_none_or(|pre| !pre.iter().any(|x| op_mentions(&x.op, obj_v)))
                }
                _ => false,
            };
            if !join_ok {
                pos += 1;
                continue;
            }
            // Backwards BFS from `join.preds` stopping at `bi`: proves `bi` strictly dominates
            // `join_bi`, no cycle returns to `join_bi` without passing through `bi`, and every
            // intermediate block is catch-free.
            let mut dom_ok = true;
            let mut reached_b0 = false;
            {
                let mut seen: BTreeSet<usize> = BTreeSet::new();
                let mut q: VecDeque<usize> = VecDeque::new();
                if let Some(jblk) = c.blocks.get(join_bi) {
                    for p in &jblk.preds {
                        if p.is_catch {
                            dom_ok = false;
                            break;
                        }
                        let pi = p.block.index();
                        if pi == bi {
                            reached_b0 = true;
                        } else if pi == join_bi || (bi != entry_idx && pi == entry_idx) {
                            dom_ok = false;
                            break;
                        } else if seen.insert(pi) {
                            q.push_back(pi);
                        }
                    }
                }
                while dom_ok {
                    let Some(cur) = q.pop_front() else {
                        break;
                    };
                    fuel.consume(1).ok()?;
                    let Some(cblk) = c.blocks.get(cur) else {
                        dom_ok = false;
                        break;
                    };
                    if cblk.preds.is_empty() || !cblk.catches.is_empty() {
                        // Unreachable predecessor, entry without passing through `bi`, or
                        // intermediate block with catch handlers.
                        dom_ok = false;
                        break;
                    }
                    for p in &cblk.preds {
                        if p.is_catch {
                            dom_ok = false;
                            break;
                        }
                        let pi = p.block.index();
                        if pi == bi {
                            reached_b0 = true;
                        } else if pi == join_bi || (bi != entry_idx && pi == entry_idx) {
                            dom_ok = false;
                            break;
                        } else if seen.insert(pi) {
                            q.push_back(pi);
                        }
                    }
                }
            }
            if !dom_ok || !reached_b0 {
                pos += 1;
                continue;
            }
            // Every other block `u != join_bi` using `obj_v` must be strictly dominated by
            // `rest_of(join_bi)` (never crossing a catch edge out of `join_bi`).
            let mut uses_dom_ok = true;
            for &u in &use_blocks {
                if u == join_bi {
                    continue;
                }
                if u == entry_idx {
                    uses_dom_ok = false;
                    break;
                }
                let mut seen: BTreeSet<usize> = BTreeSet::new();
                let mut q: VecDeque<usize> = VecDeque::new();
                let mut reached_join = false;
                if let Some(ublk) = c.blocks.get(u) {
                    if ublk.preds.is_empty() {
                        uses_dom_ok = false;
                        break;
                    }
                    for p in &ublk.preds {
                        let pi = p.block.index();
                        if pi == join_bi {
                            if p.is_catch {
                                uses_dom_ok = false;
                                break;
                            }
                            reached_join = true;
                        } else if pi == entry_idx {
                            uses_dom_ok = false;
                            break;
                        } else if seen.insert(pi) {
                            q.push_back(pi);
                        }
                    }
                }
                while uses_dom_ok {
                    let Some(cur) = q.pop_front() else {
                        break;
                    };
                    fuel.consume(1).ok()?;
                    let Some(cblk) = c.blocks.get(cur) else {
                        uses_dom_ok = false;
                        break;
                    };
                    if cblk.preds.is_empty() {
                        uses_dom_ok = false;
                        break;
                    }
                    for p in &cblk.preds {
                        let pi = p.block.index();
                        if pi == join_bi {
                            if p.is_catch {
                                uses_dom_ok = false;
                                break;
                            }
                            reached_join = true;
                        } else if pi == entry_idx {
                            uses_dom_ok = false;
                            break;
                        } else if seen.insert(pi) {
                            q.push_back(pi);
                        }
                    }
                }
                if !uses_dom_ok || !reached_join {
                    uses_dom_ok = false;
                    break;
                }
            }
            if !uses_dom_ok {
                pos += 1;
                continue;
            }
            // Sink `NewInstance` from `b0[pos]` into `join[init_idx]`.
            let Some(orig_inst) = c.blocks.get_mut(bi).map(|b| b.insts.remove(pos)) else {
                break;
            };
            if let Some(jblk) = c.blocks.get_mut(join_bi) {
                jblk.insts.insert(init_idx, orig_inst);
            }
            *indices_clean = false;
            changed = true;
            // Rebuild indices so subsequent `NewInstance`s in this pass see accurate `def_block`.
            c.rebuild_indices_fueled(fuel)?;
            *indices_clean = true;
        }
        bi += 1;
    }

    Some(changed)
}

/// Fast `TypeId`-based check if `target` is `class_ty->name(desc)`.
#[inline]
fn method_matches_ty(
    symbols: &dexrs_model::Symbols,
    target: &CanonMethod,
    class_ty: TypeId,
    name: &str,
    desc_opt: Option<&str>,
) -> bool {
    match target {
        CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
            let Some(ms) = symbols.get_method(*mid) else {
                return false;
            };
            if ms.class != class_ty {
                return false;
            }
            if symbols.get_string(ms.name) != Some(name) {
                return false;
            }
            desc_opt.is_none_or(|d| symbols.proto_descriptor(ms.proto) == d)
        }
        CanonMethod::External {
            class,
            name: n,
            desc,
            ..
        } => *class == class_ty && &**n == name && desc_opt.is_none_or(|d| &**desc == d),
        _ => false,
    }
}

/// [`method_matches_ty`] for a static member of a multi-file facade: `target` is resolved
/// (§3.8), so in a program that defines the facade it names the part class the facade inherits
/// the member from (`CollectionsKt` -> `CollectionsKt__CollectionsKt`).
fn method_matches_facade(
    program: &Program<'_>,
    target: &CanonMethod,
    facade_ty: TypeId,
    name: &str,
    desc: &str,
) -> bool {
    let symbols = program.symbols();
    if method_matches_ty(symbols, target, facade_ty, name, Some(desc)) {
        return true;
    }
    let CanonMethod::Defined(mid) = target else {
        return false;
    };
    symbols.lookup_proto_desc(desc).is_some_and(|proto| {
        symbols
            .lookup_method(facade_ty, name, proto)
            .and_then(|m| program.resolve_method_def(m, InvokeKind::Static))
            .and_then(|(cid, i)| program.class_by_id(cid).methods.get(i))
            .is_some_and(|md| md.id == *mid)
    })
}

/// Checks if `m` is `class_desc->name(desc)`.
fn method_matches(
    program: &Program<'_>,
    target: &CanonMethod,
    class_desc: &str,
    name: &str,
    desc_opt: Option<&str>,
) -> bool {
    let symbols = program.symbols();
    match target {
        CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
            let Some(ms) = symbols.get_method(*mid) else {
                return false;
            };
            if symbols.type_desc(ms.class) != class_desc {
                return false;
            }
            if symbols.get_string(ms.name) != Some(name) {
                return false;
            }
            desc_opt.is_none_or(|d| symbols.proto_descriptor(ms.proto) == d)
        }
        CanonMethod::External {
            class,
            name: n,
            desc,
            ..
        } => {
            symbols.type_desc(*class) == class_desc
                && &**n == name
                && desc_opt.is_none_or(|d| &**desc == d)
        }
        _ => false,
    }
}

/// Kotlin omits a `null` vararg of a reflective framework method that documents it as "no
/// arguments" (`Class.getMethod(name, null)`, `Method.invoke(obj, null)`:
/// [`dexrs_kotlin::null_vararg_is_empty`]), and the call without it passes a new empty array.
/// Rewrites an empty array used only as that argument to `null`, so both forms compare equal.
fn canonicalise_empty_reflective_varargs(
    c: &mut CanonIr,
    program: &Program<'_>,
    fuel: &mut Fuel,
) -> Option<bool> {
    let mut empty: BTreeSet<CanonValueId> = BTreeSet::new();
    for inst in c.blocks.iter().flat_map(|b| &b.insts) {
        fuel.consume(1).ok()?;
        if let CanonOp::NewArray {
            dst,
            len: CanonOperand::Const(CanonConst::I32(0)),
            ..
        } = &inst.op
        {
            empty.insert(*dst);
        }
    }
    if empty.is_empty() {
        return Some(false);
    }
    let symbols = program.symbols();
    let null_is_empty = |target: &CanonMethod| match target {
        CanonMethod::Defined(m) | CanonMethod::Raw(m) => symbols.get_method(*m).is_some_and(|ms| {
            dexrs_kotlin::null_vararg_is_empty(
                symbols.type_desc(ms.class),
                symbols.get_string(ms.name).unwrap_or(""),
                &symbols.proto_descriptor(ms.proto),
            )
        }),
        CanonMethod::External {
            class, name, desc, ..
        } => dexrs_kotlin::null_vararg_is_empty(symbols.type_desc(*class), name, desc),
        _ => false,
    };
    let uses = count_uses(c, fuel)?;
    let mut dropped: BTreeSet<CanonValueId> = BTreeSet::new();
    for inst in c.blocks.iter_mut().flat_map(|b| &mut b.insts) {
        if let CanonOp::Invoke { target, args, .. } = &mut inst.op
            && let Some(last) = args.last_mut()
            && let CanonOperand::Val(v) = last
            && empty.contains(v)
            && uses.get(v.index()) == Some(&1)
            && null_is_empty(target)
        {
            dropped.insert(*v);
            *last = CanonOperand::Const(CanonConst::I32(0));
        }
    }
    if dropped.is_empty() {
        return Some(false);
    }
    for blk in &mut c.blocks {
        blk.insts
            .retain(|i| !matches!(&i.op, CanonOp::NewArray { dst, .. } if dropped.contains(dst)));
    }
    Some(true)
}

enum KotlinRoleAction {
    None,
    Remove,
    CoroutineSuspended(CanonValueId),
    StringPlus {
        dst: CanonValueId,
        sb_t: TypeId,
        a: CanonOperand,
        b: CanonOperand,
        prov: CanonProv,
    },
    AreEqualEnum(CanonTerm),
    SbAppendChar {
        sb_t: TypeId,
        ch: i32,
    },
}

/// §3.14 & §6.1(4): Kotlin runtime canonicalisations (`COROUTINE_SUSPENDED` unification,
/// `Intrinsics.stringPlus` -> `StringBuilder` chain, `Intrinsics.areEqual` on identical enum
/// types -> reference comparison).
#[allow(
    clippy::indexing_slicing,
    clippy::type_complexity,
    reason = "bounds-checked block/operand slices inside canonicalise_kotlin_roles"
)]
fn canonicalise_kotlin_roles(
    c: &mut CanonIr,
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    indices_clean: &mut bool,
    fuel: &mut Fuel,
) -> Option<bool> {
    let Some(kp) = ctx.kotlin else {
        return Some(false);
    };
    let runtime = kp.runtime();
    let suspended_field = runtime.coroutine_suspended_field();
    let symbols = ctx.program.symbols();
    let sb_ty = cache.sb_ty;
    let enum_ty = cache.enum_ty;
    let intrinsics_ty = cache.intrinsics_ty;

    let mut changed = false;
    let mut uses_opt: Option<Vec<u32>> = None;

    for bi in 0..c.blocks.len() {
        let mut i = 0;
        while i < c.blocks.get(bi).map_or(0, |b| b.insts.len()) {
            fuel.consume(1).ok()?;
            let action = {
                let Some(blk) = c.blocks.get(bi) else {
                    break;
                };
                let Some(inst) = blk.insts.get(i) else {
                    break;
                };
                match &inst.op {
                    // Drop `Intrinsics.reifiedOperationMarker(I, String)` compile-time markers inside
                    // `inline fun <reified T>` bodies (no runtime semantics; always inlined).
                    CanonOp::Invoke {
                        dst: None,
                        kind: CanonInvokeKind::Static,
                        target,
                        ..
                    } if match target {
                        CanonMethod::Defined(mid) => {
                            runtime.is(*mid, dexrs_kotlin::RuntimeRole::ReifiedOperationMarker)
                        }
                        CanonMethod::External { class, name, .. } => {
                            intrinsics_ty == Some(*class) && &**name == "reifiedOperationMarker"
                        }
                        _ => false,
                    } =>
                    {
                        KotlinRoleAction::Remove
                    }
                    // §6.1(4): `sget CoroutineSingletons.COROUTINE_SUSPENDED` -> `CoroutineSuspended`.
                    CanonOp::StaticGet { dst, field, .. }
                        if match field {
                            CanonField::Defined(fid) => suspended_field == Some(*fid),
                            CanonField::External { name, .. } => &**name == "COROUTINE_SUSPENDED",
                            CanonField::Raw(_) => false,
                        } =>
                    {
                        KotlinRoleAction::CoroutineSuspended(*dst)
                    }
                    // §6.1(4): `IntrinsicsKt.getCOROUTINE_SUSPENDED()` -> `CoroutineSuspended`.
                    CanonOp::Invoke {
                        dst: Some(dst),
                        target,
                        args,
                        ..
                    } if args.is_empty()
                        && match target {
                            CanonMethod::Defined(mid) => {
                                runtime.is(*mid, dexrs_kotlin::RuntimeRole::GetCoroutineSuspended)
                            }
                            CanonMethod::External { name, .. } => {
                                &**name == "getCOROUTINE_SUSPENDED"
                            }
                            _ => false,
                        } =>
                    {
                        KotlinRoleAction::CoroutineSuspended(*dst)
                    }
                    // §3.14: `Intrinsics.stringPlus(a, b)` -> `new StringBuilder().append(a).append(b).toString()`.
                    CanonOp::Invoke {
                        dst: Some(dst),
                        kind: CanonInvokeKind::Static,
                        target,
                        args,
                    } if args.len() == 2 && sb_ty.is_some() && {
                        match target {
                            CanonMethod::Defined(mid) => {
                                runtime.is(*mid, dexrs_kotlin::RuntimeRole::StringPlus)
                            }
                            CanonMethod::External { class, name, .. } => {
                                intrinsics_ty == Some(*class) && &**name == "stringPlus"
                            }
                            _ => false,
                        }
                    } =>
                    {
                        if let (Some(sb_t), [a, b]) = (sb_ty, args.as_slice()) {
                            KotlinRoleAction::StringPlus {
                                dst: *dst,
                                sb_t,
                                a: a.clone(),
                                b: b.clone(),
                                prov: inst.prov,
                            }
                        } else {
                            KotlinRoleAction::None
                        }
                    }
                    // §3.14: `Intrinsics.areEqual(a, b)` when both `a` and `b` have the same enum type
                    // and `dst` feeds only the block's `If(Eq/Ne, dst, 0)` terminator -> `If(Ne/Eq, a, b)`.
                    CanonOp::Invoke {
                        dst: Some(dst),
                        kind: CanonInvokeKind::Static,
                        target,
                        args,
                    } if args.len() == 2
                        && enum_ty.is_some()
                        && i + 1 == blk.insts.len()
                        && match target {
                            CanonMethod::Defined(mid) => {
                                runtime.is(*mid, dexrs_kotlin::RuntimeRole::AreEqual)
                            }
                            CanonMethod::External { class, name, .. } => {
                                intrinsics_ty == Some(*class) && &**name == "areEqual"
                            }
                            _ => false,
                        } =>
                    {
                        let mut act = KotlinRoleAction::None;
                        if let (
                            Some(et),
                            [a, b],
                            CanonTerm::If {
                                pred: CanonPred::Int(cond),
                                lhs: CanonOperand::Val(lv),
                                rhs: CanonOperand::Const(CanonConst::I32(0)),
                                then_,
                                else_,
                            },
                        ) = (enum_ty, args.as_slice(), &blk.term)
                        {
                            if *lv == *dst && matches!(cond, Cond::Eq | Cond::Ne) {
                                let ty_of = |op: &CanonOperand| match op {
                                    CanonOperand::Val(v) => {
                                        c.value_types.get(v.index()).copied().flatten()
                                    }
                                    CanonOperand::Const(_) => None,
                                };
                                let same_enum = match (ty_of(a), ty_of(b)) {
                                    (Some(ta), Some(tb)) => {
                                        ta == tb && ctx.program.is_subtype(ta, et) == Subtype::Yes
                                    }
                                    _ => false,
                                };
                                if same_enum {
                                    let dst_val = *dst;
                                    let new_cond = if *cond == Cond::Eq {
                                        Cond::Ne
                                    } else {
                                        Cond::Eq
                                    };
                                    let then_b = *then_;
                                    let else_b = *else_;
                                    let a_cl = a.clone();
                                    let b_cl = b.clone();
                                    let uses = if let Some(u) = &uses_opt {
                                        u
                                    } else {
                                        uses_opt = Some(count_uses(c, fuel)?);
                                        uses_opt.as_ref()?
                                    };
                                    if uses.get(dst_val.index()).copied().unwrap_or(0) == 1 {
                                        act = KotlinRoleAction::AreEqualEnum(CanonTerm::If {
                                            pred: CanonPred::Int(new_cond),
                                            lhs: a_cl,
                                            rhs: b_cl,
                                            then_: then_b,
                                            else_: else_b,
                                        });
                                    }
                                }
                            }
                        }
                        act
                    }
                    // Reconcile 1-char `StringBuilder.append("c")` vs `StringBuilder.append('c')`.
                    CanonOp::Invoke {
                        dst: None,
                        kind: CanonInvokeKind::Virtual,
                        target,
                        args,
                    } if args.len() == 2
                        && sb_ty.is_some_and(|sb_t| {
                            method_matches_ty(
                                symbols,
                                target,
                                sb_t,
                                "append",
                                Some("(Ljava/lang/String;)Ljava/lang/StringBuilder;"),
                            )
                        }) =>
                    {
                        if let (Some(sb_t), Some(CanonOperand::Const(CanonConst::Str(units)))) =
                            (sb_ty, args.get(1))
                        {
                            if units.len() == 1 {
                                KotlinRoleAction::SbAppendChar {
                                    sb_t,
                                    ch: i32::from(units[0]),
                                }
                            } else {
                                KotlinRoleAction::None
                            }
                        } else {
                            KotlinRoleAction::None
                        }
                    }
                    _ => KotlinRoleAction::None,
                }
            };
            match action {
                KotlinRoleAction::None => {
                    i += 1;
                }
                KotlinRoleAction::Remove => {
                    if let Some(blk) = c.blocks.get_mut(bi) {
                        blk.insts.remove(i);
                    }
                    changed = true;
                }
                KotlinRoleAction::CoroutineSuspended(dst) => {
                    if let Some(slot) = c.blocks.get_mut(bi).and_then(|b| b.insts.get_mut(i)) {
                        slot.op = CanonOp::CoroutineSuspended { dst };
                        changed = true;
                    }
                    i += 1;
                }
                KotlinRoleAction::StringPlus {
                    dst,
                    sb_t,
                    a,
                    b,
                    prov,
                } => {
                    let sb_v = c.alloc_val(Some(sb_t));
                    let sb_op = CanonOperand::Val(sb_v);
                    let init_target = cache
                        .sb_init_def(ctx.program)
                        .map_or_else(|| cache.sb_ext_init_empty(sb_t), CanonMethod::Defined);
                    let app_str = cache.sb_ext_app_str(sb_t);
                    let app_obj = cache.sb_ext_app_obj(sb_t);
                    let to_str = cache.sb_ext_to_str(sb_t);
                    let seq = vec![
                        CanonInst {
                            op: CanonOp::NewInstance {
                                dst: sb_v,
                                ty: sb_t,
                            },
                            prov,
                        },
                        CanonInst {
                            op: CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Direct,
                                target: init_target,
                                args: vec![sb_op.clone()],
                            },
                            prov,
                        },
                        CanonInst {
                            op: CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Virtual,
                                target: app_str,
                                args: vec![sb_op.clone(), a],
                            },
                            prov,
                        },
                        CanonInst {
                            op: CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Virtual,
                                target: app_obj,
                                args: vec![sb_op.clone(), b],
                            },
                            prov,
                        },
                        CanonInst {
                            op: CanonOp::Invoke {
                                dst: Some(dst),
                                kind: CanonInvokeKind::Virtual,
                                target: to_str,
                                args: vec![sb_op],
                            },
                            prov,
                        },
                    ];
                    let n_new = seq.len();
                    if let Some(blk) = c.blocks.get_mut(bi) {
                        blk.insts.splice(i..=i, seq);
                    }
                    changed = true;
                    uses_opt = None;
                    i += n_new;
                }
                KotlinRoleAction::AreEqualEnum(new_term) => {
                    if let Some(blk) = c.blocks.get_mut(bi) {
                        blk.insts.remove(i);
                        blk.term = new_term;
                    }
                    changed = true;
                    uses_opt = None;
                }
                KotlinRoleAction::SbAppendChar { sb_t, ch } => {
                    if let Some(CanonOp::Invoke {
                        target: t_mut,
                        args: a_mut,
                        ..
                    }) = c
                        .blocks
                        .get_mut(bi)
                        .and_then(|b| b.insts.get_mut(i))
                        .map(|x| &mut x.op)
                    {
                        a_mut[1] = CanonOperand::Const(CanonConst::I32(ch));
                        *t_mut = cache.sb_ext_app_char(sb_t);
                        changed = true;
                    }
                    i += 1;
                }
            }
        }
    }

    // Kotlin-side cleanups inside `canonicalise_kotlin_roles`:
    // (a) Drop redundant dead `StaticGet` on a class whose `<clinit>` was already triggered earlier
    //     in the same block (e.g. kotlinc's dead `Result.Companion` before `Result.failure(e)`).
    // (b) Fold identity `b = Arrays.copyOf(a, N)` where `a = NewArray(ty, Const(N))` (`N >= 0`)
    //     and `a` is used ONLY by `ArrayPut`s before `copyOf` and by `copyOf` itself (kotlinc's
    //     spread/varargs `String.format(fmt, *arrayOf(...))`).
    let mut copy_of_aliases: BTreeMap<CanonValueId, CanonOperand> = BTreeMap::new();
    let has_ab_candidate = c.blocks.iter().any(|blk| {
        blk.insts.iter().any(|inst| {
            matches!(
                inst.op,
                CanonOp::StaticGet { .. } | CanonOp::NewArray { .. }
            )
        })
    });
    if has_ab_candidate {
        let uses = count_uses(c, fuel)?;
        let unit_ty = cache.unit_ty;
        let result_ty = cache.result_ty;
        let arrays_ty = cache.arrays_ty;
        for bi in 0..c.blocks.len() {
            let mut init_classes: BTreeSet<TypeId> = BTreeSet::new();
            let mut new_arrays: BTreeMap<CanonValueId, i32> = BTreeMap::new();
            let mut array_put_counts: BTreeMap<CanonValueId, u32> = BTreeMap::new();
            let mut i = 0;
            while let Some(inst) = c.blocks.get(bi).and_then(|b| b.insts.get(i)) {
                fuel.consume(1).ok()?;
                match &inst.op {
                    CanonOp::NewArray {
                        dst,
                        len: CanonOperand::Const(CanonConst::I32(n)),
                        ..
                    } if *n >= 0 => {
                        new_arrays.insert(*dst, *n);
                    }
                    CanonOp::ArrayPut {
                        array: CanonOperand::Val(arr),
                        ..
                    } => {
                        *array_put_counts.entry(*arr).or_insert(0) += 1;
                    }
                    CanonOp::StaticGet { dst, field, .. } => {
                        let cls = match field {
                            CanonField::Defined(fid) | CanonField::Raw(fid) => {
                                symbols.get_field(*fid).map(|fs| fs.class)
                            }
                            CanonField::External { class, .. } => Some(*class),
                        };
                        if let Some(cty) = cls {
                            let is_pure_stdlib_singleton = unit_ty == Some(cty)
                                || result_ty == Some(cty)
                                || ctx
                                    .program
                                    .class(cty)
                                    .is_some_and(|cl| kp.facts().is_singleton_holder(cl.id));
                            if (init_classes.contains(&cty) || is_pure_stdlib_singleton)
                                && uses.get(dst.index()).copied().unwrap_or(0) == 0
                            {
                                if let Some(blk) = c.blocks.get_mut(bi) {
                                    blk.insts.remove(i);
                                }
                                changed = true;
                                continue;
                            }
                            init_classes.insert(cty);
                        }
                    }
                    CanonOp::StaticPut { field, .. } => {
                        let cls = match field {
                            CanonField::Defined(fid) | CanonField::Raw(fid) => {
                                symbols.get_field(*fid).map(|fs| fs.class)
                            }
                            CanonField::External { class, .. } => Some(*class),
                        };
                        if let Some(cty) = cls {
                            init_classes.insert(cty);
                        }
                    }
                    CanonOp::Invoke {
                        dst: Some(dst),
                        kind: CanonInvokeKind::Static,
                        target,
                        args,
                    } if args.len() == 2
                        && !new_arrays.is_empty()
                        && arrays_ty.is_some_and(|aty| {
                            method_matches_ty(
                                symbols,
                                target,
                                aty,
                                "copyOf",
                                Some("([Ljava/lang/Object;I)[Ljava/lang/Object;"),
                            )
                        }) =>
                    {
                        if let (
                            CanonOperand::Val(arr_v),
                            CanonOperand::Const(CanonConst::I32(copy_n)),
                        ) = (&args[0], &args[1])
                        {
                            if new_arrays.get(arr_v) == Some(copy_n) {
                                let puts = array_put_counts.get(arr_v).copied().unwrap_or(0);
                                let total_uses = uses.get(arr_v.index()).copied().unwrap_or(0);
                                if total_uses == puts + 1 {
                                    copy_of_aliases.insert(*dst, CanonOperand::Val(*arr_v));
                                    if let Some(blk) = c.blocks.get_mut(bi) {
                                        blk.insts.remove(i);
                                    }
                                    changed = true;
                                    continue;
                                }
                            }
                        }
                    }
                    CanonOp::Invoke {
                        kind: CanonInvokeKind::Static,
                        target,
                        ..
                    } => {
                        let cls = match target {
                            CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
                                symbols.get_method(*mid).map(|ms| ms.class)
                            }
                            CanonMethod::External { class, .. } => Some(*class),
                            _ => None,
                        };
                        if let Some(cty) = cls {
                            init_classes.insert(cty);
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
        }
    }
    changed |= canonicalise_empty_reflective_varargs(c, ctx.program, fuel)?;
    // (c) If block `bi` has a single non-catch predecessor `p` that ended with a branch testing
    //     `t = InstanceOf(x, T)` and `bi` is the true-edge of `x instanceof T`, then `CheckCast(x, T)`
    //     in `bi` cannot throw and is an identity (`dst -> x`).
    if c.blocks.len() > 1 {
        c.rebuild_indices_fueled(fuel)?;
        for bi in 0..c.blocks.len() {
            let Some(blk) = c.blocks.get(bi) else {
                continue;
            };
            if blk.preds.len() != 1 || blk.preds[0].is_catch {
                continue;
            }
            let pred_idx = blk.preds[0].block.index();
            let Some(pblk) = c.blocks.get(pred_idx) else {
                continue;
            };
            let tested_val = match &pblk.term {
                CanonTerm::If {
                    pred: CanonPred::Int(Cond::Eq),
                    lhs: CanonOperand::Val(v),
                    rhs: CanonOperand::Const(CanonConst::I32(0)),
                    else_,
                    ..
                } if else_.index() == bi => Some(*v),
                CanonTerm::If {
                    pred: CanonPred::Int(Cond::Ne),
                    lhs: CanonOperand::Val(v),
                    rhs: CanonOperand::Const(CanonConst::I32(0)),
                    then_,
                    ..
                } if then_.index() == bi => Some(*v),
                _ => None,
            };
            let Some(tv) = tested_val else {
                continue;
            };
            let proven = pblk.insts.iter().find_map(|inst| match &inst.op {
                CanonOp::InstanceOf { dst, obj, ty } if *dst == tv => Some((obj.clone(), *ty)),
                _ => None,
            });
            let Some((proven_obj, proven_ty)) = proven else {
                continue;
            };
            let mut i = 0;
            while let Some(inst) = c.blocks.get(bi).and_then(|b| b.insts.get(i)) {
                fuel.consume(1).ok()?;
                if let CanonOp::CheckCast { dst, obj, ty } = &inst.op {
                    if *obj == proven_obj && *ty == proven_ty {
                        copy_of_aliases.insert(*dst, proven_obj.clone());
                        if let Some(blk_mut) = c.blocks.get_mut(bi) {
                            blk_mut.insts.remove(i);
                        }
                        changed = true;
                        continue;
                    }
                }
                i += 1;
            }
        }
    }

    // (d) Fold `CollectionsKt.collectionSizeOrDefault(coll, Const(_))` -> `Collection.size(coll)`
    //     when `coll` has known static type `<= Ljava/util/Collection;` (reversing `legalise.rs`
    //     §0c, where `collectionSizeOrDefault` is defined in stdlib as `if (this is Collection) size else default`).
    if let (Some(coll_ty), Some(ck_ty)) = (cache.coll_ty, cache.collections_kt_ty) {
        let mut has_csd = false;
        for blk in &c.blocks {
            for inst in &blk.insts {
                fuel.consume(1).ok()?;
                if let CanonOp::Invoke {
                    dst: Some(_),
                    kind: CanonInvokeKind::Static,
                    target,
                    args,
                } = &inst.op
                {
                    if args.len() == 2
                        && method_matches_ty(
                            symbols,
                            target,
                            ck_ty,
                            "collectionSizeOrDefault",
                            Some("(Ljava/lang/Iterable;I)I"),
                        )
                    {
                        has_csd = true;
                    }
                }
            }
        }
        if has_csd {
            let mut known_coll: BTreeSet<CanonValueId> = BTreeSet::new();
            for (vi, vt) in c.value_types.iter().enumerate() {
                if let Some(t) = vt {
                    if *t == coll_ty || ctx.program.is_subtype(*t, coll_ty) == Subtype::Yes {
                        known_coll.insert(CanonValueId(vi as u32));
                    }
                }
            }
            // Also collect return values of `Invoke` whose declared return type is `<= Collection`.
            for blk in &c.blocks {
                for inst in &blk.insts {
                    if let CanonOp::Invoke {
                        dst: Some(dst),
                        target,
                        ..
                    } = &inst.op
                    {
                        let ret_ty = match target {
                            CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => symbols
                                .get_method(*mid)
                                .and_then(|ms| symbols.get_proto(ms.proto))
                                .map(|pr| pr.ret),
                            CanonMethod::External { desc, .. } => desc
                                .rsplit_once(')')
                                .and_then(|(_, r)| symbols.lookup_type(r)),
                            _ => None,
                        };
                        if let Some(rt) = ret_ty {
                            if rt == coll_ty || ctx.program.is_subtype(rt, coll_ty) == Subtype::Yes
                            {
                                known_coll.insert(*dst);
                            }
                        }
                    }
                }
            }
            for blk in &mut c.blocks {
                for inst in &mut blk.insts {
                    if let CanonOp::Invoke {
                        dst: Some(dst),
                        kind: CanonInvokeKind::Static,
                        target,
                        args,
                    } = &inst.op
                    {
                        if args.len() == 2
                            && method_matches_ty(
                                symbols,
                                target,
                                ck_ty,
                                "collectionSizeOrDefault",
                                Some("(Ljava/lang/Iterable;I)I"),
                            )
                        {
                            if let (
                                CanonOperand::Val(cv),
                                CanonOperand::Const(CanonConst::I32(_)),
                            ) = (&args[0], &args[1])
                            {
                                if known_coll.contains(cv) {
                                    inst.op = CanonOp::Invoke {
                                        dst: Some(*dst),
                                        kind: CanonInvokeKind::Interface,
                                        target: CanonMethod::External {
                                            class: coll_ty,
                                            name: Rc::from("size"),
                                            desc: Rc::from("()I"),
                                            is_std_box_value_of: false,
                                        },
                                        args: vec![CanonOperand::Val(*cv)],
                                    };
                                    changed = true;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // (e) Branch-refined phi identity (kotlinc `lateinit` check):
    //     `b0: if (v == 0) goto b1 else b2; b1 (sole pred b0): ...; goto b2; b2: p = phi [b0: v, b1: 0]`
    //     On every path entering `b2`, `p == v` (because on `b0 -> b1 -> b2`, `v == 0`!), so
    //     replace `p` with `v` and remove the trivial phi!
    let has_phis = c.blocks.iter().any(|b| !b.phis.is_empty());
    if has_phis {
        for bi in 0..c.blocks.len() {
            let Some(blk) = c.blocks.get(bi) else {
                continue;
            };
            if blk.preds.len() != 2 || blk.preds.iter().any(|p| p.is_catch) || blk.phis.is_empty() {
                continue;
            }
            let p0 = blk.preds[0].block.index();
            let p1 = blk.preds[1].block.index();
            let mut to_remove = Vec::new();
            for (pi, phi) in blk.phis.iter().enumerate() {
                if phi.args.len() != 2 {
                    continue;
                }
                // Check both orientations: (val_pred, zero_pred).
                let pair = match (&phi.args[0], &phi.args[1]) {
                    (CanonOperand::Val(v), CanonOperand::Const(CanonConst::I32(0))) => {
                        Some((*v, p0, p1))
                    }
                    (CanonOperand::Const(CanonConst::I32(0)), CanonOperand::Val(v)) => {
                        Some((*v, p1, p0))
                    }
                    _ => None,
                };
                let Some((v, val_pred, zero_pred)) = pair else {
                    continue;
                };
                let z_ok = c.blocks.get(zero_pred).is_some_and(|zb| {
                    zb.preds.len() == 1
                        && !zb.preds[0].is_catch
                        && zb.preds[0].block.index() == val_pred
                });
                if !z_ok {
                    continue;
                }
                let cond_proves_zero = c.blocks.get(val_pred).is_some_and(|vb| match &vb.term {
                    CanonTerm::If {
                        pred: CanonPred::Int(Cond::Eq),
                        lhs: CanonOperand::Val(lv),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_,
                        else_,
                    } => *lv == v && then_.index() == zero_pred && else_.index() == bi,
                    CanonTerm::If {
                        pred: CanonPred::Int(Cond::Ne),
                        lhs: CanonOperand::Val(lv),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_,
                        else_,
                    } => *lv == v && then_.index() == bi && else_.index() == zero_pred,
                    _ => false,
                });
                if cond_proves_zero {
                    copy_of_aliases.insert(phi.dst, CanonOperand::Val(v));
                    to_remove.push(pi);
                    changed = true;
                }
            }
            if !to_remove.is_empty() {
                if let Some(blk_mut) = c.blocks.get_mut(bi) {
                    for pi in to_remove.into_iter().rev() {
                        blk_mut.phis.remove(pi);
                    }
                }
            }
        }
    }

    // (f) Fold `b = Boxing.box*(x)` followed by `u = Box/Number.xxxValue(b)` -> `u = x` (and drop
    //     `b` if dead). `Boxing.box*` returns a non-null standard box with identical primitive value.
    {
        let boxing_ty = cache.boxing_ty;
        let mut boxed_prims: BTreeMap<CanonValueId, (CanonOperand, &'static str)> = BTreeMap::new();
        for blk in &c.blocks {
            for inst in &blk.insts {
                if let CanonOp::Invoke {
                    dst: Some(dst),
                    kind: CanonInvokeKind::Static,
                    target,
                    args,
                } = &inst.op
                {
                    if let [arg0] = args.as_slice() {
                        let box_unbox = match target {
                            CanonMethod::External {
                                class,
                                name,
                                is_std_box_value_of: true,
                                ..
                            } if &**name == "valueOf" => match symbols.type_desc(*class) {
                                "Ljava/lang/Boolean;" => Some("booleanValue"),
                                "Ljava/lang/Byte;" => Some("byteValue"),
                                "Ljava/lang/Character;" => Some("charValue"),
                                "Ljava/lang/Short;" => Some("shortValue"),
                                "Ljava/lang/Integer;" => Some("intValue"),
                                "Ljava/lang/Long;" => Some("longValue"),
                                "Ljava/lang/Float;" => Some("floatValue"),
                                "Ljava/lang/Double;" => Some("doubleValue"),
                                _ => None,
                            },
                            CanonMethod::External { class, name, .. }
                                if boxing_ty == Some(*class) =>
                            {
                                match &**name {
                                    "boxBoolean" => Some("booleanValue"),
                                    "boxByte" => Some("byteValue"),
                                    "boxChar" => Some("charValue"),
                                    "boxShort" => Some("shortValue"),
                                    "boxInt" => Some("intValue"),
                                    "boxLong" => Some("longValue"),
                                    "boxFloat" => Some("floatValue"),
                                    "boxDouble" => Some("doubleValue"),
                                    _ => None,
                                }
                            }
                            CanonMethod::Defined(mid)
                                if runtime.is(*mid, dexrs_kotlin::RuntimeRole::Boxing) =>
                            {
                                symbols
                                    .get_method(*mid)
                                    .and_then(|ms| symbols.get_string(ms.name))
                                    .and_then(|n| match n {
                                        "boxBoolean" => Some("booleanValue"),
                                        "boxByte" => Some("byteValue"),
                                        "boxChar" => Some("charValue"),
                                        "boxShort" => Some("shortValue"),
                                        "boxInt" => Some("intValue"),
                                        "boxLong" => Some("longValue"),
                                        "boxFloat" => Some("floatValue"),
                                        "boxDouble" => Some("doubleValue"),
                                        _ => None,
                                    })
                            }
                            _ => None,
                        };
                        if let Some(unbox_name) = box_unbox {
                            boxed_prims.insert(*dst, (arg0.clone(), unbox_name));
                        }
                    }
                }
            }
        }
        if !boxed_prims.is_empty() {
            let mut unboxed_boxes: BTreeSet<CanonValueId> = BTreeSet::new();
            for bi in 0..c.blocks.len() {
                let mut i = 0;
                while let Some(inst) = c.blocks.get(bi).and_then(|b| b.insts.get(i)) {
                    fuel.consume(1).ok()?;
                    let matched = match &inst.op {
                        CanonOp::Invoke {
                            dst: Some(dst),
                            kind: CanonInvokeKind::Virtual,
                            target: CanonMethod::External { class, name, .. },
                            args,
                        } if args.len() == 1 => {
                            let cdesc = symbols.type_desc(*class);
                            let is_box_or_num = matches!(
                                cdesc,
                                "Ljava/lang/Number;"
                                    | "Ljava/lang/Boolean;"
                                    | "Ljava/lang/Byte;"
                                    | "Ljava/lang/Character;"
                                    | "Ljava/lang/Short;"
                                    | "Ljava/lang/Integer;"
                                    | "Ljava/lang/Long;"
                                    | "Ljava/lang/Float;"
                                    | "Ljava/lang/Double;"
                            );
                            if is_box_or_num {
                                if let CanonOperand::Val(bv) = &args[0] {
                                    boxed_prims
                                        .get(bv)
                                        .filter(|(_, uname)| &**name == *uname)
                                        .map(|(orig, _)| (*dst, *bv, orig.clone()))
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    if let Some((udst, bv, orig)) = matched {
                        copy_of_aliases.insert(udst, orig);
                        unboxed_boxes.insert(bv);
                        if let Some(blk_mut) = c.blocks.get_mut(bi) {
                            blk_mut.insts.remove(i);
                        }
                        changed = true;
                        continue;
                    }
                    i += 1;
                }
            }
            if !unboxed_boxes.is_empty() {
                let uses_after = count_uses(c, fuel)?;
                for blk in &mut c.blocks {
                    blk.insts.retain(|inst| {
                        if let CanonOp::Invoke { dst: Some(dst), .. } = &inst.op {
                            if unboxed_boxes.contains(dst)
                                && uses_after.get(dst.index()).copied().unwrap_or(0) == 0
                            {
                                changed = true;
                                return false;
                            }
                        }
                        true
                    });
                }
            }
        }
    }

    // (g) Flatten nested purely-local `StringBuilder`s in the same block:
    //     `sb_in = new SB(); sb_in.append(prim/String)...; s = sb_in.toString(); ...; sb_out.append(s)`
    //     when `sb_in` only appends immutable `String`/primitive values (no `Object.toString()` side
    //     effects), `sb_in` never escapes, and `s` is used ONLY by `sb_out.append(s)` in the same
    //     block: splice `sb_in`'s appends in place of `sb_out.append(s)` and remove `sb_in`.
    if let Some(sb_t) = sb_ty {
        let has_sb_new = c.blocks.iter().any(|blk| {
            blk.insts
                .iter()
                .any(|inst| matches!(inst.op, CanonOp::NewInstance { ty, .. } if ty == sb_t))
        });
        if has_sb_new {
            let mut sb_flat_changed = true;
            while sb_flat_changed {
                sb_flat_changed = false;
                let uses_cur = count_uses(c, fuel)?;
                for bi in 0..c.blocks.len() {
                    fuel.consume(1).ok()?;
                    let Some(blk) = c.blocks.get(bi) else {
                        continue;
                    };
                    // Find a candidate `(new_idx, sb_in, to_str_idx, str_val, append_ops, outer_idx)`.
                    let mut found: Option<(
                        Vec<usize>,
                        Vec<(CanonMethod, CanonOperand, CanonProv)>,
                        usize,
                        CanonValueId,
                    )> = None;
                    for (ni, inst) in blk.insts.iter().enumerate() {
                        let CanonOp::NewInstance { dst: sb_in, ty } = inst.op else {
                            continue;
                        };
                        if ty != sb_t {
                            continue;
                        }
                        let mut remove_indices = vec![ni];
                        let mut parts: Vec<(CanonMethod, CanonOperand, CanonProv)> = Vec::new();
                        let mut str_val: Option<(usize, CanonValueId)> = None;
                        let mut ok = true;
                        let mut saw_init = false;
                        let mut sb_uses_in_block = 0u32;
                        for (j, jinst) in blk.insts.iter().enumerate().skip(ni + 1) {
                            let mut uses_sb = false;
                            jinst.op.for_each_operand(|op| {
                                if *op == CanonOperand::Val(sb_in) {
                                    uses_sb = true;
                                }
                            });
                            if !uses_sb {
                                continue;
                            }
                            if str_val.is_some() {
                                // `sb_in` used again after `toString()`.
                                ok = false;
                                break;
                            }
                            match &jinst.op {
                                CanonOp::Invoke {
                                    dst: None,
                                    kind: CanonInvokeKind::Direct,
                                    target,
                                    args,
                                } if !saw_init
                                    && args.first() == Some(&CanonOperand::Val(sb_in))
                                    && method_matches_ty(symbols, target, sb_t, "<init>", None) =>
                                {
                                    saw_init = true;
                                    sb_uses_in_block += 1;
                                    remove_indices.push(j);
                                    if args.len() == 2 {
                                        // `new StringBuilder(String)` initial segment.
                                        if matches!(
                                            target,
                                            CanonMethod::External { desc, .. }
                                                if &**desc == "(Ljava/lang/String;)V"
                                        ) {
                                            let app_str = cache.sb_ext_app_str(sb_t);
                                            parts.push((app_str, args[1].clone(), jinst.prov));
                                        } else {
                                            ok = false;
                                            break;
                                        }
                                    } else if args.len() != 1 {
                                        ok = false;
                                        break;
                                    }
                                }
                                CanonOp::Invoke {
                                    dst: None,
                                    kind: CanonInvokeKind::Virtual,
                                    target,
                                    args,
                                } if saw_init
                                    && args.len() == 2
                                    && args[0] == CanonOperand::Val(sb_in)
                                    && args[1] != CanonOperand::Val(sb_in)
                                    && method_matches_ty(symbols, target, sb_t, "append", None) =>
                                {
                                    // Only immutable `String` / primitive appends (no `Object.toString()`
                                    // or `CharSequence` side effects).
                                    let pure_append = match target {
                                        CanonMethod::External { desc, .. } => matches!(
                                            &**desc,
                                            "(Ljava/lang/String;)Ljava/lang/StringBuilder;"
                                                | "(Z)Ljava/lang/StringBuilder;"
                                                | "(C)Ljava/lang/StringBuilder;"
                                                | "(I)Ljava/lang/StringBuilder;"
                                                | "(J)Ljava/lang/StringBuilder;"
                                                | "(F)Ljava/lang/StringBuilder;"
                                                | "(D)Ljava/lang/StringBuilder;"
                                        ),
                                        _ => false,
                                    };
                                    if !pure_append {
                                        ok = false;
                                        break;
                                    }
                                    sb_uses_in_block += 1;
                                    remove_indices.push(j);
                                    parts.push((target.clone(), args[1].clone(), jinst.prov));
                                }
                                CanonOp::Invoke {
                                    dst: Some(sv),
                                    kind: CanonInvokeKind::Virtual,
                                    target,
                                    args,
                                } if saw_init
                                    && args.len() == 1
                                    && args[0] == CanonOperand::Val(sb_in)
                                    && method_matches_ty(
                                        symbols,
                                        target,
                                        sb_t,
                                        "toString",
                                        Some("()Ljava/lang/String;"),
                                    ) =>
                                {
                                    sb_uses_in_block += 1;
                                    remove_indices.push(j);
                                    str_val = Some((j, *sv));
                                }
                                _ => {
                                    ok = false;
                                    break;
                                }
                            }
                        }
                        if !ok || !saw_init {
                            continue;
                        }
                        let Some((to_str_idx, sv)) = str_val else {
                            continue;
                        };
                        if uses_cur.get(sb_in.index()).copied().unwrap_or(0) != sb_uses_in_block {
                            continue;
                        }
                        if uses_cur.get(sv.index()).copied().unwrap_or(0) != 1 {
                            continue;
                        }
                        // Find the single consumer `sb_out.append(sv)` later in the same block.
                        let outer_hit = blk.insts.iter().enumerate().skip(to_str_idx + 1).find_map(
                            |(k, kinst)| match &kinst.op {
                                CanonOp::Invoke {
                                    dst: None,
                                    kind: CanonInvokeKind::Virtual,
                                    target,
                                    args,
                                } if args.len() == 2
                                    && args[1] == CanonOperand::Val(sv)
                                    && method_matches_ty(
                                        symbols,
                                        target,
                                        sb_t,
                                        "append",
                                        Some("(Ljava/lang/String;)Ljava/lang/StringBuilder;"),
                                    ) =>
                                {
                                    if let CanonOperand::Val(sb_out) = args[0] {
                                        (sb_out != sb_in).then_some((k, sb_out))
                                    } else {
                                        None
                                    }
                                }
                                _ => None,
                            },
                        );
                        if let Some((outer_idx, sb_out)) = outer_hit {
                            found = Some((remove_indices, parts, outer_idx, sb_out));
                            break;
                        }
                    }
                    if let Some((remove_indices, parts, outer_idx, sb_out)) = found {
                        if let Some(blk_mut) = c.blocks.get_mut(bi) {
                            let rem_set: BTreeSet<usize> = remove_indices.into_iter().collect();
                            let mut new_insts =
                                Vec::with_capacity(blk_mut.insts.len() + parts.len());
                            for (idx, inst) in blk_mut.insts.drain(..).enumerate() {
                                if rem_set.contains(&idx) {
                                    continue;
                                }
                                if idx == outer_idx {
                                    for (target, arg, prov) in &parts {
                                        new_insts.push(CanonInst {
                                            op: CanonOp::Invoke {
                                                dst: None,
                                                kind: CanonInvokeKind::Virtual,
                                                target: target.clone(),
                                                args: vec![CanonOperand::Val(sb_out), arg.clone()],
                                            },
                                            prov: *prov,
                                        });
                                    }
                                    continue;
                                }
                                new_insts.push(inst);
                            }
                            blk_mut.insts = new_insts;
                        }
                        changed = true;
                        sb_flat_changed = true;
                    }
                }
            }
        }

        // (g2) Coalesce adjacent constant `String` / `char` appends on the same `StringBuilder`
        //      (e.g. `sb.append(" a"); sb.append(' ')` -> `sb.append(" a ")`, common after (g)).
        for blk in &mut c.blocks {
            let mut i = 0;
            while i + 1 < blk.insts.len() {
                fuel.consume(1).ok()?;
                let extract_const_str = |inst: &CanonInst| -> Option<(CanonValueId, Vec<u16>)> {
                    if let CanonOp::Invoke {
                        dst: None,
                        kind: CanonInvokeKind::Virtual,
                        target:
                            CanonMethod::External {
                                class, name, desc, ..
                            },
                        args,
                    } = &inst.op
                    {
                        if *class == sb_t && &**name == "append" && args.len() == 2 {
                            if let CanonOperand::Val(sb) = args[0] {
                                if &**desc == "(Ljava/lang/String;)Ljava/lang/StringBuilder;" {
                                    if let CanonOperand::Const(CanonConst::Str(units)) = &args[1] {
                                        return Some((sb, units.to_vec()));
                                    }
                                } else if &**desc == "(C)Ljava/lang/StringBuilder;" {
                                    if let CanonOperand::Const(CanonConst::I32(ch)) = args[1] {
                                        if let Ok(u) = u16::try_from(ch) {
                                            return Some((sb, vec![u]));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    None
                };
                if let (Some((sb1, mut u1)), Some((sb2, u2))) = (
                    extract_const_str(&blk.insts[i]),
                    extract_const_str(&blk.insts[i + 1]),
                ) {
                    if sb1 == sb2 {
                        u1.extend_from_slice(&u2);
                        blk.insts[i].op = CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Virtual,
                            target: cache.sb_ext_app_str(sb_t),
                            args: vec![
                                CanonOperand::Val(sb1),
                                CanonOperand::Const(CanonConst::Str(Rc::from(u1))),
                            ],
                        };
                        blk.insts.remove(i + 1);
                        changed = true;
                        continue;
                    }
                }
                i += 1;
            }
        }
    }

    // (h) Hoist identical pure `Binary(op, kind, x_i, Const(C))` out of all predecessors of a phi
    //     into the merge block (R8 sinks `+ 100` into every catch/branch pred of a phi).
    //     Skip pure forwarding blocks ending in `Goto(_)` so we never ping-pong with goto-threading!
    let has_phis_hi = c.blocks.iter().any(|b| !b.phis.is_empty());
    let mut hoisted_any = false;
    let mut uses_hoist_opt: Option<Vec<u32>> = None;
    if has_phis_hi {
        if changed {
            *indices_clean = false;
        }
        c.ensure_indices(indices_clean, fuel)?;
        let uses_hoist = count_uses(c, fuel)?;
        for bi in 0..c.blocks.len() {
            let Some(blk) = c.blocks.get(bi) else {
                continue;
            };
            if blk.preds.len() < 2
                || blk.preds.iter().any(|p| p.is_catch)
                || blk.phis.is_empty()
                || matches!(blk.term, CanonTerm::Goto(_))
            {
                continue;
            }
            let pred_ids: Vec<usize> = blk.preds.iter().map(|p| p.block.index()).collect();
            // Distinct predecessors with no catches and ending with `Goto(bi)`.
            let unique_preds: BTreeSet<usize> = pred_ids.iter().copied().collect();
            if unique_preds.len() != pred_ids.len() || unique_preds.contains(&bi) {
                continue;
            }
            let preds_ok = pred_ids.iter().all(|&pi| {
                c.blocks
                    .get(pi)
                    .is_some_and(|pb| pb.term == CanonTerm::Goto(CanonBlockId(bi as u32)))
            });
            if !preds_ok {
                continue;
            }
            let mut hoisted: Option<(
                usize,
                CanonValueId,
                BinOp,
                NumKind,
                CanonOperand,
                CanonProv,
                Vec<(usize, usize, CanonOperand)>,
            )> = None;
            for (phi_idx, phi) in blk.phis.iter().enumerate() {
                if phi.args.len() != pred_ids.len() {
                    continue;
                }
                let mut spec: Option<(BinOp, NumKind, CanonOperand, CanonProv)> = None;
                let mut sources: Vec<(usize, usize, CanonOperand)> =
                    Vec::with_capacity(pred_ids.len());
                let mut all_match = true;
                for (&pi, arg) in pred_ids.iter().zip(&phi.args) {
                    let CanonOperand::Val(av) = arg else {
                        all_match = false;
                        break;
                    };
                    if uses_hoist.get(av.index()).copied().unwrap_or(0) != 1 {
                        all_match = false;
                        break;
                    }
                    let Some(pb) = c.blocks.get(pi) else {
                        all_match = false;
                        break;
                    };
                    let hit = pb.insts.last().and_then(|inst| {
                        let ii = pb.insts.len() - 1;
                        if let CanonOp::Binary {
                            dst,
                            op,
                            kind,
                            lhs,
                            rhs,
                        } = &inst.op
                        {
                            if dst == av
                                && matches!(
                                    op,
                                    BinOp::Add
                                        | BinOp::Sub
                                        | BinOp::Mul
                                        | BinOp::And
                                        | BinOp::Or
                                        | BinOp::Xor
                                        | BinOp::Shl
                                        | BinOp::Shr
                                        | BinOp::Ushr
                                )
                                && matches!(rhs, CanonOperand::Const(_))
                            {
                                return Some((ii, *op, *kind, lhs.clone(), rhs.clone(), inst.prov));
                            }
                        }
                        None
                    });
                    let Some((ii, op, kind, lhs, rhs, prov)) = hit else {
                        all_match = false;
                        break;
                    };
                    match &spec {
                        None => spec = Some((op, kind, rhs, prov)),
                        Some((sop, skind, srhs, _))
                            if *sop == op && *skind == kind && *srhs == rhs => {}
                        _ => {
                            all_match = false;
                            break;
                        }
                    }
                    sources.push((pi, ii, lhs));
                }
                if all_match {
                    if let Some((op, kind, rhs, prov)) = spec {
                        hoisted = Some((phi_idx, phi.dst, op, kind, rhs, prov, sources));
                        break;
                    }
                }
            }
            if let Some((phi_idx, old_dst, op, kind, rhs, prov, sources)) = hoisted {
                let new_phi_dst = c.alloc_val(None);
                let mut new_args = Vec::with_capacity(sources.len());
                for (pi, ii, lhs) in sources {
                    if let Some(pb) = c.blocks.get_mut(pi) {
                        pb.insts.remove(ii);
                    }
                    new_args.push(lhs);
                }
                if let Some(blk_mut) = c.blocks.get_mut(bi) {
                    blk_mut.phis[phi_idx].dst = new_phi_dst;
                    blk_mut.phis[phi_idx].args = new_args;
                    blk_mut.insts.insert(
                        0,
                        CanonInst {
                            op: CanonOp::Binary {
                                dst: old_dst,
                                op,
                                kind,
                                lhs: CanonOperand::Val(new_phi_dst),
                                rhs,
                            },
                            prov,
                        },
                    );
                }
                changed = true;
                hoisted_any = true;
            }
        }
        if !hoisted_any {
            uses_hoist_opt = Some(uses_hoist);
        }
    }

    // (i) Pure-unary constant-arm split on `Goto(J)` merge/catch blocks:
    //     When block `H` has no catches, `term == Goto(J)`, a single pure `r = Unary(NegInt, p)`
    //     instruction where `p` is a phi in `H` (with `H.exception` unused), and some pred `P_k`
    //     passes `Const(c)` while remaining preds pass non-constants, split `P_k` off `H` onto a
    //     fresh empty block `H_k -> J` supplying `Const(c.wrapping_neg())` directly to `J`'s phis!
    if has_phis_hi {
        let uses_split = if let Some(u) = uses_hoist_opt {
            u
        } else {
            c.rebuild_indices_fueled(fuel)?;
            *indices_clean = true;
            count_uses(c, fuel)?
        };
        for hi in 0..c.blocks.len() {
            let Some(hblk) = c.blocks.get(hi) else {
                continue;
            };
            if !hblk.catches.is_empty()
                || hblk.insts.len() != 1
                || hblk.phis.len() != 1
                || hblk.preds.len() < 2
            {
                continue;
            }
            let CanonTerm::Goto(j_bid) = hblk.term else {
                continue;
            };
            if j_bid.index() == hi {
                continue;
            }
            if let Some(exc_v) = hblk.exception {
                if uses_split.get(exc_v.index()).copied().unwrap_or(0) != 0 {
                    continue;
                }
            }
            let phi = &hblk.phis[0];
            let CanonOp::Unary {
                dst: r_dst,
                op: UnOp::NegInt,
                src: CanonOperand::Val(src_v),
            } = &hblk.insts[0].op
            else {
                continue;
            };
            if *src_v != phi.dst || uses_split.get(phi.dst.index()).copied().unwrap_or(0) != 1 {
                continue;
            }
            if phi.args.len() != hblk.preds.len() {
                continue;
            }
            // Only split when at least one pred passes `Const(I32(c))`, every edge from that
            // same `(block, is_catch)` pred carries the same constant, and at least one pred
            // passes non-const.
            let const_arm = phi.args.iter().enumerate().find_map(|(k, a)| {
                let CanonOperand::Const(CanonConst::I32(cv)) = a else {
                    return None;
                };
                let pred = hblk.preds[k];
                let all_same_pred_match = hblk
                    .preds
                    .iter()
                    .zip(&phi.args)
                    .all(|(&p, arg)| p != pred || arg == a);
                all_same_pred_match.then_some((k, *cv))
            });
            let Some((arm_idx, cv)) = const_arm else {
                continue;
            };
            if phi
                .args
                .iter()
                .all(|a| matches!(a, CanonOperand::Const(CanonConst::I32(_))))
            {
                continue;
            }
            // Check `J`'s phis only use `r_dst` from `hi` (and `r_dst` has no other uses outside `J`'s phis).
            let Some(jblk) = c.blocks.get(j_bid.index()) else {
                continue;
            };
            let Some(hi_pos_in_j) = jblk
                .preds
                .iter()
                .position(|p| !p.is_catch && p.block.index() == hi)
            else {
                continue;
            };
            let r_dst = *r_dst;
            let j_uses_r = jblk
                .phis
                .iter()
                .filter(|jp| jp.args.get(hi_pos_in_j) == Some(&CanonOperand::Val(r_dst)))
                .count() as u32;
            if j_uses_r == 0 || uses_split.get(r_dst.index()).copied().unwrap_or(0) != j_uses_r {
                continue;
            }
            let pred = hblk.preds[arm_idx];
            let h_bid = CanonBlockId(hi as u32);
            let new_bid = CanonBlockId(c.blocks.len() as u32);
            let h_prov = hblk.term_prov;
            let new_exc = pred.is_catch.then(|| c.alloc_val(None));
            // Redirect all matching edges from `pred.block` -> `h_bid` to `new_bid`.
            let mut redirected = 0usize;
            if let Some(pblk) = c.blocks.get_mut(pred.block.index()) {
                if pred.is_catch {
                    for ca in &mut pblk.catches {
                        if ca.handler == h_bid {
                            ca.handler = new_bid;
                            redirected += 1;
                        }
                    }
                } else {
                    pblk.term.for_each_target_mut(|t| {
                        if *t == h_bid {
                            *t = new_bid;
                            redirected += 1;
                        }
                    });
                }
            }
            c.blocks.push(CanonBlock {
                preds: vec![pred; redirected],
                phis: Vec::new(),
                exception: new_exc,
                insts: Vec::new(),
                term: CanonTerm::Goto(j_bid),
                term_prov: h_prov,
                catches: Vec::new(),
            });
            // Remove all matching `pred` edges from `H`'s phi and preds.
            if let Some(hblk_mut) = c.blocks.get_mut(hi) {
                for idx in (0..hblk_mut.preds.len()).rev() {
                    if hblk_mut.preds[idx] == pred {
                        hblk_mut.preds.remove(idx);
                        if idx < hblk_mut.phis[0].args.len() {
                            hblk_mut.phis[0].args.remove(idx);
                        }
                    }
                }
            }
            // Append new incoming edge `(new_bid, Const(-cv))` to `J`'s preds & phis.
            let neg_cv = CanonOperand::Const(CanonConst::I32(cv.wrapping_neg()));
            if let Some(jblk_mut) = c.blocks.get_mut(j_bid.index()) {
                jblk_mut.preds.push(CanonPredEdge {
                    block: new_bid,
                    is_catch: false,
                });
                for jp in &mut jblk_mut.phis {
                    let incoming = if jp.args.get(hi_pos_in_j) == Some(&CanonOperand::Val(r_dst)) {
                        neg_cv.clone()
                    } else {
                        jp.args[hi_pos_in_j].clone()
                    };
                    jp.args.push(incoming);
                }
            }
            changed = true;
            *indices_clean = false;
            break;
        }
    }

    // (j) Coalesce adjacent `RememberKeys` ops in the same block (Compose `remember(a, b)` emits
    //     separate `RememberParam(a)` + `RememberKey(b)` on the original side vs one combined
    //     `RememberKeys([a, b])` on the lowered side).
    for blk in &mut c.blocks {
        let mut i = 0;
        while i + 1 < blk.insts.len() {
            fuel.consume(1).ok()?;
            let can_merge = matches!(
                (&blk.insts[i].op, &blk.insts[i + 1].op),
                (CanonOp::RememberKeys { .. }, CanonOp::RememberKeys { .. })
            );
            if can_merge {
                let next = blk.insts.remove(i + 1);
                if let (CanonOp::RememberKeys { keys: k1 }, CanonOp::RememberKeys { keys: k2 }) =
                    (&mut blk.insts[i].op, next.op)
                {
                    k1.extend(k2);
                }
                changed = true;
                continue;
            }
            i += 1;
        }
    }

    if !copy_of_aliases.is_empty() {
        replace_uses_map(c, &copy_of_aliases, fuel)?;
    }

    c.ensure_indices(indices_clean, fuel)?;
    if canonicalise_kotlin_stdlib_inlines(c, ctx, kp, cache, fuel)? {
        changed = true;
    }

    Some(changed)
}

/// Removes all outgoing normal (non-catch) predecessor edges from `bi` in every successor block's
/// `preds` and `phis`.
fn remove_outgoing_normal_edges(c: &mut CanonIr, bi: usize) {
    let from = CanonBlockId(bi as u32);
    let mut succs: Vec<CanonBlockId> = Vec::new();
    if let Some(blk) = c.blocks.get(bi) {
        blk.term.for_each_target(|t| succs.push(t));
    }
    succs.sort();
    succs.dedup();
    for s_bid in succs {
        if let Some(sblk) = c.blocks.get_mut(s_bid.index()) {
            let mut idx = 0;
            while let Some(pred) = sblk.preds.get(idx).copied() {
                if pred.block == from && !pred.is_catch {
                    sblk.preds.remove(idx);
                    for phi in &mut sblk.phis {
                        if idx < phi.args.len() {
                            phi.args.remove(idx);
                        }
                    }
                } else {
                    idx += 1;
                }
            }
        }
    }
}

/// Splits block `bi` at instruction index `i`, removing instruction `i` itself and moving
/// `insts[i + 1..]` + `term` into a newly allocated continuation block `cont_bid`.
/// Normal predecessor edges from `bi` to its old successors are updated to point from `cont_bid`,
/// and catch handler edges from `bi` are duplicated for `cont_bid` if `bi` has catches.
fn split_block_removing_inst(
    c: &mut CanonIr,
    bi: usize,
    i: usize,
) -> (CanonBlockId, Vec<CanonCatch>, CanonProv) {
    let from = CanonBlockId(bi as u32);
    let cont_bid = CanonBlockId(c.blocks.len() as u32);
    let (tail_insts, old_term, term_prov, old_catches) = if let Some(blk) = c.blocks.get_mut(bi) {
        let mut tail = blk.insts.split_off(i);
        if !tail.is_empty() {
            tail.remove(0);
        }
        let term = std::mem::replace(&mut blk.term, CanonTerm::Goto(cont_bid));
        let tp = blk.term_prov;
        let catches = blk.catches.clone();
        (tail, term, tp, catches)
    } else {
        return (cont_bid, Vec::new(), CanonProv::Empty);
    };
    let mut succs: Vec<CanonBlockId> = Vec::new();
    old_term.for_each_target(|t| succs.push(t));
    succs.sort();
    succs.dedup();
    for s_bid in succs {
        if let Some(sblk) = c.blocks.get_mut(s_bid.index()) {
            let mut moved = false;
            for p in &mut sblk.preds {
                if p.block == from && !p.is_catch {
                    p.block = cont_bid;
                    moved = true;
                }
            }
            // Keep `sblk.preds` (and matching `sblk.phis` columns) in ascending predecessor
            // block-id order (matching `rebuild_indices_fueled`), preserving relative order of
            // duplicate edges (e.g. `If { then_ == else_ }` keeps `then_` before `else_`).
            if moved && sblk.preds.len() > 1 {
                let mut order: Vec<usize> = (0..sblk.preds.len()).collect();
                order.sort_by_key(|&idx| {
                    sblk.preds
                        .get(idx)
                        .map_or((u32::MAX, true), |p| (p.block.0, p.is_catch))
                });
                let new_preds: Vec<CanonPredEdge> = order
                    .iter()
                    .filter_map(|&idx| sblk.preds.get(idx).copied())
                    .collect();
                sblk.preds = new_preds;
                for phi in &mut sblk.phis {
                    if phi.args.len() == order.len() {
                        let new_args: Vec<CanonOperand> = order
                            .iter()
                            .filter_map(|&idx| phi.args.get(idx).cloned())
                            .collect();
                        phi.args = new_args;
                    }
                }
            }
        }
    }
    let has_catches = !old_catches.is_empty();
    c.blocks.push(CanonBlock {
        preds: Vec::new(),
        phis: Vec::new(),
        exception: None,
        insts: tail_insts,
        term: old_term,
        term_prov,
        catches: old_catches.clone(),
    });
    if has_catches {
        add_catch_pred_clone(c, from, cont_bid, &old_catches);
    }
    (cont_bid, old_catches, term_prov)
}

/// Duplicates `from`'s catch-edge entries in each handler's `preds` / `phis` for newly created
/// throwing block `new_blk`.
fn add_catch_pred_clone(
    c: &mut CanonIr,
    from: CanonBlockId,
    new_blk: CanonBlockId,
    catches: &[CanonCatch],
) {
    let mut handlers: Vec<CanonBlockId> = catches.iter().map(|ca| ca.handler).collect();
    handlers.sort();
    handlers.dedup();
    for h_bid in handlers {
        if let Some(hblk) = c.blocks.get_mut(h_bid.index()) {
            if let Some(pos) = hblk
                .preds
                .iter()
                .position(|p| p.block == from && p.is_catch)
            {
                hblk.preds.push(CanonPredEdge {
                    block: new_blk,
                    is_catch: true,
                });
                for phi in &mut hblk.phis {
                    if let Some(arg) = phi.args.get(pos).cloned() {
                        phi.args.push(arg);
                    }
                }
            }
        }
    }
}

/// Checks whether `target` resolves to a Kotlin method whose Kotlin metadata return type is
/// `kotlin/Nothing`. Returns `Some(is_final_or_static)` when true, where `is_final_or_static`
/// indicates the callee cannot be overridden to return normally.
fn is_kotlin_nothing_method(
    kp: &dexrs_kotlin::KotlinProgram,
    ctx: &CanonCtx<'_>,
    kind: CanonInvokeKind,
    target: &CanonMethod,
) -> Option<bool> {
    let (CanonMethod::Defined(mid) | CanonMethod::Raw(mid)) = *target else {
        return None;
    };
    let kf = kp
        .decl_of_method(mid)
        .and_then(|d| kp.index().function(d))
        .or_else(|| {
            kp.library()
                .method(mid)
                .and_then(|d| kp.library().function(d))
        })?;
    if !matches!(
        &kf.return_type.classifier,
        dexrs_kotlin::KmClassifier::Class(name) if name == "kotlin/Nothing"
    ) {
        return None;
    }
    let is_final_or_static = matches!(kind, CanonInvokeKind::Static | CanonInvokeKind::Direct)
        || kf.flags.modality() == dexrs_kotlin::KmModality::Final
        || ctx.program.symbols().get_method(mid).is_some_and(|ms| {
            ctx.program
                .class_decl(ms.class)
                .is_some_and(|cd| cd.access.is_final())
        });
    Some(is_final_or_static)
}

/// Returns `true` iff the suffix after a `kotlin/Nothing`-returning invoke at `blk.insts[i]` is
/// strictly either:
/// 1. the `new KotlinNothingValueException(); <init>(); throw` sequence deleted by `stdlib.rs`, OR
/// 2. an unreachable synthetic fallthrough tail immediately after a `final`/`static` `Nothing`
///    call (`return` / `return 0` / `return Unit.INSTANCE` emitted when kotlinc/lowering omits
///    `throw KotlinNothingValueException()`).
///
/// Never truncates arbitrary post-call instructions or custom throws.
fn can_truncate_nothing_tail(
    blk: &CanonBlock,
    i: usize,
    is_final_or_static: bool,
    knve_ty: Option<TypeId>,
    unit_ty: Option<TypeId>,
    symbols: &dexrs_model::Symbols,
) -> bool {
    let Some(rest) = blk.insts.get((i + 1)..) else {
        return false;
    };
    if rest.is_empty() && blk.term == CanonTerm::Throw(CanonOperand::Const(CanonConst::I32(0))) {
        return false;
    }
    if let (Some(knve), [i0, i1]) = (knve_ty, rest) {
        if let (
            CanonOp::NewInstance { dst: exc_v, ty },
            CanonOp::Invoke {
                dst: None,
                kind: CanonInvokeKind::Direct,
                target: ctor,
                args,
            },
        ) = (&i0.op, &i1.op)
        {
            if *ty == knve
                && args.as_slice() == [CanonOperand::Val(*exc_v)]
                && method_matches_ty(symbols, ctor, knve, "<init>", Some("()V"))
                && blk.term == CanonTerm::Throw(CanonOperand::Val(*exc_v))
            {
                return true;
            }
        }
    }
    if !is_final_or_static {
        return false;
    }
    if rest.is_empty() {
        return matches!(
            &blk.term,
            CanonTerm::Return(
                None | Some(CanonOperand::Const(CanonConst::I32(0) | CanonConst::I64(0)))
            )
        );
    }
    if let (Some(ut), [only]) = (unit_ty, rest) {
        if let CanonOp::StaticGet { dst, field, .. } = &only.op {
            let is_unit_inst = match field {
                CanonField::Defined(fid) | CanonField::Raw(fid) => {
                    symbols.get_field(*fid).is_some_and(|fs| {
                        fs.class == ut && symbols.get_string(fs.name) == Some("INSTANCE")
                    })
                }
                CanonField::External { class, name, .. } => *class == ut && &**name == "INSTANCE",
            };
            if is_unit_inst && blk.term == CanonTerm::Return(Some(CanonOperand::Val(*dst))) {
                return true;
            }
        }
    }
    false
}

/// Exact canonicalisations for `@PublishedApi internal` Kotlin stdlib helpers that cannot be
/// called directly from user Kotlin code (`throwIndexOverflow`, `throwCountOverflow`,
/// `MapsKt.mapCapacity`, `ProgressionUtilKt.getProgressionLastElement`, and unreachable code
/// following `Nothing`-returning calls).
#[allow(
    clippy::indexing_slicing,
    clippy::items_after_statements,
    reason = "bounds-checked block and operand indexing inside stdlib canonicalisation"
)]
fn canonicalise_kotlin_stdlib_inlines(
    c: &mut CanonIr,
    ctx: &CanonCtx<'_>,
    kp: &dexrs_kotlin::KotlinProgram,
    cache: &CanonCache,
    fuel: &mut Fuel,
) -> Option<bool> {
    let symbols = ctx.program.symbols();
    let ck_ty = cache.collections_kt_ty;
    let knve_ty = cache.knve_ty;
    let unit_ty = cache.unit_ty;
    let maps_kt_ty = cache.maps_kt_ty;
    let prog_util_ty = cache.prog_util_ty;
    let close_kt_ty = cache.close_kt_ty;
    let closeable_ty = cache.closeable_ty;
    let result_ty = cache.result_ty;
    let result_kt_ty = cache.result_kt_ty;
    let str_ty = cache.str_ty;
    let sb_ty = cache.sb_ty;
    let throwable_ty = ctx.program.throwable_type();
    let ae_ty = cache.ae_ty;
    let math_ty = cache.math_ty;
    let int_ty = cache.int_ty;
    let float_ty = cache.float_ty;

    let mut result_ctor_aliases: BTreeMap<CanonValueId, CanonOperand> = BTreeMap::new();

    let mut changed = false;
    let mut bi = 0usize;
    while bi < c.blocks.len() {
        let mut i = 0usize;
        while i < c.blocks.get(bi).map_or(0, |b| b.insts.len()) {
            fuel.consume(1).ok()?;
            let inst_prov = c.blocks[bi].insts[i].prov;
            enum Action {
                None,
                OverflowThrow(&'static str),
                NothingTruncate,
                MapCapacity {
                    dst: CanonValueId,
                    arg: CanonOperand,
                },
                ProgLast {
                    dst: CanonValueId,
                    start: CanonOperand,
                    end: CanonOperand,
                    step: i32,
                },
                CloseFinally {
                    closeable: CanonOperand,
                    cause: CanonOperand,
                },
                ResultCtorId {
                    dst: CanonValueId,
                    arg: CanonOperand,
                },
                ResultPred {
                    dst: CanonValueId,
                    arg: CanonOperand,
                    is_success: bool,
                },
                StringConcat {
                    dst: CanonValueId,
                    a: CanonOperand,
                    b: CanonOperand,
                },
            }
            let act = match &c.blocks[bi].insts[i].op {
                CanonOp::Invoke {
                    dst: None,
                    kind: CanonInvokeKind::Static,
                    target,
                    args,
                } if args.is_empty()
                    && ck_ty.is_some_and(|ckt| {
                        ["throwIndexOverflow", "throwCountOverflow"]
                            .into_iter()
                            .any(|n| method_matches_facade(ctx.program, target, ckt, n, "()V"))
                    }) =>
                {
                    if let Some(ckt) = ck_ty {
                        if method_matches_facade(
                            ctx.program,
                            target,
                            ckt,
                            "throwIndexOverflow",
                            "()V",
                        ) {
                            Action::OverflowThrow("Index overflow has happened.")
                        } else {
                            Action::OverflowThrow("Count overflow has happened.")
                        }
                    } else {
                        Action::None
                    }
                }
                CanonOp::Invoke { kind, target, .. }
                    if is_kotlin_nothing_method(kp, ctx, *kind, target).is_some_and(
                        |is_final_or_static| {
                            can_truncate_nothing_tail(
                                &c.blocks[bi],
                                i,
                                is_final_or_static,
                                knve_ty,
                                unit_ty,
                                symbols,
                            )
                        },
                    ) =>
                {
                    Action::NothingTruncate
                }
                CanonOp::Invoke {
                    dst: Some(dst),
                    kind: CanonInvokeKind::Static,
                    target,
                    args,
                } if args.len() == 1
                    && maps_kt_ty.is_some_and(|mt| {
                        method_matches_facade(ctx.program, target, mt, "mapCapacity", "(I)I")
                    }) =>
                {
                    Action::MapCapacity {
                        dst: *dst,
                        arg: args[0].clone(),
                    }
                }
                CanonOp::Invoke {
                    dst: Some(dst),
                    kind: CanonInvokeKind::Static,
                    target,
                    args,
                } if args.len() == 3
                    && math_ty.is_some()
                    && prog_util_ty.is_some_and(|pt| {
                        method_matches_ty(
                            symbols,
                            target,
                            pt,
                            "getProgressionLastElement",
                            Some("(III)I"),
                        )
                    }) =>
                {
                    if let CanonOperand::Const(CanonConst::I32(step)) = args[2] {
                        if step != 0 && step != i32::MIN {
                            Action::ProgLast {
                                dst: *dst,
                                start: args[0].clone(),
                                end: args[1].clone(),
                                step,
                            }
                        } else {
                            Action::None
                        }
                    } else {
                        Action::None
                    }
                }
                CanonOp::Invoke {
                    dst: None,
                    kind: CanonInvokeKind::Static,
                    target,
                    args,
                } if args.len() == 2
                    && closeable_ty.is_some()
                    && close_kt_ty.is_some_and(|ct| {
                        method_matches_ty(
                            symbols,
                            target,
                            ct,
                            "closeFinally",
                            Some("(Ljava/io/Closeable;Ljava/lang/Throwable;)V"),
                        )
                    }) =>
                {
                    Action::CloseFinally {
                        closeable: args[0].clone(),
                        cause: args[1].clone(),
                    }
                }
                CanonOp::Invoke {
                    dst: Some(dst),
                    kind: CanonInvokeKind::Static,
                    target,
                    args,
                } if args.len() == 1
                    && result_ty.is_some_and(|rt| {
                        method_matches_ty(
                            symbols,
                            target,
                            rt,
                            "constructor-impl",
                            Some("(Ljava/lang/Object;)Ljava/lang/Object;"),
                        )
                    }) =>
                {
                    Action::ResultCtorId {
                        dst: *dst,
                        arg: args[0].clone(),
                    }
                }
                CanonOp::Invoke {
                    dst: Some(dst),
                    kind: CanonInvokeKind::Static,
                    target,
                    args,
                } if args.len() == 1
                    && result_ty.is_some_and(|rt| {
                        method_matches_ty(
                            symbols,
                            target,
                            rt,
                            "isSuccess-impl",
                            Some("(Ljava/lang/Object;)Z"),
                        ) || method_matches_ty(
                            symbols,
                            target,
                            rt,
                            "isFailure-impl",
                            Some("(Ljava/lang/Object;)Z"),
                        )
                    }) =>
                {
                    let is_success = result_ty.is_some_and(|rt| {
                        method_matches_ty(
                            symbols,
                            target,
                            rt,
                            "isSuccess-impl",
                            Some("(Ljava/lang/Object;)Z"),
                        )
                    });
                    Action::ResultPred {
                        dst: *dst,
                        arg: args[0].clone(),
                        is_success,
                    }
                }
                CanonOp::Invoke {
                    dst: Some(dst),
                    kind: CanonInvokeKind::Virtual,
                    target,
                    args,
                } if args.len() == 2
                    && sb_ty.is_some()
                    && str_ty.is_some_and(|st| {
                        method_matches_ty(
                            symbols,
                            target,
                            st,
                            "concat",
                            Some("(Ljava/lang/String;)Ljava/lang/String;"),
                        )
                    }) =>
                {
                    Action::StringConcat {
                        dst: *dst,
                        a: args[0].clone(),
                        b: args[1].clone(),
                    }
                }
                _ => Action::None,
            };

            match act {
                Action::None => {
                    i += 1;
                }
                Action::OverflowThrow(msg) => {
                    let Some(aet) = ae_ty else {
                        i += 1;
                        continue;
                    };
                    let ae_v = c.alloc_val(Some(aet));
                    let units: Rc<[u16]> = msg.encode_utf16().collect();
                    let init_target = CanonMethod::External {
                        class: aet,
                        name: Rc::from("<init>"),
                        desc: Rc::from("(Ljava/lang/String;)V"),
                        is_std_box_value_of: false,
                    };
                    remove_outgoing_normal_edges(c, bi);
                    let blk = &mut c.blocks[bi];
                    blk.insts.truncate(i);
                    blk.insts.push(CanonInst {
                        op: CanonOp::NewInstance { dst: ae_v, ty: aet },
                        prov: inst_prov,
                    });
                    blk.insts.push(CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target: init_target,
                            args: vec![
                                CanonOperand::Val(ae_v),
                                CanonOperand::Const(CanonConst::Str(units)),
                            ],
                        },
                        prov: inst_prov,
                    });
                    blk.term = CanonTerm::Throw(CanonOperand::Val(ae_v));
                    changed = true;
                    break;
                }
                Action::NothingTruncate => {
                    let already_canon = i + 1 == c.blocks[bi].insts.len()
                        && c.blocks[bi].term
                            == CanonTerm::Throw(CanonOperand::Const(CanonConst::I32(0)));
                    if !already_canon {
                        remove_outgoing_normal_edges(c, bi);
                        let blk = &mut c.blocks[bi];
                        blk.insts.truncate(i + 1);
                        blk.term = CanonTerm::Throw(CanonOperand::Const(CanonConst::I32(0)));
                        changed = true;
                    }
                    break;
                }
                Action::MapCapacity { dst, arg } => {
                    // Expand `MapsKt.mapCapacity(arg)` to exact 4-branch CFG:
                    //   if (arg < 0) arg
                    //   else if (arg < 3) arg + 1
                    //   else if (arg < 1073741824) ((arg.toFloat() / 0.75f) + 1.0f).toInt()
                    //   else Int.MAX_VALUE
                    let (cont_bid, _catches, term_prov) = split_block_removing_inst(c, bi, i);
                    let b_neg = CanonBlockId(c.blocks.len() as u32);
                    let b_chk3 = CanonBlockId(c.blocks.len() as u32 + 1);
                    let b_lt3 = CanonBlockId(c.blocks.len() as u32 + 2);
                    let b_chk_pow = CanonBlockId(c.blocks.len() as u32 + 3);
                    let b_scale = CanonBlockId(c.blocks.len() as u32 + 4);
                    let b_max = CanonBlockId(c.blocks.len() as u32 + 5);

                    let v_p1 = c.alloc_val(int_ty);
                    let v_f = c.alloc_val(float_ty);
                    let v_div = c.alloc_val(float_ty);
                    let v_addf = c.alloc_val(float_ty);
                    let v_scaled = c.alloc_val(int_ty);

                    // Head `bi`: `if (arg < 0) goto b_neg else goto b_chk3`
                    c.blocks[bi].term = CanonTerm::If {
                        pred: CanonPred::Int(Cond::Lt),
                        lhs: arg.clone(),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_: b_neg,
                        else_: b_chk3,
                    };

                    // b_neg -> cont
                    c.blocks.push(CanonBlock {
                        preds: vec![CanonPredEdge {
                            block: CanonBlockId(bi as u32),
                            is_catch: false,
                        }],
                        phis: Vec::new(),
                        exception: None,
                        insts: Vec::new(),
                        term: CanonTerm::Goto(cont_bid),
                        term_prov,
                        catches: Vec::new(),
                    });

                    // b_chk3: `if (arg < 3) goto b_lt3 else goto b_chk_pow`
                    c.blocks.push(CanonBlock {
                        preds: vec![CanonPredEdge {
                            block: CanonBlockId(bi as u32),
                            is_catch: false,
                        }],
                        phis: Vec::new(),
                        exception: None,
                        insts: Vec::new(),
                        term: CanonTerm::If {
                            pred: CanonPred::Int(Cond::Lt),
                            lhs: arg.clone(),
                            rhs: CanonOperand::Const(CanonConst::I32(3)),
                            then_: b_lt3,
                            else_: b_chk_pow,
                        },
                        term_prov,
                        catches: Vec::new(),
                    });

                    // b_lt3: `v_p1 = arg + 1; goto cont`
                    c.blocks.push(CanonBlock {
                        preds: vec![CanonPredEdge {
                            block: b_chk3,
                            is_catch: false,
                        }],
                        phis: Vec::new(),
                        exception: None,
                        insts: vec![CanonInst {
                            op: CanonOp::Binary {
                                dst: v_p1,
                                op: BinOp::Add,
                                kind: NumKind::Int,
                                lhs: arg.clone(),
                                rhs: CanonOperand::Const(CanonConst::I32(1)),
                            },
                            prov: inst_prov,
                        }],
                        term: CanonTerm::Goto(cont_bid),
                        term_prov,
                        catches: Vec::new(),
                    });

                    // b_chk_pow: `if (arg < 1073741824) goto b_scale else goto b_max`
                    c.blocks.push(CanonBlock {
                        preds: vec![CanonPredEdge {
                            block: b_chk3,
                            is_catch: false,
                        }],
                        phis: Vec::new(),
                        exception: None,
                        insts: Vec::new(),
                        term: CanonTerm::If {
                            pred: CanonPred::Int(Cond::Lt),
                            lhs: arg.clone(),
                            rhs: CanonOperand::Const(CanonConst::I32(1 << 30)),
                            then_: b_scale,
                            else_: b_max,
                        },
                        term_prov,
                        catches: Vec::new(),
                    });

                    // b_scale: `((arg.toFloat() / 0.75f) + 1.0f).toInt(); goto cont`
                    c.blocks.push(CanonBlock {
                        preds: vec![CanonPredEdge {
                            block: b_chk_pow,
                            is_catch: false,
                        }],
                        phis: Vec::new(),
                        exception: None,
                        insts: vec![
                            CanonInst {
                                op: CanonOp::Unary {
                                    dst: v_f,
                                    op: UnOp::IntToFloat,
                                    src: arg.clone(),
                                },
                                prov: inst_prov,
                            },
                            CanonInst {
                                op: CanonOp::Binary {
                                    dst: v_div,
                                    op: BinOp::Div,
                                    kind: NumKind::Float,
                                    lhs: CanonOperand::Val(v_f),
                                    rhs: CanonOperand::Const(CanonConst::I32(
                                        0.75f32.to_bits() as i32
                                    )),
                                },
                                prov: inst_prov,
                            },
                            CanonInst {
                                op: CanonOp::Binary {
                                    dst: v_addf,
                                    op: BinOp::Add,
                                    kind: NumKind::Float,
                                    lhs: CanonOperand::Val(v_div),
                                    rhs: CanonOperand::Const(CanonConst::I32(
                                        1.0f32.to_bits() as i32
                                    )),
                                },
                                prov: inst_prov,
                            },
                            CanonInst {
                                op: CanonOp::Unary {
                                    dst: v_scaled,
                                    op: UnOp::FloatToInt,
                                    src: CanonOperand::Val(v_addf),
                                },
                                prov: inst_prov,
                            },
                        ],
                        term: CanonTerm::Goto(cont_bid),
                        term_prov,
                        catches: Vec::new(),
                    });

                    // b_max -> cont
                    c.blocks.push(CanonBlock {
                        preds: vec![CanonPredEdge {
                            block: b_chk_pow,
                            is_catch: false,
                        }],
                        phis: Vec::new(),
                        exception: None,
                        insts: Vec::new(),
                        term: CanonTerm::Goto(cont_bid),
                        term_prov,
                        catches: Vec::new(),
                    });

                    // Continuation block joins all 4 arms with phi for `dst`.
                    let cblk = &mut c.blocks[cont_bid.index()];
                    cblk.preds = vec![
                        CanonPredEdge {
                            block: b_neg,
                            is_catch: false,
                        },
                        CanonPredEdge {
                            block: b_lt3,
                            is_catch: false,
                        },
                        CanonPredEdge {
                            block: b_scale,
                            is_catch: false,
                        },
                        CanonPredEdge {
                            block: b_max,
                            is_catch: false,
                        },
                    ];
                    cblk.phis.push(CanonPhi {
                        dst,
                        args: vec![
                            arg,
                            CanonOperand::Val(v_p1),
                            CanonOperand::Val(v_scaled),
                            CanonOperand::Const(CanonConst::I32(i32::MAX)),
                        ],
                    });
                    changed = true;
                    break;
                }
                Action::ProgLast {
                    dst,
                    start,
                    end,
                    step,
                } => {
                    let Some(m_ty) = math_ty else {
                        i += 1;
                        continue;
                    };
                    let (cont_bid, old_catches, term_prov) = split_block_removing_inst(c, bi, i);
                    let b_empty = CanonBlockId(c.blocks.len() as u32);
                    let b_calc = CanonBlockId(c.blocks.len() as u32 + 1);

                    let (cond, c_val, combine_op, diff_lhs, diff_rhs) = if step > 0 {
                        (Cond::Ge, step, BinOp::Sub, end.clone(), start.clone())
                    } else {
                        (
                            Cond::Le,
                            step.wrapping_neg(),
                            BinOp::Add,
                            start.clone(),
                            end.clone(),
                        )
                    };
                    let floor_mod_target = CanonMethod::External {
                        class: m_ty,
                        name: Rc::from("floorMod"),
                        desc: Rc::from("(II)I"),
                        is_std_box_value_of: false,
                    };
                    let c_op = CanonOperand::Const(CanonConst::I32(c_val));
                    let v_ma = c.alloc_val(int_ty);
                    let v_mb = c.alloc_val(int_ty);
                    let v_diff = c.alloc_val(int_ty);
                    let v_dm = c.alloc_val(int_ty);
                    let v_res = c.alloc_val(int_ty);

                    c.blocks[bi].term = CanonTerm::If {
                        pred: CanonPred::Int(cond),
                        lhs: start,
                        rhs: end.clone(),
                        then_: b_empty,
                        else_: b_calc,
                    };

                    c.blocks.push(CanonBlock {
                        preds: vec![CanonPredEdge {
                            block: CanonBlockId(bi as u32),
                            is_catch: false,
                        }],
                        phis: Vec::new(),
                        exception: None,
                        insts: Vec::new(),
                        term: CanonTerm::Goto(cont_bid),
                        term_prov,
                        catches: Vec::new(),
                    });

                    c.blocks.push(CanonBlock {
                        preds: vec![CanonPredEdge {
                            block: CanonBlockId(bi as u32),
                            is_catch: false,
                        }],
                        phis: Vec::new(),
                        exception: None,
                        insts: vec![
                            CanonInst {
                                op: CanonOp::Invoke {
                                    dst: Some(v_ma),
                                    kind: CanonInvokeKind::Static,
                                    target: floor_mod_target.clone(),
                                    args: vec![diff_lhs, c_op.clone()],
                                },
                                prov: inst_prov,
                            },
                            CanonInst {
                                op: CanonOp::Invoke {
                                    dst: Some(v_mb),
                                    kind: CanonInvokeKind::Static,
                                    target: floor_mod_target.clone(),
                                    args: vec![diff_rhs, c_op.clone()],
                                },
                                prov: inst_prov,
                            },
                            CanonInst {
                                op: CanonOp::Binary {
                                    dst: v_diff,
                                    op: BinOp::Sub,
                                    kind: NumKind::Int,
                                    lhs: CanonOperand::Val(v_ma),
                                    rhs: CanonOperand::Val(v_mb),
                                },
                                prov: inst_prov,
                            },
                            CanonInst {
                                op: CanonOp::Invoke {
                                    dst: Some(v_dm),
                                    kind: CanonInvokeKind::Static,
                                    target: floor_mod_target,
                                    args: vec![CanonOperand::Val(v_diff), c_op],
                                },
                                prov: inst_prov,
                            },
                            CanonInst {
                                op: CanonOp::Binary {
                                    dst: v_res,
                                    op: combine_op,
                                    kind: NumKind::Int,
                                    lhs: end.clone(),
                                    rhs: CanonOperand::Val(v_dm),
                                },
                                prov: inst_prov,
                            },
                        ],
                        term: CanonTerm::Goto(cont_bid),
                        term_prov,
                        catches: old_catches.clone(),
                    });
                    if !old_catches.is_empty() {
                        add_catch_pred_clone(c, CanonBlockId(bi as u32), b_calc, &old_catches);
                    }

                    let cblk = &mut c.blocks[cont_bid.index()];
                    cblk.preds = vec![
                        CanonPredEdge {
                            block: b_empty,
                            is_catch: false,
                        },
                        CanonPredEdge {
                            block: b_calc,
                            is_catch: false,
                        },
                    ];
                    cblk.phis.push(CanonPhi {
                        dst,
                        args: vec![end, CanonOperand::Val(v_res)],
                    });
                    changed = true;
                    break;
                }
                Action::CloseFinally { closeable, cause } => {
                    let Some(c_ty) = closeable_ty else {
                        i += 1;
                        continue;
                    };
                    let (cont_bid, old_catches, term_prov) = split_block_removing_inst(c, bi, i);
                    // Resolved as §3.8 resolves the printed `close()` (`AutoCloseable.close`).
                    let close_target = CanonMethod::External {
                        class: root_super_interface_decl(ctx.program, c_ty, "close", "()V"),
                        name: Rc::from("close"),
                        desc: Rc::from("()V"),
                        is_std_box_value_of: false,
                    };
                    if matches!(cause, CanonOperand::Const(CanonConst::I32(0))) {
                        // `if (closeable != null) { closeable.close(); }`
                        let b_close = CanonBlockId(c.blocks.len() as u32);
                        c.blocks[bi].term = CanonTerm::If {
                            pred: CanonPred::Int(Cond::Ne),
                            lhs: closeable.clone(),
                            rhs: CanonOperand::Const(CanonConst::I32(0)),
                            then_: b_close,
                            else_: cont_bid,
                        };
                        c.blocks.push(CanonBlock {
                            preds: vec![CanonPredEdge {
                                block: CanonBlockId(bi as u32),
                                is_catch: false,
                            }],
                            phis: Vec::new(),
                            exception: None,
                            insts: vec![CanonInst {
                                op: CanonOp::Invoke {
                                    dst: None,
                                    kind: CanonInvokeKind::Interface,
                                    target: close_target,
                                    args: vec![closeable],
                                },
                                prov: inst_prov,
                            }],
                            term: CanonTerm::Goto(cont_bid),
                            term_prov,
                            catches: old_catches.clone(),
                        });
                        if !old_catches.is_empty() {
                            add_catch_pred_clone(c, CanonBlockId(bi as u32), b_close, &old_catches);
                        }
                        c.blocks[cont_bid.index()].preds = vec![
                            CanonPredEdge {
                                block: CanonBlockId(bi as u32),
                                is_catch: false,
                            },
                            CanonPredEdge {
                                block: b_close,
                                is_catch: false,
                            },
                        ];
                    } else {
                        // `if (c != null) { if (th == null) { c.close() } else { try { c.close() } catch (ex) { if (th != ex) th.addSuppressed(ex) } } }`
                        let b_non_null = CanonBlockId(c.blocks.len() as u32);
                        let b_close_plain = CanonBlockId(c.blocks.len() as u32 + 1);
                        let b_close_try = CanonBlockId(c.blocks.len() as u32 + 2);
                        let b_catch = CanonBlockId(c.blocks.len() as u32 + 3);
                        let b_add_supp = CanonBlockId(c.blocks.len() as u32 + 4);
                        let ex_v = c.alloc_val(Some(throwable_ty));
                        let add_supp_target = CanonMethod::External {
                            class: throwable_ty,
                            name: Rc::from("addSuppressed"),
                            desc: Rc::from("(Ljava/lang/Throwable;)V"),
                            is_std_box_value_of: false,
                        };

                        c.blocks[bi].term = CanonTerm::If {
                            pred: CanonPred::Int(Cond::Ne),
                            lhs: closeable.clone(),
                            rhs: CanonOperand::Const(CanonConst::I32(0)),
                            then_: b_non_null,
                            else_: cont_bid,
                        };

                        // b_non_null: `if (cause == null) goto b_close_plain else goto b_close_try`
                        c.blocks.push(CanonBlock {
                            preds: vec![CanonPredEdge {
                                block: CanonBlockId(bi as u32),
                                is_catch: false,
                            }],
                            phis: Vec::new(),
                            exception: None,
                            insts: Vec::new(),
                            term: CanonTerm::If {
                                pred: CanonPred::Int(Cond::Eq),
                                lhs: cause.clone(),
                                rhs: CanonOperand::Const(CanonConst::I32(0)),
                                then_: b_close_plain,
                                else_: b_close_try,
                            },
                            term_prov,
                            catches: Vec::new(),
                        });

                        // b_close_plain: `c.close(); goto cont_bid`
                        c.blocks.push(CanonBlock {
                            preds: vec![CanonPredEdge {
                                block: b_non_null,
                                is_catch: false,
                            }],
                            phis: Vec::new(),
                            exception: None,
                            insts: vec![CanonInst {
                                op: CanonOp::Invoke {
                                    dst: None,
                                    kind: CanonInvokeKind::Interface,
                                    target: close_target.clone(),
                                    args: vec![closeable.clone()],
                                },
                                prov: inst_prov,
                            }],
                            term: CanonTerm::Goto(cont_bid),
                            term_prov,
                            catches: old_catches.clone(),
                        });
                        if !old_catches.is_empty() {
                            add_catch_pred_clone(
                                c,
                                CanonBlockId(bi as u32),
                                b_close_plain,
                                &old_catches,
                            );
                        }

                        // b_close_try: `try { c.close(); goto cont_bid } catch (Throwable) -> b_catch`
                        let mut try_catches = vec![CanonCatch {
                            ty: None,
                            handler: b_catch,
                        }];
                        try_catches.extend(old_catches.iter().copied());
                        c.blocks.push(CanonBlock {
                            preds: vec![CanonPredEdge {
                                block: b_non_null,
                                is_catch: false,
                            }],
                            phis: Vec::new(),
                            exception: None,
                            insts: vec![CanonInst {
                                op: CanonOp::Invoke {
                                    dst: None,
                                    kind: CanonInvokeKind::Interface,
                                    target: close_target,
                                    args: vec![closeable],
                                },
                                prov: inst_prov,
                            }],
                            term: CanonTerm::Goto(cont_bid),
                            term_prov,
                            catches: try_catches,
                        });
                        if !old_catches.is_empty() {
                            add_catch_pred_clone(
                                c,
                                CanonBlockId(bi as u32),
                                b_close_try,
                                &old_catches,
                            );
                        }

                        // b_catch: `if (cause != ex_v) goto b_add_supp else goto cont_bid`
                        c.blocks.push(CanonBlock {
                            preds: vec![CanonPredEdge {
                                block: b_close_try,
                                is_catch: true,
                            }],
                            phis: Vec::new(),
                            exception: Some(ex_v),
                            insts: Vec::new(),
                            term: CanonTerm::If {
                                pred: CanonPred::Int(Cond::Ne),
                                lhs: cause.clone(),
                                rhs: CanonOperand::Val(ex_v),
                                then_: b_add_supp,
                                else_: cont_bid,
                            },
                            term_prov,
                            catches: Vec::new(),
                        });

                        // b_add_supp: `cause.addSuppressed(ex_v); goto cont_bid`
                        c.blocks.push(CanonBlock {
                            preds: vec![CanonPredEdge {
                                block: b_catch,
                                is_catch: false,
                            }],
                            phis: Vec::new(),
                            exception: None,
                            insts: vec![CanonInst {
                                op: CanonOp::Invoke {
                                    dst: None,
                                    kind: CanonInvokeKind::Virtual,
                                    target: add_supp_target,
                                    args: vec![cause, CanonOperand::Val(ex_v)],
                                },
                                prov: inst_prov,
                            }],
                            term: CanonTerm::Goto(cont_bid),
                            term_prov,
                            catches: old_catches.clone(),
                        });
                        if !old_catches.is_empty() {
                            add_catch_pred_clone(
                                c,
                                CanonBlockId(bi as u32),
                                b_add_supp,
                                &old_catches,
                            );
                        }

                        c.blocks[cont_bid.index()].preds = vec![
                            CanonPredEdge {
                                block: CanonBlockId(bi as u32),
                                is_catch: false,
                            },
                            CanonPredEdge {
                                block: b_close_plain,
                                is_catch: false,
                            },
                            CanonPredEdge {
                                block: b_close_try,
                                is_catch: false,
                            },
                            CanonPredEdge {
                                block: b_catch,
                                is_catch: false,
                            },
                            CanonPredEdge {
                                block: b_add_supp,
                                is_catch: false,
                            },
                        ];
                    }
                    changed = true;
                    break;
                }
                Action::ResultCtorId { dst, arg } => {
                    c.blocks[bi].insts.remove(i);
                    result_ctor_aliases.insert(dst, arg);
                    changed = true;
                }
                Action::ResultPred {
                    dst,
                    arg,
                    is_success,
                } => {
                    let Some(rt) = result_ty else {
                        i += 1;
                        continue;
                    };
                    let (cont_bid, _catches, term_prov) = split_block_removing_inst(c, bi, i);
                    let b_true = CanonBlockId(c.blocks.len() as u32);
                    let b_false = CanonBlockId(c.blocks.len() as u32 + 1);
                    let ex_v = c.alloc_val(Some(throwable_ty));
                    let exc_target = CanonMethod::External {
                        class: rt,
                        name: Rc::from("exceptionOrNull-impl"),
                        desc: Rc::from("(Ljava/lang/Object;)Ljava/lang/Throwable;"),
                        is_std_box_value_of: false,
                    };
                    c.blocks[bi].insts.push(CanonInst {
                        op: CanonOp::Invoke {
                            dst: Some(ex_v),
                            kind: CanonInvokeKind::Static,
                            target: exc_target,
                            args: vec![arg],
                        },
                        prov: inst_prov,
                    });
                    c.blocks[bi].term = CanonTerm::If {
                        pred: CanonPred::Int(if is_success { Cond::Eq } else { Cond::Ne }),
                        lhs: CanonOperand::Val(ex_v),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_: b_true,
                        else_: b_false,
                    };
                    c.blocks.push(CanonBlock {
                        preds: vec![CanonPredEdge {
                            block: CanonBlockId(bi as u32),
                            is_catch: false,
                        }],
                        phis: Vec::new(),
                        exception: None,
                        insts: Vec::new(),
                        term: CanonTerm::Goto(cont_bid),
                        term_prov,
                        catches: Vec::new(),
                    });
                    c.blocks.push(CanonBlock {
                        preds: vec![CanonPredEdge {
                            block: CanonBlockId(bi as u32),
                            is_catch: false,
                        }],
                        phis: Vec::new(),
                        exception: None,
                        insts: Vec::new(),
                        term: CanonTerm::Goto(cont_bid),
                        term_prov,
                        catches: Vec::new(),
                    });
                    let cblk = &mut c.blocks[cont_bid.index()];
                    cblk.preds = vec![
                        CanonPredEdge {
                            block: b_true,
                            is_catch: false,
                        },
                        CanonPredEdge {
                            block: b_false,
                            is_catch: false,
                        },
                    ];
                    cblk.phis.push(CanonPhi {
                        dst,
                        args: vec![
                            CanonOperand::Const(CanonConst::I32(1)),
                            CanonOperand::Const(CanonConst::I32(0)),
                        ],
                    });
                    changed = true;
                    break;
                }
                Action::StringConcat { dst, a, b } => {
                    let Some(sb_t) = sb_ty else {
                        i += 1;
                        continue;
                    };
                    let sb_v = c.alloc_val(Some(sb_t));
                    let sb_op = CanonOperand::Val(sb_v);
                    let init_target = cache
                        .sb_init_def(ctx.program)
                        .map_or_else(|| cache.sb_ext_init_empty(sb_t), CanonMethod::Defined);
                    let app_str = cache.sb_ext_app_str(sb_t);
                    let to_str = cache.sb_ext_to_str(sb_t);
                    let seq = vec![
                        CanonInst {
                            op: CanonOp::NullCheck { obj: a.clone() },
                            prov: inst_prov,
                        },
                        CanonInst {
                            op: CanonOp::NullCheck { obj: b.clone() },
                            prov: inst_prov,
                        },
                        CanonInst {
                            op: CanonOp::NewInstance {
                                dst: sb_v,
                                ty: sb_t,
                            },
                            prov: inst_prov,
                        },
                        CanonInst {
                            op: CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Direct,
                                target: init_target,
                                args: vec![sb_op.clone()],
                            },
                            prov: inst_prov,
                        },
                        CanonInst {
                            op: CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Virtual,
                                target: app_str.clone(),
                                args: vec![sb_op.clone(), a],
                            },
                            prov: inst_prov,
                        },
                        CanonInst {
                            op: CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Virtual,
                                target: app_str,
                                args: vec![sb_op.clone(), b],
                            },
                            prov: inst_prov,
                        },
                        CanonInst {
                            op: CanonOp::Invoke {
                                dst: Some(dst),
                                kind: CanonInvokeKind::Virtual,
                                target: to_str,
                                args: vec![sb_op],
                            },
                            prov: inst_prov,
                        },
                    ];
                    let n_new = seq.len();
                    c.blocks[bi].insts.splice(i..=i, seq);
                    changed = true;
                    i += n_new;
                }
            }
        }
        bi += 1;
    }

    if !result_ctor_aliases.is_empty() {
        replace_uses_map(c, &result_ctor_aliases, fuel)?;
    }

    // Drop `ResultKt.throwOnFailure(r)` in a block whose sole normal predecessor branched on
    // `Result.exceptionOrNull-impl(r) == null` into this block (guaranteed no-op).
    if let (Some(rt), Some(rkt)) = (result_ty, result_kt_ty) {
        let mut exc_def_of: BTreeMap<CanonValueId, CanonOperand> = BTreeMap::new();
        for blk in &c.blocks {
            fuel.consume(1).ok()?;
            for inst in &blk.insts {
                fuel.consume(1).ok()?;
                if let CanonOp::Invoke {
                    dst: Some(dst),
                    kind: CanonInvokeKind::Static,
                    target,
                    args,
                } = &inst.op
                {
                    if args.len() == 1
                        && method_matches_ty(
                            symbols,
                            target,
                            rt,
                            "exceptionOrNull-impl",
                            Some("(Ljava/lang/Object;)Ljava/lang/Throwable;"),
                        )
                    {
                        exc_def_of.insert(*dst, args[0].clone());
                    }
                }
            }
        }
        if !exc_def_of.is_empty() {
            for blk_idx in 0..c.blocks.len() {
                fuel.consume(1).ok()?;
                if c.blocks[blk_idx].preds.len() != 1 || c.blocks[blk_idx].preds[0].is_catch {
                    continue;
                }
                let pred_idx = c.blocks[blk_idx].preds[0].block.index();
                let Some(pred_blk) = c.blocks.get(pred_idx) else {
                    continue;
                };
                let proven_ok: Option<CanonOperand> = match &pred_blk.term {
                    CanonTerm::If {
                        pred: CanonPred::Int(cond),
                        lhs: CanonOperand::Val(v),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_,
                        else_,
                    } => {
                        let is_eq_path = (*cond == Cond::Eq && then_.index() == blk_idx)
                            || (*cond == Cond::Ne && else_.index() == blk_idx);
                        if is_eq_path {
                            exc_def_of.get(v).cloned()
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                let Some(ok_res) = proven_ok else {
                    continue;
                };
                let mut idx = 0usize;
                while idx < c.blocks[blk_idx].insts.len() {
                    fuel.consume(1).ok()?;
                    let drop_it = match &c.blocks[blk_idx].insts[idx].op {
                        CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Static,
                            target,
                            args,
                        } => {
                            args.len() == 1
                                && args[0] == ok_res
                                && method_matches_ty(
                                    symbols,
                                    target,
                                    rkt,
                                    "throwOnFailure",
                                    Some("(Ljava/lang/Object;)V"),
                                )
                        }
                        _ => false,
                    };
                    if drop_it {
                        c.blocks[blk_idx].insts.remove(idx);
                        changed = true;
                        continue;
                    }
                    idx += 1;
                }
            }
        }
    }

    // Hoist `v_cast = CheckCast(phi [arm_nn: v1, arm_sub: v_sub], T)` across a null-check
    // diamond `B_head: if (v1 ==/!= null) ...` (e.g. `groupBy` `map.get(k)` vs `new ArrayList()`)
    // when `v_sub` already has static type `<= T`, `arm_nn` is `B_head` (or an empty
    // pass-through from `B_head`), `B_head != M`, and neither `M` nor `B_head` has catch handlers.
    {
        struct CastHoistPlan {
            mi: usize,
            b_head: usize,
            phi_idx: usize,
            nn_arm: usize,
            v1: CanonValueId,
            cast_dst: CanonValueId,
            cast_ty: TypeId,
            phi_v_idx: usize,
        }
        let mut hoist_plan: Option<CastHoistPlan> = None;
        for mi in 0..c.blocks.len() {
            fuel.consume(1).ok()?;
            let Some(mblk) = c.blocks.get(mi) else {
                continue;
            };
            if mblk.preds.len() != 2
                || mblk.preds.iter().any(|p| p.is_catch)
                || !mblk.catches.is_empty()
                || mblk.phis.is_empty()
            {
                continue;
            }
            let Some(first_inst) = mblk.insts.first() else {
                continue;
            };
            let CanonOp::CheckCast {
                dst: cast_dst,
                obj: CanonOperand::Val(phi_v),
                ty: cast_ty,
            } = first_inst.op
            else {
                continue;
            };
            let Some(phi_idx) = mblk.phis.iter().position(|p| p.dst == phi_v) else {
                continue;
            };
            let phi = &mblk.phis[phi_idx];
            if phi.args.len() != 2 {
                continue;
            }
            for nn_arm in 0..2 {
                let sub_arm = 1 - nn_arm;
                let (CanonOperand::Val(v1), CanonOperand::Val(v_sub)) =
                    (&phi.args[nn_arm], &phi.args[sub_arm])
                else {
                    continue;
                };
                let sub_ok = c
                    .value_types
                    .get(v_sub.index())
                    .copied()
                    .flatten()
                    .is_some_and(|st| {
                        st == cast_ty || ctx.program.is_subtype(st, cast_ty) == Subtype::Yes
                    });
                if !sub_ok {
                    continue;
                }
                let p_nn = mblk.preds[nn_arm].block.index();
                let (b_head, checked_arm_target) = if c.blocks.get(p_nn).is_some_and(|b| {
                    b.insts.is_empty()
                        && b.phis.is_empty()
                        && b.preds.len() == 1
                        && !b.preds[0].is_catch
                        && matches!(b.term, CanonTerm::Goto(t) if t.index() == mi)
                }) {
                    (c.blocks[p_nn].preds[0].block.index(), p_nn)
                } else {
                    (p_nn, mi)
                };
                if b_head == mi {
                    continue;
                }
                let Some(hblk) = c.blocks.get(b_head) else {
                    continue;
                };
                if !hblk.catches.is_empty() {
                    continue;
                }
                let branch_ok = match &hblk.term {
                    CanonTerm::If {
                        pred: CanonPred::Int(Cond::Ne),
                        lhs: CanonOperand::Val(lv),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_,
                        else_,
                    } => {
                        *lv == *v1
                            && then_.index() == checked_arm_target
                            && else_.index() != checked_arm_target
                    }
                    CanonTerm::If {
                        pred: CanonPred::Int(Cond::Eq),
                        lhs: CanonOperand::Val(lv),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_,
                        else_,
                    } => {
                        *lv == *v1
                            && else_.index() == checked_arm_target
                            && then_.index() != checked_arm_target
                    }
                    _ => false,
                };
                if !branch_ok {
                    continue;
                }
                hoist_plan = Some(CastHoistPlan {
                    mi,
                    b_head,
                    phi_idx,
                    nn_arm,
                    v1: *v1,
                    cast_dst,
                    cast_ty,
                    phi_v_idx: phi_v.index(),
                });
                break;
            }
            if hoist_plan.is_some() {
                break;
            }
        }
        if let Some(CastHoistPlan {
            mi,
            b_head,
            phi_idx,
            nn_arm,
            v1,
            cast_dst,
            cast_ty,
            phi_v_idx,
        }) = hoist_plan
        {
            let cast_prov = c.blocks[mi].insts[0].prov;
            let v_checked = c.alloc_val(Some(cast_ty));
            c.blocks[b_head].insts.push(CanonInst {
                op: CanonOp::CheckCast {
                    dst: v_checked,
                    obj: CanonOperand::Val(v1),
                    ty: cast_ty,
                },
                prov: cast_prov,
            });
            if let CanonTerm::If { lhs, .. } = &mut c.blocks[b_head].term {
                if *lhs == CanonOperand::Val(v1) {
                    *lhs = CanonOperand::Val(v_checked);
                }
            }
            c.blocks[mi].phis[phi_idx].args[nn_arm] = CanonOperand::Val(v_checked);
            c.blocks[mi].insts.remove(0);
            let mut repl = BTreeMap::new();
            repl.insert(cast_dst, CanonOperand::Val(CanonValueId(phi_v_idx as u32)));
            replace_uses_map(c, &repl, fuel)?;
            changed = true;
        }
    }

    Some(changed)
}

/// The parameters (by index) that `insts`, the start of `c`'s entry block, null-checks before
/// anything else. A check of a parameter further down is the body's own (`checkNotNull(p)`
/// before an array store): it stays in both forms and is compared, but it is no entry check.
pub(crate) fn leading_checked_params(c: &CanonIr, insts: &[CanonInst]) -> BTreeSet<usize> {
    insts
        .iter()
        .take_while(|inst| {
            matches!(
                inst.op,
                CanonOp::NullCheck { .. }
                    | CanonOp::ContinuationOf { .. }
                    | CanonOp::ComposeMarker { .. }
            )
        })
        .filter_map(|inst| match &inst.op {
            CanonOp::NullCheck {
                obj: CanonOperand::Val(v),
            } => c.params.iter().position(|p| p == v),
            _ => None,
        })
        .collect()
}

/// §3.10 D6(a): removes leading `NullCheck(param)` instructions in the lowered entry block that
/// the reference lacks (R8 removed parameter null checks on non-null Kotlin parameters, or
/// kotlinc omitted checks in a coroutine state machine), returning the count of removed checks
/// (`param_check_added`).
pub(crate) fn strip_added_param_checks(canon_l: &mut CanonIr, canon_r: &CanonIr) -> u64 {
    let Some(entry_r) = canon_r.blocks.get(canon_r.entry.index()) else {
        return 0;
    };
    let ref_checked = leading_checked_params(canon_r, &entry_r.insts);
    let Some(entry_l) = canon_l.blocks.get_mut(canon_l.entry.index()) else {
        return 0;
    };
    let mut removed = 0u64;
    let mut kept = Vec::with_capacity(entry_l.insts.len());
    let mut prefix = true;
    for inst in std::mem::take(&mut entry_l.insts) {
        if prefix {
            // Skip over leading pseudo-ops (`ContinuationOf`, `ComposeMarker`) before entry checks.
            if matches!(
                inst.op,
                CanonOp::ContinuationOf { .. } | CanonOp::ComposeMarker { .. }
            ) {
                kept.push(inst);
                continue;
            }
            if let CanonOp::NullCheck {
                obj: CanonOperand::Val(v),
            } = &inst.op
            {
                if let Some(idx) = canon_l.params.iter().position(|p| p == v) {
                    if !ref_checked.contains(&idx) {
                        removed += 1;
                        continue;
                    }
                }
                kept.push(inst);
                continue;
            }
            prefix = false;
        }
        kept.push(inst);
    }
    entry_l.insts = kept;
    removed
}

/// §3.11: `StringBuilder.append` returns `this`, and `new StringBuilder().append("c")` folds to
/// `new StringBuilder("c")`.
fn canonicalise_string_builders(
    c: &mut CanonIr,
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    fuel: &mut Fuel,
) -> Option<bool> {
    let symbols = ctx.program.symbols();
    let sb_ty = cache.sb_ty;
    let sbuf_ty = cache.sbuf_ty;
    let str_ty = cache.str_ty;
    let mut changed = false;
    let mut has_sb_init = false;
    let mut has_sb_new = false;
    let mut has_str_value_of = false;

    // 1. StringBuilder/StringBuffer `append`, `insert`, `reverse`, `delete`, `deleteCharAt`,
    //    `replace` always return their receiver (`this`). Chase chains so `sb3 -> sb2 -> sb1 -> sb0`
    //    all resolve cleanly to `sb0`!
    let mut alias_map: BTreeMap<CanonValueId, CanonOperand> = BTreeMap::new();
    for blk in &mut c.blocks {
        for inst in &mut blk.insts {
            fuel.consume(1).ok()?;
            match &mut inst.op {
                CanonOp::NewInstance { ty, .. } if sb_ty == Some(*ty) => {
                    has_sb_new = true;
                }
                CanonOp::Invoke {
                    dst,
                    kind: CanonInvokeKind::Virtual,
                    target,
                    args,
                } if !args.is_empty() => {
                    let is_sb_fluent = match target {
                        CanonMethod::External { class, name, .. } => {
                            (sb_ty == Some(*class) || sbuf_ty == Some(*class))
                                && matches!(
                                    &**name,
                                    "append"
                                        | "insert"
                                        | "reverse"
                                        | "delete"
                                        | "deleteCharAt"
                                        | "replace"
                                )
                        }
                        CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
                            symbols.get_method(*mid).is_some_and(|ms| {
                                (sb_ty == Some(ms.class) || sbuf_ty == Some(ms.class))
                                    && matches!(
                                        symbols.get_string(ms.name),
                                        Some(
                                            "append"
                                                | "insert"
                                                | "reverse"
                                                | "delete"
                                                | "deleteCharAt"
                                                | "replace"
                                        )
                                    )
                            })
                        }
                        _ => false,
                    };
                    if is_sb_fluent {
                        if let Some(d) = dst.take() {
                            if let Some(recv) = args.first().cloned() {
                                alias_map.insert(d, recv);
                                changed = true;
                            }
                        }
                    }
                }
                CanonOp::Invoke {
                    kind: CanonInvokeKind::Direct,
                    target,
                    ..
                } if sb_ty
                    .is_some_and(|t| method_matches_ty(symbols, target, t, "<init>", None)) =>
                {
                    has_sb_init = true;
                }
                CanonOp::Invoke {
                    dst: Some(_),
                    kind: CanonInvokeKind::Static,
                    target,
                    ..
                } if str_ty
                    .is_some_and(|t| method_matches_ty(symbols, target, t, "valueOf", None)) =>
                {
                    has_str_value_of = true;
                }
                _ => {}
            }
        }
    }
    replace_uses_map(c, &alias_map, fuel)?;

    // 1b. Eliminate `String.toString()` / `Object.toString()` on a proven non-null `String`
    //     (`Const(Str)`, `StringBuilder.toString()`, `StringBuffer.toString()`, or
    //     `String.valueOf(...)`): `java.lang.String` is `final` and its `toString()` literally
    //     returns `this`, so on a proven non-null `String` the call is a pure identity no-op.
    {
        let mut proven_non_null_str: BTreeSet<CanonValueId> = BTreeSet::new();
        for blk in &c.blocks {
            for inst in &blk.insts {
                if let CanonOp::Invoke {
                    dst: Some(d),
                    kind,
                    target,
                    ..
                } = &inst.op
                {
                    let produces_non_null_str = match kind {
                        CanonInvokeKind::Virtual => {
                            (sb_ty.is_some_and(|t| {
                                method_matches_ty(
                                    symbols,
                                    target,
                                    t,
                                    "toString",
                                    Some("()Ljava/lang/String;"),
                                )
                            })) || (sbuf_ty.is_some_and(|t| {
                                method_matches_ty(
                                    symbols,
                                    target,
                                    t,
                                    "toString",
                                    Some("()Ljava/lang/String;"),
                                )
                            }))
                        }
                        CanonInvokeKind::Static => str_ty.is_some_and(|st| {
                            method_matches_ty(symbols, target, st, "valueOf", None)
                        }),
                        _ => false,
                    };
                    if produces_non_null_str {
                        proven_non_null_str.insert(*d);
                    }
                }
            }
        }
        let mut to_str_aliases: BTreeMap<CanonValueId, CanonOperand> = BTreeMap::new();
        for blk in &mut c.blocks {
            let mut i = 0usize;
            while i < blk.insts.len() {
                fuel.consume(1).ok()?;
                let drop_op = match blk.insts.get(i).map(|x| &x.op) {
                    Some(CanonOp::Invoke {
                        dst,
                        kind: CanonInvokeKind::Virtual,
                        target,
                        args,
                    }) if args.len() == 1
                        && (str_ty.is_some_and(|st| {
                            method_matches_ty(
                                symbols,
                                target,
                                st,
                                "toString",
                                Some("()Ljava/lang/String;"),
                            )
                        }) || method_matches_ty(
                            symbols,
                            target,
                            cache.obj_ty,
                            "toString",
                            Some("()Ljava/lang/String;"),
                        )) =>
                    {
                        let Some(arg0) = args.first() else {
                            i += 1;
                            continue;
                        };
                        let is_proven = match arg0 {
                            CanonOperand::Const(CanonConst::Str(_)) => true,
                            CanonOperand::Val(v) => proven_non_null_str.contains(v),
                            CanonOperand::Const(_) => false,
                        };
                        is_proven.then(|| (*dst, arg0.clone()))
                    }
                    _ => None,
                };
                if let Some((dst_opt, recv_op)) = drop_op {
                    if let Some(d) = dst_opt {
                        to_str_aliases.insert(d, recv_op);
                    }
                    blk.insts.remove(i);
                    changed = true;
                    continue;
                }
                i += 1;
            }
        }
        if !to_str_aliases.is_empty() {
            replace_uses_map(c, &to_str_aliases, fuel)?;
        }
    }

    let Some(sb_ty) = sb_ty else {
        return Some(changed);
    };
    if !has_sb_init && !has_sb_new {
        return Some(changed);
    }

    // 2. `new StringBuilder()` + `<init>()V` + `append(Const(Str(c)))` -> `<init>(String)V(c)`
    //    (§3.11: string constant only, so `String.valueOf(x)` is folded by Step 3 below into
    //    `append(Object)(x)` instead, unifying R8's `new SB(String.valueOf(x))`, Java 17's
    //    `String.valueOf(x); new SB().append(s)`, and kotlinc's `new SB().append(Object)(x)`!).
    let mut non_null_strings: BTreeSet<CanonValueId> = BTreeSet::new();
    if has_str_value_of {
        if let Some(st) = str_ty {
            for blk in &c.blocks {
                for inst in &blk.insts {
                    if let CanonOp::Invoke {
                        dst: Some(d),
                        kind: CanonInvokeKind::Static,
                        target,
                        ..
                    } = &inst.op
                    {
                        if method_matches_ty(symbols, target, st, "valueOf", None) {
                            non_null_strings.insert(*d);
                        }
                    }
                }
            }
        }
    }
    let is_non_null_str = |op: &CanonOperand| -> bool {
        match op {
            CanonOperand::Const(CanonConst::Str(_)) => true,
            CanonOperand::Val(v) => non_null_strings.contains(v),
            CanonOperand::Const(_) => false,
        }
    };
    let is_const_str = |op: &CanonOperand| matches!(op, CanonOperand::Const(CanonConst::Str(_)));
    if has_sb_init {
        let init_str_target = cache.sb_resolved_init_str(ctx.program, sb_ty);

        // Within same block: `<init>()V(sb)` followed immediately by `append(String)(sb, Const(Str))`.
        for blk in &mut c.blocks {
            let mut i = 0;
            while i + 1 < blk.insts.len() {
                fuel.consume(1).ok()?;
                let is_empty_init = match blk.insts.get(i).map(|x| &x.op) {
                    Some(CanonOp::Invoke {
                        kind: CanonInvokeKind::Direct,
                        target,
                        args,
                        ..
                    }) if method_matches_ty(symbols, target, sb_ty, "<init>", Some("()V")) => {
                        if let [arg0] = args.as_slice() {
                            Some(arg0.clone())
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                if let Some(sb_op) = is_empty_init {
                    let next_const_str = match blk.insts.get(i + 1).map(|x| &x.op) {
                        Some(CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Virtual,
                            target,
                            args,
                        }) if method_matches_ty(
                            symbols,
                            target,
                            sb_ty,
                            "append",
                            Some("(Ljava/lang/String;)Ljava/lang/StringBuilder;"),
                        ) =>
                        {
                            if let [a0, a1] = args.as_slice() {
                                (*a0 == sb_op && is_const_str(a1)).then(|| a1.clone())
                            } else {
                                None
                            }
                        }
                        Some(CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Virtual,
                            target,
                            args,
                        }) if method_matches_ty(
                            symbols,
                            target,
                            sb_ty,
                            "append",
                            Some("(C)Ljava/lang/StringBuilder;"),
                        ) =>
                        {
                            if let [a0, CanonOperand::Const(CanonConst::I32(ch))] = args.as_slice()
                            {
                                (*a0 == sb_op && (0..=0xFFFF).contains(ch)).then(|| {
                                    CanonOperand::Const(CanonConst::Str(Rc::from([*ch as u16])))
                                })
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    if let Some(str_const) = next_const_str {
                        if let Some(inst_i) = blk.insts.get_mut(i) {
                            inst_i.op = CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Direct,
                                target: init_str_target.clone(),
                                args: vec![sb_op, str_const],
                            };
                        }
                        blk.insts.remove(i + 1);
                        changed = true;
                        continue;
                    }
                }
                i += 1;
            }
        }

        // Also across a single-pred Goto with matching catches (try blocks split before every
        // throwing invoke!).
        if c.blocks.len() > 1 {
            c.rebuild_indices_fueled(fuel)?;
            for bi in 0..c.blocks.len() {
                fuel.consume(1).ok()?;
                let Some(blk_bi) = c.blocks.get(bi) else {
                    continue;
                };
                let CanonTerm::Goto(next_b) = blk_bi.term else {
                    continue;
                };
                if next_b.index() == bi || blk_bi.insts.is_empty() {
                    continue;
                }
                let Some(nblk) = c.blocks.get(next_b.index()) else {
                    continue;
                };
                let next_ok = nblk.preds.len() == 1
                    && nblk.preds.first().is_some_and(|p| !p.is_catch)
                    && nblk.phis.is_empty()
                    && nblk.exception.is_none()
                    && nblk.catches == blk_bi.catches
                    && !nblk.insts.is_empty();
                if !next_ok {
                    continue;
                }
                let last_idx = blk_bi.insts.len() - 1;
                let sb_op = match blk_bi.insts.get(last_idx).map(|x| &x.op) {
                    Some(CanonOp::Invoke {
                        kind: CanonInvokeKind::Direct,
                        target,
                        args,
                        ..
                    }) if method_matches_ty(symbols, target, sb_ty, "<init>", Some("()V")) => {
                        if let [arg0] = args.as_slice() {
                            arg0.clone()
                        } else {
                            continue;
                        }
                    }
                    _ => continue,
                };
                let str_const = match nblk.insts.first().map(|x| &x.op) {
                    Some(CanonOp::Invoke {
                        dst: None,
                        kind: CanonInvokeKind::Virtual,
                        target,
                        args,
                    }) if method_matches_ty(
                        symbols,
                        target,
                        sb_ty,
                        "append",
                        Some("(Ljava/lang/String;)Ljava/lang/StringBuilder;"),
                    ) =>
                    {
                        if let [a0, a1] = args.as_slice() {
                            if *a0 == sb_op && matches!(a1, CanonOperand::Const(CanonConst::Str(_)))
                            {
                                a1.clone()
                            } else {
                                continue;
                            }
                        } else {
                            continue;
                        }
                    }
                    _ => continue,
                };
                if let Some(inst) = c.blocks.get_mut(bi).and_then(|b| b.insts.get_mut(last_idx)) {
                    inst.op = CanonOp::Invoke {
                        dst: None,
                        kind: CanonInvokeKind::Direct,
                        target: init_str_target.clone(),
                        args: vec![sb_op, str_const],
                    };
                }
                if let Some(nb_m) = c.blocks.get_mut(next_b.index()) {
                    if !nb_m.insts.is_empty() {
                        nb_m.insts.remove(0);
                    }
                }
                changed = true;
            }
        }

        // 2b. Unconditionally expand `sb.<init>(String)(s)` when `s` is `String.valueOf(...)`
        //     into `sb.<init>()V; sb.append(String)(s)` BEFORE Step 3! That way, if Step 3 can
        //     fold `String.valueOf(x)` into `sb.append(Object)(x)` both sides fold it, and if an
        //     intervening call prevents folding (e.g. R8 `localRecord`/`pairSwap`), both sides
        //     still match on `sb.<init>(); sb.append(String)(s)`.
        if !non_null_strings.is_empty() {
            let init_empty_target = cache.sb_resolved_init_empty(ctx.program, sb_ty);
            let app_str_target = cache.sb_resolved_app_str(ctx.program, sb_ty);
            for blk in &mut c.blocks {
                if !blk.catches.is_empty() {
                    continue;
                }
                let mut i = 0usize;
                while let Some(cur_inst) = blk.insts.get(i) {
                    fuel.consume(1).ok()?;
                    let expand = match &cur_inst.op {
                        CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target,
                            args,
                        } if method_matches_ty(
                            symbols,
                            target,
                            sb_ty,
                            "<init>",
                            Some("(Ljava/lang/String;)V"),
                        ) =>
                        {
                            if let [a0, a1] = args.as_slice() {
                                matches!(a1, CanonOperand::Val(v) if non_null_strings.contains(v))
                                    .then(|| (a0.clone(), a1.clone()))
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    if let Some((sb_recv, s_op)) = expand {
                        let prov = cur_inst.prov;
                        if let Some(inst_i) = blk.insts.get_mut(i) {
                            inst_i.op = CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Direct,
                                target: init_empty_target.clone(),
                                args: vec![sb_recv.clone()],
                            };
                        }
                        blk.insts.insert(
                            i + 1,
                            CanonInst {
                                op: CanonOp::Invoke {
                                    dst: None,
                                    kind: CanonInvokeKind::Virtual,
                                    target: app_str_target.clone(),
                                    args: vec![sb_recv, s_op],
                                },
                                prov,
                            },
                        );
                        changed = true;
                        i += 2;
                        continue;
                    }
                    i += 1;
                }
            }
        }
    }

    if !has_sb_new {
        return Some(changed);
    }

    {
        // 3. Expand `sb.append(Object)(x)` on a fresh non-null `StringBuilder` into:
        //    - `sb.append(String)(x)` when `x` is already a `String` (`String.valueOf(s)` is exact
        //      identity / `"null"`, identical to `append(String)(s)`),
        //    - `s = String.valueOf((Object) x); sb.append(String)(s)` otherwise (the exact JDK body
        //      of `StringBuilder.append(Object)`).
        //    This keeps `x.toString()` at its exact original side-effect point while making every
        //    remaining `append` on `sb` pure/non-throwing so Step 4 can sink `new SB() + appends`
        //    across calls and pure/branching blocks, unifying Java 17, JVM 1.8, kotlinc, and R8!
        let mut fresh_sbs: BTreeSet<CanonValueId> = BTreeSet::new();
        for blk in &c.blocks {
            for inst in &blk.insts {
                if let CanonOp::NewInstance { dst, ty } = inst.op {
                    if ty == sb_ty {
                        fresh_sbs.insert(dst);
                    }
                }
            }
        }
        let app_str_target = cache.sb_resolved_app_str(ctx.program, sb_ty);
        let value_of_obj_target = cache.str_resolved_value_of_obj(ctx.program);
        if let (Some(st), Some(vo_target)) = (str_ty, value_of_obj_target) {
            for bi in 0..c.blocks.len() {
                let mut i = 0usize;
                while let Some(cur_inst) = c.blocks.get(bi).and_then(|b| b.insts.get(i)) {
                    fuel.consume(1).ok()?;
                    let expand = match &cur_inst.op {
                        CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Virtual,
                            target,
                            args,
                        } if method_matches_ty(
                            symbols,
                            target,
                            sb_ty,
                            "append",
                            Some("(Ljava/lang/Object;)Ljava/lang/StringBuilder;"),
                        ) =>
                        {
                            if let [a0, a1] = args.as_slice() {
                                matches!(a0, CanonOperand::Val(v) if fresh_sbs.contains(v))
                                    .then(|| (a0.clone(), a1.clone()))
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    let Some((sb_op, x_op)) = expand else {
                        i += 1;
                        continue;
                    };
                    let is_str = match &x_op {
                        CanonOperand::Const(CanonConst::Str(_)) => true,
                        CanonOperand::Val(v) => {
                            c.value_types.get(v.index()).copied().flatten() == Some(st)
                        }
                        CanonOperand::Const(_) => false,
                    };
                    let prov = cur_inst.prov;
                    if is_str {
                        if let Some(inst_i) = c.blocks.get_mut(bi).and_then(|b| b.insts.get_mut(i))
                        {
                            inst_i.op = CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Virtual,
                                target: app_str_target.clone(),
                                args: vec![sb_op, x_op],
                            };
                        }
                        changed = true;
                        i += 1;
                    } else {
                        let s_val = c.alloc_val(Some(st));
                        if let Some(blk) = c.blocks.get_mut(bi) {
                            if let Some(inst_i) = blk.insts.get_mut(i) {
                                inst_i.op = CanonOp::Invoke {
                                    dst: Some(s_val),
                                    kind: CanonInvokeKind::Static,
                                    target: vo_target.clone(),
                                    args: vec![x_op],
                                };
                            }
                            blk.insts.insert(
                                i + 1,
                                CanonInst {
                                    op: CanonOp::Invoke {
                                        dst: None,
                                        kind: CanonInvokeKind::Virtual,
                                        target: app_str_target.clone(),
                                        args: vec![sb_op, CanonOperand::Val(s_val)],
                                    },
                                    prov,
                                },
                            );
                        }
                        changed = true;
                        i += 2;
                    }
                }
            }
        }

        // 3b. On a fresh `StringBuilder`:
        //     - Normalise pure constant primitive/char appends (`append(C/I/J/Z)` with a constant)
        //       to `append(String)(Const(Str))` (exact locale-independent base-10 / UTF-16 output).
        //     - Merge immediately-adjacent constant appends on the same fresh `sb_v` (and
        //       `<init>(Const(Str))` immediately followed by `append(Const(Str))`), capped at
        //       32768 UTF-16 code units, unifying javac compile-time string folding with DEX.
        if !fresh_sbs.is_empty() {
            const MAX_MERGED_UTF16: usize = 32_768;
            let app_str_target = cache.sb_resolved_app_str(ctx.program, sb_ty);
            let extract_const_append = |op: &CanonOp| -> Option<(CanonValueId, Vec<u16>, bool)> {
                let CanonOp::Invoke {
                    dst: None,
                    kind: CanonInvokeKind::Virtual,
                    target,
                    args,
                } = op
                else {
                    return None;
                };
                let [CanonOperand::Val(sb_v), val] = args.as_slice() else {
                    return None;
                };
                if !fresh_sbs.contains(sb_v) {
                    return None;
                }
                if method_matches_ty(
                    symbols,
                    target,
                    sb_ty,
                    "append",
                    Some("(Ljava/lang/String;)Ljava/lang/StringBuilder;"),
                ) {
                    if let CanonOperand::Const(CanonConst::Str(u)) = val {
                        return Some((*sb_v, u.to_vec(), true));
                    }
                } else if method_matches_ty(
                    symbols,
                    target,
                    sb_ty,
                    "append",
                    Some("(C)Ljava/lang/StringBuilder;"),
                ) {
                    if let CanonOperand::Const(CanonConst::I32(ch)) = val {
                        if (0..=0xFFFF).contains(ch) {
                            return Some((*sb_v, vec![*ch as u16], false));
                        }
                    }
                } else if method_matches_ty(
                    symbols,
                    target,
                    sb_ty,
                    "append",
                    Some("(I)Ljava/lang/StringBuilder;"),
                ) {
                    if let CanonOperand::Const(CanonConst::I32(n)) = val {
                        return Some((*sb_v, n.to_string().encode_utf16().collect(), false));
                    }
                } else if method_matches_ty(
                    symbols,
                    target,
                    sb_ty,
                    "append",
                    Some("(J)Ljava/lang/StringBuilder;"),
                ) {
                    if let CanonOperand::Const(CanonConst::I64(n)) = val {
                        return Some((*sb_v, n.to_string().encode_utf16().collect(), false));
                    }
                } else if method_matches_ty(
                    symbols,
                    target,
                    sb_ty,
                    "append",
                    Some("(Z)Ljava/lang/StringBuilder;"),
                ) {
                    if let CanonOperand::Const(CanonConst::I32(b)) = val {
                        let s = if *b != 0 { "true" } else { "false" };
                        return Some((*sb_v, s.encode_utf16().collect(), false));
                    }
                }
                None
            };

            for blk in &mut c.blocks {
                // First normalise constant C/I/J/Z appends to `append(String)(Const(Str))`.
                for inst in &mut blk.insts {
                    fuel.consume(1).ok()?;
                    if let Some((sb_v, units, already_str)) = extract_const_append(&inst.op) {
                        if !already_str {
                            inst.op = CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Virtual,
                                target: app_str_target.clone(),
                                args: vec![
                                    CanonOperand::Val(sb_v),
                                    CanonOperand::Const(CanonConst::Str(Rc::from(units))),
                                ],
                            };
                            changed = true;
                        }
                    }
                }
                // Then merge adjacent `<init>(Str)` + `append(Str)` and `append(Str)` + `append(Str)`.
                let mut i = 0usize;
                while i + 1 < blk.insts.len() {
                    fuel.consume(1).ok()?;
                    let merge_info = match (
                        blk.insts.get(i).map(|x| &x.op),
                        blk.insts.get(i + 1).map(|x| &x.op),
                    ) {
                        (
                            Some(CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Direct,
                                target: t1,
                                args: a1,
                            }),
                            Some(CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Virtual,
                                target: t2,
                                args: a2,
                            }),
                        ) if method_matches_ty(
                            symbols,
                            t1,
                            sb_ty,
                            "<init>",
                            Some("(Ljava/lang/String;)V"),
                        ) && method_matches_ty(
                            symbols,
                            t2,
                            sb_ty,
                            "append",
                            Some("(Ljava/lang/String;)Ljava/lang/StringBuilder;"),
                        ) =>
                        {
                            match (a1.as_slice(), a2.as_slice()) {
                                (
                                    [
                                        CanonOperand::Val(sb1),
                                        CanonOperand::Const(CanonConst::Str(u1)),
                                    ],
                                    [
                                        CanonOperand::Val(sb2),
                                        CanonOperand::Const(CanonConst::Str(u2)),
                                    ],
                                ) if sb1 == sb2
                                    && fresh_sbs.contains(sb1)
                                    && u1.len().saturating_add(u2.len()) <= MAX_MERGED_UTF16 =>
                                {
                                    let mut combined = Vec::with_capacity(u1.len() + u2.len());
                                    combined.extend_from_slice(u1);
                                    combined.extend_from_slice(u2);
                                    Some(Rc::from(combined))
                                }
                                _ => None,
                            }
                        }
                        (
                            Some(CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Virtual,
                                target: t1,
                                args: a1,
                            }),
                            Some(CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Virtual,
                                target: t2,
                                args: a2,
                            }),
                        ) if method_matches_ty(
                            symbols,
                            t1,
                            sb_ty,
                            "append",
                            Some("(Ljava/lang/String;)Ljava/lang/StringBuilder;"),
                        ) && method_matches_ty(
                            symbols,
                            t2,
                            sb_ty,
                            "append",
                            Some("(Ljava/lang/String;)Ljava/lang/StringBuilder;"),
                        ) =>
                        {
                            match (a1.as_slice(), a2.as_slice()) {
                                (
                                    [
                                        CanonOperand::Val(sb1),
                                        CanonOperand::Const(CanonConst::Str(u1)),
                                    ],
                                    [
                                        CanonOperand::Val(sb2),
                                        CanonOperand::Const(CanonConst::Str(u2)),
                                    ],
                                ) if sb1 == sb2
                                    && fresh_sbs.contains(sb1)
                                    && u1.len().saturating_add(u2.len()) <= MAX_MERGED_UTF16 =>
                                {
                                    let mut combined = Vec::with_capacity(u1.len() + u2.len());
                                    combined.extend_from_slice(u1);
                                    combined.extend_from_slice(u2);
                                    Some(Rc::from(combined))
                                }
                                _ => None,
                            }
                        }
                        _ => None,
                    };
                    if let Some(combined) = merge_info {
                        if let Some(CanonOp::Invoke { args, .. }) =
                            blk.insts.get_mut(i).map(|x| &mut x.op)
                        {
                            if let Some(slot) = args.get_mut(1) {
                                *slot = CanonOperand::Const(CanonConst::Str(combined));
                            }
                        }
                        blk.insts.remove(i + 1);
                        changed = true;
                        continue;
                    }
                    i += 1;
                }
            }
        }

        // 4. Sink fresh unescaped `StringBuilder` creation + `<init>` + allowlisted `append`s right
        //    before `toString()` inside a single non-try block.
        for blk in &mut c.blocks {
            if !blk.catches.is_empty() {
                continue;
            }
            let mut pos = 0usize;
            while let Some(pos_inst) = blk.insts.get(pos) {
                fuel.consume(1).ok()?;
                let sb_v = match pos_inst.op {
                    CanonOp::NewInstance { dst, ty } if ty == sb_ty => dst,
                    _ => {
                        pos += 1;
                        continue;
                    }
                };
                let mut sb_ops: Vec<usize> = vec![pos];
                let mut to_str_pos: Option<usize> = None;
                let mut safe = true;
                for (j, inst_j) in blk.insts.iter().enumerate().skip(pos + 1) {
                    fuel.consume(1).ok()?;
                    let op = &inst_j.op;
                    let mut uses_sb = false;
                    op.for_each_operand(|o| {
                        if matches!(o, CanonOperand::Val(v) if *v == sb_v) {
                            uses_sb = true;
                        }
                    });
                    if !uses_sb {
                        continue;
                    }
                    match op {
                        CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target,
                            args,
                        } if args.first() == Some(&CanonOperand::Val(sb_v))
                            && !args.iter().skip(1).any(|a| *a == CanonOperand::Val(sb_v))
                            && (method_matches_ty(
                                symbols,
                                target,
                                sb_ty,
                                "<init>",
                                Some("()V"),
                            ) || method_matches_ty(
                                symbols,
                                target,
                                sb_ty,
                                "<init>",
                                Some("(Ljava/lang/String;)V"),
                            )) =>
                        {
                            if args.len() == 2 && !args.get(1).is_some_and(&is_non_null_str) {
                                safe = false;
                                break;
                            }
                            sb_ops.push(j);
                        }
                        CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Virtual,
                            target,
                            args,
                        } if args.first() == Some(&CanonOperand::Val(sb_v))
                            && !args.iter().skip(1).any(|a| *a == CanonOperand::Val(sb_v))
                            && is_pure_sb_append(symbols, sb_ty, target) =>
                        {
                            sb_ops.push(j);
                        }
                        CanonOp::Invoke {
                            kind: CanonInvokeKind::Virtual,
                            target,
                            args,
                            ..
                        } if args.first() == Some(&CanonOperand::Val(sb_v))
                            && method_matches_ty(
                                symbols,
                                target,
                                sb_ty,
                                "toString",
                                Some("()Ljava/lang/String;"),
                            ) =>
                        {
                            to_str_pos = Some(j);
                            break;
                        }
                        _ => {
                            safe = false;
                            break;
                        }
                    }
                }
                let Some(end_j) = to_str_pos else {
                    pos += 1;
                    continue;
                };
                if !safe {
                    pos += 1;
                    continue;
                }
                let mut used_after = false;
                for inst_j in blk.insts.iter().skip(end_j + 1) {
                    inst_j.op.for_each_operand(|o| {
                        if matches!(o, CanonOperand::Val(v) if *v == sb_v) {
                            used_after = true;
                        }
                    });
                }
                blk.term.for_each_operand(|o| {
                    if matches!(o, CanonOperand::Val(v) if *v == sb_v) {
                        used_after = true;
                    }
                });
                if used_after {
                    pos += 1;
                    continue;
                }
                let expected_first = end_j.saturating_sub(sb_ops.len());
                let already = sb_ops
                    .iter()
                    .enumerate()
                    .all(|(k, &idx)| idx == expected_first + k);
                if already {
                    pos = end_j + 1;
                    continue;
                }
                let sb_set: BTreeSet<usize> = sb_ops.iter().copied().collect();
                let mut others = Vec::new();
                let mut sunk = Vec::with_capacity(sb_ops.len());
                for (j, inst_j) in blk.insts.iter().enumerate().take(end_j).skip(pos) {
                    if sb_set.contains(&j) {
                        sunk.push(inst_j.clone());
                    } else {
                        others.push(inst_j.clone());
                    }
                }
                let mut rebuilt = Vec::with_capacity(end_j - pos);
                rebuilt.extend(others);
                rebuilt.extend(sunk);
                blk.insts.splice(pos..end_j, rebuilt);
                changed = true;
                pos = end_j + 1;
            }
        }

        // 4b. Cross-block sink of fresh unescaped `StringBuilder` prefix (e.g. `new SB().append(a)..`
        //     before a ternary diamond whose join block finishes with `.append(phi).toString()`):
        //     when every use of `sb_v` lives in either `def_bi` (only `new`/`<init>`/pure-`append`)
        //     or a single `to_bi` (`to_bi != def_bi`, ending with `toString()` and no use after),
        //     and neither `def_bi` nor `to_bi` has catches and `def_bi` is not reachable from
        //     `to_bi` (acyclic, not in a loop), move the prefix ops from `def_bi` to the start of
        //     `to_bi` (right before `to_bi`'s own ops on `sb_v`, so Step 4 then packs them right
        //     before `toString()`!).
        let mut sb_defs: Vec<(usize, usize, CanonValueId)> = Vec::new();
        for (bi, blk) in c.blocks.iter().enumerate() {
            if !blk.catches.is_empty() {
                continue;
            }
            for (ii, inst) in blk.insts.iter().enumerate() {
                if let CanonOp::NewInstance { dst, ty } = inst.op {
                    if ty == sb_ty {
                        sb_defs.push((bi, ii, dst));
                    }
                }
            }
        }
        'sb_cross: for (def_bi, def_ii, sb_v) in sb_defs {
            fuel.consume(1).ok()?;
            let mut def_ops: Vec<usize> = vec![def_ii];
            let mut other_bi: Option<usize> = None;
            let mut to_str_in_other = false;
            for (bi, blk) in c.blocks.iter().enumerate() {
                fuel.consume(1).ok()?;
                for phi in &blk.phis {
                    if phi.args.contains(&CanonOperand::Val(sb_v)) {
                        continue 'sb_cross;
                    }
                }
                let mut used_in_term = false;
                blk.term.for_each_operand(|o| {
                    if *o == CanonOperand::Val(sb_v) {
                        used_in_term = true;
                    }
                });
                if used_in_term {
                    continue 'sb_cross;
                }
                for (ii, inst) in blk.insts.iter().enumerate() {
                    fuel.consume(1).ok()?;
                    if bi == def_bi && ii == def_ii {
                        continue;
                    }
                    let mut uses_it = false;
                    inst.op.for_each_operand(|o| {
                        if *o == CanonOperand::Val(sb_v) {
                            uses_it = true;
                        }
                    });
                    if !uses_it {
                        continue;
                    }
                    if bi == def_bi {
                        let ok = match &inst.op {
                            CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Direct,
                                target,
                                args,
                            } if args.first() == Some(&CanonOperand::Val(sb_v))
                                && !args.iter().skip(1).any(|a| *a == CanonOperand::Val(sb_v))
                                && (method_matches_ty(
                                    symbols,
                                    target,
                                    sb_ty,
                                    "<init>",
                                    Some("()V"),
                                ) || (method_matches_ty(
                                    symbols,
                                    target,
                                    sb_ty,
                                    "<init>",
                                    Some("(Ljava/lang/String;)V"),
                                ) && args.get(1).is_some_and(&is_non_null_str))) =>
                            {
                                true
                            }
                            CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Virtual,
                                target,
                                args,
                            } if args.first() == Some(&CanonOperand::Val(sb_v))
                                && !args.iter().skip(1).any(|a| *a == CanonOperand::Val(sb_v))
                                && is_pure_sb_append(symbols, sb_ty, target) =>
                            {
                                true
                            }
                            _ => false,
                        };
                        if !ok {
                            continue 'sb_cross;
                        }
                        def_ops.push(ii);
                    } else {
                        if other_bi.is_some_and(|ob| ob != bi) || !blk.catches.is_empty() {
                            continue 'sb_cross;
                        }
                        other_bi = Some(bi);
                        if matches!(
                            &inst.op,
                            CanonOp::Invoke {
                                kind: CanonInvokeKind::Virtual,
                                target,
                                args,
                                ..
                            } if args.first() == Some(&CanonOperand::Val(sb_v))
                                && method_matches_ty(symbols, target, sb_ty, "toString", Some("()Ljava/lang/String;"))
                        ) {
                            to_str_in_other = true;
                        }
                    }
                }
            }
            let Some(to_bi) = other_bi else {
                continue;
            };
            if !to_str_in_other {
                continue;
            }
            // Ensure `def_bi` is not reachable from `to_bi` (so we never hoist/sink across a loop).
            let mut seen_reach = vec![false; c.blocks.len()];
            let mut work = vec![to_bi];
            if let Some(s) = seen_reach.get_mut(to_bi) {
                *s = true;
            }
            while let Some(u) = work.pop() {
                fuel.consume(1).ok()?;
                let Some(ublk) = c.blocks.get(u) else {
                    continue;
                };
                for t in ublk.term.targets() {
                    if t.index() == def_bi {
                        continue 'sb_cross;
                    }
                    if let Some(s) = seen_reach.get_mut(t.index()) {
                        if !*s {
                            *s = true;
                            work.push(t.index());
                        }
                    }
                }
                for ca in &ublk.catches {
                    if ca.handler.index() == def_bi {
                        continue 'sb_cross;
                    }
                    if let Some(s) = seen_reach.get_mut(ca.handler.index()) {
                        if !*s {
                            *s = true;
                            work.push(ca.handler.index());
                        }
                    }
                }
            }
            // Extract `def_ops` in order and insert at the beginning of `to_bi`.
            let moved: Vec<CanonInst> = def_ops
                .iter()
                .filter_map(|&idx| c.blocks.get(def_bi)?.insts.get(idx).cloned())
                .collect();
            for &idx in def_ops.iter().rev() {
                if let Some(blk) = c.blocks.get_mut(def_bi) {
                    if idx < blk.insts.len() {
                        blk.insts.remove(idx);
                    }
                }
            }
            if let Some(blk) = c.blocks.get_mut(to_bi) {
                blk.insts.splice(0..0, moved);
            }
            changed = true;
            break;
        }

        // 4c. Linear same-catch `try`-block chain packing of fresh unescaped `StringBuilder`:
        //     inside a `try` block, every throwing op lives in its own single-instruction block
        //     chained by `Goto` with identical `catches`. Because `StringBuilder` creation,
        //     `<init>()V`, `<init>(non_null_str)V`, and allowlisted pure `append`s cannot throw
        //     (other than OOM) and `sb_v` does not escape, sink them along the linear chain right
        //     before `toString()` (leaving every operand evaluation in its exact original try
        //     block and order!).
        let mut try_sb_defs: Vec<(usize, usize, CanonValueId)> = Vec::new();
        for (bi, blk) in c.blocks.iter().enumerate() {
            if blk.catches.is_empty() {
                continue;
            }
            for (ii, inst) in blk.insts.iter().enumerate() {
                if let CanonOp::NewInstance { dst, ty } = inst.op {
                    if ty == sb_ty {
                        try_sb_defs.push((bi, ii, dst));
                    }
                }
            }
        }
        'sb_try: for (def_bi, def_ii, sb_v) in try_sb_defs {
            fuel.consume(1).ok()?;
            if !matches!(
                c.blocks.get(def_bi).and_then(|b| b.insts.get(def_ii)).map(|x| &x.op),
                Some(CanonOp::NewInstance { dst, ty }) if *dst == sb_v && *ty == sb_ty
            ) {
                continue;
            }
            let start_catches = match c.blocks.get(def_bi) {
                Some(b) if !b.catches.is_empty() => b.catches.clone(),
                _ => continue,
            };
            let mut chain: Vec<usize> = vec![def_bi];
            let mut to_str_pos: Option<(usize, usize)> = None;
            let mut cur = def_bi;
            for _ in 0..64 {
                fuel.consume(1).ok()?;
                let Some(blk) = c.blocks.get(cur) else {
                    continue 'sb_try;
                };
                if let Some(pos) = blk.insts.iter().position(|inst| {
                    matches!(
                        &inst.op,
                        CanonOp::Invoke {
                            kind: CanonInvokeKind::Virtual,
                            target,
                            args,
                            ..
                        } if args.first() == Some(&CanonOperand::Val(sb_v))
                            && method_matches_ty(symbols, target, sb_ty, "toString", Some("()Ljava/lang/String;"))
                    )
                }) {
                    to_str_pos = Some((cur, pos));
                    break;
                }
                let CanonTerm::Goto(next_b) = blk.term else {
                    continue 'sb_try;
                };
                let next_i = next_b.index();
                if chain.contains(&next_i) {
                    continue 'sb_try;
                }
                let Some(nblk) = c.blocks.get(next_i) else {
                    continue 'sb_try;
                };
                if nblk.catches != start_catches
                    || !nblk.phis.is_empty()
                    || nblk.exception.is_some()
                {
                    continue 'sb_try;
                }
                chain.push(next_i);
                cur = next_i;
            }
            let Some((to_bi, to_ii)) = to_str_pos else {
                continue;
            };
            let chain_set: BTreeSet<usize> = chain.iter().copied().collect();
            let chain_tail: BTreeSet<usize> = chain.iter().skip(1).copied().collect();
            for (bi, blk) in c.blocks.iter().enumerate() {
                fuel.consume(1).ok()?;
                if !chain_set.contains(&bi) {
                    for t in blk.term.targets() {
                        if chain_tail.contains(&t.index()) {
                            continue 'sb_try;
                        }
                    }
                    for ca in &blk.catches {
                        if chain_tail.contains(&ca.handler.index()) {
                            continue 'sb_try;
                        }
                    }
                }
                for phi in &blk.phis {
                    if phi.args.contains(&CanonOperand::Val(sb_v)) {
                        continue 'sb_try;
                    }
                }
                let mut used_in_term = false;
                blk.term.for_each_operand(|o| {
                    if *o == CanonOperand::Val(sb_v) {
                        used_in_term = true;
                    }
                });
                if used_in_term {
                    continue 'sb_try;
                }
                if !chain_set.contains(&bi) {
                    for inst in &blk.insts {
                        let mut uses_it = false;
                        inst.op.for_each_operand(|o| {
                            if *o == CanonOperand::Val(sb_v) {
                                uses_it = true;
                            }
                        });
                        if uses_it {
                            continue 'sb_try;
                        }
                    }
                }
            }
            let mut sb_locs: Vec<(usize, usize)> = Vec::new();
            for &bi in &chain {
                let Some(blk) = c.blocks.get(bi) else {
                    continue 'sb_try;
                };
                for (ii, inst) in blk.insts.iter().enumerate() {
                    if bi == to_bi && ii == to_ii {
                        continue;
                    }
                    if bi == def_bi && ii == def_ii {
                        sb_locs.push((bi, ii));
                        continue;
                    }
                    let mut uses_it = false;
                    inst.op.for_each_operand(|o| {
                        if *o == CanonOperand::Val(sb_v) {
                            uses_it = true;
                        }
                    });
                    if !uses_it {
                        continue;
                    }
                    if bi == to_bi && ii > to_ii {
                        continue 'sb_try;
                    }
                    let ok = match &inst.op {
                        CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target,
                            args,
                        } if args.first() == Some(&CanonOperand::Val(sb_v))
                            && !args.iter().skip(1).any(|a| *a == CanonOperand::Val(sb_v))
                            && (method_matches_ty(
                                symbols,
                                target,
                                sb_ty,
                                "<init>",
                                Some("()V"),
                            ) || (method_matches_ty(
                                symbols,
                                target,
                                sb_ty,
                                "<init>",
                                Some("(Ljava/lang/String;)V"),
                            ) && args.get(1).is_some_and(&is_non_null_str))) =>
                        {
                            true
                        }
                        CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Virtual,
                            target,
                            args,
                        } if args.first() == Some(&CanonOperand::Val(sb_v))
                            && !args.iter().skip(1).any(|a| *a == CanonOperand::Val(sb_v))
                            && is_pure_sb_append(symbols, sb_ty, target) =>
                        {
                            true
                        }
                        _ => false,
                    };
                    if !ok {
                        continue 'sb_try;
                    }
                    sb_locs.push((bi, ii));
                }
            }
            let expected_first = to_ii.saturating_sub(sb_locs.len());
            let already = sb_locs
                .iter()
                .enumerate()
                .all(|(k, &(bi, ii))| bi == to_bi && ii == expected_first + k);
            if already {
                continue;
            }
            let moved: Vec<CanonInst> = sb_locs
                .iter()
                .filter_map(|&(bi, ii)| c.blocks.get(bi)?.insts.get(ii).cloned())
                .collect();
            let removed_before_to_ii = sb_locs
                .iter()
                .filter(|&&(bi, ii)| bi == to_bi && ii < to_ii)
                .count();
            let mut per_blk: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            for &(bi, ii) in &sb_locs {
                per_blk.entry(bi).or_default().push(ii);
            }
            for (bi, mut idxs) in per_blk {
                idxs.sort_unstable();
                if let Some(blk) = c.blocks.get_mut(bi) {
                    for idx in idxs.into_iter().rev() {
                        if idx < blk.insts.len() {
                            blk.insts.remove(idx);
                        }
                    }
                }
            }
            let insert_at = to_ii.saturating_sub(removed_before_to_ii);
            if let Some(blk) = c.blocks.get_mut(to_bi) {
                if insert_at <= blk.insts.len() {
                    blk.insts.splice(insert_at..insert_at, moved);
                }
            }
            changed = true;
            break;
        }

        // 5. Fuse chained fresh unescaped `StringBuilder`s:
        //    `s1 = sb1.toString()` (single use, where `sb1` is a fresh `NewInstance(StringBuilder)`
        //    in the same block `bi` before `i`, never escaped, only initialised/appended via
        //    allowlisted non-escaping ops, and unused anywhere after `i` or in any other block/phi)
        //    followed by `sb2 = new StringBuilder(); sb2.<init>(); sb2.append(String)(s1); ...`
        //    (or `sb2 = new StringBuilder(s1); ...`) -> append directly onto `sb1`!
        let uses_fuse = count_uses(c, fuel)?;
        for bi in 0..c.blocks.len() {
            if c.blocks.get(bi).is_none_or(|b| !b.catches.is_empty()) {
                continue;
            }
            let mut i = 0usize;
            while i + 3 < c.blocks.get(bi).map_or(0, |b| b.insts.len()) {
                fuel.consume(1).ok()?;
                let (s1_val, sb1_v) =
                    match c.blocks.get(bi).and_then(|b| b.insts.get(i)).map(|x| &x.op) {
                        Some(CanonOp::Invoke {
                            dst: Some(d),
                            kind: CanonInvokeKind::Virtual,
                            target,
                            args,
                        }) if args.len() == 1
                            && uses_fuse.get(d.index()).copied().unwrap_or(0) == 1
                            && method_matches_ty(
                                symbols,
                                target,
                                sb_ty,
                                "toString",
                                Some("()Ljava/lang/String;"),
                            ) =>
                        {
                            if let Some(CanonOperand::Val(v)) = args.first() {
                                (*d, *v)
                            } else {
                                i += 1;
                                continue;
                            }
                        }
                        _ => {
                            i += 1;
                            continue;
                        }
                    };
                let Some(blk_bi) = c.blocks.get(bi) else {
                    break;
                };
                let def_pos = (0..i).find(|&k| {
                    matches!(
                        blk_bi.insts.get(k).map(|inst| &inst.op),
                        Some(CanonOp::NewInstance { dst, ty }) if *dst == sb1_v && *ty == sb_ty
                    )
                });
                let Some(def_pos) = def_pos else {
                    i += 1;
                    continue;
                };
                let mut sb1_ok = true;
                for (j, inst_j) in blk_bi.insts.iter().enumerate().take(i) {
                    fuel.consume(1).ok()?;
                    if j == def_pos {
                        continue;
                    }
                    let op = &inst_j.op;
                    let mut uses_sb = false;
                    op.for_each_operand(|o| {
                        if matches!(o, CanonOperand::Val(v) if *v == sb1_v) {
                            uses_sb = true;
                        }
                    });
                    if !uses_sb {
                        continue;
                    }
                    if j < def_pos {
                        sb1_ok = false;
                        break;
                    }
                    let valid_use = match op {
                        CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target,
                            args,
                        } if args.first() == Some(&CanonOperand::Val(sb1_v))
                            && !args.iter().skip(1).any(|a| *a == CanonOperand::Val(sb1_v))
                            && (method_matches_ty(
                                symbols,
                                target,
                                sb_ty,
                                "<init>",
                                Some("()V"),
                            ) || method_matches_ty(
                                symbols,
                                target,
                                sb_ty,
                                "<init>",
                                Some("(Ljava/lang/String;)V"),
                            )) =>
                        {
                            true
                        }
                        CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Virtual,
                            target,
                            args,
                        } if args.first() == Some(&CanonOperand::Val(sb1_v))
                            && !args.iter().skip(1).any(|a| *a == CanonOperand::Val(sb1_v))
                            && is_pure_sb_append(symbols, sb_ty, target) =>
                        {
                            true
                        }
                        _ => false,
                    };
                    if !valid_use {
                        sb1_ok = false;
                        break;
                    }
                }
                if sb1_ok {
                    'check_rest: for (blk_i, blk) in c.blocks.iter().enumerate() {
                        fuel.consume(1).ok()?;
                        for phi in &blk.phis {
                            if phi.args.contains(&CanonOperand::Val(sb1_v)) {
                                sb1_ok = false;
                                break 'check_rest;
                            }
                        }
                        let start_j = if blk_i == bi { i + 1 } else { 0 };
                        for inst_j in blk.insts.iter().skip(start_j) {
                            fuel.consume(1).ok()?;
                            inst_j.op.for_each_operand(|o| {
                                if matches!(o, CanonOperand::Val(v) if *v == sb1_v) {
                                    sb1_ok = false;
                                }
                            });
                            if !sb1_ok {
                                break 'check_rest;
                            }
                        }
                        blk.term.for_each_operand(|o| {
                            if matches!(o, CanonOperand::Val(v) if *v == sb1_v) {
                                sb1_ok = false;
                            }
                        });
                        if !sb1_ok {
                            break 'check_rest;
                        }
                    }
                }
                if !sb1_ok {
                    i += 1;
                    continue;
                }
                let mut found: Option<(CanonValueId, usize, usize)> = None;
                let Some(blk_bi) = c.blocks.get(bi) else {
                    break;
                };
                for j in (i + 1)..blk_bi.insts.len() {
                    fuel.consume(1).ok()?;
                    if let (Some(ij0), Some(ij1), Some(ij2)) = (
                        blk_bi.insts.get(j),
                        blk_bi.insts.get(j + 1),
                        blk_bi.insts.get(j + 2),
                    ) {
                        if let (
                            CanonOp::NewInstance { dst: sb2, ty },
                            CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Direct,
                                target: t_init,
                                args: a_init,
                            },
                            CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Virtual,
                                target: t_app,
                                args: a_app,
                            },
                        ) = (&ij0.op, &ij1.op, &ij2.op)
                        {
                            if *ty == sb_ty
                                && a_init.as_slice() == [CanonOperand::Val(*sb2)]
                                && a_app.as_slice()
                                    == [CanonOperand::Val(*sb2), CanonOperand::Val(s1_val)]
                                && method_matches_ty(symbols, t_init, sb_ty, "<init>", Some("()V"))
                                && method_matches_ty(
                                    symbols,
                                    t_app,
                                    sb_ty,
                                    "append",
                                    Some("(Ljava/lang/String;)Ljava/lang/StringBuilder;"),
                                )
                            {
                                found = Some((*sb2, j, 3));
                                break;
                            }
                        }
                    }
                    if let (Some(ij0), Some(ij1)) = (blk_bi.insts.get(j), blk_bi.insts.get(j + 1)) {
                        if let (
                            CanonOp::NewInstance { dst: sb2, ty },
                            CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Direct,
                                target: t_init,
                                args: a_init,
                            },
                        ) = (&ij0.op, &ij1.op)
                        {
                            if *ty == sb_ty
                                && a_init.as_slice()
                                    == [CanonOperand::Val(*sb2), CanonOperand::Val(s1_val)]
                                && method_matches_ty(
                                    symbols,
                                    t_init,
                                    sb_ty,
                                    "<init>",
                                    Some("(Ljava/lang/String;)V"),
                                )
                            {
                                found = Some((*sb2, j, 2));
                                break;
                            }
                        }
                    }
                }
                if let Some((sb2, j, remove_count)) = found {
                    if let Some(blk_m) = c.blocks.get_mut(bi) {
                        blk_m.insts.drain(j..(j + remove_count));
                        blk_m.insts.remove(i);
                    }
                    replace_all_uses(c, sb2, &CanonOperand::Val(sb1_v), fuel)?;
                    changed = true;
                    break;
                }
                i += 1;
            }
        }
    }
    Some(changed)
}

/// §3.10: `Objects.requireNonNull(x)` and unused `x.getClass()` become `NullCheck(x)`, and a
/// `NullCheck(x)` directly followed by an instruction dereferencing `x` is removed.
fn canonicalise_null_checks(
    c: &mut CanonIr,
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    indices_clean: &mut bool,
    fuel: &mut Fuel,
) -> Option<bool> {
    let mut has_invoke = false;
    let mut has_null_check = false;
    let mut need_uses = false;
    for blk in &c.blocks {
        for inst in &blk.insts {
            match &inst.op {
                CanonOp::NullCheck { .. } => has_null_check = true,
                CanonOp::Invoke { dst, kind, .. } => {
                    has_invoke = true;
                    if dst.is_some()
                        && (matches!(kind, CanonInvokeKind::Virtual) || ctx.kotlin.is_some())
                    {
                        need_uses = true;
                    }
                }
                _ => {}
            }
        }
    }
    if !has_invoke && !has_null_check {
        return Some(false);
    }
    let symbols = ctx.program.symbols();
    let objects_ty = cache.objects_ty;
    let obj_ty = cache.obj_ty;
    let str_ty = cache.str_ty;
    let intrinsics_ty = cache.intrinsics_ty;
    let mut changed = false;
    if has_invoke {
        let uses = if need_uses {
            count_uses(c, fuel)?
        } else {
            Vec::new()
        };
        let mut aliases: Vec<(CanonValueId, CanonOperand)> = Vec::new();

        for blk in &mut c.blocks {
            for inst in &mut blk.insts {
                fuel.consume(1).ok()?;
                let CanonOp::Invoke {
                    dst,
                    kind,
                    target,
                    args,
                } = &inst.op
                else {
                    continue;
                };
                // `Objects.requireNonNull(x)` -> `NullCheck(x)` (if dst used, replace dst with x!).
                if *kind == CanonInvokeKind::Static
                    && objects_ty.is_some_and(|ot| {
                        method_matches_ty(
                            symbols,
                            target,
                            ot,
                            "requireNonNull",
                            Some("(Ljava/lang/Object;)Ljava/lang/Object;"),
                        )
                    })
                {
                    if let [arg0] = args.as_slice() {
                        let obj = arg0.clone();
                        if let Some(d) = *dst {
                            aliases.push((d, obj.clone()));
                        }
                        inst.op = CanonOp::NullCheck { obj };
                        changed = true;
                        has_null_check = true;
                        continue;
                    }
                }
                // Kotlin runtime null-check roles (`checkNotNull*`, `checkParameterIsNotNull`,
                // `checkExpressionValueIsNotNull`, §3.10) -> `NullCheck(args[idx])` (handling R8's
                // reversed `(String, Object)V` overload where the checked object is at index 1).
                if let Some(kp) = ctx.kotlin {
                    let kotlin_nc_idx = match target {
                        CanonMethod::Defined(mid) => {
                            let role = kp.runtime().role_of_method(*mid);
                            matches!(
                                role,
                                Some(
                                    dexrs_kotlin::RuntimeRole::CheckNotNull
                                        | dexrs_kotlin::RuntimeRole::CheckNotNullMessage
                                        | dexrs_kotlin::RuntimeRole::CheckNotNullParameter
                                        | dexrs_kotlin::RuntimeRole::CheckParameterIsNotNull
                                        | dexrs_kotlin::RuntimeRole::CheckNotNullExpressionValue
                                        | dexrs_kotlin::RuntimeRole::CheckExpressionValueIsNotNull
                                )
                            )
                            .then(|| checked_arg_index(symbols, *mid))
                        }
                        CanonMethod::External {
                            class, name, desc, ..
                        } if (intrinsics_ty == Some(*class) || *class == obj_ty)
                            && matches!(
                                &**name,
                                "checkNotNull"
                                    | "checkNotNullParameter"
                                    | "checkParameterIsNotNull"
                                    | "checkNotNullExpressionValue"
                                    | "checkExpressionValueIsNotNull"
                            ) =>
                        {
                            Some(usize::from(
                                &**desc == "(Ljava/lang/String;Ljava/lang/Object;)V",
                            ))
                        }
                        _ => None,
                    };
                    if let Some(idx) = kotlin_nc_idx
                        && dst.is_none_or(|d| uses.get(d.index()).copied().unwrap_or(0) == 0)
                    {
                        if let Some(arg) = args.get(idx) {
                            inst.op = CanonOp::NullCheck { obj: arg.clone() };
                            changed = true;
                            has_null_check = true;
                            continue;
                        }
                    }
                }
                // Unused `x.getClass()` or unused `String.hashCode()` -> `NullCheck(x)` (§3.10).
                if matches!(kind, CanonInvokeKind::Virtual)
                    && dst.is_none_or(|d| uses.get(d.index()).copied().unwrap_or(0) == 0)
                    && (method_matches_ty(
                        symbols,
                        target,
                        obj_ty,
                        "getClass",
                        Some("()Ljava/lang/Class;"),
                    ) || str_ty.is_some_and(|st| {
                        method_matches_ty(symbols, target, st, "hashCode", Some("()I"))
                    }))
                {
                    if let [arg0] = args.as_slice() {
                        let obj = arg0.clone();
                        inst.op = CanonOp::NullCheck { obj };
                        changed = true;
                        has_null_check = true;
                    }
                }
            }
        }
        if !aliases.is_empty() {
            let alias_map: BTreeMap<CanonValueId, CanonOperand> = aliases.into_iter().collect();
            replace_uses_map(c, &alias_map, fuel)?;
            *indices_clean = false;
        }
    }

    if !has_null_check {
        return Some(changed);
    }

    // Remove `NullCheck(x)` when `x` is already proven non-null (a `NewInstance`/`NewArray`/
    // `String`/`Class` constant, `this`, or previously dereferenced in the same block), OR when
    // `NullCheck(x)` is directly followed by an instruction dereferencing `x`.
    let mut always_non_null: BTreeSet<CanonValueId> = BTreeSet::new();
    if ctx.is_instance_method {
        if let Some(&tv) = c.params.first() {
            always_non_null.insert(tv);
        }
    }
    for blk in &c.blocks {
        for inst in &blk.insts {
            match &inst.op {
                CanonOp::NewInstance { dst, .. } | CanonOp::NewArray { dst, .. } => {
                    always_non_null.insert(*dst);
                }
                // `Arrays.copyOf` returns a new array or throws (Kotlin's `*arr` copies `arr`).
                CanonOp::Invoke {
                    dst: Some(dst),
                    kind: CanonInvokeKind::Static,
                    target,
                    ..
                } if ["copyOf", "copyOfRange"].iter().any(|n| {
                    cache.arrays_ty.is_some()
                        && method_matches(ctx.program, target, "Ljava/util/Arrays;", n, None)
                }) =>
                {
                    always_non_null.insert(*dst);
                }
                // A cast passes the value through.
                CanonOp::CheckCast {
                    dst,
                    obj: CanonOperand::Val(v),
                    ..
                } if always_non_null.contains(v) => {
                    always_non_null.insert(*dst);
                }
                _ => {}
            }
            // `Boolean.TRUE` and `Boolean.FALSE`, which the platform sets before use.
            if let CanonOp::StaticGet {
                dst,
                field: CanonField::External { class, name, .. },
                ..
            } = &inst.op
            {
                if matches!(&**name, "TRUE" | "FALSE")
                    && symbols.type_desc(*class) == "Ljava/lang/Boolean;"
                {
                    always_non_null.insert(*dst);
                }
            }
        }
    }

    c.ensure_indices(indices_clean, fuel)?;
    for bi in 0..c.blocks.len() {
        let mut i = 0;
        let mut derefed_before: BTreeSet<CanonValueId> = BTreeSet::new();
        // Values a kept `NullCheck` proved non-null with only pure instructions since: a second
        // check of one cannot throw. (Not across an effect, so that §3.10 D6(a) still sees a
        // body check of a parameter apart from the entry check kotlinc adds.)
        let mut just_checked: BTreeSet<CanonValueId> = BTreeSet::new();
        while let Some(cur_op) = c.blocks.get(bi).and_then(|b| b.insts.get(i)).map(|x| &x.op) {
            fuel.consume(1).ok()?;
            let CanonOp::NullCheck { obj } = cur_op else {
                if !cur_op.is_pure() {
                    just_checked.clear();
                }
                // Track values dereferenced earlier in this block (only when no catches on block).
                if c.blocks.get(bi).is_some_and(|b| b.catches.is_empty()) {
                    if let Some(v) = dereferenced_val(cur_op) {
                        derefed_before.insert(v);
                    }
                }
                i += 1;
                continue;
            };
            // `y = CheckCast(x); NullCheck(y)` is `NullCheck(x); y = CheckCast(x)`: a cast lets
            // `null` through, so either way `null` throws the `NullPointerException`, and any
            // other value meets the cast alone.
            if let (CanonOperand::Val(y), Some(prev)) = (obj, i.checked_sub(1)) {
                let y = *y;
                let cast_src = match c.blocks.get(bi).and_then(|b| b.insts.get(prev)) {
                    Some(CanonInst {
                        op: CanonOp::CheckCast { dst, obj: src, .. },
                        ..
                    }) if *dst == y => Some(src.clone()),
                    _ => None,
                };
                if let Some(src) = cast_src {
                    if let Some(blk) = c.blocks.get_mut(bi) {
                        blk.insts.swap(prev, i);
                        if let Some(moved) = blk.insts.get_mut(prev) {
                            moved.op = CanonOp::NullCheck { obj: src };
                        }
                    }
                    changed = true;
                    i = prev;
                    continue;
                }
            }
            let obj = obj.clone();
            let already_non_null = match &obj {
                CanonOperand::Const(CanonConst::Str(_) | CanonConst::Class(_)) => true,
                CanonOperand::Val(v) => {
                    always_non_null.contains(v)
                        || derefed_before.contains(v)
                        || just_checked.contains(v)
                }
                CanonOperand::Const(_) => false,
            };
            if already_non_null {
                if let Some(blk) = c.blocks.get_mut(bi) {
                    blk.insts.remove(i);
                }
                changed = true;
                continue;
            }
            // Skip any intervening pure (non-throwing, side-effect-free) instructions — including
            // JLS §5.1.7 cached primitive boxing `valueOf` which cannot throw — to find the next
            // effectful instruction or terminator.
            let directly_followed_by_deref = {
                let mut cur_obj = obj.clone();
                let mut found = false;
                let mut hit_effect = false;
                if let Some(rest) = c.blocks.get(bi).and_then(|b| b.insts.get((i + 1)..)) {
                    for inst in rest {
                        if inst.op.dereferences(&cur_obj) {
                            found = true;
                            hit_effect = true;
                            break;
                        }
                        // In Kotlin units, a defined static call (same class, or a class with no
                        // side-effectful `<clinit>`) whose entry CFG unconditionally dereferences
                        // or null-checks that parameter before any other effect throws NPE at the
                        // exact same point (covers `fun T.ext()`, R8 `x.getClass()`, and `$default`
                        // stubs for instance methods).
                        if let (
                            Some(kp),
                            CanonOp::Invoke {
                                kind: CanonInvokeKind::Static,
                                target: CanonMethod::Defined(mid),
                                args,
                                ..
                            },
                        ) = (ctx.kotlin, &inst.op)
                        {
                            if let Some(arg_pos) = args.iter().position(|a| *a == cur_obj) {
                                let target_cls =
                                    ctx.program.symbols().get_method(*mid).map(|ms| ms.class);
                                let init_safe = target_cls.is_some_and(|tc| {
                                    ctx.calling_class == Some(tc)
                                        || cache.class_is_init_free(ctx.program, ctx.reference, tc)
                                });
                                if init_safe
                                    && callee_entry_null_checks_param(
                                        ctx, cache, kp, *mid, arg_pos, args,
                                    )
                                {
                                    found = true;
                                    hit_effect = true;
                                    break;
                                }
                            }
                        }
                        if let CanonOp::CheckCast {
                            dst, obj: cast_src, ..
                        } = &inst.op
                        {
                            if *cast_src == cur_obj {
                                cur_obj = CanonOperand::Val(*dst);
                                continue;
                            }
                        }
                        let skippable = inst.op.is_pure()
                            || matches!(
                                &inst.op,
                                CanonOp::Invoke {
                                    target: CanonMethod::External {
                                        is_std_box_value_of: true,
                                        ..
                                    },
                                    ..
                                }
                            );
                        if !skippable {
                            hit_effect = true;
                            break;
                        }
                    }
                }
                if !found && !hit_effect {
                    let Some(blk_bi) = c.blocks.get(bi) else {
                        break;
                    };
                    found = match &blk_bi.term {
                        CanonTerm::Throw(t) => t == &cur_obj,
                        CanonTerm::Goto(next_b) if next_b.index() != bi => {
                            c.blocks.get(next_b.index()).is_some_and(|nblk| {
                                nblk.preds.len() == 1
                                    && nblk.preds.first().is_some_and(|p| !p.is_catch)
                                    && nblk.phis.is_empty()
                                    && nblk.exception.is_none()
                                    && nblk.catches == blk_bi.catches
                                    && match nblk.insts.iter().find(|inst| !inst.op.is_pure()) {
                                        Some(first) => first.op.dereferences(&cur_obj),
                                        None => {
                                            matches!(&nblk.term, CanonTerm::Throw(t) if t == &cur_obj)
                                        }
                                    }
                            })
                        }
                        _ => false,
                    };
                }
                found
            };
            if directly_followed_by_deref {
                if let Some(blk) = c.blocks.get_mut(bi) {
                    blk.insts.remove(i);
                }
                changed = true;
                continue;
            }
            if let CanonOperand::Val(v) = obj {
                just_checked.insert(v);
            }
            i += 1;
        }
    }
    Some(changed)
}

/// Returns the parameter index checked for null by a Kotlin runtime null-check helper:
/// `1` when R8 reordered `checkNotNull(Object, String)` to `(Ljava/lang/String;Ljava/lang/Object;)V`,
/// and `0` otherwise.
fn checked_arg_index(symbols: &dexrs_model::Symbols, method: MethodId) -> usize {
    let is_reversed = symbols
        .get_method(method)
        .and_then(|ms| symbols.get_proto(ms.proto))
        .is_some_and(|pr| {
            pr.params.len() == 2
                && symbols.type_desc(pr.ret) == "V"
                && pr
                    .params
                    .first()
                    .is_some_and(|&t| symbols.type_desc(t) == "Ljava/lang/String;")
                && pr
                    .params
                    .get(1)
                    .is_some_and(|&t| symbols.type_desc(t) == "Ljava/lang/Object;")
        });
    usize::from(is_reversed)
}

/// Whether defined static method `mid`'s entry CFG unconditionally null-checks or dereferences
/// parameter `param_idx` as its first effectful instruction (no catch handlers on checked blocks),
/// taking into account any constant `null` (`0`) arguments passed at the call site (such as the
/// trailing `null` handler argument of a Kotlin `$default` stub).
fn callee_entry_null_checks_param(
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    kp: &dexrs_kotlin::KotlinProgram,
    mid: MethodId,
    param_idx: usize,
    call_args: &[CanonOperand],
) -> bool {
    let cached = ctx.unit_cache.and_then(|uc| {
        uc.callee_null_check
            .borrow()
            .get(&(mid, param_idx))
            .copied()
    });
    if let Some(true) = cached {
        return true;
    }
    let uncond = if cached.is_none() {
        let r = callee_entry_null_checks_param_uncached(ctx, cache, kp, mid, param_idx, None);
        if let Some(uc) = ctx.unit_cache {
            uc.callee_null_check
                .borrow_mut()
                .insert((mid, param_idx), r);
        }
        r
    } else {
        false
    };
    if uncond {
        return true;
    }
    // Only retry with call-site constant-zero args (e.g. `$default` `handler == null` guard) when
    // the call actually passes at least one `Const(I32(0))` operand.
    if call_args
        .iter()
        .any(|a| matches!(a, CanonOperand::Const(CanonConst::I32(0))))
    {
        return callee_entry_null_checks_param_uncached(
            ctx,
            cache,
            kp,
            mid,
            param_idx,
            Some(call_args),
        );
    }
    false
}

fn callee_entry_null_checks_param_uncached(
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    kp: &dexrs_kotlin::KotlinProgram,
    mid: MethodId,
    param_idx: usize,
    call_args: Option<&[CanonOperand]>,
) -> bool {
    struct Checker<'a, 'b> {
        ctx: &'a CanonCtx<'b>,
        cache: &'a CanonCache,
        kp: &'a dexrs_kotlin::KotlinProgram,
        ir: &'a MethodIr,
        param_v: ValueId,
        call_args: Option<&'a [CanonOperand]>,
        visits: usize,
        on_stack: BTreeSet<BlockId>,
        proven: BTreeSet<BlockId>,
    }

    impl Checker<'_, '_> {
        const MAX_DEPTH: u8 = 6;
        const MAX_VISITS: usize = 32;

        fn check(&mut self, bid: BlockId, depth: u8) -> bool {
            if self.proven.contains(&bid) {
                return true;
            }
            if depth > Self::MAX_DEPTH
                || self.visits >= Self::MAX_VISITS
                || !self.on_stack.insert(bid)
            {
                return false;
            }
            self.visits += 1;
            let Some(blk) = self.ir.blocks.get(bid.index()) else {
                self.on_stack.remove(&bid);
                return false;
            };
            if !blk.catches.is_empty() {
                self.on_stack.remove(&bid);
                return false;
            }
            let symbols = self.ctx.program.symbols();
            let mut path_proven = false;
            for &iid in &blk.insts {
                let Some(inst) = self.ir.insts.get(iid.index()) else {
                    self.on_stack.remove(&bid);
                    return false;
                };
                match inst.op {
                    Op::Const { .. }
                    | Op::Phi { .. }
                    | Op::Binary {
                        op:
                            BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Shl | BinOp::Shr | BinOp::Ushr,
                        ..
                    } => {}
                    // Allocation of a `<clinit>`-free DTO/wrapper right before `invoke-virtual param.get()`
                    // (kotlinc's `fun Foo.toDto() = Dto(this.a, ...)` pattern) has no observable side
                    // effect before `param_v` is dereferenced.
                    Op::NewInstance { ty, .. }
                        if self.cache.class_is_init_free(
                            self.ctx.program,
                            self.ctx.reference,
                            ty,
                        ) => {}
                    Op::InstanceGet { obj, .. }
                    | Op::InstancePut { obj, .. }
                    | Op::ArrayLength { array: obj, .. }
                    | Op::ArrayGet { array: obj, .. }
                    | Op::ArrayPut { array: obj, .. }
                    | Op::MonitorEnter { obj }
                    | Op::MonitorExit { obj }
                        if obj == self.param_v =>
                    {
                        path_proven = true;
                        break;
                    }
                    Op::Invoke {
                        kind: InvokeKind::Virtual | InvokeKind::Interface | InvokeKind::Direct,
                        args,
                        ..
                    } if self.ir.operands_of(args).first() == Some(&self.param_v) => {
                        path_proven = true;
                        break;
                    }
                    Op::Invoke {
                        kind: InvokeKind::Static,
                        target: InvokeTarget::Method(cm),
                        args,
                        ..
                    } => {
                        let idx = checked_arg_index(symbols, cm);
                        if self.ir.operands_of(args).get(idx) == Some(&self.param_v) {
                            let role = self.kp.runtime().role_of_method(cm);
                            if matches!(
                                role,
                                Some(
                                    dexrs_kotlin::RuntimeRole::CheckNotNull
                                        | dexrs_kotlin::RuntimeRole::CheckNotNullMessage
                                        | dexrs_kotlin::RuntimeRole::CheckNotNullParameter
                                        | dexrs_kotlin::RuntimeRole::CheckParameterIsNotNull
                                )
                            ) {
                                path_proven = true;
                                break;
                            }
                        }
                        self.on_stack.remove(&bid);
                        return false;
                    }
                    _ => {
                        self.on_stack.remove(&bid);
                        return false;
                    }
                }
            }
            let ok = if path_proven {
                true
            } else {
                match blk.term {
                    Terminator::Goto(next) => self.check(next, depth + 1),
                    Terminator::If {
                        cond,
                        lhs,
                        rhs: None,
                        then_,
                        else_,
                    } => {
                        // If `lhs` is a parameter proven constant-zero at the call site (e.g.
                        // `$default` `handler == null` guard), follow only the guaranteed taken edge.
                        let const_zero_param = self.call_args.and_then(|ca| {
                            let pi = self.ir.params.iter().position(|&p| p == lhs)?;
                            matches!(ca.get(pi), Some(CanonOperand::Const(CanonConst::I32(0))))
                                .then_some(())
                        });
                        if const_zero_param.is_some() {
                            match cond {
                                Cond::Eq => self.check(then_, depth + 1),
                                Cond::Ne => self.check(else_, depth + 1),
                                _ => false,
                            }
                        } else {
                            self.check(then_, depth + 1) && self.check(else_, depth + 1)
                        }
                    }
                    _ => false,
                }
            };
            self.on_stack.remove(&bid);
            if ok {
                self.proven.insert(bid);
            }
            ok
        }
    }

    let Some((cls, def_idx)) = ctx.program.method_def(mid) else {
        return false;
    };
    let Some(md) = cls.methods.get(def_idx) else {
        return false;
    };
    if !md.access.is_static() || md.access.is_synchronized() || md.access.is_declared_synchronized()
    {
        return false;
    }
    let Some(ir) = (ctx.reference)(mid) else {
        return false;
    };
    let Some(&param_v) = ir.params.get(param_idx) else {
        return false;
    };

    // Depth- and visit-bounded DFS verifying that EVERY reachable path from `ir.entry`
    // unconditionally dereferences or null-checks `param_v` before any other effectful op.
    // Cycle detection (`on_stack`) + `proven` memoization allows acyclic `$default` mask
    // diamonds (`if (mask & 1 != 0) { ... } -> join: p0.foo()`) to prove cleanly while
    // failing closed on any cycle.
    let mut checker = Checker {
        ctx,
        cache,
        kp,
        ir: &ir,
        param_v,
        call_args,
        visits: 0,
        on_stack: BTreeSet::new(),
        proven: BTreeSet::new(),
    };
    checker.check(ir.entry, 0)
}

fn dereferenced_val(op: &CanonOp) -> Option<CanonValueId> {
    match op {
        CanonOp::ArrayLength {
            array: CanonOperand::Val(v),
            ..
        }
        | CanonOp::ArrayGet {
            array: CanonOperand::Val(v),
            ..
        }
        | CanonOp::ArrayPut {
            array: CanonOperand::Val(v),
            ..
        }
        | CanonOp::InstanceGet {
            obj: CanonOperand::Val(v),
            ..
        }
        | CanonOp::InstancePut {
            obj: CanonOperand::Val(v),
            ..
        }
        | CanonOp::MonitorEnter {
            obj: CanonOperand::Val(v),
        }
        | CanonOp::MonitorExit {
            obj: CanonOperand::Val(v),
        } => Some(*v),
        CanonOp::Invoke { kind, args, .. }
            if !matches!(kind, CanonInvokeKind::Static | CanonInvokeKind::Custom) =>
        {
            match args.first() {
                Some(CanonOperand::Val(v)) => Some(*v),
                _ => None,
            }
        }
        _ => None,
    }
}

/// §3.7: Remove `CheckCast` when operand is `null` or proven a subtype of target (`Subtype::Yes`),
/// or guaranteed by `LambdaMetafactory.altMetafactory` (its primary interface, `Serializable`
/// when `FLAG_SERIALIZABLE` is set, and its listed marker interfaces).
fn eliminate_safe_casts(
    c: &mut CanonIr,
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    indices_clean: &mut bool,
    fuel: &mut Fuel,
) -> Option<bool> {
    if !c.blocks.iter().any(|b| {
        b.insts
            .iter()
            .any(|i| matches!(i.op, CanonOp::CheckCast { .. }))
    }) {
        return Some(false);
    }
    let mut changed = false;
    let mut replacements: Vec<(CanonValueId, CanonOperand)> = Vec::new();
    // Map `Invoke(Custom, CallSite(cs))` results to the extra interfaces `altMetafactory` guarantees.
    let mut callsite_ifaces: BTreeMap<CanonValueId, Vec<TypeId>> = BTreeMap::new();
    for blk in &c.blocks {
        for inst in &blk.insts {
            if let CanonOp::Invoke {
                dst: Some(d),
                kind: CanonInvokeKind::Custom,
                target: CanonMethod::CallSite(cs_id),
                ..
            } = &inst.op
            {
                if let Ok(cs) = ctx.program.call_site(*cs_id) {
                    let mut guaranteed = Vec::new();
                    if let Some(proto) = ctx.program.symbols().get_proto(cs.proto) {
                        guaranteed.push(proto.ret);
                    }
                    let is_alt_metafactory = ctx
                        .program
                        .method_handle(cs.bootstrap)
                        .ok()
                        .is_some_and(|mh| {
                            if let dexrs_model::HandleTarget::Method(bm) = mh.target {
                                ctx.program.symbols().get_method(bm).is_some_and(|ms| {
                                    cache.lambda_metafactory_ty == Some(ms.class)
                                        && ctx.program.symbols().get_string(ms.name)
                                            == Some("altMetafactory")
                                })
                            } else {
                                false
                            }
                        });
                    if is_alt_metafactory {
                        if let Some(dexrs_model::ProgramValue::Int(flags)) = cs.args.get(3) {
                            if (*flags & 1) != 0 {
                                if let Some(ser) = cache.serializable_ty {
                                    guaranteed.push(ser);
                                }
                            }
                            if (*flags & 2) != 0 {
                                if let Some(dexrs_model::ProgramValue::Int(count)) = cs.args.get(4)
                                {
                                    if let Ok(n) = usize::try_from(*count) {
                                        for extra in cs.args.iter().skip(5).take(n) {
                                            if let dexrs_model::ProgramValue::Type(t) = extra {
                                                guaranteed.push(*t);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if !guaranteed.is_empty() {
                        callsite_ifaces.insert(*d, guaranteed);
                    }
                }
            }
        }
    }
    let mut phi_args_map: BTreeMap<CanonValueId, Vec<CanonOperand>> = BTreeMap::new();
    for blk in &c.blocks {
        for phi in &blk.phis {
            phi_args_map.insert(phi.dst, phi.args.clone());
        }
    }

    for blk in &mut c.blocks {
        let mut i = 0;
        while i < blk.insts.len() {
            fuel.consume(1).ok()?;
            let Some(CanonOp::CheckCast { dst, obj, ty }) = blk.insts.get(i).map(|x| &x.op) else {
                i += 1;
                continue;
            };
            let is_safe = *ty == cache.obj_ty
                || match obj {
                    CanonOperand::Const(CanonConst::I32(0)) => true, // null
                    CanonOperand::Const(CanonConst::Str(_)) => cache.str_ty.is_some_and(|st| {
                        st == *ty || ctx.program.is_subtype(st, *ty) == Subtype::Yes
                    }),
                    CanonOperand::Const(CanonConst::Class(_)) => cache.class_ty.is_some_and(|ct| {
                        ct == *ty || ctx.program.is_subtype(ct, *ty) == Subtype::Yes
                    }),
                    CanonOperand::Val(v) => {
                        let is_sub = |mut src_ty: TypeId| -> bool {
                            if src_ty == *ty || ctx.program.is_subtype(src_ty, *ty) == Subtype::Yes
                            {
                                return true;
                            }
                            if let Some(kp) = ctx.kotlin {
                                let target_desc = ctx.program.symbols().type_desc(*ty);
                                for _ in 0..32 {
                                    if kp.library().class_file_subtype(src_ty, target_desc) {
                                        return true;
                                    }
                                    match ctx.program.superclass(src_ty) {
                                        Some(sup) if sup != src_ty => {
                                            if sup == *ty
                                                || ctx.program.is_subtype(sup, *ty) == Subtype::Yes
                                            {
                                                return true;
                                            }
                                            src_ty = sup;
                                        }
                                        _ => break,
                                    }
                                }
                            }
                            false
                        };
                        let by_ty = c
                            .value_types
                            .get(v.index())
                            .copied()
                            .flatten()
                            .is_some_and(&is_sub);
                        let by_cs = callsite_ifaces
                            .get(v)
                            .is_some_and(|ifaces| ifaces.iter().copied().any(&is_sub));
                        by_ty
                            || by_cs
                            || phi_args_map.get(v).is_some_and(|args| {
                                !args.is_empty()
                                    && args.iter().any(|a| *a != CanonOperand::Val(*v))
                                    && args.iter().all(|a| match a {
                                        CanonOperand::Const(CanonConst::I32(0)) => true,
                                        CanonOperand::Const(CanonConst::Str(_)) => {
                                            cache.str_ty.is_some_and(&is_sub)
                                        }
                                        CanonOperand::Const(CanonConst::Class(_)) => {
                                            cache.class_ty.is_some_and(&is_sub)
                                        }
                                        CanonOperand::Val(u) if u == v => true,
                                        CanonOperand::Val(u) => {
                                            c.value_types
                                                .get(u.index())
                                                .copied()
                                                .flatten()
                                                .is_some_and(&is_sub)
                                                || callsite_ifaces.get(u).is_some_and(|ifaces| {
                                                    ifaces.iter().copied().any(&is_sub)
                                                })
                                        }
                                        CanonOperand::Const(_) => false,
                                    })
                            })
                    }
                    CanonOperand::Const(_) => false,
                };
            if is_safe {
                replacements.push((*dst, obj.clone()));
                blk.insts.remove(i);
                changed = true;
                continue;
            }
            i += 1;
        }
    }
    // Chase chained safe casts (e.g. `v2 = (List) v1; v3 = (List<T>) v2`) to their root in one pass.
    let repl_map: BTreeMap<CanonValueId, CanonOperand> = replacements.into_iter().collect();
    replace_uses_map(c, &repl_map, fuel)?;

    // Sink a trailing `v_cast = CheckCast(v_raw, T)` from a predecessor `P_j` (ending in
    // `Goto(J)` when both `P_j` and `J` are catch-free, `uses[v_cast] == 1`) into `J.insts[0]`
    // across a phi `p = phi [P_0: a_0, ..]` when the other arm of `p` is `null` (`Const(0)`)
    // (unifying per-arm erasure casts on `cond ? null : creator.createFromParcel(p)` with d8's
    // post-phi `check-cast` in `J`).
    let has_phi_for_sink = c.blocks.iter().any(|b| !b.phis.is_empty());
    if has_phi_for_sink {
        if changed {
            *indices_clean = false;
        }
        c.ensure_indices(indices_clean, fuel)?;
        let uses = count_uses(c, fuel)?;
        for ji in 0..c.blocks.len() {
            fuel.consume(1).ok()?;
            let Some(jblk) = c.blocks.get(ji) else {
                continue;
            };
            if jblk.phis.is_empty()
                || !jblk.catches.is_empty()
                || jblk.preds.len() != 2
                || jblk.preds.iter().any(|p| p.is_catch)
            {
                continue;
            }
            let j_bid = CanonBlockId(ji as u32);
            let mut found_sink: Option<(
                usize,
                usize,
                CanonBlockId,
                CanonOperand,
                TypeId,
                CanonProv,
            )> = None;
            for (phi_idx, phi) in jblk.phis.iter().enumerate() {
                if phi.args.len() != 2 {
                    continue;
                }
                // Match a 2-arm diamond `(CheckCast arm, null arm)` from a shared branching block
                // `b0` (never a loop header!).
                for k in 0..2 {
                    let other = 1 - k;
                    if !matches!(
                        phi.args.get(other),
                        Some(CanonOperand::Const(CanonConst::I32(0)))
                    ) {
                        continue;
                    }
                    let Some(CanonOperand::Val(arm_v)) = phi.args.get(k) else {
                        continue;
                    };
                    let arm_v = *arm_v;
                    let Some(pred) = jblk.preds.get(k) else {
                        continue;
                    };
                    let Some(other_pred) = jblk.preds.get(other) else {
                        continue;
                    };
                    if pred.block == j_bid
                        || other_pred.block == j_bid
                        || pred.block == other_pred.block
                        || uses.get(arm_v.index()).copied().unwrap_or(0) != 1
                    {
                        continue;
                    }
                    let Some(pblk) = c.blocks.get(pred.block.index()) else {
                        continue;
                    };
                    if pblk.term != CanonTerm::Goto(j_bid)
                        || !(pblk.catches.is_empty() && jblk.catches.is_empty())
                        || pblk.preds.len() != 1
                    {
                        continue;
                    }
                    let Some(branch_b) = pblk.preds.first().map(|p| p.block) else {
                        continue;
                    };
                    // `other_pred` must be either `branch_b` directly or a sole-pred arm of `branch_b`.
                    let is_diamond = other_pred.block == branch_b
                        || c.blocks.get(other_pred.block.index()).is_some_and(|ob| {
                            ob.preds.len() == 1
                                && ob.preds.first().is_some_and(|p| p.block == branch_b)
                        });
                    if !is_diamond || branch_b == j_bid {
                        continue;
                    }
                    let Some(CanonInst {
                        op:
                            CanonOp::CheckCast {
                                dst: cast_dst,
                                obj: cast_obj,
                                ty: cast_ty,
                            },
                        prov: cast_prov,
                    }) = pblk.insts.last()
                    else {
                        continue;
                    };
                    if *cast_dst != arm_v {
                        continue;
                    }
                    found_sink = Some((
                        phi_idx,
                        k,
                        pred.block,
                        cast_obj.clone(),
                        *cast_ty,
                        *cast_prov,
                    ));
                    break;
                }
                if found_sink.is_some() {
                    break;
                }
            }
            let Some((phi_idx, arm_k, pred_bid, cast_obj, cast_ty, cast_prov)) = found_sink else {
                continue;
            };
            let raw_phi_v = c.alloc_val(None);
            if let Some(pblk) = c.blocks.get_mut(pred_bid.index()) {
                pblk.insts.pop();
            }
            if let Some(jblk_m) = c.blocks.get_mut(ji) {
                if let Some(phi_m) = jblk_m.phis.get_mut(phi_idx) {
                    let old_phi_dst = phi_m.dst;
                    phi_m.dst = raw_phi_v;
                    if let Some(slot) = phi_m.args.get_mut(arm_k) {
                        *slot = cast_obj;
                    }
                    jblk_m.insts.insert(
                        0,
                        CanonInst {
                            op: CanonOp::CheckCast {
                                dst: old_phi_dst,
                                obj: CanonOperand::Val(raw_phi_v),
                                ty: cast_ty,
                            },
                            prov: cast_prov,
                        },
                    );
                }
            }
            *indices_clean = false;
            changed = true;
            break;
        }
    }

    // Hoist a leading `dst = CheckCast(v, T)` from the sole-predecessor non-null branch of a
    // catch-free `If(v == 0)` / `If(v != 0)` into the end of the branching block (just before
    // the `If`) under Java verification (`ctx.kotlin.is_none()`). Sound because
    // `CheckCast(null, T)` is a guaranteed no-op yielding `null` under JVMS §6.5, and both blocks
    // are catch-free with no intervening instructions between the branch and `CheckCast`.
    // Kept disabled under Kotlin (`ctx.kotlin.is_some()`) so explicit `as T?` cast mutations before
    // `if (x != null)` remain distinguishable from receiver coercions inside the branch.
    if ctx.kotlin.is_none() && c.blocks.len() > 1 {
        if changed {
            *indices_clean = false;
        }
        c.ensure_indices(indices_clean, fuel)?;
        for bi in 0..c.blocks.len() {
            fuel.consume(1).ok()?;
            let Some(blk_bi) = c.blocks.get(bi) else {
                continue;
            };
            if !blk_bi.catches.is_empty() {
                continue;
            }
            let (tested_v, nonnull_blk, null_blk) = match &blk_bi.term {
                CanonTerm::If {
                    pred: CanonPred::Int(Cond::Eq),
                    lhs: CanonOperand::Val(v),
                    rhs: CanonOperand::Const(CanonConst::I32(0)),
                    then_,
                    else_,
                }
                | CanonTerm::If {
                    pred: CanonPred::Int(Cond::Eq),
                    lhs: CanonOperand::Const(CanonConst::I32(0)),
                    rhs: CanonOperand::Val(v),
                    then_,
                    else_,
                } => (*v, *else_, *then_),
                CanonTerm::If {
                    pred: CanonPred::Int(Cond::Ne),
                    lhs: CanonOperand::Val(v),
                    rhs: CanonOperand::Const(CanonConst::I32(0)),
                    then_,
                    else_,
                }
                | CanonTerm::If {
                    pred: CanonPred::Int(Cond::Ne),
                    lhs: CanonOperand::Const(CanonConst::I32(0)),
                    rhs: CanonOperand::Val(v),
                    then_,
                    else_,
                } => (*v, *then_, *else_),
                _ => continue,
            };
            if nonnull_blk.index() == bi || nonnull_blk == null_blk {
                continue;
            }
            let Some(nn_blk) = c.blocks.get(nonnull_blk.index()) else {
                continue;
            };
            if !nn_blk.catches.is_empty()
                || !nn_blk.phis.is_empty()
                || nn_blk.exception.is_some()
                || nn_blk.preds.len() != 1
                || nn_blk
                    .preds
                    .first()
                    .is_none_or(|p| p.block != CanonBlockId(bi as u32) || p.is_catch)
            {
                continue;
            }
            let cast_dst = match nn_blk.insts.first().map(|x| &x.op) {
                Some(CanonOp::CheckCast {
                    dst,
                    obj: CanonOperand::Val(cast_v),
                    ..
                }) if *cast_v == tested_v => *dst,
                _ => continue,
            };
            let cast_inst = match c.blocks.get_mut(nonnull_blk.index()) {
                Some(nb) if !nb.insts.is_empty() => nb.insts.remove(0),
                _ => continue,
            };
            if let Some(b_mut) = c.blocks.get_mut(bi) {
                b_mut.insts.push(cast_inst);
                b_mut.term.for_each_operand_mut(|op| {
                    if *op == CanonOperand::Val(tested_v) {
                        *op = CanonOperand::Val(cast_dst);
                    }
                });
            }
            *indices_clean = false;
            changed = true;
            break;
        }
    }

    Some(changed)
}

/// §3.5: Arithmetic normalisation (constant on right for commutative ops, `x - k` -> `x + (-k)`,
/// `~x` -> `x ^ -1`, `0 - x` -> `-x` for integers).
fn canonicalise_arithmetic(c: &mut CanonIr, fuel: &mut Fuel) -> Option<bool> {
    let mut changed = false;
    let mut const_repls: BTreeMap<CanonValueId, CanonOperand> = BTreeMap::new();
    for blk in &mut c.blocks {
        let mut i = 0usize;
        while i < blk.insts.len() {
            fuel.consume(1).ok()?;
            // Constant-fold exact unary conversions / negations on constant operands.
            #[allow(
                clippy::cast_precision_loss,
                reason = "JVM int/long-to-float/double conversion intentionally uses IEEE-754 round-to-nearest"
            )]
            if let Some(CanonOp::Unary {
                dst,
                op,
                src: CanonOperand::Const(k),
            }) = blk.insts.get(i).map(|x| &x.op)
            {
                let folded = match (op, k) {
                    (UnOp::NegInt, CanonConst::I32(v)) => Some(CanonConst::I32(v.wrapping_neg())),
                    (UnOp::NotInt, CanonConst::I32(v)) => Some(CanonConst::I32(!v)),
                    (UnOp::NegLong, CanonConst::I64(v)) => Some(CanonConst::I64(v.wrapping_neg())),
                    (UnOp::NotLong, CanonConst::I64(v)) => Some(CanonConst::I64(!v)),
                    (UnOp::NegFloat, CanonConst::I32(v)) => {
                        Some(CanonConst::I32(*v ^ (1i32 << 31)))
                    }
                    (UnOp::NegDouble, CanonConst::I64(v)) => {
                        Some(CanonConst::I64(*v ^ (1i64 << 63)))
                    }
                    (UnOp::IntToLong, CanonConst::I32(v)) => Some(CanonConst::I64(i64::from(*v))),
                    (UnOp::IntToFloat, CanonConst::I32(v)) => {
                        Some(CanonConst::I32((*v as f32).to_bits() as i32))
                    }
                    (UnOp::IntToDouble, CanonConst::I32(v)) => {
                        Some(CanonConst::I64(f64::from(*v).to_bits() as i64))
                    }
                    (UnOp::LongToInt, CanonConst::I64(v)) => Some(CanonConst::I32(*v as i32)),
                    (UnOp::LongToFloat, CanonConst::I64(v)) => {
                        Some(CanonConst::I32((*v as f32).to_bits() as i32))
                    }
                    (UnOp::LongToDouble, CanonConst::I64(v)) => {
                        Some(CanonConst::I64((*v as f64).to_bits() as i64))
                    }
                    (UnOp::FloatToDouble, CanonConst::I32(v)) => {
                        let d = f64::from(f32::from_bits(*v as u32));
                        let bits = if d.is_nan() {
                            0x7ff8_0000_0000_0000u64 as i64
                        } else {
                            d.to_bits() as i64
                        };
                        Some(CanonConst::I64(bits))
                    }
                    (UnOp::DoubleToFloat, CanonConst::I64(v)) => {
                        let f = f64::from_bits(*v as u64) as f32;
                        let bits = if f.is_nan() {
                            0x7fc0_0000u32 as i32
                        } else {
                            f.to_bits() as i32
                        };
                        Some(CanonConst::I32(bits))
                    }
                    (UnOp::IntToByte, CanonConst::I32(v)) => {
                        Some(CanonConst::I32(i32::from(*v as i8)))
                    }
                    (UnOp::IntToShort, CanonConst::I32(v)) => {
                        Some(CanonConst::I32(i32::from(*v as i16)))
                    }
                    (UnOp::IntToChar, CanonConst::I32(v)) => {
                        Some(CanonConst::I32(i32::from(*v as u16)))
                    }
                    _ => None,
                };
                if let Some(fk) = folded {
                    const_repls.insert(*dst, CanonOperand::Const(fk));
                    blk.insts.remove(i);
                    changed = true;
                    continue;
                }
            }
            // IEEE 754 §5.4.1: `x - k` is bit-identical to `x + (-k)` (sign-bit flip) for all
            // floats and doubles (including ±0.0, ±Inf, NaN). Also fold const+const float/double Add.
            if let Some(CanonOp::Binary {
                dst,
                op,
                kind: kind @ (NumKind::Float | NumKind::Double),
                lhs,
                rhs,
            }) = blk.insts.get_mut(i).map(|x| &mut x.op)
            {
                if *op == BinOp::Sub {
                    match (*kind, &*rhs) {
                        (NumKind::Float, CanonOperand::Const(CanonConst::I32(k))) => {
                            *op = BinOp::Add;
                            *rhs = CanonOperand::Const(CanonConst::I32(*k ^ (1i32 << 31)));
                            changed = true;
                        }
                        (NumKind::Double, CanonOperand::Const(CanonConst::I64(k))) => {
                            *op = BinOp::Add;
                            *rhs = CanonOperand::Const(CanonConst::I64(*k ^ (1i64 << 63)));
                            changed = true;
                        }
                        _ => {}
                    }
                }
                if *op == BinOp::Add {
                    let folded = match (*kind, &*lhs, &*rhs) {
                        (
                            NumKind::Float,
                            CanonOperand::Const(CanonConst::I32(lhs_bits)),
                            CanonOperand::Const(CanonConst::I32(rhs_bits)),
                        ) => {
                            let sum =
                                f32::from_bits(*lhs_bits as u32) + f32::from_bits(*rhs_bits as u32);
                            let bits = if sum.is_nan() {
                                0x7fc0_0000u32 as i32
                            } else {
                                sum.to_bits() as i32
                            };
                            Some(CanonConst::I32(bits))
                        }
                        (
                            NumKind::Double,
                            CanonOperand::Const(CanonConst::I64(lhs_bits)),
                            CanonOperand::Const(CanonConst::I64(rhs_bits)),
                        ) => {
                            let sum =
                                f64::from_bits(*lhs_bits as u64) + f64::from_bits(*rhs_bits as u64);
                            let bits = if sum.is_nan() {
                                0x7ff8_0000_0000_0000u64 as i64
                            } else {
                                sum.to_bits() as i64
                            };
                            Some(CanonConst::I64(bits))
                        }
                        _ => None,
                    };
                    if let Some(fk) = folded {
                        const_repls.insert(*dst, CanonOperand::Const(fk));
                        blk.insts.remove(i);
                        changed = true;
                        continue;
                    }
                }
            }
            let Some(inst) = blk.insts.get_mut(i) else {
                break;
            };
            match &mut inst.op {
                CanonOp::Binary {
                    op, kind, lhs, rhs, ..
                } if matches!(kind, NumKind::Int | NumKind::Long) => {
                    if matches!(
                        op,
                        BinOp::Add | BinOp::Mul | BinOp::And | BinOp::Or | BinOp::Xor
                    ) && matches!(lhs, CanonOperand::Const(_))
                        && matches!(rhs, CanonOperand::Val(_))
                    {
                        std::mem::swap(lhs, rhs);
                        changed = true;
                    }
                    if *op == BinOp::Sub {
                        match (*kind, &*rhs) {
                            (NumKind::Int, CanonOperand::Const(CanonConst::I32(k))) => {
                                *op = BinOp::Add;
                                *rhs = CanonOperand::Const(CanonConst::I32(k.wrapping_neg()));
                                changed = true;
                            }
                            (NumKind::Long, CanonOperand::Const(CanonConst::I64(k))) => {
                                *op = BinOp::Add;
                                *rhs = CanonOperand::Const(CanonConst::I64(k.wrapping_neg()));
                                changed = true;
                            }
                            _ => {}
                        }
                    }
                }
                CanonOp::Unary { dst, op, src } => {
                    if *op == UnOp::NotInt {
                        inst.op = CanonOp::Binary {
                            dst: *dst,
                            op: BinOp::Xor,
                            kind: NumKind::Int,
                            lhs: src.clone(),
                            rhs: CanonOperand::Const(CanonConst::I32(-1)),
                        };
                        changed = true;
                    } else if *op == UnOp::NotLong {
                        inst.op = CanonOp::Binary {
                            dst: *dst,
                            op: BinOp::Xor,
                            kind: NumKind::Long,
                            lhs: src.clone(),
                            rhs: CanonOperand::Const(CanonConst::I64(-1)),
                        };
                        changed = true;
                    }
                }
                _ => {}
            }
            // Integral `0 - x` -> `NegInt` / `NegLong` (NOT for floats because of `-0.0`!).
            if let CanonOp::Binary {
                dst,
                op: BinOp::Sub,
                kind,
                lhs,
                rhs,
            } = &inst.op
            {
                match (*kind, lhs) {
                    (NumKind::Int, CanonOperand::Const(CanonConst::I32(0))) => {
                        inst.op = CanonOp::Unary {
                            dst: *dst,
                            op: UnOp::NegInt,
                            src: rhs.clone(),
                        };
                        changed = true;
                    }
                    (NumKind::Long, CanonOperand::Const(CanonConst::I64(0))) => {
                        inst.op = CanonOp::Unary {
                            dst: *dst,
                            op: UnOp::NegLong,
                            src: rhs.clone(),
                        };
                        changed = true;
                    }
                    _ => {}
                }
            }
            i += 1;
        }
    }
    replace_uses_map(c, &const_repls, fuel)?;
    Some(changed)
}

/// Non-null-after-dereference exit state per block in `canonicalise_conditions`.
enum NonNullOut {
    Empty,
    Bits {
        vals: Vec<CanonValueId>,
        out: Vec<u64>,
    },
    Sets(Vec<BTreeSet<CanonValueId>>),
}

impl NonNullOut {
    #[inline]
    fn contains(&self, bi: usize, v: CanonValueId) -> bool {
        match self {
            Self::Empty => false,
            Self::Bits { vals, out } => {
                let Some(mask) = out.get(bi).copied() else {
                    return false;
                };
                if mask == 0 {
                    return false;
                }
                vals.binary_search(&v)
                    .ok()
                    .is_some_and(|bit| (mask & (1u64 << bit)) != 0)
            }
            Self::Sets(sets) => sets.get(bi).is_some_and(|s| s.contains(&v)),
        }
    }
}

/// §3.2: Fuse `Compare` into `If`, fold constant `If`s, put constants on the right, and choose
/// canonical polarity (never negating float predicates into complementary relations).
fn canonicalise_conditions(
    c: &mut CanonIr,
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    indices_clean: &mut bool,
    fuel: &mut Fuel,
) -> Option<bool> {
    fuel.consume(c.blocks.len() as u64).ok()?;
    if !c
        .blocks
        .iter()
        .any(|b| matches!(b.term, CanonTerm::If { .. }))
    {
        return Some(false);
    }
    let mut changed = false;
    // Map `Compare` definitions: `dst -> (CmpOp, lhs, rhs)`.
    let mut compares: BTreeMap<CanonValueId, (CmpOp, CanonOperand, CanonOperand)> = BTreeMap::new();
    for blk in &c.blocks {
        for inst in &blk.insts {
            if let CanonOp::Compare { dst, op, lhs, rhs } = &inst.op {
                compares.insert(*dst, (*op, lhs.clone(), rhs.clone()));
            }
        }
    }

    // 4b. Non-null-after-dereference across normal-edge chains:
    //     only track values actually tested against `0`/`null` in an `If(Eq/Ne, v, 0)` terminator
    //     so memory stays O(B * |tested|) instead of O(B^2), and run a fueled RPO worklist!
    c.ensure_indices(indices_clean, fuel)?;
    let mut tested_null_vals: Vec<CanonValueId> = Vec::new();
    for blk in &c.blocks {
        fuel.consume(1).ok()?;
        if let CanonTerm::If {
            pred: CanonPred::Int(Cond::Eq | Cond::Ne),
            lhs,
            rhs,
            ..
        } = &blk.term
        {
            if let (CanonOperand::Val(v), CanonOperand::Const(CanonConst::I32(0)))
            | (CanonOperand::Const(CanonConst::I32(0)), CanonOperand::Val(v)) = (lhs, rhs)
            {
                tested_null_vals.push(*v);
            }
        }
    }
    tested_null_vals.sort_unstable();
    tested_null_vals.dedup();

    let non_null_out = if tested_null_vals.is_empty() {
        NonNullOut::Empty
    } else {
        // Compute RPO order for fast convergence (2-state iterative DFS, zero per-block Vec).
        let n_blks = c.blocks.len();
        let mut vis = vec![false; n_blks];
        let mut post: Vec<usize> = Vec::with_capacity(n_blks);
        let mut dfs: Vec<(usize, bool)> = Vec::with_capacity(n_blks.saturating_mul(2));
        let entry_i = c.entry.index();
        if let Some(v) = vis.get_mut(entry_i) {
            *v = true;
            dfs.push((entry_i, false));
        }
        while let Some((u, expanded)) = dfs.pop() {
            fuel.consume(1).ok()?;
            if expanded {
                post.push(u);
                continue;
            }
            dfs.push((u, true));
            if let Some(b) = c.blocks.get(u) {
                b.term.for_each_target(|t| {
                    let ti = t.index();
                    if vis.get(ti).copied() == Some(false) {
                        if let Some(slot) = vis.get_mut(ti) {
                            *slot = true;
                        }
                        dfs.push((ti, false));
                    }
                });
                for ca in &b.catches {
                    let ti = ca.handler.index();
                    if vis.get(ti).copied() == Some(false) {
                        if let Some(slot) = vis.get_mut(ti) {
                            *slot = true;
                        }
                        dfs.push((ti, false));
                    }
                }
            }
        }
        post.reverse();

        let deref_val_of_op = |op: &CanonOp| -> Option<CanonValueId> {
            match op {
                CanonOp::NewInstance { dst, .. } | CanonOp::NewArray { dst, .. } => Some(*dst),
                CanonOp::ArrayLength {
                    array: CanonOperand::Val(v),
                    ..
                }
                | CanonOp::ArrayGet {
                    array: CanonOperand::Val(v),
                    ..
                }
                | CanonOp::ArrayPut {
                    array: CanonOperand::Val(v),
                    ..
                }
                | CanonOp::InstanceGet {
                    obj: CanonOperand::Val(v),
                    ..
                }
                | CanonOp::InstancePut {
                    obj: CanonOperand::Val(v),
                    ..
                }
                | CanonOp::MonitorEnter {
                    obj: CanonOperand::Val(v),
                }
                | CanonOp::MonitorExit {
                    obj: CanonOperand::Val(v),
                }
                | CanonOp::NullCheck {
                    obj: CanonOperand::Val(v),
                } => Some(*v),
                CanonOp::Invoke { kind, args, .. }
                    if !matches!(kind, CanonInvokeKind::Static | CanonInvokeKind::Custom) =>
                {
                    match args.first() {
                        Some(CanonOperand::Val(v)) => Some(*v),
                        _ => None,
                    }
                }
                _ => None,
            }
        };

        if tested_null_vals.len() <= 64 {
            // Fast O(1)-bitmask dataflow (covers 99.99% of methods with zero BTreeSet allocations).
            let mut gen_nn: Vec<u64> = vec![0u64; n_blks];
            for (bi, blk) in c.blocks.iter().enumerate() {
                fuel.consume(1).ok()?;
                let mut g = 0u64;
                for inst in &blk.insts {
                    fuel.consume(1).ok()?;
                    if let Some(v) = deref_val_of_op(&inst.op) {
                        if let Ok(bit) = tested_null_vals.binary_search(&v) {
                            g |= 1u64 << bit;
                        }
                    }
                }
                if let Some(slot) = gen_nn.get_mut(bi) {
                    *slot = g;
                }
            }
            let mut out: Vec<u64> = vec![0u64; n_blks];
            let mut in_work = vec![false; n_blks];
            let mut work: VecDeque<usize> = VecDeque::with_capacity(post.len());
            let mut initialized = vec![false; n_blks];
            for &bi in &post {
                if let Some(slot) = in_work.get_mut(bi) {
                    *slot = true;
                }
                work.push_back(bi);
            }
            while let Some(bi) = work.pop_front() {
                fuel.consume(1).ok()?;
                if let Some(slot) = in_work.get_mut(bi) {
                    *slot = false;
                }
                let Some(blk) = c.blocks.get(bi) else {
                    continue;
                };
                let mut cur = if bi == entry_i
                    || blk.preds.is_empty()
                    || blk.preds.iter().any(|p| p.is_catch)
                {
                    0u64
                } else {
                    let mut iter = blk.preds.iter();
                    if let Some(first) = iter.next() {
                        let mut acc = out.get(first.block.index()).copied().unwrap_or(0);
                        for p in iter {
                            fuel.consume(1).ok()?;
                            acc &= out.get(p.block.index()).copied().unwrap_or(0);
                        }
                        acc
                    } else {
                        0u64
                    }
                };
                cur |= gen_nn.get(bi).copied().unwrap_or(0);
                let was_init = initialized.get(bi).copied().unwrap_or(false);
                if !was_init || out.get(bi).copied() != Some(cur) {
                    if let Some(slot) = initialized.get_mut(bi) {
                        *slot = true;
                    }
                    if let Some(slot) = out.get_mut(bi) {
                        *slot = cur;
                    }
                    blk.term.for_each_target(|t| {
                        let ti = t.index();
                        if in_work.get(ti).copied() == Some(false) {
                            if let Some(slot) = in_work.get_mut(ti) {
                                *slot = true;
                            }
                            work.push_back(ti);
                        }
                    });
                }
            }
            NonNullOut::Bits {
                vals: tested_null_vals,
                out,
            }
        } else {
            let tested_set: BTreeSet<CanonValueId> = tested_null_vals.into_iter().collect();
            let mut gen_nn: Vec<BTreeSet<CanonValueId>> = vec![BTreeSet::new(); n_blks];
            for (bi, blk) in c.blocks.iter().enumerate() {
                fuel.consume(1).ok()?;
                let mut g = BTreeSet::new();
                for inst in &blk.insts {
                    fuel.consume(1).ok()?;
                    if let Some(v) = deref_val_of_op(&inst.op) {
                        if tested_set.contains(&v) {
                            g.insert(v);
                        }
                    }
                }
                if let Some(slot) = gen_nn.get_mut(bi) {
                    *slot = g;
                }
            }
            let mut out: Vec<BTreeSet<CanonValueId>> = vec![BTreeSet::new(); n_blks];
            let mut in_work = vec![false; n_blks];
            let mut work: VecDeque<usize> = VecDeque::with_capacity(post.len());
            let mut initialized = vec![false; n_blks];
            for &bi in &post {
                if let Some(slot) = in_work.get_mut(bi) {
                    *slot = true;
                }
                work.push_back(bi);
            }
            while let Some(bi) = work.pop_front() {
                fuel.consume(1).ok()?;
                if let Some(slot) = in_work.get_mut(bi) {
                    *slot = false;
                }
                let Some(blk) = c.blocks.get(bi) else {
                    continue;
                };
                let mut cur: BTreeSet<CanonValueId> = if bi == entry_i
                    || blk.preds.is_empty()
                    || blk.preds.iter().any(|p| p.is_catch)
                {
                    BTreeSet::new()
                } else {
                    let mut iter = blk.preds.iter();
                    if let Some(first) = iter.next() {
                        let mut acc = out.get(first.block.index()).cloned().unwrap_or_default();
                        for p in iter {
                            fuel.consume(1u64.saturating_add(acc.len() as u64)).ok()?;
                            let other = out.get(p.block.index());
                            acc.retain(|v| other.is_some_and(|s| s.contains(v)));
                        }
                        acc
                    } else {
                        BTreeSet::new()
                    }
                };
                if let Some(g) = gen_nn.get(bi) {
                    for &v in g {
                        cur.insert(v);
                    }
                }
                let was_init = initialized.get(bi).copied().unwrap_or(false);
                if !was_init || out.get(bi).is_none_or(|old| *old != cur) {
                    if let Some(slot) = initialized.get_mut(bi) {
                        *slot = true;
                    }
                    if let Some(slot) = out.get_mut(bi) {
                        *slot = cur;
                    }
                    blk.term.for_each_target(|t| {
                        let ti = t.index();
                        if in_work.get(ti).copied() == Some(false) {
                            if let Some(slot) = in_work.get_mut(ti) {
                                *slot = true;
                            }
                            work.push_back(ti);
                        }
                    });
                }
            }
            NonNullOut::Sets(out)
        }
    };

    // Values the bytecode types `boolean`, where some `If` compares a value with `1`: such a
    // value is `0` or `1`, so `== 1` (Kotlin's `x == true`) is `!= 0`.
    let compares_with_one = c.blocks.iter().any(|b| {
        matches!(
            b.term,
            CanonTerm::If {
                rhs: CanonOperand::Const(CanonConst::I32(1)),
                ..
            }
        )
    });
    let mut booleans: BTreeSet<CanonValueId> = BTreeSet::new();
    if compares_with_one {
        for inst in c.blocks.iter().flat_map(|b| &b.insts) {
            fuel.consume(1).ok()?;
            if let Some(dst) = inst.op.dst() {
                if op_yields_boolean(ctx.program.symbols(), &inst.op) {
                    booleans.insert(dst);
                }
            }
        }
    }

    // Precompute which blocks have phis, and track If polarity flips where `then_ == else_`.
    let has_phis: Vec<bool> = c.blocks.iter().map(|b| !b.phis.is_empty()).collect();
    let mut swapped_self_ifs: Vec<(CanonBlockId, CanonBlockId)> = Vec::new();
    let mut const_folded_ifs: Vec<(CanonBlockId, bool, CanonBlockId, CanonBlockId)> = Vec::new();

    for (bi, blk) in c.blocks.iter_mut().enumerate() {
        fuel.consume(1).ok()?;
        let CanonTerm::If {
            pred,
            lhs,
            rhs,
            then_,
            else_,
        } = &mut blk.term
        else {
            continue;
        };

        // 1. Put constant on right when comparing Val vs Const.
        if matches!(lhs, CanonOperand::Const(_)) && matches!(rhs, CanonOperand::Val(_)) {
            std::mem::swap(lhs, rhs);
            *pred = pred.swapped();
            changed = true;
        }

        // 2. Fuse `Compare` into `If(Int(cond), cmp, Const(I32(k)))`.
        if let (
            CanonPred::Int(cond),
            CanonOperand::Val(v),
            CanonOperand::Const(CanonConst::I32(k)),
        ) = (*pred, &*lhs, &*rhs)
        {
            if let Some((cmp_op, a, b)) = compares.get(v) {
                if *cmp_op == CmpOp::CmpLong {
                    if let Some(long_cond) = fuse_cmp_long(cond, *k) {
                        *pred = CanonPred::Long(long_cond);
                        *lhs = a.clone();
                        *rhs = b.clone();
                        changed = true;
                    }
                } else if let Some((fkind, fpred)) = FloatPred::from_cmp(*cmp_op, cond, *k) {
                    if fpred.is_always_true()
                        && !has_phis.get(then_.index()).copied().unwrap_or(false)
                    {
                        blk.term = CanonTerm::Goto(*then_);
                        changed = true;
                        continue;
                    }
                    if fpred.is_always_false()
                        && !has_phis.get(else_.index()).copied().unwrap_or(false)
                    {
                        blk.term = CanonTerm::Goto(*else_);
                        changed = true;
                        continue;
                    }
                    *pred = CanonPred::Float {
                        kind: fkind,
                        pred: fpred,
                    };
                    *lhs = a.clone();
                    *rhs = b.clone();
                    changed = true;
                }
            }
        }

        // Re-check const-on-right after fusion.
        if let CanonTerm::If {
            pred,
            lhs,
            rhs,
            then_,
            else_,
        } = &mut blk.term
        {
            if matches!(lhs, CanonOperand::Const(_)) && matches!(rhs, CanonOperand::Val(_)) {
                std::mem::swap(lhs, rhs);
                *pred = pred.swapped();
                changed = true;
            }

            // 3. Same target on both branches -> Goto (ONLY when target has no phis that
            //    distinguish the two incoming edges!).
            if *then_ == *else_ && !has_phis.get(then_.index()).copied().unwrap_or(false) {
                blk.term = CanonTerm::Goto(*then_);
                changed = true;
                continue;
            }

            // 4. Constant-fold `If` on two constants (e.g. `if (false) { throw (X) null; }`).
            if let Some(res) = eval_const_if(*pred, lhs, rhs) {
                let target = if res { *then_ } else { *else_ };
                let dead = if res { *else_ } else { *then_ };
                if !has_phis.get(dead.index()).copied().unwrap_or(false)
                    && !has_phis.get(target.index()).copied().unwrap_or(false)
                {
                    blk.term = CanonTerm::Goto(target);
                    changed = true;
                    continue;
                }
                // Even when `dead` (possibly == `target`) has phis, record it to trim the dead
                // branch's phi slot right after this loop!
                const_folded_ifs.push((CanonBlockId(bi as u32), res, *then_, *else_));
                continue;
            }

            // 4b. Non-null-after-dereference: if `lhs` was already dereferenced in this block or
            //     along every dominating normal path into this block, `lhs != null` is guaranteed!
            if let (
                CanonPred::Int(Cond::Eq),
                CanonOperand::Val(v),
                CanonOperand::Const(CanonConst::I32(0)),
            ) = (*pred, &*lhs, &*rhs)
            {
                if non_null_out.contains(bi, *v) {
                    if !has_phis.get(then_.index()).copied().unwrap_or(false)
                        && !has_phis.get(else_.index()).copied().unwrap_or(false)
                    {
                        blk.term = CanonTerm::Goto(*else_);
                        changed = true;
                        continue;
                    }
                    const_folded_ifs.push((CanonBlockId(bi as u32), false, *then_, *else_));
                    continue;
                }
            }

            // 4c. A `boolean` compared with `1`.
            if let (
                CanonPred::Int(cond @ (Cond::Eq | Cond::Ne)),
                CanonOperand::Val(v),
                CanonOperand::Const(CanonConst::I32(k @ 1)),
            ) = (*pred, &*lhs, &mut *rhs)
            {
                if booleans.contains(v) {
                    *k = 0;
                    *pred = CanonPred::Int(cond.negated());
                    changed = true;
                }
            }

            // 5. Canonical polarity + exact integral `< k` <=> `<= k - 1` normalisation.
            let flip = match *pred {
                CanonPred::Int(c) | CanonPred::Long(c) => {
                    matches!(c, Cond::Ne | Cond::Ge | Cond::Gt)
                }
                CanonPred::Float { pred: fp, .. } => fp.on_nan(),
            };
            if flip {
                *pred = pred.negated_exact();
                if *then_ == *else_ && has_phis.get(then_.index()).copied().unwrap_or(false) {
                    swapped_self_ifs.push((CanonBlockId(bi as u32), *then_));
                }
                std::mem::swap(then_, else_);
                changed = true;
            }
            match (*pred, &mut *rhs) {
                (CanonPred::Int(Cond::Lt), CanonOperand::Const(CanonConst::I32(k)))
                    if *k > i32::MIN && *k != 0 =>
                {
                    *pred = CanonPred::Int(Cond::Le);
                    *k -= 1;
                    changed = true;
                }
                (CanonPred::Long(Cond::Lt), CanonOperand::Const(CanonConst::I64(k)))
                    if *k > i64::MIN && *k != 0 =>
                {
                    *pred = CanonPred::Long(Cond::Le);
                    *k -= 1;
                    changed = true;
                }
                _ => {}
            }
        }
    }

    if changed {
        *indices_clean = false;
    }

    // If an `If(then_ == else_ == target)` flipped polarity, swap the two corresponding phi
    // arguments in `target` for that predecessor!
    if !swapped_self_ifs.is_empty() {
        c.ensure_indices(indices_clean, fuel)?;
        for (src, target) in swapped_self_ifs {
            if let Some(tblk) = c.blocks.get_mut(target.index()) {
                let positions: Vec<usize> = tblk
                    .preds
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, p)| (p.block == src && !p.is_catch).then_some(idx))
                    .collect();
                if let [p0, p1] = positions.as_slice() {
                    for phi in &mut tblk.phis {
                        if *p0 < phi.args.len() && *p1 < phi.args.len() {
                            phi.args.swap(*p0, *p1);
                        }
                    }
                }
            }
        }
    }
    // Apply constant-folded `If`s that target phi blocks by trimming the dead edge's phi slot!
    if !const_folded_ifs.is_empty() {
        c.ensure_indices(indices_clean, fuel)?;
        for (src, res, then_b, else_b) in const_folded_ifs {
            let (live, dead, dead_is_second_if_same) = if res {
                (then_b, else_b, true)
            } else {
                (else_b, then_b, false)
            };
            if let Some(dblk) = c.blocks.get_mut(dead.index()) {
                let positions: Vec<usize> = dblk
                    .preds
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, p)| (p.block == src && !p.is_catch).then_some(idx))
                    .collect();
                let drop_pos = if then_b == else_b {
                    if dead_is_second_if_same {
                        positions.get(1).copied()
                    } else {
                        positions.first().copied()
                    }
                } else {
                    positions.first().copied()
                };
                if let Some(dp) = drop_pos {
                    dblk.preds.remove(dp);
                    for phi in &mut dblk.phis {
                        if dp < phi.args.len() {
                            phi.args.remove(dp);
                        }
                    }
                }
            }
            if let Some(sblk) = c.blocks.get_mut(src.index()) {
                sblk.term = CanonTerm::Goto(live);
            }
            changed = true;
            *indices_clean = false;
        }
        c.ensure_indices(indices_clean, fuel)?;
    }

    // 6. Forward constant-phi `If` edges.
    c.ensure_indices(indices_clean, fuel)?;
    let has_phis2: Vec<bool> = c.blocks.iter().map(|b| !b.phis.is_empty()).collect();
    let mut uses_all_cache: Option<Vec<u32>> = None;
    for bi in 0..c.blocks.len() {
        fuel.consume(1).ok()?;
        let bid = CanonBlockId(bi as u32);
        let Some((pred, key_v, rhs_const, then_, else_, phi, bi_preds)) =
            c.blocks.get(bi).and_then(|blk| {
                if bid == c.entry
                    || !blk.insts.is_empty()
                    || blk.exception.is_some()
                    || !blk.catches.is_empty()
                    || blk.phis.len() != 1
                {
                    return None;
                }
                let CanonTerm::If {
                    pred,
                    lhs: CanonOperand::Val(key_v),
                    rhs: rhs_const @ CanonOperand::Const(_),
                    then_,
                    else_,
                } = blk.term.clone()
                else {
                    return None;
                };
                let phi = blk.phis.first()?.clone();
                if phi.dst != key_v || phi.args.len() != blk.preds.len() {
                    return None;
                }
                Some((pred, key_v, rhs_const, then_, else_, phi, blk.preds.clone()))
            })
        else {
            continue;
        };
        let uses_all = match &uses_all_cache {
            Some(u) => u,
            None => uses_all_cache.insert(count_uses(c, fuel)?),
        };
        let mut chain_blocks: BTreeSet<CanonBlockId> = BTreeSet::new();
        let mut edge_targets: Vec<CanonBlockId> = Vec::with_capacity(phi.args.len());
        let mut all_ok = true;
        for arg in &phi.args {
            if !matches!(arg, CanonOperand::Const(_)) {
                all_ok = false;
                break;
            }
            let mut cur_b = bid;
            let mut steps = 0;
            loop {
                steps += 1;
                if steps > 16 {
                    all_ok = false;
                    break;
                }
                let Some(blk) = c.blocks.get(cur_b.index()) else {
                    all_ok = false;
                    break;
                };
                if !blk.insts.is_empty() || blk.exception.is_some() || !blk.catches.is_empty() {
                    break;
                }
                if cur_b != bid && !blk.phis.is_empty() {
                    break;
                }
                match &blk.term {
                    CanonTerm::If {
                        pred: p2,
                        lhs: CanonOperand::Val(v2),
                        rhs: r2 @ CanonOperand::Const(_),
                        then_: t2,
                        else_: e2,
                    } if *v2 == key_v => {
                        chain_blocks.insert(cur_b);
                        if let Some(res) = eval_const_if(*p2, arg, r2) {
                            cur_b = if res { *t2 } else { *e2 };
                        } else {
                            all_ok = false;
                            break;
                        }
                    }
                    _ => break,
                }
            }
            if !all_ok || has_phis2.get(cur_b.index()).copied().unwrap_or(false) {
                all_ok = false;
                break;
            }
            edge_targets.push(cur_b);
        }
        if all_ok {
            let mut uses_in_chain = 0u32;
            for &cb in &chain_blocks {
                if let Some(cblk) = c.blocks.get(cb.index()) {
                    cblk.term.for_each_operand(|op| {
                        if matches!(op, CanonOperand::Val(v) if *v == key_v) {
                            uses_in_chain += 1;
                        }
                    });
                }
            }
            if uses_in_chain != uses_all.get(key_v.index()).copied().unwrap_or(0) {
                all_ok = false;
            }
        }
        // 6b. Special case for 2-way boolean-select relay (`BasicsKt.clampToLimit`).
        if let ([p0, p1], [a0, a1]) = (bi_preds.as_slice(), phi.args.as_slice()) {
            let then_ok = c.blocks.get(then_.index()).is_some_and(|tb| {
                matches!(
                    tb.preds.as_slice(),
                    [tp0, tp1] if tp0.block == bid && tp1.block == bid
                )
            });
            if p0.block == p1.block
                && !p0.is_catch
                && !p1.is_catch
                && then_ == else_
                && then_ != bid
                && then_ok
                && uses_all.get(key_v.index()).copied().unwrap_or(0) == 1
            {
                let b0 = p0.block;
                if let (Some(r0), Some(r1)) = (
                    eval_const_if(pred, a0, &rhs_const),
                    eval_const_if(pred, a1, &rhs_const),
                ) {
                    if r0 != r1 {
                        let b2 = then_;
                        if let Some(CanonTerm::If {
                            then_: t0,
                            else_: e0,
                            ..
                        }) = c.blocks.get_mut(b0.index()).map(|b| &mut b.term)
                        {
                            *t0 = b2;
                            *e0 = b2;
                        }
                        if !r0 {
                            if let Some(b2_m) = c.blocks.get_mut(b2.index()) {
                                for p2 in &mut b2_m.phis {
                                    if p2.args.len() == 2 {
                                        p2.args.swap(0, 1);
                                    }
                                }
                            }
                        }
                        if let Some(bi_m) = c.blocks.get_mut(bi) {
                            bi_m.phis.clear();
                            bi_m.term = CanonTerm::Return(None);
                        }
                        c.rebuild_indices_fueled(fuel)?;
                        changed = true;
                        break;
                    }
                }
            }
        }
        // 6c. General 1-hop constant-phi `If` forwarding into targets that MAY have phis.
        if then_ != else_
            && then_ != bid
            && else_ != bid
            && uses_all.get(key_v.index()).copied().unwrap_or(0) == 1
            && !bi_preds.iter().any(|p| p.is_catch)
        {
            let mut per_edge: Vec<CanonBlockId> = Vec::with_capacity(phi.args.len());
            let mut all_const = true;
            for arg in &phi.args {
                if let Some(res) = eval_const_if(pred, arg, &rhs_const) {
                    per_edge.push(if res { then_ } else { else_ });
                } else {
                    all_const = false;
                    break;
                }
            }
            if all_const && !per_edge.is_empty() {
                type SavedPhiCols = (Vec<CanonValueId>, Vec<Vec<CanonOperand>>, usize);
                let mut saved: BTreeMap<CanonBlockId, SavedPhiCols> = BTreeMap::new();
                let mut ok_phi = true;
                for tb in [then_, else_] {
                    let Some(blk) = c.blocks.get(tb.index()) else {
                        ok_phi = false;
                        break;
                    };
                    if blk.phis.is_empty() {
                        continue;
                    }
                    if !blk.phis.iter().all(|p| p.args.len() == blk.preds.len()) {
                        ok_phi = false;
                        break;
                    }
                    let Some(pos_bi) = blk.preds.iter().position(|p| p.block == bid && !p.is_catch)
                    else {
                        ok_phi = false;
                        break;
                    };
                    let mut cols = Vec::with_capacity(blk.preds.len());
                    for pi in 0..blk.preds.len() {
                        let Some(col) = blk
                            .phis
                            .iter()
                            .map(|p| p.args.get(pi).cloned())
                            .collect::<Option<Vec<CanonOperand>>>()
                        else {
                            ok_phi = false;
                            break;
                        };
                        cols.push(col);
                    }
                    if !ok_phi {
                        break;
                    }
                    saved.insert(tb, (blk.phis.iter().map(|p| p.dst).collect(), cols, pos_bi));
                }
                if ok_phi {
                    let mut new_cols_map: BTreeMap<CanonBlockId, Vec<Vec<CanonOperand>>> =
                        saved.keys().map(|&tb| (tb, Vec::new())).collect();
                    let mut old_cur: BTreeMap<CanonBlockId, usize> =
                        saved.keys().map(|&tb| (tb, 0usize)).collect();
                    let mut bi_cur = 0usize;
                    for (src_i, src_blk) in c.blocks.iter().enumerate() {
                        if src_i == bi {
                            if let Some(cur) = old_cur.get_mut(&then_) {
                                *cur += 1;
                            }
                            if let Some(cur) = old_cur.get_mut(&else_) {
                                *cur += 1;
                            }
                            continue;
                        }
                        for t in src_blk.term.targets() {
                            if t == bid {
                                let Some(&resolved) = per_edge.get(bi_cur) else {
                                    ok_phi = false;
                                    break;
                                };
                                bi_cur += 1;
                                if let Some((_, cols, pos_bi)) = saved.get(&resolved) {
                                    if let (Some(col), Some(out)) =
                                        (cols.get(*pos_bi), new_cols_map.get_mut(&resolved))
                                    {
                                        out.push(col.clone());
                                    }
                                }
                            } else if let Some((_, cols, _)) = saved.get(&t) {
                                if let Some(cur) = old_cur.get_mut(&t) {
                                    if let Some(col) = cols.get(*cur) {
                                        if let Some(out) = new_cols_map.get_mut(&t) {
                                            out.push(col.clone());
                                        }
                                    }
                                    *cur += 1;
                                }
                            }
                        }
                        if !ok_phi {
                            break;
                        }
                        for catch in &src_blk.catches {
                            if let Some((_, cols, _)) = saved.get(&catch.handler) {
                                if let Some(cur) = old_cur.get_mut(&catch.handler) {
                                    if let Some(col) = cols.get(*cur) {
                                        if let Some(out) = new_cols_map.get_mut(&catch.handler) {
                                            out.push(col.clone());
                                        }
                                    }
                                    *cur += 1;
                                }
                            }
                        }
                    }
                    if ok_phi {
                        let mut cur_e = 0usize;
                        for (src_i, src_blk) in c.blocks.iter_mut().enumerate() {
                            if src_i == bi {
                                continue;
                            }
                            src_blk.term.for_each_target_mut(|t| {
                                if *t == bid {
                                    if let Some(&resolved) = per_edge.get(cur_e) {
                                        *t = resolved;
                                    }
                                    cur_e += 1;
                                }
                            });
                        }
                        if let Some(bi_m) = c.blocks.get_mut(bi) {
                            bi_m.phis.clear();
                            bi_m.term = CanonTerm::Return(None);
                        }
                        c.rebuild_indices_fueled(fuel)?;
                        for (tb, (dsts, _, _)) in saved {
                            if let Some(cols) = new_cols_map.get(&tb) {
                                if let Some(tblk) = c.blocks.get_mut(tb.index()) {
                                    if cols.len() == tblk.preds.len() {
                                        tblk.phis = dsts
                                            .iter()
                                            .enumerate()
                                            .map(|(pi, &dst)| CanonPhi {
                                                dst,
                                                args: cols
                                                    .iter()
                                                    .filter_map(|col| col.get(pi).cloned())
                                                    .collect(),
                                            })
                                            .collect();
                                    }
                                }
                            }
                        }
                        changed = true;
                        break;
                    }
                }
            }
        }
        let _ = (pred, rhs_const, then_, else_);
        if !all_ok || edge_targets.is_empty() {
            continue;
        }
        let mut cursor = 0usize;
        for (src_i, src_blk) in c.blocks.iter_mut().enumerate() {
            if src_i == bi {
                continue;
            }
            src_blk.term.for_each_target_mut(|t| {
                if *t == bid {
                    if let Some(&resolved) = edge_targets.get(cursor) {
                        *t = resolved;
                    }
                    cursor += 1;
                }
            });
            for catch in &mut src_blk.catches {
                if catch.handler == bid {
                    cursor += 1;
                }
            }
        }
        if let Some(bi_m) = c.blocks.get_mut(bi) {
            bi_m.phis.clear();
        }
        changed = true;
        *indices_clean = false;
        break;
    }

    // 7. Refine redundant chained comparisons on the same `(lhs, rhs)`.
    c.ensure_indices(indices_clean, fuel)?;
    let has_phis3: Vec<bool> = c.blocks.iter().map(|b| !b.phis.is_empty()).collect();
    let pred_info = |p: CanonPred| -> (u8, u8, u8) {
        match p {
            CanonPred::Int(cond) => (0, 0b0111, cond_mask(cond)),
            CanonPred::Long(cond) => (1, 0b0111, cond_mask(cond)),
            CanonPred::Float { kind, pred } => {
                let fam = if kind == FloatKind::Float { 2 } else { 3 };
                (fam, 0b1111, pred.0)
            }
        }
    };
    let mut known_rel: BTreeMap<CanonBlockId, (u8, CanonOperand, CanonOperand, u8)> =
        BTreeMap::new();
    let mut q_rel: VecDeque<CanonBlockId> = VecDeque::new();
    for blk in &c.blocks {
        if let CanonTerm::If {
            pred,
            lhs,
            rhs,
            then_,
            else_,
        } = &blk.term
        {
            let (fam, all_m, true_m) = pred_info(*pred);
            let false_m = all_m & !true_m;
            for (target, m) in [(*then_, true_m), (*else_, false_m)] {
                if c.blocks.get(target.index()).is_some_and(|tb| {
                    matches!(tb.term, CanonTerm::If { .. })
                        && tb.preds.len() == 1
                        && tb.preds.first().is_some_and(|p| !p.is_catch)
                }) && !known_rel.contains_key(&target)
                {
                    known_rel.insert(target, (fam, lhs.clone(), rhs.clone(), m));
                    q_rel.push_back(target);
                }
            }
        }
    }
    while let Some(b) = q_rel.pop_front() {
        fuel.consume(1).ok()?;
        let Some((fam, kl, kr, cur_mask)) = known_rel.get(&b).cloned() else {
            continue;
        };
        let Some((pred, eff_true, then_, else_)) = c.blocks.get(b.index()).and_then(|blk| {
            let CanonTerm::If {
                pred,
                lhs,
                rhs,
                then_,
                else_,
            } = &blk.term
            else {
                return None;
            };
            let (pfam, _, p_true) = pred_info(*pred);
            if pfam != fam {
                return None;
            }
            let eff_true = if *lhs == kl && *rhs == kr {
                p_true
            } else if *lhs == kr && *rhs == kl {
                FloatPred(p_true).swapped().0
            } else {
                return None;
            };
            Some((*pred, eff_true, *then_, *else_))
        }) else {
            continue;
        };
        let on_true = cur_mask & eff_true;
        let on_false = cur_mask & !eff_true;
        if on_true == 0
            && !has_phis3.get(else_.index()).copied().unwrap_or(false)
            && !has_phis3.get(then_.index()).copied().unwrap_or(false)
        {
            if let Some(bm) = c.blocks.get_mut(b.index()) {
                bm.term = CanonTerm::Goto(else_);
            }
            changed = true;
            continue;
        }
        if on_false == 0
            && !has_phis3.get(then_.index()).copied().unwrap_or(false)
            && !has_phis3.get(else_.index()).copied().unwrap_or(false)
        {
            if let Some(bm) = c.blocks.get_mut(b.index()) {
                bm.term = CanonTerm::Goto(then_);
            }
            changed = true;
            continue;
        }
        for (target, nm) in [(then_, on_true), (else_, on_false)] {
            if c.blocks.get(target.index()).is_some_and(|tb| {
                matches!(tb.term, CanonTerm::If { .. })
                    && tb.preds.len() == 1
                    && tb.preds.first().is_some_and(|p| !p.is_catch)
            }) && !known_rel.contains_key(&target)
            {
                known_rel.insert(target, (fam, kl.clone(), kr.clone(), nm));
                q_rel.push_back(target);
            }
        }
        if (fam == 0 || fam == 1)
            && cur_mask == (FloatPred::EQ | FloatPred::GT)
            && on_true == FloatPred::EQ
        {
            let eq_pred = if fam == 0 {
                CanonPred::Int(Cond::Eq)
            } else {
                CanonPred::Long(Cond::Eq)
            };
            if pred != eq_pred {
                if let Some(bm) = c.blocks.get_mut(b.index()) {
                    bm.term = CanonTerm::If {
                        pred: eq_pred,
                        lhs: kl,
                        rhs: kr,
                        then_,
                        else_,
                    };
                }
                changed = true;
            }
        }
    }

    // 8. Re-fold `STRUCTURE.md` §2 step 5's `Compare`-as-value ternary diamonds back into
    //    `CanonOp::Compare`.
    if changed {
        *indices_clean = false;
    }
    c.ensure_indices(indices_clean, fuel)?;
    for bi in 0..c.blocks.len() {
        fuel.consume(1).ok()?;
        let bid = CanonBlockId(bi as u32);
        let (p0, a, b_op, j_block, b1_block) = match c.blocks.get(bi).map(|b| &b.term) {
            Some(CanonTerm::If {
                pred,
                lhs,
                rhs,
                then_,
                else_,
            }) if *then_ != *else_ && then_.index() != bi && else_.index() != bi => {
                (*pred, lhs.clone(), rhs.clone(), *then_, *else_)
            }
            _ => continue,
        };
        let Some(b1) = c.blocks.get(b1_block.index()) else {
            continue;
        };
        if !b1.phis.is_empty()
            || b1.exception.is_some()
            || !b1.insts.is_empty()
            || !b1.catches.is_empty()
            || b1.preds.len() != 1
        {
            continue;
        }
        let CanonTerm::If {
            pred: p1,
            lhs: l1,
            rhs: r1,
            then_: t1,
            else_: e1,
        } = &b1.term
        else {
            continue;
        };
        if *t1 != j_block || *e1 != j_block || *l1 != a || *r1 != b_op {
            continue;
        }
        let Some(jb) = c.blocks.get(j_block.index()) else {
            continue;
        };
        if jb.preds.len() != 3 || jb.phis.len() != 1 || jb.exception.is_some() {
            continue;
        }
        let Some(phi) = jb.phis.first() else {
            continue;
        };
        if phi.args.len() != 3 {
            continue;
        }
        let mut c_b0 = None;
        let mut c_b1 = Vec::new();
        for (pe, arg) in jb.preds.iter().zip(&phi.args) {
            if let CanonOperand::Const(CanonConst::I32(k)) = *arg {
                if pe.block == bid {
                    c_b0 = Some(k);
                } else if pe.block == b1_block {
                    c_b1.push(k);
                }
            }
        }
        let (Some(k0), [k1t, k1e]) = (c_b0, c_b1.as_slice()) else {
            continue;
        };
        let cmp_op = match (p0, *p1, k0, *k1t, *k1e) {
            (
                CanonPred::Float {
                    kind: FloatKind::Float,
                    pred: fp0,
                },
                CanonPred::Float {
                    kind: FloatKind::Float,
                    pred: fp1,
                },
                -1,
                0,
                1,
            ) if fp0.0 == FloatPred::LT && fp1.0 == FloatPred::EQ => Some(CmpOp::CmpgFloat),
            (
                CanonPred::Float {
                    kind: FloatKind::Double,
                    pred: fp0,
                },
                CanonPred::Float {
                    kind: FloatKind::Double,
                    pred: fp1,
                },
                -1,
                0,
                1,
            ) if fp0.0 == FloatPred::LT && fp1.0 == FloatPred::EQ => Some(CmpOp::CmpgDouble),
            (
                CanonPred::Float {
                    kind: FloatKind::Float,
                    pred: fp0,
                },
                CanonPred::Float {
                    kind: FloatKind::Float,
                    pred: fp1,
                },
                1,
                0,
                -1,
            ) if fp0.0 == FloatPred::GT && fp1.0 == FloatPred::EQ => Some(CmpOp::CmplFloat),
            (
                CanonPred::Float {
                    kind: FloatKind::Double,
                    pred: fp0,
                },
                CanonPred::Float {
                    kind: FloatKind::Double,
                    pred: fp1,
                },
                1,
                0,
                -1,
            ) if fp0.0 == FloatPred::GT && fp1.0 == FloatPred::EQ => Some(CmpOp::CmplDouble),
            (CanonPred::Long(Cond::Lt), CanonPred::Long(Cond::Eq), -1, 0, 1) => {
                Some(CmpOp::CmpLong)
            }
            _ => None,
        };
        let Some(cmp_op) = cmp_op else { continue };
        let dst = phi.dst;
        if let Some(bi_m) = c.blocks.get_mut(bi) {
            let prov = bi_m.term_prov;
            bi_m.insts.push(CanonInst {
                op: CanonOp::Compare {
                    dst,
                    op: cmp_op,
                    lhs: a,
                    rhs: b_op,
                },
                prov,
            });
            bi_m.term = CanonTerm::Goto(j_block);
        }
        if let Some(b1_m) = c.blocks.get_mut(b1_block.index()) {
            b1_m.term = CanonTerm::Return(None);
        }
        if let Some(jb_m) = c.blocks.get_mut(j_block.index()) {
            jb_m.phis.clear();
        }
        c.rebuild_indices_fueled(fuel)?;
        *indices_clean = true;
        changed = true;
        break;
    }

    // 9. Hoist `ArrayLength(v)` out of a post-dominating pure-diamond join `b2` into `b0`.
    c.ensure_indices(indices_clean, fuel)?;
    for bi in 0..c.blocks.len() {
        fuel.consume(1).ok()?;
        let bid = CanonBlockId(bi as u32);
        let Some((then_, else_)) = c.blocks.get(bi).and_then(|blk| {
            if !blk.catches.is_empty() {
                return None;
            }
            match blk.term {
                CanonTerm::If { then_, else_, .. } if then_ != else_ => Some((then_, else_)),
                _ => None,
            }
        }) else {
            continue;
        };
        let candidates = [(then_, else_), (else_, then_)];
        for (arm, join) in candidates {
            let Some(ab) = c.blocks.get(arm.index()) else {
                continue;
            };
            if !ab.phis.is_empty()
                || ab.exception.is_some()
                || !ab.catches.is_empty()
                || ab.preds.len() != 1
                || !ab.insts.iter().all(|i| i.op.is_pure())
                || !matches!(ab.term, CanonTerm::Goto(t) if t == join)
            {
                continue;
            }
            let Some(jb) = c.blocks.get(join.index()) else {
                continue;
            };
            if !jb.catches.is_empty()
                || jb.exception.is_some()
                || jb.preds.len() != 2
                || jb.insts.is_empty()
            {
                continue;
            }
            let is_hoistable_len = match jb.insts.first().map(|x| &x.op) {
                Some(CanonOp::ArrayLength {
                    array: CanonOperand::Val(av),
                    ..
                }) => c.params.contains(av),
                _ => false,
            };
            if is_hoistable_len && bid != join {
                if let Some(len_inst) = c
                    .blocks
                    .get_mut(join.index())
                    .and_then(|j| (!j.insts.is_empty()).then(|| j.insts.remove(0)))
                {
                    if let Some(bi_m) = c.blocks.get_mut(bi) {
                        bi_m.insts.push(len_inst);
                    }
                    changed = true;
                    break;
                }
            }
        }
        if changed {
            break;
        }
    }

    // 8. Fold `if (b != 0) return 1; else return 0;` into `return b;`.
    let ret_const_i32 = |blocks: &[CanonBlock], bid: CanonBlockId| -> Option<i32> {
        let b = blocks.get(bid.index())?;
        if !b.phis.is_empty()
            || b.exception.is_some()
            || !b.insts.is_empty()
            || !b.catches.is_empty()
        {
            return None;
        }
        match b.term {
            CanonTerm::Return(Some(CanonOperand::Const(CanonConst::I32(k)))) => Some(k),
            _ => None,
        }
    };
    let mut bool_ret_candidates: Vec<(usize, CanonValueId)> = Vec::new();
    for bi in 0..c.blocks.len() {
        fuel.consume(1).ok()?;
        let Some(CanonTerm::If {
            pred: pred @ CanonPred::Int(Cond::Eq | Cond::Ne),
            lhs: CanonOperand::Val(bv),
            rhs: CanonOperand::Const(CanonConst::I32(0)),
            then_,
            else_,
        }) = c.blocks.get(bi).map(|b| &b.term)
        else {
            continue;
        };
        let (pred, bv, then_, else_) = (*pred, *bv, *then_, *else_);
        let (Some(tk), Some(ek)) = (
            ret_const_i32(&c.blocks, then_),
            ret_const_i32(&c.blocks, else_),
        ) else {
            continue;
        };
        let is_identity = (pred == CanonPred::Int(Cond::Ne) && tk == 1 && ek == 0)
            || (pred == CanonPred::Int(Cond::Eq) && tk == 0 && ek == 1);
        if is_identity {
            bool_ret_candidates.push((bi, bv));
        }
    }
    if !bool_ret_candidates.is_empty() {
        let mut bool_vals: BTreeSet<CanonValueId> = BTreeSet::new();
        let z_ty = cache.z_ty;
        for (idx, ty_opt) in c.value_types.iter().enumerate() {
            if z_ty.is_some() && *ty_opt == z_ty {
                bool_vals.insert(CanonValueId(idx as u32));
            }
        }
        for blk in &c.blocks {
            for inst in &blk.insts {
                match &inst.op {
                    CanonOp::InstanceOf { dst, .. }
                    | CanonOp::ArrayGet {
                        dst,
                        kind: ElemKind::Boolean,
                        ..
                    }
                    | CanonOp::InstanceGet {
                        dst,
                        kind: ElemKind::Boolean,
                        ..
                    }
                    | CanonOp::StaticGet {
                        dst,
                        kind: ElemKind::Boolean,
                        ..
                    } => {
                        bool_vals.insert(*dst);
                    }
                    CanonOp::Invoke {
                        dst: Some(dst),
                        target,
                        ..
                    } => {
                        let returns_bool = match target {
                            CanonMethod::Defined(m) | CanonMethod::Raw(m) => ctx
                                .program
                                .symbols()
                                .get_method(*m)
                                .and_then(|ms| ctx.program.symbols().get_proto(ms.proto))
                                .is_some_and(|pr| {
                                    ctx.program.symbols().prim(pr.ret)
                                        == Some(dexrs_model::Prim::Boolean)
                                }),
                            CanonMethod::External { desc, .. } => desc.ends_with(")Z"),
                            CanonMethod::CallSite(_) | CanonMethod::Polymorphic { .. } => false,
                        };
                        if returns_bool {
                            bool_vals.insert(*dst);
                        }
                    }
                    _ => {}
                }
            }
        }
        for (bi, bv) in bool_ret_candidates {
            if bool_vals.contains(&bv) {
                if let Some(bi_m) = c.blocks.get_mut(bi) {
                    bi_m.term = CanonTerm::Return(Some(CanonOperand::Val(bv)));
                }
                changed = true;
            }
        }
    }

    Some(changed)
}

const fn cond_mask(c: Cond) -> u8 {
    match c {
        Cond::Lt => FloatPred::LT,
        Cond::Eq => FloatPred::EQ,
        Cond::Gt => FloatPred::GT,
        Cond::Le => FloatPred::LT | FloatPred::EQ,
        Cond::Ge => FloatPred::EQ | FloatPred::GT,
        Cond::Ne => FloatPred::LT | FloatPred::GT,
    }
}

fn fuse_cmp_long(cond: Cond, k: i32) -> Option<Cond> {
    match (cond, k) {
        (_, 0) => Some(cond),
        (Cond::Eq, 1) => Some(Cond::Gt),
        (Cond::Ne, 1) => Some(Cond::Le),
        (Cond::Eq, -1) => Some(Cond::Lt),
        (Cond::Ne, -1) => Some(Cond::Ge),
        _ => None,
    }
}

fn eval_const_if(pred: CanonPred, lhs: &CanonOperand, rhs: &CanonOperand) -> Option<bool> {
    match (pred, lhs, rhs) {
        (
            CanonPred::Int(c),
            CanonOperand::Const(CanonConst::I32(a)),
            CanonOperand::Const(CanonConst::I32(b)),
        ) => Some(match c {
            Cond::Eq => a == b,
            Cond::Ne => a != b,
            Cond::Lt => a < b,
            Cond::Ge => a >= b,
            Cond::Gt => a > b,
            Cond::Le => a <= b,
        }),
        (
            CanonPred::Long(c),
            CanonOperand::Const(CanonConst::I64(a)),
            CanonOperand::Const(CanonConst::I64(b)),
        ) => Some(match c {
            Cond::Eq => a == b,
            Cond::Ne => a != b,
            Cond::Lt => a < b,
            Cond::Ge => a >= b,
            Cond::Gt => a > b,
            Cond::Le => a <= b,
        }),
        _ => None,
    }
}

/// §3.3: Normalise switches (drop cases matching default, 0-case -> Goto, 1-case -> If, collapse
/// chains of `If(Eq, key, k)` on one value into a `Switch`, forward constant-phi `Switch` edges,
/// and canonicalise `String.equals(const)` hash-collision chains in lexicographic order).
fn canonicalise_switches(
    c: &mut CanonIr,
    ctx: &CanonCtx<'_>,
    indices_clean: &mut bool,
    fuel: &mut Fuel,
) -> Option<bool> {
    let mut has_switch = false;
    let mut has_if = false;
    for blk in &c.blocks {
        match blk.term {
            CanonTerm::Switch { .. } => has_switch = true,
            CanonTerm::If { .. } => has_if = true,
            _ => {}
        }
    }
    if !has_switch && !has_if {
        return Some(false);
    }
    let mut changed = false;
    // 1. Clean existing switches (updating target phi args whenever a case edge is dropped).
    if has_switch {
        c.ensure_indices(indices_clean, fuel)?;
        let has_phis: Vec<bool> = c.blocks.iter().map(|b| !b.phis.is_empty()).collect();
        for blk in &mut c.blocks {
            fuel.consume(1).ok()?;
            let CanonTerm::Switch {
                key,
                cases,
                default,
            } = &mut blk.term
            else {
                continue;
            };
            let d = *default;
            let d_has_phis = has_phis.get(d.index()).copied().unwrap_or(false);
            if !d_has_phis {
                let before = cases.len();
                cases.retain(|_, t| *t != d);
                if cases.len() != before {
                    changed = true;
                    *indices_clean = false;
                }
                if cases.is_empty() {
                    blk.term = CanonTerm::Goto(d);
                    changed = true;
                    *indices_clean = false;
                } else if cases.len() == 1 {
                    if let Some((&k, &t)) = cases.iter().next() {
                        blk.term = CanonTerm::If {
                            pred: CanonPred::Int(Cond::Eq),
                            lhs: key.clone(),
                            rhs: CanonOperand::Const(CanonConst::I32(k)),
                            then_: t,
                            else_: d,
                        };
                        changed = true;
                        has_if = true;
                        *indices_clean = false;
                    }
                }
            }
        }
    }

    // 2. Collapse chains of `If(Eq, key, Const(I32(k)))` into a `Switch` (handling targets with
    //    phis cleanly by preserving exact per-edge phi columns in `rebuild_indices()` order!).
    if has_if {
        c.ensure_indices(indices_clean, fuel)?;
        let n = c.blocks.len();
        for bi in 0..n {
            fuel.consume(1).ok()?;
            let bid = CanonBlockId(bi as u32);
            let (key, first_k, first_t, mut next_b) = match c.blocks.get(bi).map(|b| &b.term) {
                Some(CanonTerm::If {
                    pred: CanonPred::Int(Cond::Eq),
                    lhs,
                    rhs: CanonOperand::Const(CanonConst::I32(k)),
                    then_,
                    else_,
                }) => (lhs.clone(), *k, *then_, *else_),
                _ => continue,
            };
            // Collect chain: `(case_key, target_block, original_src_block)` for each `If` link.
            let mut links: Vec<(i32, CanonBlockId, CanonBlockId)> = vec![(first_k, first_t, bid)];
            let mut chain_blocks: Vec<CanonBlockId> = Vec::new();
            let mut visited: BTreeSet<CanonBlockId> = BTreeSet::new();
            visited.insert(bid);
            let mut last_else_src = bid;
            while visited.insert(next_b) {
                let Some(nb) = c.blocks.get(next_b.index()) else {
                    break;
                };
                if !nb.phis.is_empty()
                    || nb.exception.is_some()
                    || !nb.insts.is_empty()
                    || !nb.catches.is_empty()
                    || nb.preds.len() != 1
                {
                    break;
                }
                match &nb.term {
                    CanonTerm::If {
                        pred: CanonPred::Int(Cond::Eq),
                        lhs,
                        rhs: CanonOperand::Const(CanonConst::I32(k)),
                        then_,
                        else_,
                    } if lhs == &key => {
                        chain_blocks.push(next_b);
                        if !links.iter().any(|&(lk, _, _)| lk == *k) {
                            links.push((*k, *then_, next_b));
                        }
                        last_else_src = next_b;
                        next_b = *else_;
                    }
                    CanonTerm::Switch {
                        key: sk,
                        cases: sc,
                        default: sd,
                    } if sk == &key => {
                        chain_blocks.push(next_b);
                        for (&k, &t) in sc {
                            if !links.iter().any(|&(lk, _, _)| lk == k) {
                                links.push((k, t, next_b));
                            }
                        }
                        last_else_src = next_b;
                        next_b = *sd;
                        break;
                    }
                    _ => break,
                }
            }
            if chain_blocks.is_empty() {
                continue;
            }
            let default = next_b;
            let mut cases = BTreeMap::new();
            let mut key_src: BTreeMap<i32, CanonBlockId> = BTreeMap::new();
            for &(k, t, src) in &links {
                cases.insert(k, t);
                key_src.insert(k, src);
            }
            // Snapshot old phi columns of every affected target block (case targets + default).
            let mut affected: BTreeSet<CanonBlockId> = cases.values().copied().collect();
            affected.insert(default);
            let mut saved_phis: BTreeMap<CanonBlockId, Vec<(CanonPredEdge, Vec<CanonOperand>)>> =
                BTreeMap::new();
            let mut phi_dsts: BTreeMap<CanonBlockId, Vec<CanonValueId>> = BTreeMap::new();
            let mut phi_ok = true;
            for &tb in &affected {
                let Some(blk) = c.blocks.get(tb.index()) else {
                    phi_ok = false;
                    break;
                };
                if blk.phis.is_empty() {
                    continue;
                }
                if !blk.phis.iter().all(|p| p.args.len() == blk.preds.len()) {
                    phi_ok = false;
                    break;
                }
                let mut cols = Vec::with_capacity(blk.preds.len());
                for (pi, &pe) in blk.preds.iter().enumerate() {
                    let Some(col) = blk
                        .phis
                        .iter()
                        .map(|p| p.args.get(pi).cloned())
                        .collect::<Option<Vec<CanonOperand>>>()
                    else {
                        phi_ok = false;
                        break;
                    };
                    cols.push((pe, col));
                }
                if !phi_ok {
                    break;
                }
                saved_phis.insert(tb, cols);
                phi_dsts.insert(tb, blk.phis.iter().map(|p| p.dst).collect());
            }
            if !phi_ok {
                continue;
            }
            // Apply the new Switch on `bid` and neutralize absorbed `chain_blocks`.
            let absorbed_set: BTreeSet<CanonBlockId> = chain_blocks.iter().copied().collect();
            for &cb in &chain_blocks {
                if let Some(cblk) = c.blocks.get_mut(cb.index()) {
                    cblk.term = CanonTerm::Return(None);
                }
            }
            // Drop cases matching `default` only if `default` has no phis.
            if !saved_phis.contains_key(&default) {
                cases.retain(|_, t| *t != default);
            }
            if let Some(blk_bi) = c.blocks.get_mut(bi) {
                if cases.is_empty() {
                    blk_bi.term = CanonTerm::Goto(default);
                } else if cases.len() == 1 {
                    if let Some((&k, &t)) = cases.iter().next() {
                        blk_bi.term = CanonTerm::If {
                            pred: CanonPred::Int(Cond::Eq),
                            lhs: key,
                            rhs: CanonOperand::Const(CanonConst::I32(k)),
                            then_: t,
                            else_: default,
                        };
                    }
                } else {
                    blk_bi.term = CanonTerm::Switch {
                        key,
                        cases: cases.clone(),
                        default,
                    };
                }
            }

            // Rebuild phi args for every affected target that had phis!
            c.rebuild_indices_fueled(fuel)?;
            for (tb, old_cols) in saved_phis {
                let Some(dsts) = phi_dsts.get(&tb) else {
                    continue;
                };
                let mut by_src: BTreeMap<(CanonBlockId, bool), VecDeque<Vec<CanonOperand>>> =
                    BTreeMap::new();
                for (pe, col) in old_cols {
                    by_src
                        .entry((pe.block, pe.is_catch))
                        .or_default()
                        .push_back(col);
                }
                let mut bid_edge_orig_srcs: VecDeque<CanonBlockId> = VecDeque::new();
                if let Some(blk_bi) = c.blocks.get(bi) {
                    match &blk_bi.term {
                        CanonTerm::Goto(t) if *t == tb => {
                            bid_edge_orig_srcs.push_back(last_else_src);
                        }
                        CanonTerm::If { then_, else_, .. } => {
                            if *then_ == tb {
                                if let Some((&k, _)) = cases.iter().next() {
                                    bid_edge_orig_srcs
                                        .push_back(key_src.get(&k).copied().unwrap_or(bid));
                                }
                            }
                            if *else_ == tb {
                                bid_edge_orig_srcs.push_back(last_else_src);
                            }
                        }
                        CanonTerm::Switch {
                            cases: sc,
                            default: sd,
                            ..
                        } => {
                            for (&k, &t) in sc {
                                if t == tb {
                                    bid_edge_orig_srcs
                                        .push_back(key_src.get(&k).copied().unwrap_or(bid));
                                }
                            }
                            if *sd == tb {
                                bid_edge_orig_srcs.push_back(last_else_src);
                            }
                        }
                        _ => {}
                    }
                }
                let Some(new_preds) = c.blocks.get(tb.index()).map(|b| b.preds.clone()) else {
                    continue;
                };
                let mut new_cols: Vec<Vec<CanonOperand>> = Vec::with_capacity(new_preds.len());
                for np in &new_preds {
                    let lookup_src = if np.block == bid && !np.is_catch {
                        bid_edge_orig_srcs.pop_front().unwrap_or(bid)
                    } else {
                        np.block
                    };
                    if let Some(q) = by_src.get_mut(&(lookup_src, np.is_catch)) {
                        if let Some(col) = q.pop_front() {
                            new_cols.push(col);
                            continue;
                        }
                    }
                    let _ = &absorbed_set;
                    phi_ok = false;
                    break;
                }
                if phi_ok && new_cols.len() == new_preds.len() {
                    if let Some(tblk) = c.blocks.get_mut(tb.index()) {
                        tblk.phis = dsts
                            .iter()
                            .enumerate()
                            .map(|(pi, &dst)| CanonPhi {
                                dst,
                                args: new_cols
                                    .iter()
                                    .filter_map(|col| col.get(pi).cloned())
                                    .collect(),
                            })
                            .collect();
                    }
                }
            }
            changed = true;
            has_switch = true;
            *indices_clean = false;
            break;
        }
    }

    // 2b. Absorb `If(Eq, key, Const(k), then, else)` OR another `Switch(key, ...)` at a
    //     `Switch`'s `default` target!
    if has_switch {
        c.ensure_indices(indices_clean, fuel)?;
        for bi in 0..c.blocks.len() {
            fuel.consume(1).ok()?;
            let (key, def_b) = match c.blocks.get(bi).map(|b| &b.term) {
                Some(CanonTerm::Switch { key, default, .. }) => (key.clone(), *default),
                _ => continue,
            };
            if def_b.index() == bi {
                continue;
            }
            let Some(def_term) = c.blocks.get(def_b.index()).and_then(|def_blk| {
                (def_blk.phis.is_empty()
                    && def_blk.exception.is_none()
                    && def_blk.insts.is_empty()
                    && def_blk.catches.is_empty()
                    && def_blk.preds.len() == 1)
                    .then(|| def_blk.term.clone())
            }) else {
                continue;
            };
            match def_term {
                CanonTerm::If {
                    pred: CanonPred::Int(Cond::Eq),
                    lhs,
                    rhs: CanonOperand::Const(CanonConst::I32(k)),
                    then_,
                    else_,
                } if lhs == key
                    && c.blocks
                        .get(then_.index())
                        .is_some_and(|b| b.phis.is_empty())
                    && c.blocks
                        .get(else_.index())
                        .is_some_and(|b| b.phis.is_empty()) =>
                {
                    if let Some(CanonTerm::Switch { cases, default, .. }) =
                        c.blocks.get_mut(bi).map(|b| &mut b.term)
                    {
                        cases.entry(k).or_insert(then_);
                        *default = else_;
                        if let Some(dblk) = c.blocks.get_mut(def_b.index()) {
                            dblk.term = CanonTerm::Return(None);
                        }
                        changed = true;
                        break;
                    }
                }
                CanonTerm::Switch {
                    key: sk,
                    cases: sc,
                    default: sd,
                } if sk == key
                    && c.blocks.get(sd.index()).is_some_and(|b| b.phis.is_empty())
                    && sc
                        .values()
                        .all(|t| c.blocks.get(t.index()).is_some_and(|b| b.phis.is_empty())) =>
                {
                    if let Some(CanonTerm::Switch { cases, default, .. }) =
                        c.blocks.get_mut(bi).map(|b| &mut b.term)
                    {
                        for (k, t) in sc {
                            cases.entry(k).or_insert(t);
                        }
                        *default = sd;
                        if let Some(dblk) = c.blocks.get_mut(def_b.index()) {
                            dblk.term = CanonTerm::Return(None);
                        }
                        changed = true;
                        *indices_clean = false;
                        break;
                    }
                }
                _ => {}
            }
        }

        // 3. Forward constant-phi `Switch` edges.
        if changed {
            *indices_clean = false;
        }
        c.ensure_indices(indices_clean, fuel)?;
        let has_phis2: Vec<bool> = c.blocks.iter().map(|b| !b.phis.is_empty()).collect();
        for si in 0..c.blocks.len() {
            fuel.consume(1).ok()?;
            let sid = CanonBlockId(si as u32);
            let Some(sblk) = c.blocks.get(si) else {
                continue;
            };
            if !sblk.insts.is_empty()
                || sblk.exception.is_some()
                || !sblk.catches.is_empty()
                || sblk.phis.len() != 1
            {
                continue;
            }
            let CanonTerm::Switch {
                key: CanonOperand::Val(key_v),
                cases,
                default,
            } = &sblk.term
            else {
                continue;
            };
            let Some(phi) = sblk.phis.first() else {
                continue;
            };
            if phi.dst != *key_v || phi.args.len() != sblk.preds.len() {
                continue;
            }
            let targets_clean = !has_phis2.get(default.index()).copied().unwrap_or(false)
                && cases
                    .values()
                    .all(|t| !has_phis2.get(t.index()).copied().unwrap_or(false));
            if !targets_clean {
                continue;
            }
            let mut edge_targets: Vec<Option<CanonBlockId>> = Vec::with_capacity(phi.args.len());
            let mut all_const = true;
            for arg in &phi.args {
                if let CanonOperand::Const(CanonConst::I32(k)) = arg {
                    edge_targets.push(Some(cases.get(k).copied().unwrap_or(*default)));
                } else {
                    all_const = false;
                    break;
                }
            }
            if !all_const || edge_targets.is_empty() {
                continue;
            }
            let mut cursor = 0usize;
            for (src_i, src_blk) in c.blocks.iter_mut().enumerate() {
                if src_i == si {
                    continue;
                }
                src_blk.term.for_each_target_mut(|t| {
                    if *t == sid {
                        if let Some(Some(resolved)) = edge_targets.get(cursor) {
                            *t = *resolved;
                        }
                        cursor += 1;
                    }
                });
                for catch in &mut src_blk.catches {
                    if catch.handler == sid {
                        cursor += 1;
                    }
                }
            }
            if let Some(sblk_m) = c.blocks.get_mut(si) {
                sblk_m.phis.clear();
            }
            changed = true;
            *indices_clean = false;
            break;
        }
    }

    // 4. Canonicalise chains of `String.equals(Const(Str(c)))` tests.
    if has_if {
        c.ensure_indices(indices_clean, fuel)?;
        for bi in 0..c.blocks.len() {
            fuel.consume(1).ok()?;
            let Some(blk1) = c.blocks.get(bi) else {
                continue;
            };
            let Some((recv1, str1, hit1, next_b)) = extract_str_equals_branch(blk1, ctx) else {
                continue;
            };
            if next_b.index() == bi {
                continue;
            }
            let Some(blk2) = c.blocks.get(next_b.index()) else {
                continue;
            };
            if blk2.preds.len() != 1 {
                continue;
            }
            let Some((recv2, str2, hit2, miss2)) = extract_str_equals_branch(blk2, ctx) else {
                continue;
            };
            if recv1 == recv2 && str1 > str2 {
                let b1 = bi;
                let b2 = next_b.index();
                if let Some(blk1_m) = c.blocks.get_mut(b1) {
                    if let Some(CanonOp::Invoke { args, .. }) =
                        blk1_m.insts.first_mut().map(|x| &mut x.op)
                    {
                        if let Some(a1) = args.get_mut(1) {
                            *a1 = CanonOperand::Const(CanonConst::Str(str2));
                        }
                    }
                    if let CanonTerm::If { then_, else_, .. } = &mut blk1_m.term {
                        *then_ = next_b;
                        *else_ = hit2;
                    }
                }
                if let Some(blk2_m) = c.blocks.get_mut(b2) {
                    if let Some(CanonOp::Invoke { args, .. }) =
                        blk2_m.insts.first_mut().map(|x| &mut x.op)
                    {
                        if let Some(a1) = args.get_mut(1) {
                            *a1 = CanonOperand::Const(CanonConst::Str(str1));
                        }
                    }
                    if let CanonTerm::If { then_, else_, .. } = &mut blk2_m.term {
                        *then_ = miss2;
                        *else_ = hit1;
                    }
                }
                changed = true;
                *indices_clean = false;
                break;
            }
        }
    }

    Some(changed)
}

/// Recognises a single-instruction block testing `eq = s.equals(Const(Str(lit))); if eq == 0 -> miss else hit`.
fn extract_str_equals_branch(
    blk: &CanonBlock,
    ctx: &CanonCtx<'_>,
) -> Option<(CanonOperand, Rc<[u16]>, CanonBlockId, CanonBlockId)> {
    if !blk.phis.is_empty()
        || blk.exception.is_some()
        || !blk.catches.is_empty()
        || blk.insts.len() != 1
    {
        return None;
    }
    let Some(CanonOp::Invoke {
        dst: Some(eq_v),
        kind: CanonInvokeKind::Virtual,
        target,
        args,
    }) = blk.insts.first().map(|x| &x.op)
    else {
        return None;
    };
    let [arg0, arg1] = args.as_slice() else {
        return None;
    };
    if !method_matches(
        ctx.program,
        target,
        "Ljava/lang/String;",
        "equals",
        Some("(Ljava/lang/Object;)Z"),
    ) {
        return None;
    }
    let CanonOperand::Const(CanonConst::Str(lit)) = arg1 else {
        return None;
    };
    match &blk.term {
        CanonTerm::If {
            pred: CanonPred::Int(Cond::Eq),
            lhs: CanonOperand::Val(v),
            rhs: CanonOperand::Const(CanonConst::I32(0)),
            then_: miss,
            else_: hit,
        } if v == eq_v => Some((arg0.clone(), lit.clone(), *hit, *miss)),
        _ => None,
    }
}

/// Exact field-access canonicalisations:
/// 1. Dominated duplicate reads of a `static final` field reuse the first read (e.g. d8
///    release/R8 caching `$assertionsDisabled` across multiple `assert` statements); inside
///    `<clinit>`, of a field of another class only (an enum's constants sharing an argument).
/// 2. Inside `<clinit>`, an immediate `StaticGet(f)` after `StaticPut(f, v)` on the class's own
///    field (with no intervening calls or writes) reuses `v`.
/// 3. Consecutive independent `InstancePut`s onto `this` into distinct fields of `calling_class`
///    are sorted by `FieldId` (unifying constructor capture-store order differences in R8).
fn canonicalise_field_accesses(
    c: &mut CanonIr,
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    is_ctor: bool,
    indices_clean: &mut bool,
    fuel: &mut Fuel,
) -> Option<bool> {
    let mut changed = false;
    let symbols = ctx.program.symbols();

    // 1. Dominated `static final` `StaticGet` CSE: once its class is initialised, or is being
    //    initialised by a caller of this method, nothing this method runs writes it.
    {
        let is_static_final = |field: &CanonField| -> bool {
            let CanonField::Defined(fid) = field else {
                return false;
            };
            ctx.program
                .field_def(*fid)
                .filter(|(cls, _)| !ctx.is_clinit || !zz('E') && Some(cls.ty) != ctx.calling_class)
                .and_then(|(cls, idx)| cls.fields.get(idx))
                .is_some_and(|fd| fd.access.is_static() && fd.access.is_final())
        };
        // Find all `static final` reads in `entry` (which dominates every block in the method!).
        let mut entry_reads: BTreeMap<CanonField, CanonValueId> = BTreeMap::new();
        let entry_idx = c.entry.index();
        if let Some(eb) = c.blocks.get(entry_idx) {
            if eb.catches.is_empty() {
                for inst in &eb.insts {
                    if let CanonOp::StaticGet { dst, field, .. } = &inst.op {
                        if is_static_final(field) {
                            entry_reads.entry(field.clone()).or_insert(*dst);
                        }
                    }
                }
            }
        }
        if !entry_reads.is_empty() {
            let mut replacements: Vec<(CanonValueId, CanonOperand)> = Vec::new();
            for blk in &mut c.blocks {
                let mut i = 0usize;
                while let Some(cur_op) = blk.insts.get(i).map(|x| &x.op) {
                    fuel.consume(1).ok()?;
                    if let CanonOp::StaticGet { dst, field, .. } = cur_op {
                        if let Some(&dom_v) = entry_reads.get(field) {
                            if *dst != dom_v {
                                replacements.push((*dst, CanonOperand::Val(dom_v)));
                                blk.insts.remove(i);
                                changed = true;
                                continue;
                            }
                        }
                    }
                    i += 1;
                }
            }
            let repl_map: BTreeMap<CanonValueId, CanonOperand> = replacements.into_iter().collect();
            replace_uses_map(c, &repl_map, fuel)?;
        }
    }

    // 1b. In non-constructor instance methods, CSE duplicate `InstanceGet`s of `this.<final
    //     synthetic field>` within the same block (e.g. `f.invoke(f.invoke(p1))` on a captured
    //     `crossinline` parameter vs R8's cached local `var tmp = this.$f; tmp.invoke(tmp.invoke(p1))`).
    if !is_ctor && ctx.is_instance_method {
        if let (Some(&tv), Some(cls_ty)) = (c.params.first(), ctx.calling_class) {
            let mut repl_map: BTreeMap<CanonValueId, CanonOperand> = BTreeMap::new();
            for blk in &mut c.blocks {
                let mut seen: BTreeMap<FieldId, CanonValueId> = BTreeMap::new();
                let mut i = 0usize;
                while let Some(cur_op) = blk.insts.get(i).map(|x| &x.op) {
                    fuel.consume(1).ok()?;
                    if let CanonOp::InstanceGet {
                        dst,
                        obj: CanonOperand::Val(ov),
                        field: CanonField::Defined(fid),
                        ..
                    } = cur_op
                    {
                        if *ov == tv && symbols.get_field(*fid).map(|fs| fs.class) == Some(cls_ty) {
                            let is_final_synth = ctx
                                .program
                                .field_def(*fid)
                                .and_then(|(cls, idx)| cls.fields.get(idx))
                                .is_some_and(|fd| {
                                    fd.access.is_final()
                                        && (fd.access.is_synthetic()
                                            || symbols
                                                .get_field(*fid)
                                                .and_then(|fs| symbols.get_string(fs.name))
                                                .is_some_and(|n| n.starts_with('$')))
                                        && !fd.access.is_volatile()
                                });
                            if is_final_synth {
                                if let Some(&prev_v) = seen.get(fid) {
                                    repl_map.insert(*dst, CanonOperand::Val(prev_v));
                                    blk.insts.remove(i);
                                    changed = true;
                                    continue;
                                }
                                seen.insert(*fid, *dst);
                            }
                        }
                    }
                    i += 1;
                }
            }
            if !repl_map.is_empty() {
                replace_uses_map(c, &repl_map, fuel)?;
            }
        }
    }

    // 2. Inside `<clinit>`, forward `StaticPut(f, v)` directly to an immediately following
    //    `StaticGet(f)` on the calling class's own field (no intervening calls/writes).
    if ctx.is_clinit {
        if let Some(cls_ty) = ctx.calling_class {
            let mut replacements: BTreeMap<CanonValueId, CanonOperand> = BTreeMap::new();
            for blk in &mut c.blocks {
                if !blk.catches.is_empty() {
                    continue;
                }
                let mut known: BTreeMap<FieldId, CanonOperand> = BTreeMap::new();
                let mut i = 0usize;
                while let Some(cur_op) = blk.insts.get(i).map(|x| &x.op) {
                    fuel.consume(1).ok()?;
                    match cur_op {
                        CanonOp::StaticPut {
                            field: CanonField::Defined(fid),
                            value,
                            ..
                        } if symbols.get_field(*fid).map(|fs| fs.class) == Some(cls_ty) => {
                            known.insert(*fid, value.clone());
                            i += 1;
                        }
                        CanonOp::StaticGet {
                            dst,
                            field: CanonField::Defined(fid),
                            ..
                        } if known.contains_key(fid) => {
                            if let Some(val) = known.get(fid).cloned() {
                                replacements.insert(*dst, val);
                                blk.insts.remove(i);
                                changed = true;
                                continue;
                            }
                            i += 1;
                        }
                        CanonOp::Invoke { target, args, .. } => {
                            let is_array_clone = method_matches(
                                ctx.program,
                                target,
                                "Ljava/lang/Object;",
                                "clone",
                                Some("()Ljava/lang/Object;"),
                            ) && args.first().is_some_and(|a| match a {
                                CanonOperand::Val(v) => c
                                    .value_types
                                    .get(v.index())
                                    .copied()
                                    .flatten()
                                    .is_some_and(|t| symbols.is_array(t)),
                                CanonOperand::Const(_) => false,
                            });
                            if !is_array_clone {
                                // Keep `static final` fields of `cls_ty` (cannot be mutated by any
                                // callee after being written in `<clinit>`!).
                                known.retain(|fid, _| {
                                    ctx.program
                                        .field_def(*fid)
                                        .and_then(|(cls, idx)| cls.fields.get(idx))
                                        .is_some_and(|fd| fd.access.is_final())
                                });
                            }
                            i += 1;
                        }
                        _ => i += 1,
                    }
                }
            }
            replace_uses_map(c, &replacements, fuel)?;

            // 2b. Inside `<clinit>`, a `static final` field of `cls_ty` stored once in the
            //     catch-free entry block (and written nowhere else in `<clinit>`) dominates every
            //     block of `<clinit>` (including `try` blocks such as `$SwitchMap` initialisers):
            //     forward every subsequent `StaticGet(f)` to that stored value.
            let mut put_counts: BTreeMap<FieldId, usize> = BTreeMap::new();
            for blk in &c.blocks {
                for inst in &blk.insts {
                    if let CanonOp::StaticPut {
                        field: CanonField::Defined(fid),
                        ..
                    } = &inst.op
                    {
                        if symbols.get_field(*fid).map(|fs| fs.class) == Some(cls_ty) {
                            *put_counts.entry(*fid).or_default() += 1;
                        }
                    }
                }
            }
            let mut entry_final_puts: BTreeMap<FieldId, CanonOperand> = BTreeMap::new();
            let entry_idx = c.entry.index();
            if let Some(eb) = c.blocks.get(entry_idx) {
                if eb.catches.is_empty() {
                    for inst in &eb.insts {
                        if let CanonOp::StaticPut {
                            field: CanonField::Defined(fid),
                            value,
                            ..
                        } = &inst.op
                        {
                            if put_counts.get(fid).copied() == Some(1)
                                && ctx
                                    .program
                                    .field_def(*fid)
                                    .and_then(|(cls, idx)| cls.fields.get(idx))
                                    .is_some_and(|fd| {
                                        fd.access.is_static()
                                            && fd.access.is_final()
                                            && !fd.access.is_volatile()
                                    })
                            {
                                entry_final_puts.insert(*fid, value.clone());
                            }
                        }
                    }
                }
            }
            if !entry_final_puts.is_empty() {
                let mut clinit_repls: BTreeMap<CanonValueId, CanonOperand> = BTreeMap::new();
                for (bi, blk) in c.blocks.iter_mut().enumerate() {
                    let mut seen_put: BTreeSet<FieldId> = BTreeSet::new();
                    let mut i = 0usize;
                    while let Some(cur_op) = blk.insts.get(i).map(|x| &x.op) {
                        fuel.consume(1).ok()?;
                        match cur_op {
                            CanonOp::StaticPut {
                                field: CanonField::Defined(fid),
                                ..
                            } if bi == entry_idx && entry_final_puts.contains_key(fid) => {
                                seen_put.insert(*fid);
                                i += 1;
                            }
                            CanonOp::StaticGet {
                                dst,
                                field: CanonField::Defined(fid),
                                ..
                            } if entry_final_puts.contains_key(fid)
                                && (bi != entry_idx || seen_put.contains(fid)) =>
                            {
                                if let Some(val) = entry_final_puts.get(fid).cloned() {
                                    clinit_repls.insert(*dst, val);
                                    blk.insts.remove(i);
                                    changed = true;
                                    continue;
                                }
                                i += 1;
                            }
                            _ => i += 1,
                        }
                    }
                }
                if !clinit_repls.is_empty() {
                    replace_uses_map(c, &clinit_repls, fuel)?;
                }
            }
        }
    }

    // 2c. In constructors (`<init>`), forward `InstancePut(this, fid, val)` to subsequent
    //     `InstanceGet(this, fid)` in the same block for non-volatile `final synthetic` fields of
    //     `calling_class` (e.g. `this.this$0 = outer; super(this.this$0)` vs `super(outer)`).
    if is_ctor && ctx.is_instance_method {
        if let (Some(&tv), Some(cls_ty)) = (c.params.first(), ctx.calling_class) {
            let is_final_synth = |fid: FieldId| -> bool {
                symbols.get_field(fid).map(|fs| fs.class) == Some(cls_ty)
                    && ctx
                        .program
                        .field_def(fid)
                        .and_then(|(cls, fidx)| cls.fields.get(fidx))
                        .is_some_and(|fd| {
                            fd.access.is_final()
                                && fd.access.is_synthetic()
                                && !fd.access.is_volatile()
                        })
            };
            let mut ctor_repls: BTreeMap<CanonValueId, CanonOperand> = BTreeMap::new();
            for blk in &mut c.blocks {
                let mut known: BTreeMap<FieldId, CanonOperand> = BTreeMap::new();
                let mut i = 0usize;
                while let Some(cur_op) = blk.insts.get(i).map(|x| &x.op) {
                    fuel.consume(1).ok()?;
                    match cur_op {
                        CanonOp::InstancePut {
                            obj, field, value, ..
                        } => {
                            match field {
                                CanonField::Defined(fid)
                                    if matches!(obj, CanonOperand::Val(ov) if *ov == tv)
                                        && is_final_synth(*fid) =>
                                {
                                    known.insert(*fid, value.clone());
                                }
                                CanonField::Defined(fid) | CanonField::Raw(fid) => {
                                    known.remove(fid);
                                }
                                CanonField::External { .. } => {}
                            }
                            i += 1;
                        }
                        CanonOp::Invoke {
                            kind: CanonInvokeKind::Direct,
                            target,
                            ..
                        } if method_is_init(symbols, target)
                            && match target {
                                CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
                                    symbols.get_method(*mid).map(|ms| ms.class) == Some(cls_ty)
                                }
                                CanonMethod::External { class, .. } => *class == cls_ty,
                                _ => false,
                            } =>
                        {
                            known.clear();
                            i += 1;
                        }
                        CanonOp::InstanceGet {
                            dst,
                            obj: CanonOperand::Val(ov),
                            field: CanonField::Defined(fid),
                            ..
                        } if *ov == tv && known.contains_key(fid) => {
                            if let Some(val) = known.get(fid).cloned() {
                                ctor_repls.insert(*dst, val);
                                blk.insts.remove(i);
                                changed = true;
                                continue;
                            }
                            i += 1;
                        }
                        _ => i += 1,
                    }
                }
            }
            if !ctor_repls.is_empty() {
                replace_uses_map(c, &ctor_repls, fuel)?;
            }
        }
    }

    // 3. In constructors (`<init>`), sort consecutive independent non-volatile `InstancePut`s onto
    //    `this` into distinct SYNTHETIC fields of `calling_class` by `FieldId` (matching javac/d8/
    //    R8 synthetic capture & outer-this store order). All user fields and volatile fields keep
    //    their exact source store order!
    if is_ctor && ctx.is_instance_method {
        if let (Some(&tv), Some(cls_ty)) = (c.params.first(), ctx.calling_class) {
            let field_sortable = |fid: FieldId| -> bool {
                if symbols.get_field(fid).map(|fs| fs.class) != Some(cls_ty) {
                    return false;
                }
                let Some((cls, fidx)) = ctx.program.field_def(fid) else {
                    return false;
                };
                let Some(fd) = cls.fields.get(fidx) else {
                    return false;
                };
                !fd.access.is_volatile() && fd.access.is_synthetic()
            };
            for blk in &mut c.blocks {
                if !blk.catches.is_empty() {
                    continue;
                }
                let mut i = 0usize;
                while i + 1 < blk.insts.len() {
                    fuel.consume(1).ok()?;
                    let f1 = match blk.insts.get(i).map(|x| &x.op) {
                        Some(CanonOp::InstancePut {
                            obj: CanonOperand::Val(ov),
                            field: CanonField::Defined(fid),
                            ..
                        }) if *ov == tv && field_sortable(*fid) => *fid,
                        _ => {
                            i += 1;
                            continue;
                        }
                    };
                    let f2 = match blk.insts.get(i + 1).map(|x| &x.op) {
                        Some(CanonOp::InstancePut {
                            obj: CanonOperand::Val(ov),
                            field: CanonField::Defined(fid),
                            ..
                        }) if *ov == tv && field_sortable(*fid) => *fid,
                        _ => {
                            i += 1;
                            continue;
                        }
                    };
                    if f1 > f2 {
                        blk.insts.swap(i, i + 1);
                        changed = true;
                        i = i.saturating_sub(1);
                    } else {
                        i += 1;
                    }
                }
            }
        }
    }

    // 4. Constructor prologue normalisation (exact inverse of `prologue.rs`):
    //    In `<init>`, sink eligible prologue instructions immediately preceding `super(..)`
    //    (a strict superclass `<init>` call on `this`, NEVER a delegating `this(..)` call) to
    //    immediately after `super(..)`, preserving their exact relative order:
    //    - Under a pure `super(..)` (`Object.<init>()`, `Enum`, `Record`, `Lambda`, pure
    //      `FRAMEWORK_CTORS`, or pure program superclass chain): sink own-class non-volatile
    //      `InstancePut`s on `this`, param null checks, pure/init-free `StaticGet`s, and (for
    //      `Object.<init>()` or finalizer-free classes) any `this`-free instruction whose result
    //      is not consumed by `super(..)`'s arguments.
    //    - Under a `this`-keeping `super(..)` (`FRAMEWORK_CTORS` or a program superclass chain
    //      that never escapes `this` or calls methods on `this`, with no `finalize()` on the
    //      class hierarchy): sink own-class non-volatile `InstancePut`s on `this`.
    if is_ctor && ctx.is_instance_method && !ctx.is_clinit {
        if let (Some(&tv), Some(cls_ty)) = (c.params.first(), ctx.calling_class) {
            let eb = c.entry.index();
            // 4a. R8 constructor merging: when the catch-free entry block branches via `If` or
            //     `Switch` into distinct sole-pred catch-free arms that ALL begin with
            //     `Object.<init>(this)`, hoist `Object.<init>(this)` into the entry block before
            //     the branch (unifying merged R8 constructors with Java's implicit `super();`).
            let is_obj_init_on_this = |op: &CanonOp| -> bool {
                matches!(
                    op,
                    CanonOp::Invoke {
                        dst: None,
                        kind: CanonInvokeKind::Direct,
                        target,
                        args,
                    } if args.as_slice() == [CanonOperand::Val(tv)]
                        && method_matches_ty(symbols, target, cache.obj_ty, "<init>", Some("()V"))
                )
            };
            if c.blocks.len() > 1 {
                if changed {
                    *indices_clean = false;
                }
                c.ensure_indices(indices_clean, fuel)?;
                let hoist_targets: Option<Vec<usize>> = c.blocks.get(eb).and_then(|eblk| {
                    if !eblk.catches.is_empty()
                        || eblk.insts.iter().any(|i| is_obj_init_on_this(&i.op))
                    {
                        return None;
                    }
                    let targets: Vec<usize> = match &eblk.term {
                        CanonTerm::If { then_, else_, .. } => {
                            vec![then_.index(), else_.index()]
                        }
                        CanonTerm::Switch { cases, default, .. } => {
                            let mut ts: Vec<usize> = cases.values().map(|b| b.index()).collect();
                            ts.push(default.index());
                            ts.sort_unstable();
                            ts.dedup();
                            ts
                        }
                        _ => return None,
                    };
                    if targets.len() < 2 {
                        return None;
                    }
                    // Ensure all targets are distinct from `eb` and from each other (for `If`).
                    if targets.contains(&eb) {
                        return None;
                    }
                    if let CanonTerm::If { then_, else_, .. } = &eblk.term {
                        if then_ == else_ {
                            return None;
                        }
                    }
                    let eb_bid = CanonBlockId(eb as u32);
                    let all_ok = targets.iter().all(|&ti| {
                        c.blocks.get(ti).is_some_and(|tb| {
                            tb.catches.is_empty()
                                && tb.phis.is_empty()
                                && tb.exception.is_none()
                                && tb.preds.len() == 1
                                && tb
                                    .preds
                                    .first()
                                    .is_some_and(|p| p.block == eb_bid && !p.is_catch)
                                && tb
                                    .insts
                                    .first()
                                    .is_some_and(|inst| is_obj_init_on_this(&inst.op))
                        })
                    });
                    all_ok.then_some(targets)
                });
                if let Some(targets) = hoist_targets {
                    let mut hoisted: Option<CanonInst> = None;
                    for ti in targets {
                        if let Some(tb) = c.blocks.get_mut(ti) {
                            if !tb.insts.is_empty() {
                                let inst = tb.insts.remove(0);
                                if hoisted.is_none() {
                                    hoisted = Some(inst);
                                }
                            }
                        }
                    }
                    if let (Some(inst), Some(eblk)) = (hoisted, c.blocks.get_mut(eb)) {
                        eblk.insts.push(inst);
                        changed = true;
                    }
                }
            }
            let op_uses_val = |op: &CanonOp, target_v: CanonValueId| -> bool {
                let mut hit = false;
                op.for_each_operand(|o| {
                    if matches!(o, CanonOperand::Val(v) if *v == target_v) {
                        hit = true;
                    }
                });
                hit
            };
            let is_own_non_volatile_put = |op: &CanonOp| -> bool {
                if let CanonOp::InstancePut {
                    obj: CanonOperand::Val(ov),
                    field: CanonField::Defined(fid),
                    value,
                    ..
                } = op
                {
                    if *ov != tv || matches!(value, CanonOperand::Val(vv) if *vv == tv) {
                        return false;
                    }
                    if symbols.get_field(*fid).map(|fs| fs.class) != Some(cls_ty) {
                        return false;
                    }
                    return ctx
                        .program
                        .field_def(*fid)
                        .and_then(|(cls, fidx)| cls.fields.get(fidx))
                        .is_none_or(|fd| !fd.access.is_volatile());
                }
                false
            };
            let is_init_free_static_get = |op: &CanonOp| -> bool {
                let CanonOp::StaticGet { field, .. } = op else {
                    return false;
                };
                let fcls = match field {
                    CanonField::Defined(fid) | CanonField::Raw(fid) => {
                        symbols.get_field(*fid).map(|fs| fs.class)
                    }
                    CanonField::External { class, .. } => Some(*class),
                };
                fcls.is_some_and(|ft| new_instance_is_init_free(ctx, cache, ft))
            };
            changed |= move_pure_super_call_first(
                c,
                ctx,
                cache,
                (tv, cls_ty),
                &is_own_non_volatile_put,
                fuel,
            )?;
            let super_info: Option<(usize, CanonMethod, Vec<CanonValueId>)> =
                c.blocks.get(eb).and_then(|eblk| {
                    if !eblk.catches.is_empty() || eblk.insts.len() < 2 {
                        return None;
                    }
                    for (i, inst) in eblk.insts.iter().enumerate() {
                        if let CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target,
                            args,
                        } = &inst.op
                        {
                            if args.first() == Some(&CanonOperand::Val(tv))
                                && is_strict_super_init(symbols, cls_ty, target)
                            {
                                let super_vals: Vec<CanonValueId> = args
                                    .iter()
                                    .skip(1)
                                    .filter_map(|a| match a {
                                        CanonOperand::Val(v) => Some(*v),
                                        CanonOperand::Const(_) => None,
                                    })
                                    .collect();
                                return Some((i, target.clone(), super_vals));
                            }
                        }
                    }
                    None
                });
            if let Some((sp, super_target, super_vals)) = super_info {
                if sp > 0 {
                    let super_is_object = method_matches_ty(
                        symbols,
                        &super_target,
                        cache.obj_ty,
                        "<init>",
                        Some("()V"),
                    );
                    let super_is_pure =
                        super_is_object || is_pure_super_ctor(
                            ctx,
                            cache,
                            &super_target,
                            PURE_CTOR_DEPTH,
                            fuel,
                        );
                    let no_fin = class_has_no_finalizer(ctx, cls_ty, fuel);
                    let super_keeps_this = super_is_pure
                        || (no_fin && super_ctor_keeps_this(ctx, cache, &super_target, 6, fuel));
                    // A constructor that throws on every path without using the object: the
                    // call before cannot be told from none.
                    let throws_only = super_is_pure
                        && no_fin
                        && c.blocks.iter().enumerate().all(|(bi, b)| {
                            !matches!(b.term, CanonTerm::Return(_))
                                && b.insts.iter().enumerate().all(|(ii, i)| {
                                    (bi, ii) == (eb, sp) || !op_uses_val(&i.op, tv)
                                })
                        });
                    if throws_only {
                        if let Some(eblk) = c.blocks.get_mut(eb) {
                            eblk.insts.remove(sp);
                            return Some(true);
                        }
                    }
                    // Own stores cross the computation of the arguments too: it does not use
                    // the object, and an object it leaves by throwing is never seen.
                    let mut sp = sp;
                    if super_keeps_this {
                        if let Some(eblk) = c.blocks.get_mut(eb) {
                            let mut stores: Vec<CanonInst> = Vec::new();
                            for i in (0..sp).rev() {
                                fuel.consume(1).ok()?;
                                let Some(inst) = eblk.insts.get(i) else {
                                    break;
                                };
                                if is_own_non_volatile_put(&inst.op) {
                                    stores.push(eblk.insts.remove(i));
                                    sp -= 1;
                                } else if op_uses_val(&inst.op, tv) {
                                    break;
                                }
                            }
                            changed |= !stores.is_empty();
                            for s in stores {
                                eblk.insts.insert(sp + 1, s);
                            }
                        }
                    }
                    if super_keeps_this {
                        let mut sink_start = sp;
                        if let Some(eblk) = c.blocks.get(eb) {
                            while sink_start > 0 {
                                fuel.consume(1).ok()?;
                                let Some(inst) = eblk.insts.get(sink_start - 1) else {
                                    break;
                                };
                                if inst.op.dst().is_some_and(|d| super_vals.contains(&d)) {
                                    break;
                                }
                                let sinkable = if is_own_non_volatile_put(&inst.op) {
                                    true
                                } else if super_is_pure {
                                    if no_fin {
                                        !op_uses_val(&inst.op, tv)
                                    } else {
                                        is_init_free_static_get(&inst.op)
                                            || (inst.op.is_pure() && !op_uses_val(&inst.op, tv))
                                    }
                                } else {
                                    false
                                };
                                if sinkable {
                                    sink_start -= 1;
                                } else {
                                    break;
                                }
                            }
                        }
                        if sink_start < sp {
                            if let Some(eblk) = c.blocks.get_mut(eb) {
                                let super_inst = eblk.insts.remove(sp);
                                eblk.insts.insert(sink_start, super_inst);
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
    }

    // 5. Canonicalise `Number.<prim>Value()` on a receiver of exact final box type (`Integer`,
    //    `Long`, `Float`, `Double`, `Byte`, `Short`) to `Box.<prim>Value()` (exact dynamic
    //    dispatch equivalence since all six box classes are `final`).
    for blk in &mut c.blocks {
        for inst in &mut blk.insts {
            fuel.consume(1).ok()?;
            let CanonOp::Invoke {
                kind: CanonInvokeKind::Virtual,
                target,
                args,
                ..
            } = &mut inst.op
            else {
                continue;
            };
            if args.len() != 1 {
                continue;
            }
            let Some(CanonOperand::Val(recv_v)) = args.first() else {
                continue;
            };
            let Some(recv_ty) = c.value_types.get(recv_v.index()).copied().flatten() else {
                continue;
            };
            let CanonMethod::External {
                class, name, desc, ..
            } = target
            else {
                continue;
            };
            if symbols.type_desc(*class) != "Ljava/lang/Number;" {
                continue;
            }
            let rdesc = symbols.type_desc(recv_ty);
            let matches_final_box = matches!(
                (rdesc, &**name, &**desc),
                ("Ljava/lang/Integer;", "intValue", "()I")
                    | ("Ljava/lang/Long;", "longValue", "()J")
                    | ("Ljava/lang/Float;", "floatValue", "()F")
                    | ("Ljava/lang/Double;", "doubleValue", "()D")
                    | ("Ljava/lang/Byte;", "byteValue", "()B")
                    | ("Ljava/lang/Short;", "shortValue", "()S")
            );
            if matches_final_box {
                *class = recv_ty;
                changed = true;
            }
        }
    }

    Some(changed)
}

/// Moves the one superclass constructor call of a constructor out of a later block to the
/// start of its entry block, when the called constructor is pure ([`is_pure_super_ctor`])
/// and its arguments are parameters and constants: a pure call neither throws nor does
/// anything the code before it, which may only store into the object's own fields, could
/// see, and a path that throws before the call leaves an object nothing ever reaches (no
/// class of it declares `finalize()`). The code before it is the check of a parameter with a
/// branch in it, which Java writes after the call.
fn move_pure_super_call_first(
    c: &mut CanonIr,
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    (this, class): (CanonValueId, TypeId),
    is_own_put: &dyn Fn(&CanonOp) -> bool,
    fuel: &mut Fuel,
) -> Option<bool> {
    let symbols = ctx.program.symbols();
    let entry = c.entry.index();
    let mut call: Option<(usize, usize)> = None;
    for (bi, b) in c.blocks.iter().enumerate() {
        for (ii, inst) in b.insts.iter().enumerate() {
            fuel.consume(1).ok()?;
            if let CanonOp::Invoke {
                dst: None,
                kind: CanonInvokeKind::Direct,
                target,
                args,
            } = &inst.op
            {
                if args.first() == Some(&CanonOperand::Val(this))
                    && is_strict_super_init(symbols, class, target)
                    && call.replace((bi, ii)).is_some()
                {
                    return Some(false);
                }
            }
        }
    }
    let Some((bi, ii)) = call.filter(|&(b, _)| b != entry) else {
        return Some(false);
    };
    let Some(CanonOp::Invoke { target, args, .. }) = c
        .blocks
        .get(bi)
        .and_then(|b| b.insts.get(ii))
        .map(|i| &i.op)
    else {
        return Some(false);
    };
    let fixed = args.iter().all(|a| match a {
        CanonOperand::Const(_) => true,
        CanonOperand::Val(v) => c.params.contains(v),
    });
    let covered = |b: usize| c.blocks.get(b).is_none_or(|b| !b.catches.is_empty());
    if !fixed
        || covered(entry)
        || covered(bi)
        || !is_pure_super_ctor(ctx, cache, target, PURE_CTOR_DEPTH, fuel)
        || !class_has_no_finalizer(ctx, class, fuel)
    {
        return Some(false);
    }
    // The blocks that may run before the call.
    let mut before: BTreeSet<usize> = BTreeSet::new();
    let mut todo = vec![bi];
    while let Some(b) = todo.pop() {
        for p in c.blocks.get(b).iter().flat_map(|b| &b.preds) {
            fuel.consume(1).ok()?;
            if before.insert(p.block.index()) {
                todo.push(p.block.index());
            }
        }
    }
    let uses_this = |op: &CanonOp| {
        let mut hit = false;
        op.for_each_operand(|o| hit |= matches!(o, CanonOperand::Val(v) if *v == this));
        hit
    };
    let quiet = |i: &CanonInst| is_own_put(&i.op) || !uses_this(&i.op);
    let clear = !before.contains(&bi)
        && before
            .iter()
            .filter_map(|&b| c.blocks.get(b))
            .all(|b| b.insts.iter().all(quiet))
        && c.blocks
            .get(bi)
            .is_some_and(|b| b.insts.iter().take(ii).all(quiet));
    if !clear {
        return Some(false);
    }
    let Some(inst) = c.blocks.get_mut(bi).map(|b| b.insts.remove(ii)) else {
        return Some(false);
    };
    if let Some(e) = c.blocks.get_mut(entry) {
        e.insts.insert(0, inst);
    }
    Some(true)
}

/// How many constructors deep [`is_pure_super_ctor`] reads: a view model, its base classes
/// and what they create.
const PURE_CTOR_DEPTH: u8 = 12;

fn is_strict_super_init(
    symbols: &dexrs_model::Symbols,
    calling_class: TypeId,
    target: &CanonMethod,
) -> bool {
    match target {
        CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
            symbols.get_method(*mid).is_some_and(|ms| {
                ms.class != calling_class && symbols.get_string(ms.name) == Some("<init>")
            })
        }
        CanonMethod::External { class, name, .. } => *class != calling_class && &**name == "<init>",
        _ => false,
    }
}

fn lookup_framework_ctor(
    symbols: &dexrs_model::Symbols,
    target: &CanonMethod,
) -> Option<&'static dexrs_idioms::ThisKeepingCtor> {
    let (cls_desc, proto_desc): (&str, String) = match target {
        CanonMethod::External {
            class, name, desc, ..
        } if &**name == "<init>" => (symbols.type_desc(*class), desc.to_string()),
        CanonMethod::Defined(mid) | CanonMethod::Raw(mid) => {
            let ms = symbols.get_method(*mid)?;
            if symbols.get_string(ms.name) != Some("<init>") {
                return None;
            }
            (
                symbols.type_desc(ms.class),
                symbols.proto_descriptor(ms.proto),
            )
        }
        _ => return None,
    };
    dexrs_idioms::FRAMEWORK_CTORS
        .iter()
        .find(|e| e.class == cls_desc && e.proto == proto_desc.as_str())
}

fn is_pure_super_ctor(
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    target: &CanonMethod,
    depth: u8,
    fuel: &mut Fuel,
) -> bool {
    if depth == 0 || fuel.consume(1).is_err() {
        return false;
    }
    let symbols = ctx.program.symbols();
    if method_matches_ty(symbols, target, cache.obj_ty, "<init>", Some("()V"))
        || cache.enum_ty.is_some_and(|t| {
            method_matches_ty(symbols, target, t, "<init>", Some("(Ljava/lang/String;I)V"))
        })
        || cache
            .record_ty
            .is_some_and(|t| method_matches_ty(symbols, target, t, "<init>", Some("()V")))
        || cache
            .kt_lambda_ty
            .is_some_and(|t| method_matches_ty(symbols, target, t, "<init>", Some("(I)V")))
        || lookup_framework_ctor(symbols, target).is_some_and(|e| e.pure)
    {
        return true;
    }
    let CanonMethod::Defined(mid) = target else {
        return false;
    };
    let Some(ms) = symbols.get_method(*mid) else {
        return false;
    };
    if symbols.get_string(ms.name) != Some("<init>") {
        return false;
    }
    // Never commute own-class field stores across a delegating `this(...)` constructor on
    // `calling_class`: `this(...)` can overwrite those exact fields!
    if ctx.calling_class == Some(ms.class) {
        return false;
    }
    if let Some(uc) = ctx.unit_cache {
        if let Some(&hit) = uc
            .pure_super_ctor
            .borrow()
            .get(&(ctx.calling_class, *mid, depth))
        {
            return hit;
        }
    }
    let res = is_pure_super_ctor_body(ctx, cache, *mid, depth, fuel);
    if !fuel.is_exhausted() {
        if let Some(uc) = ctx.unit_cache {
            uc.pure_super_ctor
                .borrow_mut()
                .insert((ctx.calling_class, *mid, depth), res);
        }
    }
    res
}

/// Whether `target` is a constructor the framework table lists as having no effect
/// ([`dexrs_idioms::QUIET_CREATIONS`]).
fn is_quiet_framework_creation(symbols: &dexrs_model::Symbols, target: &CanonMethod) -> bool {
    let quiet = |class, name: &str, desc: &str| {
        name == "<init>"
            && desc == "()V"
            && dexrs_idioms::QUIET_CREATIONS.contains(&symbols.type_desc(class))
    };
    match target {
        CanonMethod::External {
            class, name, desc, ..
        } => quiet(*class, name, desc),
        CanonMethod::Raw(m) => symbols.get_method(*m).is_some_and(|ms| {
            symbols
                .get_string(ms.name)
                .is_some_and(|n| quiet(ms.class, n, &symbols.proto_descriptor(ms.proto)))
        }),
        _ => false,
    }
}

/// Whether allocating a `ty` runs no code of the program: neither it nor a supertype, all of
/// them known, has a static initialiser, and none declares `finalize()`.
fn creation_is_silent(ctx: &CanonCtx<'_>, ty: TypeId, fuel: &mut Fuel) -> bool {
    let program = ctx.program;
    let symbols = program.symbols();
    let mut seen: BTreeSet<TypeId> = BTreeSet::new();
    let mut todo = vec![ty];
    while let Some(t) = todo.pop() {
        if !seen.insert(t) {
            continue;
        }
        if fuel.consume(1).is_err() {
            return false;
        }
        let Some(cd) = program.class(t) else {
            if t == program.object_type()
                || program.is_framework(t)
                || dexrs_idioms::QUIET_CREATIONS.contains(&symbols.type_desc(t))
            {
                continue;
            }
            return false;
        };
        if cd.methods.iter().any(|m| {
            symbols
                .get_method(m.id)
                .and_then(|ms| symbols.get_string(ms.name))
                .is_none_or(|n| n == "<clinit>" || n == "finalize")
        }) {
            return false;
        }
        todo.extend(cd.superclass);
        todo.extend(cd.interfaces.iter().copied());
    }
    true
}

fn is_pure_super_ctor_body(
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    mid: MethodId,
    depth: u8,
    fuel: &mut Fuel,
) -> bool {
    let Some(ir) = (ctx.reference)(mid) else {
        return false;
    };
    let [blk0] = ir.blocks.as_slice() else {
        return false;
    };
    if !blk0.catches.is_empty() {
        return false;
    }
    let Some(&this_p) = ir.params.first() else {
        return false;
    };
    let mut created: Vec<dexrs_ir::ValueId> = Vec::new();
    for &iid in &blk0.insts {
        let Some(inst) = ir.inst(iid) else { continue };
        match inst.op {
            Op::Const { .. } | Op::Unary { .. } => {}
            // An object whose creation nothing can see: its constructor, run below, has no
            // effect, and neither its class nor a supertype runs code of the program when
            // initialised or finalised.
            Op::NewInstance { dst, ty, .. } if creation_is_silent(ctx, ty, fuel) => {
                created.push(dst);
            }
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: sub_t,
                args,
            } if ir
                .operands_of(args)
                .first()
                .is_some_and(|v| created.contains(v))
                && !ir.operands_of(args).contains(&this_p) =>
            {
                let (ct, _) = resolve_method_target_cached(
                    ctx.program,
                    cache,
                    sub_t,
                    InvokeKind::Direct,
                    &ir,
                );
                if !is_quiet_framework_creation(ctx.program.symbols(), &ct)
                    && !is_pure_super_ctor(ctx, cache, &ct, depth - 1, fuel)
                {
                    return false;
                }
            }
            Op::InstancePut { obj, field, .. } if obj == this_p => {
                // Reject volatile fields (write barrier) and unresolved fields (fail-closed).
                let non_volatile = ctx
                    .program
                    .resolve_field_decl(field)
                    .is_some_and(|(_, fd)| !fd.access.is_volatile());
                if !non_volatile {
                    return false;
                }
            }
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: sub_t,
                args,
            } if ir.operands_of(args).first() == Some(&this_p) => {
                let (ct, _) = resolve_method_target_cached(
                    ctx.program,
                    cache,
                    sub_t,
                    InvokeKind::Direct,
                    &ir,
                );
                if !is_pure_super_ctor(ctx, cache, &ct, depth - 1, fuel) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    matches!(blk0.term, Terminator::Return(None))
}

/// Checks whether superclass `<init>` `target` keeps `this` strictly to itself (never escapes
/// `this` and never invokes any method on `this` other than a `<init>` chain that also keeps
/// `this` to itself, per `prologue.rs` condition (iii)).
fn super_ctor_keeps_this(
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    target: &CanonMethod,
    depth: u8,
    fuel: &mut Fuel,
) -> bool {
    if depth == 0 || fuel.consume(1).is_err() {
        return false;
    }
    let symbols = ctx.program.symbols();
    if method_matches_ty(symbols, target, cache.obj_ty, "<init>", Some("()V"))
        || cache.enum_ty.is_some_and(|t| {
            method_matches_ty(symbols, target, t, "<init>", Some("(Ljava/lang/String;I)V"))
        })
        || cache
            .record_ty
            .is_some_and(|t| method_matches_ty(symbols, target, t, "<init>", Some("()V")))
        || cache
            .kt_lambda_ty
            .is_some_and(|t| method_matches_ty(symbols, target, t, "<init>", Some("(I)V")))
        || lookup_framework_ctor(symbols, target).is_some()
    {
        return true;
    }
    let CanonMethod::Defined(mid) = target else {
        return false;
    };
    let Some(ms) = symbols.get_method(*mid) else {
        return false;
    };
    if symbols.get_string(ms.name) != Some("<init>") || ctx.calling_class == Some(ms.class) {
        return false;
    }
    if let Some(uc) = ctx.unit_cache {
        if let Some(&hit) = uc
            .this_keeping_ctor
            .borrow()
            .get(&(ctx.calling_class, *mid, depth))
        {
            return hit;
        }
    }
    let res = super_ctor_keeps_this_body(ctx, cache, *mid, depth, fuel);
    if !fuel.is_exhausted() {
        if let Some(uc) = ctx.unit_cache {
            uc.this_keeping_ctor
                .borrow_mut()
                .insert((ctx.calling_class, *mid, depth), res);
        }
    }
    res
}

/// Whether a store of a value into each of `fields`, own fields of the class under
/// construction, may run before the superclass constructor `ctor` as well as after it: the
/// constructor keeps the object to itself, nothing finalises an object it leaves, and no
/// field is volatile.
pub(crate) fn stores_cross_super_call(
    ctx: &CanonCtx<'_>,
    ctor: MethodId,
    fields: &[FieldId],
    fuel: &mut Fuel,
) -> bool {
    let program = ctx.program;
    let own = |f: &FieldId| {
        program.field_def(*f).is_some_and(|(cd, i)| {
            Some(cd.ty) == ctx.calling_class
                && cd
                    .fields
                    .get(i)
                    .is_some_and(|fd| !fd.is_static && !fd.access.is_volatile())
        })
    };
    fields.iter().all(own)
        && ctx
            .calling_class
            .is_some_and(|c| class_has_no_finalizer(ctx, c, fuel))
        && with_canon_cache(program, |cache| {
            super_ctor_keeps_this(ctx, cache, &CanonMethod::Defined(ctor), 6, fuel)
        })
}

fn super_ctor_keeps_this_body(
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    mid: MethodId,
    depth: u8,
    fuel: &mut Fuel,
) -> bool {
    let Some(ir) = (ctx.reference)(mid) else {
        return false;
    };
    let Some(&this_p) = ir.params.first() else {
        return false;
    };
    let op_uses_this = |op: &Op| -> bool {
        match *op {
            Op::Const { .. }
            | Op::Exception { .. }
            | Op::NewInstance { .. }
            | Op::StaticGet { .. } => false,
            Op::Unary { src: a, .. }
            | Op::InstanceOf { obj: a, .. }
            | Op::CheckCast { obj: a, .. }
            | Op::ArrayLength { array: a, .. }
            | Op::NewArray { len: a, .. }
            | Op::FillArrayData { array: a, .. }
            | Op::InstanceGet { obj: a, .. }
            | Op::StaticPut { value: a, .. }
            | Op::MonitorEnter { obj: a }
            | Op::MonitorExit { obj: a } => a == this_p,
            Op::Binary { lhs, rhs, .. }
            | Op::Compare { lhs, rhs, .. }
            | Op::ArrayGet {
                array: lhs,
                index: rhs,
                ..
            }
            | Op::InstancePut {
                obj: lhs,
                value: rhs,
                ..
            } => lhs == this_p || rhs == this_p,
            Op::ArrayPut {
                array,
                index,
                value,
                ..
            } => array == this_p || index == this_p || value == this_p,
            Op::Phi { args: list, .. }
            | Op::FilledNewArray { elems: list, .. }
            | Op::Invoke { args: list, .. } => ir.operands_of(list).contains(&this_p),
        }
    };
    for blk in &ir.blocks {
        if fuel.consume(1).is_err() {
            return false;
        }
        match blk.term {
            Terminator::Return(Some(v))
            | Terminator::Throw(v)
            | Terminator::Switch { key: v, .. }
                if v == this_p =>
            {
                return false;
            }
            Terminator::If { lhs, rhs, .. } if lhs == this_p || rhs == Some(this_p) => {
                return false;
            }
            _ => {}
        }
        for &iid in &blk.insts {
            if fuel.consume(1).is_err() {
                return false;
            }
            let Some(inst) = ir.inst(iid) else { continue };
            match inst.op {
                Op::InstanceGet { obj, .. } if obj == this_p => {}
                Op::InstancePut { obj, value, .. } if obj == this_p && value != this_p => {}
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: sub_t,
                    args,
                } if ir.operands_of(args).first() == Some(&this_p)
                    && !ir
                        .operands_of(args)
                        .get(1..)
                        .is_some_and(|rest| rest.contains(&this_p)) =>
                {
                    let (ct, _) = resolve_method_target_cached(
                        ctx.program,
                        cache,
                        sub_t,
                        InvokeKind::Direct,
                        &ir,
                    );
                    if !super_ctor_keeps_this(ctx, cache, &ct, depth - 1, fuel) {
                        return false;
                    }
                }
                // An AIDL stub attaching the object to itself: `Binder` only stores both
                // arguments into the object's own fields.
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(t),
                    args,
                } if matches!(ir.operands_of(args), [r, _, text] if *r == this_p && *text != this_p)
                    && attaches_to_binder(ctx, t, fuel) => {}
                ref other => {
                    if op_uses_this(other) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

/// Whether `m`, called on an instance of the class under construction, is
/// `android.os.Binder.attachInterface(IInterface, String)`: that is its name, the first
/// superclass outside the program is `Binder`, and no program class the object can be an
/// instance of declares it.
fn attaches_to_binder(ctx: &CanonCtx<'_>, m: MethodId, fuel: &mut Fuel) -> bool {
    let program = ctx.program;
    let symbols = program.symbols();
    let is_attach = |m: MethodId| {
        symbols.get_method(m).is_some_and(|ms| {
            symbols.get_string(ms.name) == Some(dexrs_idioms::ATTACH_INTERFACE.0)
                && symbols.proto_descriptor(ms.proto) == dexrs_idioms::ATTACH_INTERFACE.1
        })
    };
    let Some(class) = ctx.calling_class.filter(|_| is_attach(m)) else {
        return false;
    };
    let mut set: BTreeSet<TypeId> = BTreeSet::new();
    let mut cur = class;
    while program.class(cur).is_some() {
        if !set.insert(cur) || fuel.consume(1).is_err() {
            return false;
        }
        let Some(sup) = program.superclass(cur) else {
            return false;
        };
        cur = sup;
    }
    if symbols.type_desc(cur) != "Landroid/os/Binder;" {
        return false;
    }
    let mut todo = vec![class];
    while let Some(t) = todo.pop() {
        for s in program.subclasses(t) {
            let s = program.class_by_id(*s).ty;
            if fuel.consume(1).is_err() {
                return false;
            }
            if set.insert(s) {
                todo.push(s);
            }
        }
    }
    set.iter()
        .filter_map(|t| program.class(*t))
        .all(|d| !d.methods.iter().any(|x| is_attach(x.id)))
}

/// Checks that neither `cls_ty`, any superclass of `cls_ty`, nor any program subclass of `cls_ty`
/// declares `finalize()V` (so an aborted constructor cannot expose partially-initialised fields).
fn class_has_no_finalizer(ctx: &CanonCtx<'_>, cls_ty: TypeId, fuel: &mut Fuel) -> bool {
    if let Some(uc) = ctx.unit_cache {
        if let Some(&hit) = uc.no_finalizer.borrow().get(&cls_ty) {
            return hit;
        }
    }
    let symbols = ctx.program.symbols();
    let obj_ty = ctx.program.object_type();
    let declares_finalize = |ty: TypeId| -> bool {
        if ty == obj_ty {
            return false;
        }
        if let Some(cd) = ctx.program.class(ty) {
            return cd.methods.iter().any(|md| {
                !md.access.is_static()
                    && symbols.get_method(md.id).is_some_and(|ms| {
                        symbols.get_string(ms.name) == Some("finalize")
                            && symbols.proto_descriptor(ms.proto) == "()V"
                    })
            });
        }
        ctx.program
            .framework_methods(ty, "finalize")
            .iter()
            .any(|fm| !fm.decl.access.is_static() && &*fm.descriptor == "()V")
    };
    let mut ok = true;
    // Walk superclasses up to `Object`.
    let mut cur = Some(cls_ty);
    let mut hops = 0u16;
    while let Some(ty) = cur {
        if fuel.consume(1).is_err() || hops >= 64 {
            ok = false;
            break;
        }
        hops += 1;
        if declares_finalize(ty) {
            ok = false;
            break;
        }
        // The chain of a listed constructor's class declares none.
        if ty == obj_ty
            || ctx.program.class(ty).is_none()
                && dexrs_idioms::FRAMEWORK_CTORS
                    .iter()
                    .any(|e| e.class == symbols.type_desc(ty))
        {
            break;
        }
        let Some(sup) = ctx.program.superclass(ty) else {
            // Unresolved superclass before reaching `java.lang.Object`: fail closed because
            // it could declare `finalize()V`.
            ok = false;
            break;
        };
        cur = Some(sup);
    }
    // Walk program subclasses (bounded by 256).
    if ok {
        let mut seen: BTreeSet<TypeId> = BTreeSet::new();
        let mut q: VecDeque<TypeId> = VecDeque::new();
        seen.insert(cls_ty);
        q.push_back(cls_ty);
        while let Some(ty) = q.pop_front() {
            if fuel.consume(1).is_err() || seen.len() > 256 {
                ok = false;
                break;
            }
            for &sub_cid in ctx.program.subclasses(ty) {
                let sub_ty = ctx.program.class_by_id(sub_cid).ty;
                if declares_finalize(sub_ty) {
                    ok = false;
                    break;
                }
                if seen.insert(sub_ty) {
                    q.push_back(sub_ty);
                }
            }
            if !ok {
                break;
            }
        }
    }
    if !fuel.is_exhausted() {
        if let Some(uc) = ctx.unit_cache {
            uc.no_finalizer.borrow_mut().insert(cls_ty, ok);
        }
    }
    ok
}

/// Removes the phi argument slots in `handler` corresponding to dropped catch edges from `src`.
fn trim_handler_phis_for_catches(
    c: &mut CanonIr,
    src: CanonBlockId,
    old_catches: &[CanonCatch],
    new_catches: &[CanonCatch],
) {
    // Count how many catch edges from `src` to each handler were kept vs dropped.
    let mut old_counts: BTreeMap<CanonBlockId, usize> = BTreeMap::new();
    for ca in old_catches {
        *old_counts.entry(ca.handler).or_default() += 1;
    }
    let mut new_counts: BTreeMap<CanonBlockId, usize> = BTreeMap::new();
    for ca in new_catches {
        *new_counts.entry(ca.handler).or_default() += 1;
    }
    for (handler, old_n) in old_counts {
        let new_n = new_counts.get(&handler).copied().unwrap_or(0);
        if new_n >= old_n {
            continue;
        }
        let drop_n = old_n - new_n;
        let Some(hb) = c.blocks.get_mut(handler.index()) else {
            continue;
        };
        let mut dropped = 0usize;
        let mut keep = Vec::with_capacity(hb.preds.len());
        for p in &hb.preds {
            if p.block == src && p.is_catch && dropped < drop_n {
                keep.push(false);
                dropped += 1;
            } else {
                keep.push(true);
            }
        }
        if dropped == 0 {
            continue;
        }
        for phi in &mut hb.phis {
            if phi.args.len() == keep.len() {
                let old = std::mem::take(&mut phi.args);
                phi.args = old
                    .into_iter()
                    .zip(keep.iter().copied())
                    .filter_map(|(a, k)| k.then_some(a))
                    .collect();
            }
        }
        // Keep `hb.preds` synchronized with trimmed `hb.phis` so subsequent blocks dropping
        // catch edges to the same handler in the same loop see accurate predecessor slots.
        let old_preds = std::mem::take(&mut hb.preds);
        hb.preds = old_preds
            .into_iter()
            .zip(keep)
            .filter_map(|(p, k)| k.then_some(p))
            .collect();
    }
}

/// The field reads, field stores and array lengths, by block and position, of the blocks
/// with handlers whose object is surely not null there: on every path to them it was
/// accessed since it was defined, or found not null by a test. Such an access cannot throw,
/// so R8 leaves it out of the ranges of the handlers around it, while javac covers it
/// (§3.13). A must-analysis over the blocks, at most 64 objects at a time.
fn accesses_of_non_null(c: &CanonIr, fuel: &mut Fuel) -> Option<BTreeSet<(usize, usize)>> {
    let accessed = |op: &CanonOp| match op {
        CanonOp::InstanceGet {
            obj: CanonOperand::Val(v),
            field: CanonField::Defined(_),
            ..
        }
        | CanonOp::InstancePut {
            obj: CanonOperand::Val(v),
            field: CanonField::Defined(_),
            ..
        }
        | CanonOp::ArrayLength {
            array: CanonOperand::Val(v),
            ..
        } => Some(*v),
        _ => None,
    };
    let mut wanted: Vec<CanonValueId> = Vec::new();
    for b in &c.blocks {
        // Only a block with nothing else that throws can lose its handlers.
        if b.catches.is_empty() || matches!(b.term, CanonTerm::Throw(_)) {
            continue;
        }
        fuel.consume(b.insts.len() as u64 + 1).ok()?;
        let objects = b
            .insts
            .iter()
            .filter(|i| i.op.can_throw())
            .map(|i| accessed(&i.op))
            .collect::<Option<Vec<_>>>();
        for v in objects.into_iter().flatten() {
            if !wanted.contains(&v) && wanted.len() < 64 {
                wanted.push(v);
            }
        }
    }
    let mut out = BTreeSet::new();
    if wanted.is_empty() {
        return Some(out);
    }
    let bit = |o: &CanonOperand| match o {
        CanonOperand::Val(v) => wanted
            .iter()
            .position(|w| w == v)
            .map_or(0u64, |k| 1u64 << k),
        CanonOperand::Const(_) => 0,
    };
    // The objects an operation dereferences: after it they are not null.
    let proves = |op: &CanonOp| match op {
        CanonOp::InstanceGet { obj, .. }
        | CanonOp::InstancePut { obj, .. }
        | CanonOp::MonitorEnter { obj }
        | CanonOp::MonitorExit { obj }
        | CanonOp::NullCheck { obj } => bit(obj),
        CanonOp::ArrayLength { array, .. }
        | CanonOp::ArrayGet { array, .. }
        | CanonOp::ArrayPut { array, .. } => bit(array),
        CanonOp::Invoke { kind, args, .. }
            if !matches!(
                kind,
                CanonInvokeKind::Static | CanonInvokeKind::Custom | CanonInvokeKind::Polymorphic
            ) =>
        {
            args.first().map_or(0, bit)
        }
        _ => 0,
    };
    // Per block: what it defines, and what it has proved at its end.
    let mut defined = vec![0u64; c.blocks.len()];
    let mut proved = vec![0u64; c.blocks.len()];
    for (bi, b) in c.blocks.iter().enumerate() {
        fuel.consume(b.insts.len() as u64 + 1).ok()?;
        let mut d = 0;
        let mut p = 0;
        for v in b.phis.iter().map(|x| x.dst).chain(b.exception) {
            d |= bit(&CanonOperand::Val(v));
        }
        for i in &b.insts {
            if let Some(v) = i.op.dst() {
                d |= bit(&CanonOperand::Val(v));
                if matches!(i.op, CanonOp::NewInstance { .. } | CanonOp::NewArray { .. }) {
                    p |= bit(&CanonOperand::Val(v));
                }
            }
            p |= proves(&i.op);
        }
        if let (Some(x), Some(y)) = (defined.get_mut(bi), proved.get_mut(bi)) {
            *x = d;
            *y = p;
        }
    }
    let zero = |o: &CanonOperand| matches!(o, CanonOperand::Const(CanonConst::I32(0)));
    let mut at_start = vec![u64::MAX; c.blocks.len()];
    if let Some(e) = at_start.get_mut(c.entry.index()) {
        *e = 0;
    }
    loop {
        let mut grew = false;
        for (bi, b) in c.blocks.iter().enumerate() {
            fuel.consume(b.preds.len() as u64 + 1).ok()?;
            if bi == c.entry.index() {
                continue;
            }
            let mut all = u64::MAX;
            for p in &b.preds {
                let pi = p.block.index();
                let (Some(&i), Some(&d), Some(&g), Some(pb)) = (
                    at_start.get(pi),
                    defined.get(pi),
                    proved.get(pi),
                    c.blocks.get(pi),
                ) else {
                    all = 0;
                    continue;
                };
                let mut on_edge = i & !d;
                if !p.is_catch {
                    on_edge |= g;
                    if let CanonTerm::If {
                        pred: CanonPred::Int(cond @ (Cond::Eq | Cond::Ne)),
                        lhs,
                        rhs,
                        then_,
                        else_,
                    } = &pb.term
                    {
                        let side = if *cond == Cond::Ne { then_ } else { else_ };
                        if then_ != else_ && side.index() == bi {
                            if zero(rhs) {
                                on_edge |= bit(lhs);
                            } else if zero(lhs) {
                                on_edge |= bit(rhs);
                            }
                        }
                    }
                }
                all &= on_edge;
            }
            if let Some(x) = at_start.get_mut(bi) {
                if *x & all != *x {
                    *x &= all;
                    grew = true;
                }
            }
        }
        if !grew {
            break;
        }
    }
    for (bi, b) in c.blocks.iter().enumerate() {
        if b.catches.is_empty() || b.preds.is_empty() {
            continue;
        }
        let mut now =
            at_start.get(bi).copied().unwrap_or(0) & !defined.get(bi).copied().unwrap_or(0);
        for (ii, i) in b.insts.iter().enumerate() {
            let known = accessed(&i.op).map_or(0, |v| bit(&CanonOperand::Val(v)));
            if known != 0 && now & known != 0 {
                out.insert((bi, ii));
            }
            now |= proves(&i.op);
        }
    }
    Some(out)
}

/// §3.12 (monitors) and §3.13 (catch lists modulo shadowing).
fn canonicalise_catches_and_monitors(
    c: &mut CanonIr,
    ctx: &CanonCtx<'_>,
    indices_clean: &mut bool,
    fuel: &mut Fuel,
) -> Option<bool> {
    let mut changed = false;
    let has_any_catches = c.blocks.iter().any(|b| !b.catches.is_empty());
    if !has_any_catches {
        if ctx.kotlin.is_some() {
            let mut triv_repl: BTreeMap<CanonValueId, CanonOperand> = BTreeMap::new();
            for blk in &mut c.blocks {
                blk.phis.retain(|phi| {
                    if let Some(first) = phi.args.first() {
                        if phi.args.iter().all(|a| a == first)
                            && *first != CanonOperand::Val(phi.dst)
                        {
                            triv_repl.insert(phi.dst, first.clone());
                            changed = true;
                            return false;
                        }
                    }
                    true
                });
            }
            if !triv_repl.is_empty() {
                replace_uses_map(c, &triv_repl, fuel)?;
            }
        }
        return Some(changed);
    }
    c.ensure_indices(indices_clean, fuel)?;
    let throwable = ctx.program.throwable_type();
    let this_val = (ctx.is_instance_method)
        .then(|| c.params.first().copied())
        .flatten();
    let op_can_throw = |op: &CanonOp| -> bool {
        if !op.can_throw() {
            return false;
        }
        // `this.field` on an instance field declared in `calling_class` can never throw
        // (`this` is guaranteed non-null, class is already initialised, field is present).
        if let (Some(tv), Some(cls_ty)) = (this_val, ctx.calling_class) {
            match op {
                CanonOp::InstanceGet {
                    obj: CanonOperand::Val(ov),
                    field: CanonField::Defined(fid),
                    ..
                }
                | CanonOp::InstancePut {
                    obj: CanonOperand::Val(ov),
                    field: CanonField::Defined(fid),
                    ..
                } if *ov == tv
                    && ctx.program.symbols().get_field(*fid).map(|f| f.class) == Some(cls_ty) =>
                {
                    return false;
                }
                _ => {}
            }
        }
        true
    };
    let on_non_null = if ctx.unit_cache.is_some_and(|u| u.non_null.get()) {
        accesses_of_non_null(c, fuel)?
    } else {
        BTreeSet::new()
    };
    for bi in 0..c.blocks.len() {
        fuel.consume(1).ok()?;
        let bid = CanonBlockId(bi as u32);
        let Some(blk_info) = c.blocks.get(bi).map(|b| {
            let can_throw = b
                .insts
                .iter()
                .enumerate()
                .any(|(ii, i)| op_can_throw(&i.op) && !on_non_null.contains(&(bi, ii)))
                || matches!(b.term, CanonTerm::Throw(_));
            (can_throw, b.catches.is_empty())
        }) else {
            continue;
        };
        let (can_throw, catches_empty) = blk_info;
        if !can_throw && !catches_empty {
            let old = c
                .blocks
                .get_mut(bi)
                .map_or_else(Vec::new, |b| std::mem::take(&mut b.catches));
            trim_handler_phis_for_catches(c, bid, &old, &[]);
            changed = true;
            continue;
        }
        if catches_empty {
            continue;
        }
        // §3.13: drop shadowed catch entries.
        let old = c
            .blocks
            .get(bi)
            .map_or_else(Vec::new, |b| b.catches.clone());
        let mut pruned: Vec<CanonCatch> = Vec::with_capacity(old.len());
        for &(mut entry) in &old {
            if entry.ty == Some(throwable) {
                entry.ty = None;
                changed = true;
            }
            let shadowed = pruned.iter().any(|prev| match (prev.ty, entry.ty) {
                (None, _) => true,
                (Some(t1), Some(t2)) => t1 == t2 || ctx.program.is_subtype(t2, t1) == Subtype::Yes,
                (Some(_), None) => false,
            });
            if shadowed {
                changed = true;
            } else {
                pruned.push(entry);
            }
        }
        if pruned.len() != old.len() {
            if let Some(blk) = c.blocks.get_mut(bi) {
                blk.catches.clone_from(&pruned);
            }
            trim_handler_phis_for_catches(c, bid, &old, &pruned);
            changed = true;
        }
    }

    // §3.12: Monitor handler canonicalisation.
    // First identify all monitor handler blocks (`H -> M [-> T]` releasing `m` and rethrowing).
    let mut monitor_handlers: BTreeMap<CanonBlockId, CanonOperand> = BTreeMap::new();
    for (bi, blk) in c.blocks.iter().enumerate() {
        let bid = CanonBlockId(bi as u32);
        // 1-block form: `H: Exception(e), MonitorExit(m), Throw(e)`
        if blk.exception.is_some()
            && blk.insts.len() == 1
            && matches!(
                &blk.term,
                CanonTerm::Throw(CanonOperand::Val(v)) if Some(*v) == blk.exception
            )
        {
            if let Some(CanonOp::MonitorExit { obj }) = blk.insts.first().map(|x| &x.op) {
                monitor_handlers.insert(bid, obj.clone());
            }
        }
        // 2- or 3-block form: `H: Exception(e), Goto(M)` -> `M: MonitorExit(m), Throw(e) | Goto(T: Throw(e))`
        if blk.exception.is_some() && blk.insts.is_empty() {
            if let CanonTerm::Goto(mb) = blk.term {
                if let Some(mblk) = c.blocks.get(mb.index()) {
                    if mblk.exception.is_none() && mblk.insts.len() == 1 {
                        if let Some(CanonOp::MonitorExit { obj }) =
                            mblk.insts.first().map(|x| &x.op)
                        {
                            let is_rethrow = match &mblk.term {
                                CanonTerm::Throw(CanonOperand::Val(v)) => Some(*v) == blk.exception,
                                CanonTerm::Goto(tb) => {
                                    c.blocks.get(tb.index()).is_some_and(|tblk| {
                                        tblk.phis.is_empty()
                                            && tblk.exception.is_none()
                                            && tblk.insts.is_empty()
                                            && matches!(
                                                &tblk.term,
                                                CanonTerm::Throw(CanonOperand::Val(v))
                                                    if Some(*v) == blk.exception
                                            )
                                    })
                                }
                                _ => false,
                            };
                            if is_rethrow {
                                monitor_handlers.insert(bid, obj.clone());
                            }
                        }
                    }
                }
            }
        }
    }

    // For any block whose ONLY throwing instruction is `MonitorExit(m)` (and whose terminator is
    // not `Throw`), releasing a lock already guarded by a monitor handler in this method cannot
    // throw — clear its catch list (§3.12).
    if !monitor_handlers.is_empty() {
        let guarded_locks: BTreeSet<&CanonOperand> = monitor_handlers.values().collect();
        for bi in 0..c.blocks.len() {
            fuel.consume(1).ok()?;
            let bid = CanonBlockId(bi as u32);
            let Some((is_throw_term, single_mon_obj, has_catches)) = c.blocks.get(bi).map(|blk| {
                let is_throw = matches!(blk.term, CanonTerm::Throw(_));
                let mut throwing = blk.insts.iter().filter(|i| i.op.can_throw());
                let mon_obj = match (throwing.next(), throwing.next()) {
                    (
                        Some(CanonInst {
                            op: CanonOp::MonitorExit { obj },
                            ..
                        }),
                        None,
                    ) => Some(obj.clone()),
                    _ => None,
                };
                (is_throw, mon_obj, !blk.catches.is_empty())
            }) else {
                continue;
            };
            let Some(obj) = single_mon_obj else {
                continue;
            };
            if is_throw_term {
                let old = c
                    .blocks
                    .get(bi)
                    .map_or_else(Vec::new, |b| b.catches.clone());
                let kept: Vec<CanonCatch> = old
                    .iter()
                    .copied()
                    .filter(|catch| {
                        !(catch.ty.is_none() && monitor_handlers.get(&catch.handler) == Some(&obj))
                    })
                    .collect();
                if kept.len() != old.len() {
                    if let Some(blk) = c.blocks.get_mut(bi) {
                        blk.catches.clone_from(&kept);
                    }
                    trim_handler_phis_for_catches(c, bid, &old, &kept);
                    changed = true;
                }
            } else if guarded_locks.contains(&obj) && has_catches {
                let old = c
                    .blocks
                    .get_mut(bi)
                    .map_or_else(Vec::new, |b| std::mem::take(&mut b.catches));
                trim_handler_phis_for_catches(c, bid, &old, &[]);
                changed = true;
            }
        }
    }

    // Fold any trivial uniform phis (`phi [x, x, ...] -> x`) before §3.13b in Kotlin units so pure
    // exception trampolines carrying redundant uniform phis (common under R8) collapse cleanly.
    if ctx.kotlin.is_some() {
        let mut triv_repl: BTreeMap<CanonValueId, CanonOperand> = BTreeMap::new();
        for blk in &mut c.blocks {
            blk.phis.retain(|phi| {
                if let Some(first) = phi.args.first() {
                    if phi.args.iter().all(|a| a == first) && *first != CanonOperand::Val(phi.dst) {
                        triv_repl.insert(phi.dst, first.clone());
                        changed = true;
                        return false;
                    }
                }
                true
            });
        }
        if !triv_repl.is_empty() {
            replace_uses_map(c, &triv_repl, fuel)?;
        }
    }

    // §3.13b: Collapse pure multi-catch exception trampoline blocks (`move-exception v; goto M`).
    // When every predecessor of `M` is a distinct catch-only trampoline block `T_i` with no phis,
    // no instructions, no catches, `Goto(M)`, and `T_i.exception == Some(e_i)` used only as the
    // matching phi argument in `M`, redirect all catch edges targeting any `T_i` directly to `M`
    // and replace `M`'s exception-merging phis with `M.exception`.
    if changed {
        c.rebuild_indices_fueled(fuel)?;
    }
    let uses = count_uses(c, fuel)?;
    for mi in 0..c.blocks.len() {
        fuel.consume(1).ok()?;
        let mid = CanonBlockId(mi as u32);
        if mid == c.entry {
            continue;
        }
        let Some(m_info) = c.blocks.get(mi).and_then(|mblk| {
            if mblk.exception.is_some() || mblk.preds.len() < 2 {
                return None;
            }
            if mblk.preds.iter().any(|p| p.is_catch || p.block == mid) {
                return None;
            }
            // All predecessors must be distinct pure exception trampolines jumping to `mid`.
            let mut tramps: Vec<(CanonBlockId, CanonValueId)> =
                Vec::with_capacity(mblk.preds.len());
            let mut seen = BTreeSet::new();
            for p in &mblk.preds {
                if !seen.insert(p.block) {
                    return None;
                }
                let tblk = c.blocks.get(p.block.index())?;
                if tblk.preds.is_empty()
                    || tblk.preds.iter().any(|tp| !tp.is_catch)
                    || !tblk.phis.is_empty()
                    || !tblk.insts.is_empty()
                    || !tblk.catches.is_empty()
                    || tblk.term != CanonTerm::Goto(mid)
                {
                    return None;
                }
                let exc_t = tblk.exception?;
                tramps.push((p.block, exc_t));
            }
            // Every phi in `M` must either merge exactly the trampoline `Exception` values in pred
            // order OR be a trivial uniform phi (`phi [x, x, ...]`).
            let mut phi_dsts: Vec<CanonValueId> = Vec::new();
            let mut trivial_phis: Vec<(CanonValueId, CanonOperand)> = Vec::new();
            for phi in &mblk.phis {
                if phi.args.len() != tramps.len() {
                    return None;
                }
                let is_exc_phi = phi
                    .args
                    .iter()
                    .zip(&tramps)
                    .all(|(arg, &(_, exc_t))| *arg == CanonOperand::Val(exc_t));
                if is_exc_phi {
                    phi_dsts.push(phi.dst);
                } else {
                    let first = phi.args.first()?;
                    if phi.args.iter().all(|a| a == first) {
                        trivial_phis.push((phi.dst, first.clone()));
                    } else {
                        return None;
                    }
                }
            }
            // Each trampoline's `exc_t` must be used ONLY in `M`'s exception phis.
            for &(_, exc_t) in &tramps {
                if uses.get(exc_t.index()).copied().unwrap_or(0) != phi_dsts.len() as u32 {
                    return None;
                }
            }
            Some((tramps, phi_dsts, trivial_phis))
        }) else {
            continue;
        };
        let (tramps, phi_dsts, trivial_phis) = m_info;
        let tramp_set: BTreeSet<CanonBlockId> = tramps.iter().map(|&(t, _)| t).collect();
        let exc_m = c.alloc_val(None);
        if let Some(mblk) = c.blocks.get_mut(mi) {
            mblk.exception = Some(exc_m);
            mblk.phis.clear();
        }
        // Redirect all catch edges from any trampoline `T_i` directly to `M`.
        for blk in &mut c.blocks {
            for ca in &mut blk.catches {
                if tramp_set.contains(&ca.handler) {
                    ca.handler = mid;
                }
            }
        }
        let mut repl: BTreeMap<CanonValueId, CanonOperand> = BTreeMap::new();
        for dst in phi_dsts {
            repl.insert(dst, CanonOperand::Val(exc_m));
        }
        for (dst, op) in trivial_phis {
            repl.insert(dst, op);
        }
        for (_, exc_t) in tramps {
            repl.insert(exc_t, CanonOperand::Val(exc_m));
        }
        if !repl.is_empty() {
            replace_uses_map(c, &repl, fuel)?;
        }
        changed = true;
    }

    if changed {
        c.rebuild_indices_fueled(fuel)?;
    }
    Some(changed)
}

/// §3.6: Remove dead pure instructions, unused invoke/filled-new-array destinations, dead phis,
/// and trivial phis.
fn eliminate_dead_code(c: &mut CanonIr, fuel: &mut Fuel) -> Option<bool> {
    let mut changed = false;
    let uses = count_uses(c, fuel)?;

    // 1. Drop unused pure instructions and unused `Invoke`/`FilledNewArray` dsts.
    for blk in &mut c.blocks {
        let mut i = 0;
        while i < blk.insts.len() {
            fuel.consume(1).ok()?;
            let drop_pure = blk.insts.get(i).is_some_and(|inst| {
                inst.op.is_pure()
                    && inst
                        .op
                        .dst()
                        .is_some_and(|d| uses.get(d.index()).copied().unwrap_or(0) == 0)
            });
            if drop_pure {
                blk.insts.remove(i);
                changed = true;
                continue;
            }
            if let Some(inst) = blk.insts.get_mut(i) {
                match &mut inst.op {
                    CanonOp::Invoke { dst, .. } | CanonOp::FilledNewArray { dst, .. } => {
                        if let Some(d) = *dst {
                            if uses.get(d.index()).copied().unwrap_or(0) == 0 {
                                *dst = None;
                                changed = true;
                            }
                        }
                    }
                    _ => {}
                }
            }
            i += 1;
        }
    }

    // 2. Drop dead phis and eliminate trivial phis (including cyclic redundant phi SCCs whose
    //    only external operand is one unique value `x`, per Braun et al. §3.2).
    if !c.blocks.iter().any(|b| !b.phis.is_empty()) {
        return Some(changed);
    }
    let mut phi_args_map: BTreeMap<CanonValueId, Vec<CanonOperand>> = BTreeMap::new();
    for blk in &c.blocks {
        for phi in &blk.phis {
            phi_args_map.insert(phi.dst, phi.args.clone());
        }
    }
    let mut trivial: Vec<(CanonValueId, CanonOperand)> = Vec::new();
    for blk in &mut c.blocks {
        let mut i = 0;
        while i < blk.phis.len() {
            fuel.consume(1).ok()?;
            let Some(dst) = blk.phis.get(i).map(|p| p.dst) else {
                break;
            };
            if uses.get(dst.index()).copied().unwrap_or(0) == 0 {
                blk.phis.remove(i);
                changed = true;
                continue;
            }
            // BFS over phi operands starting from `dst`: if every external (non-visited-phi)
            // operand is one unique operand `rep`, then `dst == rep` on every execution!
            let mut visited_phis: BTreeSet<CanonValueId> = BTreeSet::new();
            let mut queue: Vec<CanonValueId> = vec![dst];
            visited_phis.insert(dst);
            let mut unique_ext: Option<CanonOperand> = None;
            let mut is_trivial = true;
            while let Some(cur) = queue.pop() {
                fuel.consume(1).ok()?;
                let Some(args) = phi_args_map.get(&cur) else {
                    continue;
                };
                for a in args {
                    if let CanonOperand::Val(v) = a {
                        if visited_phis.contains(v) {
                            continue;
                        }
                        if phi_args_map.contains_key(v) {
                            visited_phis.insert(*v);
                            queue.push(*v);
                            continue;
                        }
                    }
                    match &unique_ext {
                        None => unique_ext = Some(a.clone()),
                        Some(prev) if prev == a => {}
                        Some(_) => {
                            is_trivial = false;
                            break;
                        }
                    }
                }
                if !is_trivial {
                    break;
                }
            }
            if is_trivial {
                if let Some(rep) = unique_ext {
                    trivial.push((dst, rep));
                    blk.phis.remove(i);
                    changed = true;
                    continue;
                }
            }
            i += 1;
        }
    }
    if !trivial.is_empty() {
        let trivial_map: BTreeMap<CanonValueId, CanonOperand> = trivial.into_iter().collect();
        replace_uses_map(c, &trivial_map, fuel)?;
    }
    Some(changed)
}

/// §3.1: Prune unreachable blocks, thread empty `Goto` blocks, and merge single-predecessor
/// straight-line blocks without altering catch entry states.
fn simplify_cfg(c: &mut CanonIr, indices_clean: &mut bool, fuel: &mut Fuel) -> Option<bool> {
    if c.blocks.len() <= 1
        && matches!(
            c.blocks.first().map(|b| &b.term),
            None | Some(CanonTerm::Return(_) | CanonTerm::Throw(_))
        )
    {
        return Some(false);
    }
    let mut changed = false;

    // 0a. Collapse `If { then_, else_ }` where `then_ == else_` and every phi in `then_` carries
    //     identical values on the two edges from `bid` -> `Goto(then_)` with duplicate phi arg dropped.
    c.ensure_indices(indices_clean, fuel)?;
    for bi in 0..c.blocks.len() {
        fuel.consume(1).ok()?;
        let bid = CanonBlockId(bi as u32);
        let Some(target) = c.blocks.get(bi).and_then(|b| match b.term {
            CanonTerm::If { then_, else_, .. } if then_ == else_ => Some(then_),
            _ => None,
        }) else {
            continue;
        };
        let Some(tblk) = c.blocks.get(target.index()) else {
            continue;
        };
        let positions: Vec<usize> = tblk
            .preds
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.is_catch && p.block == bid)
            .map(|(idx, _)| idx)
            .collect();
        if let [p0, p1] = positions.as_slice() {
            let (p0, p1) = (*p0, *p1);
            let same_args = tblk
                .phis
                .iter()
                .all(|ph| ph.args.get(p0) == ph.args.get(p1));
            if same_args {
                if let Some(tblk_m) = c.blocks.get_mut(target.index()) {
                    tblk_m.preds.remove(p1);
                    for ph in &mut tblk_m.phis {
                        if p1 < ph.args.len() {
                            ph.args.remove(p1);
                        }
                    }
                }
                if let Some(b_m) = c.blocks.get_mut(bi) {
                    b_m.term = CanonTerm::Goto(target);
                }
                changed = true;
                *indices_clean = false;
            }
        }
    }
    c.ensure_indices(indices_clean, fuel)?;

    // 0. Push phi-only `Return` and `Throw` blocks into their `Goto` predecessors:
    for bi in 0..c.blocks.len() {
        fuel.consume(1).ok()?;
        let bid = CanonBlockId(bi as u32);
        if bid == c.entry {
            continue;
        }
        let Some((term_clone, preds, bi_phis)) = c.blocks.get(bi).and_then(|blk| {
            let is_phi_only_exit = blk.insts.is_empty()
                && blk.exception.is_none()
                && blk.catches.is_empty()
                && matches!(blk.term, CanonTerm::Return(_) | CanonTerm::Throw(_));
            (is_phi_only_exit && !blk.preds.is_empty())
                .then(|| (blk.term.clone(), blk.preds.clone(), blk.phis.clone()))
        }) else {
            continue;
        };
        let mut any_pushed = false;
        for (p_idx, p) in preds.iter().enumerate() {
            if p.is_catch || p.block == bid {
                continue;
            }
            let Some(pblk) = c.blocks.get(p.block.index()) else {
                continue;
            };
            if !matches!(pblk.term, CanonTerm::Goto(t) if t == bid) {
                continue;
            }
            if matches!(term_clone, CanonTerm::Throw(_)) && !pblk.catches.is_empty() {
                continue;
            }
            let subst_op = |op: &CanonOperand| -> CanonOperand {
                match op {
                    CanonOperand::Const(k) => CanonOperand::Const(k.clone()),
                    CanonOperand::Val(v) => bi_phis
                        .iter()
                        .find(|ph| ph.dst == *v)
                        .and_then(|ph| ph.args.get(p_idx))
                        .cloned()
                        .unwrap_or(CanonOperand::Val(*v)),
                }
            };
            let new_term = match &term_clone {
                CanonTerm::Return(None) => CanonTerm::Return(None),
                CanonTerm::Return(Some(v)) => CanonTerm::Return(Some(subst_op(v))),
                CanonTerm::Throw(v) => CanonTerm::Throw(subst_op(v)),
                _ => continue,
            };
            if let Some(pblk_m) = c.blocks.get_mut(p.block.index()) {
                pblk_m.term = new_term;
            }
            any_pushed = true;
        }
        if any_pushed {
            let keep: Vec<bool> = preds
                .iter()
                .map(|p| {
                    p.is_catch
                        || p.block == bid
                        || !c.blocks.get(p.block.index()).is_some_and(|pb| {
                            matches!(pb.term, CanonTerm::Return(_) | CanonTerm::Throw(_))
                        })
                })
                .collect();
            if let Some(blk_m) = c.blocks.get_mut(bi) {
                for phi in &mut blk_m.phis {
                    let old = std::mem::take(&mut phi.args);
                    phi.args = old
                        .into_iter()
                        .zip(keep.iter().copied())
                        .filter_map(|(a, k)| k.then_some(a))
                        .collect();
                }
            }
            changed = true;
        }
    }

    // 1. Thread empty `Goto` blocks (no phis, no exception, no insts, no catches).
    let has_empty_goto = c.blocks.iter().enumerate().any(|(i, blk)| {
        blk.phis.is_empty()
            && blk.exception.is_none()
            && blk.insts.is_empty()
            && blk.catches.is_empty()
            && matches!(blk.term, CanonTerm::Goto(t) if t.index() != i)
    });
    if has_empty_goto {
        let n = c.blocks.len();
        let mut redirect: Vec<CanonBlockId> = (0..n).map(|i| CanonBlockId(i as u32)).collect();
        for (i, slot) in redirect.iter_mut().enumerate() {
            let Some(blk) = c.blocks.get(i) else {
                continue;
            };
            if blk.phis.is_empty()
                && blk.exception.is_none()
                && blk.insts.is_empty()
                && blk.catches.is_empty()
            {
                if let CanonTerm::Goto(t) = blk.term {
                    if t.index() != i {
                        *slot = t;
                    }
                }
            }
        }
        // Follow chains in O(B) using three-state cycle-detecting path compression.
        let mut state = vec![0u8; n]; // 0 = unvisited, 1 = visiting, 2 = resolved
        let mut path: Vec<usize> = Vec::new();
        for i in 0..n {
            if state.get(i).copied() == Some(2) {
                continue;
            }
            path.clear();
            let mut cur = i;
            let resolved = loop {
                fuel.consume(1).ok()?;
                if let Some(s) = state.get_mut(cur) {
                    *s = 1;
                }
                path.push(cur);
                let next = redirect.get(cur).map_or(cur, |r| r.index());
                if next == cur {
                    break CanonBlockId(cur as u32);
                }
                match state.get(next).copied().unwrap_or(2) {
                    2 => {
                        break redirect
                            .get(next)
                            .copied()
                            .unwrap_or(CanonBlockId(cur as u32));
                    }
                    1 => break CanonBlockId(cur as u32), // Cycle: stop cleanly at `cur`.
                    _ => cur = next,
                }
            };
            for &node in &path {
                if let Some(slot) = redirect.get_mut(node) {
                    *slot = resolved;
                }
                if let Some(s) = state.get_mut(node) {
                    *s = 2;
                }
            }
        }
        let has_redirect = redirect.iter().enumerate().any(|(i, r)| r.index() != i);
        if has_redirect {
            for (i, slot) in redirect.iter_mut().enumerate() {
                let r = *slot;
                if r.index() != i && c.blocks.get(r.index()).is_some_and(|b| !b.phis.is_empty()) {
                    *slot = CanonBlockId(i as u32);
                }
            }
            // The entry block has an entry edge that `preds` does not list, so it must have no
            // listed one: a loop header that became the entry would seem reached by its back
            // edge alone, and the loop's exit test would fold to the back edge's outcome.
            let entry_i = c.entry.index();
            let new_entry = redirect.get(entry_i).copied().unwrap_or(c.entry);
            let is_redirected = |i: usize| {
                redirect
                    .get(i)
                    .is_some_and(|r: &CanonBlockId| r.index() != i)
            };
            let leads_to_new_entry =
                |t: CanonBlockId| redirect.get(t.index()).copied().unwrap_or(t) == new_entry;
            fuel.consume(n as u64).ok()?;
            let has_other_pred = c.blocks.iter().enumerate().any(|(i, blk)| {
                let mut hit = false;
                blk.term.for_each_target(|t| hit |= leads_to_new_entry(t));
                hit |= blk.catches.iter().any(|ca| leads_to_new_entry(ca.handler));
                hit && i != entry_i && !is_redirected(i)
            });
            if has_other_pred {
                if let Some(slot) = redirect.get_mut(entry_i) {
                    *slot = c.entry;
                }
            }
            let still_has = redirect.iter().enumerate().any(|(i, r)| r.index() != i);
            if still_has {
                if let Some(&ent_r) = redirect.get(c.entry.index()) {
                    if ent_r != c.entry {
                        c.entry = ent_r;
                        changed = true;
                    }
                }
                for blk in &mut c.blocks {
                    blk.term.for_each_target_mut(|t| {
                        if let Some(&r) = redirect.get(t.index()) {
                            if r != *t {
                                *t = r;
                                changed = true;
                            }
                        }
                    });
                    for catch in &mut blk.catches {
                        if let Some(&r) = redirect.get(catch.handler.index()) {
                            if r != catch.handler {
                                catch.handler = r;
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
    }

    // 1b. Hoist tiny pure-only `Goto(target)` join blocks (1..=4 pure insts, 2..=4 non-catch
    //     `Goto` predecessors, no catches/exception) into their predecessors.
    if changed {
        *indices_clean = false;
    }
    c.ensure_indices(indices_clean, fuel)?;
    for bi in 0..c.blocks.len() {
        fuel.consume(1).ok()?;
        let bid = CanonBlockId(bi as u32);
        if bid == c.entry {
            continue;
        }
        let Some((target, preds)) = c.blocks.get(bi).and_then(|blk| {
            if blk.exception.is_some()
                || !blk.catches.is_empty()
                || blk.insts.is_empty()
                || blk.insts.len() > 4
                || !blk
                    .insts
                    .iter()
                    .all(|i| i.op.is_pure() && i.op.dst().is_some())
            {
                return None;
            }
            match blk.term {
                CanonTerm::Goto(t) if t != bid => Some((t, blk.preds.clone())),
                _ => None,
            }
        }) else {
            continue;
        };
        if preds.len() < 2
            || preds.len() > 4
            || preds.iter().any(|p| {
                p.is_catch
                    || p.block == bid
                    || c.blocks.get(p.block.index()).is_none_or(|pb| {
                        !pb.catches.is_empty() || !matches!(pb.term, CanonTerm::Goto(t) if t == bid)
                    })
            })
        {
            continue;
        }
        // Do not hoist a loop latch / backedge block (`bi` reachable from `target`).
        let mut reaches_bi = false;
        {
            let mut seen_r = vec![false; c.blocks.len()];
            let mut work_r = vec![target.index()];
            if let Some(s) = seen_r.get_mut(target.index()) {
                *s = true;
            }
            while let Some(u) = work_r.pop() {
                fuel.consume(1).ok()?;
                if u == bi {
                    reaches_bi = true;
                    break;
                }
                let Some(ublk) = c.blocks.get(u) else {
                    continue;
                };
                ublk.term.for_each_target(|t| {
                    if let Some(s) = seen_r.get_mut(t.index()) {
                        if !*s {
                            *s = true;
                            work_r.push(t.index());
                        }
                    }
                });
                for ca in &ublk.catches {
                    if let Some(s) = seen_r.get_mut(ca.handler.index()) {
                        if !*s {
                            *s = true;
                            work_r.push(ca.handler.index());
                        }
                    }
                }
            }
        }
        if reaches_bi {
            continue;
        }
        let Some((orig_insts, orig_phis)) = c
            .blocks
            .get_mut(bi)
            .map(|b| (std::mem::take(&mut b.insts), b.phis.clone()))
        else {
            continue;
        };
        let mut new_phis: Vec<CanonPhi> = Vec::with_capacity(orig_insts.len());
        let mut per_pred_vals: Vec<BTreeMap<CanonValueId, CanonOperand>> =
            vec![BTreeMap::new(); preds.len()];
        for (p_idx, p) in preds.iter().enumerate() {
            for ph in &orig_phis {
                if let (Some(arg), Some(pmap)) = (ph.args.get(p_idx), per_pred_vals.get_mut(p_idx))
                {
                    pmap.insert(ph.dst, arg.clone());
                }
            }
            for inst in &orig_insts {
                let Some(orig_dst) = inst.op.dst() else {
                    continue;
                };
                let dst_ty = c.value_types.get(orig_dst.index()).copied().flatten();
                let fresh = c.alloc_val(dst_ty);
                let mut cloned = inst.clone();
                cloned.op.for_each_operand_mut(|op| {
                    if let CanonOperand::Val(v) = op {
                        if let Some(rep) = per_pred_vals.get(p_idx).and_then(|m| m.get(v)) {
                            *op = rep.clone();
                        }
                    }
                });
                set_op_dst(&mut cloned.op, Some(fresh));
                if let Some(pblk) = c.blocks.get_mut(p.block.index()) {
                    pblk.insts.push(cloned);
                }
                if let Some(pmap) = per_pred_vals.get_mut(p_idx) {
                    pmap.insert(orig_dst, CanonOperand::Val(fresh));
                }
            }
        }
        for inst in &orig_insts {
            if let Some(orig_dst) = inst.op.dst() {
                let args: Vec<CanonOperand> = per_pred_vals
                    .iter()
                    .map(|pmap| {
                        pmap.get(&orig_dst)
                            .cloned()
                            .unwrap_or(CanonOperand::Val(orig_dst))
                    })
                    .collect();
                new_phis.push(CanonPhi {
                    dst: orig_dst,
                    args,
                });
            }
        }
        if let Some(blk_m) = c.blocks.get_mut(bi) {
            blk_m.phis.extend(new_phis);
        }
        changed = true;
        *indices_clean = false;
        break;
    }

    // 2. Thread empty OR phi-only `Goto` blocks into `target` (even when `target` has phis and
    //    even when a pred already has another edge to `target`), computing per-edge phi arguments
    //    in exact `rebuild_indices()` order!
    c.ensure_indices(indices_clean, fuel)?;
    let mut uses_for_thread: Option<Vec<u32>> = None;
    for bi in 0..c.blocks.len() {
        fuel.consume(1).ok()?;
        let bid = CanonBlockId(bi as u32);
        if bid == c.entry {
            continue;
        }
        let Some((target, bi_preds, bi_phis)) = c.blocks.get(bi).and_then(|blk| {
            if blk.exception.is_some() || !blk.insts.is_empty() || !blk.catches.is_empty() {
                return None;
            }
            match blk.term {
                CanonTerm::Goto(t) if t != bid => Some((t, blk.preds.clone(), blk.phis.clone())),
                _ => None,
            }
        }) else {
            continue;
        };
        let Some((pos_bi, old_phis, target_pred_len)) =
            c.blocks.get(target.index()).and_then(|tb| {
                if tb.phis.is_empty() {
                    return None;
                }
                let pos = tb
                    .preds
                    .iter()
                    .position(|p| p.block == bid && !p.is_catch)?;
                Some((pos, tb.phis.clone(), tb.preds.len()))
            })
        else {
            continue;
        };
        if bi_preds.is_empty() || bi_preds.iter().any(|p| p.is_catch) {
            continue;
        }
        if !old_phis.iter().all(|p| p.args.len() == target_pred_len) {
            continue;
        }
        if !bi_phis.iter().all(|p| p.args.len() == bi_preds.len()) {
            continue;
        }
        let bi_phis_only_in_target = if bi_phis.is_empty() {
            true
        } else {
            let uses = match &uses_for_thread {
                Some(u) => u,
                None => uses_for_thread.insert(count_uses(c, fuel)?),
            };
            bi_phis.iter().all(|bp| {
                let in_target = old_phis
                    .iter()
                    .filter(
                        |tp| matches!(tp.args.get(pos_bi), Some(CanonOperand::Val(v)) if *v == bp.dst),
                    )
                    .count() as u32;
                in_target > 0 && uses.get(bp.dst.index()).copied().unwrap_or(0) == in_target
            })
        };
        if !bi_phis_only_in_target {
            continue;
        }
        let Some(bi_col) = old_phis
            .iter()
            .map(|phi| phi.args.get(pos_bi).cloned())
            .collect::<Option<Vec<CanonOperand>>>()
        else {
            continue;
        };

        let mut old_cursor = 0usize;
        let mut bi_cursor = 0usize;
        let mut new_cols: Vec<Vec<CanonOperand>> = Vec::new();
        let mut redirected_any = false;
        let mut col_ok = true;
        for (src_i, src_blk) in c.blocks.iter().enumerate() {
            let src_id = CanonBlockId(src_i as u32);
            if src_id == bid {
                old_cursor += 1;
                continue;
            }
            for t in src_blk.term.targets() {
                if t == target {
                    let Some(col) = old_phis
                        .iter()
                        .map(|phi| phi.args.get(old_cursor).cloned())
                        .collect::<Option<Vec<CanonOperand>>>()
                    else {
                        col_ok = false;
                        break;
                    };
                    new_cols.push(col);
                    old_cursor += 1;
                } else if t == bid {
                    let col: Vec<CanonOperand> = bi_col
                        .iter()
                        .map(|op| {
                            if let CanonOperand::Val(v) = op {
                                if let Some(bp) = bi_phis.iter().find(|p| p.dst == *v) {
                                    if let Some(a) = bp.args.get(bi_cursor) {
                                        return a.clone();
                                    }
                                }
                            }
                            op.clone()
                        })
                        .collect();
                    new_cols.push(col);
                    bi_cursor += 1;
                    redirected_any = true;
                }
            }
            if !col_ok {
                break;
            }
            for catch in &src_blk.catches {
                if catch.handler == target {
                    let Some(col) = old_phis
                        .iter()
                        .map(|phi| phi.args.get(old_cursor).cloned())
                        .collect::<Option<Vec<CanonOperand>>>()
                    else {
                        col_ok = false;
                        break;
                    };
                    new_cols.push(col);
                    old_cursor += 1;
                }
            }
            if !col_ok {
                break;
            }
        }
        if !redirected_any || !col_ok {
            continue;
        }
        for (src_i, src_blk) in c.blocks.iter_mut().enumerate() {
            if src_i == bi {
                continue;
            }
            src_blk.term.for_each_target_mut(|t| {
                if *t == bid {
                    *t = target;
                }
            });
        }
        if let Some(blk_m) = c.blocks.get_mut(bi) {
            blk_m.phis.clear();
            blk_m.term = CanonTerm::Return(None);
        }
        c.rebuild_indices_fueled(fuel)?;
        *indices_clean = true;
        let mut new_phis = Vec::with_capacity(old_phis.len());
        for (phi_idx, phi) in old_phis.iter().enumerate() {
            let new_args = new_cols
                .iter()
                .filter_map(|col| col.get(phi_idx).cloned())
                .collect();
            new_phis.push(CanonPhi {
                dst: phi.dst,
                args: new_args,
            });
        }
        if let Some(tblk) = c.blocks.get_mut(target.index()) {
            tblk.phis = new_phis;
        }
        changed = true;
        break;
    }

    // 3. Merge straight-line `b1 -> Goto(b2)` chains completely in one round.
    c.ensure_indices(indices_clean, fuel)?;
    let mut absorbed = vec![false; c.blocks.len()];
    let mut merged_any = false;
    for bi in 0..c.blocks.len() {
        if absorbed.get(bi).copied().unwrap_or(false) {
            continue;
        }
        loop {
            fuel.consume(1).ok()?;
            let Some(CanonTerm::Goto(b2)) = c.blocks.get(bi).map(|b| &b.term) else {
                break;
            };
            let b2 = *b2;
            if b2.index() == bi
                || b2 == c.entry
                || absorbed.get(b2.index()).copied().unwrap_or(true)
            {
                break;
            }
            let Some(b2_blk) = c.blocks.get(b2.index()) else {
                break;
            };
            let b2_ok = b2_blk.preds.len() == 1
                && b2_blk.preds.first()
                    == Some(&CanonPredEdge {
                        block: CanonBlockId(bi as u32),
                        is_catch: false,
                    })
                && b2_blk.phis.is_empty()
                && b2_blk.exception.is_none();
            if !b2_ok {
                break;
            }
            let Some(b1_blk) = c.blocks.get(bi) else {
                break;
            };
            let b1_no_catch = b1_blk.catches.is_empty();
            let b2_no_catch = b2_blk.catches.is_empty();
            let b2_no_throw = !b2_blk.insts.iter().any(|i| i.op.can_throw())
                && !matches!(b2_blk.term, CanonTerm::Throw(_));
            // `b1` has no instruction and `b2` no phi, so what a handler's phi takes along
            // `b2`'s edge is defined at `b1`'s entry too, and the edge moves as it is.
            let b1_empty_adopts_b2_catches = b1_no_catch && b1_blk.insts.is_empty();
            if !((b2_no_catch && (b1_no_catch || b2_no_throw)) || b1_empty_adopts_b2_catches) {
                break;
            }
            let (mut moved_insts, moved_term, moved_term_prov, moved_catches) = {
                let Some(b2_mut) = c.blocks.get_mut(b2.index()) else {
                    break;
                };
                let insts = std::mem::take(&mut b2_mut.insts);
                let term = std::mem::replace(&mut b2_mut.term, CanonTerm::Return(None));
                let prov = b2_mut.term_prov;
                let catches = if b1_empty_adopts_b2_catches {
                    std::mem::take(&mut b2_mut.catches)
                } else {
                    b2_mut.catches.clear();
                    Vec::new()
                };
                b2_mut.preds.clear();
                (insts, term, prov, catches)
            };
            let succs = moved_term.targets();
            let new_b1 = CanonBlockId(bi as u32);
            if let Some(b1_mut) = c.blocks.get_mut(bi) {
                if b1_empty_adopts_b2_catches {
                    b1_mut.catches.clone_from(&moved_catches);
                }
                b1_mut.insts.append(&mut moved_insts);
                b1_mut.term = moved_term;
                b1_mut.term_prov = moved_term_prov;
            }
            if let Some(slot) = absorbed.get_mut(b2.index()) {
                *slot = true;
            }
            // Update `preds` in place on successors/handlers so `preds` stays aligned with `phis`
            // while continuing to merge the rest of the chain!
            for s in succs {
                if let Some(sb) = c.blocks.get_mut(s.index()) {
                    if let Some(p) = sb.preds.iter_mut().find(|p| p.block == b2 && !p.is_catch) {
                        p.block = new_b1;
                    }
                }
            }
            for ca in &moved_catches {
                if let Some(hb) = c.blocks.get_mut(ca.handler.index()) {
                    if let Some(p) = hb.preds.iter_mut().find(|p| p.block == b2 && p.is_catch) {
                        p.block = new_b1;
                    }
                }
            }
            merged_any = true;
            changed = true;
        }
    }
    if merged_any {
        // Re-align successor phis to canonical `rebuild_indices()` predecessor order in O(P log P).
        let mut saved_phis: Vec<(usize, Vec<CanonPredEdge>, Vec<CanonPhi>)> = Vec::new();
        for (si, blk) in c.blocks.iter().enumerate() {
            if !absorbed.get(si).copied().unwrap_or(false) && !blk.phis.is_empty() {
                saved_phis.push((si, blk.preds.clone(), blk.phis.clone()));
            }
        }
        c.rebuild_indices_fueled(fuel)?;
        for (si, old_preds, old_phis) in saved_phis {
            let Some(new_preds) = c.blocks.get(si).map(|b| b.preds.clone()) else {
                continue;
            };
            if old_preds.len() != new_preds.len() {
                continue;
            }
            let mut by_edge: BTreeMap<(CanonBlockId, bool), VecDeque<usize>> = BTreeMap::new();
            for (idx, op) in old_preds.iter().enumerate() {
                fuel.consume(1).ok()?;
                by_edge
                    .entry((op.block, op.is_catch))
                    .or_default()
                    .push_back(idx);
            }
            let mut perm = Vec::with_capacity(new_preds.len());
            for np in &new_preds {
                fuel.consume(1).ok()?;
                if let Some(idx) = by_edge
                    .get_mut(&(np.block, np.is_catch))
                    .and_then(VecDeque::pop_front)
                {
                    perm.push(idx);
                }
            }
            if perm.len() == new_preds.len() {
                if let Some(sb) = c.blocks.get_mut(si) {
                    for (phi_i, phi) in old_phis.iter().enumerate() {
                        if phi.args.len() != old_preds.len() {
                            continue;
                        }
                        if let Some(dst_phi) = sb.phis.get_mut(phi_i) {
                            let mut reordered = Vec::with_capacity(perm.len());
                            let mut ok = true;
                            for &idx in &perm {
                                if let Some(arg) = phi.args.get(idx) {
                                    reordered.push(arg.clone());
                                } else {
                                    ok = false;
                                    break;
                                }
                            }
                            if ok {
                                dst_phi.args = reordered;
                            }
                        }
                    }
                }
            }
        }
    }

    // 4. Prune unreachable blocks and compact block ids.
    if prune_unreachable(c, fuel)? {
        changed = true;
    }
    Some(changed)
}

/// Splits every block of a `try` before each instruction that can throw, as the lifter splits
/// the bytecode: a rule above may have left several in one block (d8's one `filled-new-array`
/// becomes a `new-array` and its stores) where the other side has a block for each. A part with
/// nothing that can throw has no handler. The handlers' phis take along each part's edge what
/// they took along the block's, a value defined at its entry.
fn split_try_blocks(c: &mut CanonIr, fuel: &mut Fuel) -> Option<bool> {
    let n = c.blocks.len();
    let mut cuts: Vec<(usize, Vec<usize>)> = Vec::new();
    for (bi, blk) in c.blocks.iter().enumerate() {
        if blk.catches.is_empty() {
            continue;
        }
        fuel.consume(blk.insts.len() as u64).ok()?;
        let at: Vec<usize> = blk
            .insts
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, inst)| inst.op.can_throw())
            .map(|(i, _)| i)
            .collect();
        if !at.is_empty() {
            cuts.push((bi, at));
        }
    }
    if cuts.is_empty() {
        return Some(false);
    }
    c.rebuild_indices_fueled(fuel)?;
    let old_preds: Vec<Vec<CanonPredEdge>> = c.blocks.iter().map(|b| b.preds.clone()).collect();
    // The block each block was part of.
    let mut origin: Vec<usize> = (0..n).collect();
    for (bi, at) in cuts {
        let Some(blk) = c.blocks.get_mut(bi) else {
            continue;
        };
        let catches = blk.catches.clone();
        let mut parts: Vec<Vec<CanonInst>> = Vec::with_capacity(at.len());
        for &i in at.iter().rev() {
            parts.push(blk.insts.split_off(i));
        }
        parts.reverse();
        let term_prov = blk.term_prov;
        let first_new = CanonBlockId(origin.len() as u32);
        let term = std::mem::replace(&mut blk.term, CanonTerm::Goto(first_new));
        if !blk.insts.iter().any(|inst| inst.op.can_throw()) {
            blk.catches.clear();
        }
        let last = parts.len() - 1;
        for (k, insts) in parts.into_iter().enumerate() {
            let next = CanonBlockId(origin.len() as u32 + 1);
            origin.push(bi);
            c.blocks.push(CanonBlock {
                phis: Vec::new(),
                exception: None,
                insts,
                term: if k == last {
                    term.clone()
                } else {
                    CanonTerm::Goto(next)
                },
                term_prov,
                catches: catches.clone(),
                preds: Vec::new(),
            });
        }
    }
    c.rebuild_indices_fueled(fuel)?;
    // Phi operands follow the edges: the `k`-th edge of its kind out of a part is the `k`-th of
    // that kind out of the block it was cut from.
    for (bi, old) in old_preds.iter().enumerate() {
        let Some(blk) = c.blocks.get_mut(bi) else {
            continue;
        };
        if blk.phis.is_empty() {
            continue;
        }
        fuel.consume(blk.preds.len() as u64).ok()?;
        let mut slots_of: BTreeMap<(usize, bool), Vec<usize>> = BTreeMap::new();
        for (slot, p) in old.iter().enumerate() {
            let key = (p.block.index(), p.is_catch);
            slots_of.entry(key).or_default().push(slot);
        }
        let mut taken: BTreeMap<(usize, bool), usize> = BTreeMap::new();
        let mut from: Vec<usize> = Vec::with_capacity(blk.preds.len());
        for p in &blk.preds {
            let k = taken.entry((p.block.index(), p.is_catch)).or_default();
            let was = origin.get(p.block.index()).copied()?;
            from.push(slots_of.get(&(was, p.is_catch))?.get(*k).copied()?);
            *k += 1;
        }
        for phi in &mut blk.phis {
            phi.args = from
                .iter()
                .map(|&slot| phi.args.get(slot).cloned())
                .collect::<Option<_>>()?;
        }
    }
    Some(true)
}

fn prune_unreachable(c: &mut CanonIr, fuel: &mut Fuel) -> Option<bool> {
    let n = c.blocks.len();
    let mut reach = vec![false; n];
    let mut q = VecDeque::new();
    if let Some(slot) = reach.get_mut(c.entry.index()) {
        *slot = true;
        q.push_back(c.entry);
    }
    while let Some(b) = q.pop_front() {
        fuel.consume(1).ok()?;
        let Some(blk) = c.blocks.get(b.index()) else {
            continue;
        };
        blk.term.for_each_target(|t| {
            if let Some(slot) = reach.get_mut(t.index()) {
                if !*slot {
                    *slot = true;
                    q.push_back(t);
                }
            }
        });
        for catch in &blk.catches {
            if let Some(slot) = reach.get_mut(catch.handler.index()) {
                if !*slot {
                    *slot = true;
                    q.push_back(catch.handler);
                }
            }
        }
    }
    if reach.iter().all(|&r| r) {
        return Some(false);
    }
    let mut remap: Vec<Option<CanonBlockId>> = vec![None; n];
    let mut new_blocks = Vec::new();
    for (i, blk) in c.blocks.drain(..).enumerate() {
        if reach.get(i).copied().unwrap_or(false) {
            if let Some(slot) = remap.get_mut(i) {
                *slot = Some(CanonBlockId(new_blocks.len() as u32));
            }
            new_blocks.push(blk);
        }
    }
    // Trim phi args for dropped predecessors before remapping targets.
    for blk in &mut new_blocks {
        let keep: Vec<bool> = blk
            .preds
            .iter()
            .map(|p| reach.get(p.block.index()).copied().unwrap_or(false))
            .collect();
        if keep.iter().any(|&k| !k) {
            for phi in &mut blk.phis {
                let old = std::mem::take(&mut phi.args);
                phi.args = old
                    .into_iter()
                    .zip(keep.iter().copied())
                    .filter_map(|(a, k)| k.then_some(a))
                    .collect();
            }
        }
        blk.term.for_each_target_mut(|t| {
            if let Some(nt) = remap.get(t.index()).copied().flatten() {
                *t = nt;
            }
        });
        for catch in &mut blk.catches {
            if let Some(nh) = remap.get(catch.handler.index()).copied().flatten() {
                catch.handler = nh;
            }
        }
    }
    if let Some(ne) = remap.get(c.entry.index()).copied().flatten() {
        c.entry = ne;
    }
    c.blocks = new_blocks;
    c.rebuild_indices_fueled(fuel)?;
    Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ir::{IrBuilder, MethodMeta};
    use dexrs_model::CodeUnit;

    fn empty_program() -> Program<'static> {
        let mut p = Program::new();
        p.finish().unwrap();
        p
    }

    #[test]
    fn float_pred_negation_preserves_nan_and_rejects_complementary_relation() {
        // `cmpl < 0` is `!(a >= b)` (LT | NAN), `cmpg < 0` is `a < b` (LT).
        let (k1, p_lt) = FloatPred::from_cmp(CmpOp::CmpgFloat, Cond::Lt, 0).unwrap();
        let (k2, p_ge) = FloatPred::from_cmp(CmpOp::CmplFloat, Cond::Ge, 0).unwrap();
        let (_, p_not_lt) = FloatPred::from_cmp(CmpOp::CmpgFloat, Cond::Ge, 0).unwrap();
        assert_eq!(k1, FloatKind::Float);
        assert_eq!(k2, FloatKind::Float);
        // Exact negation of `a < b` is `!(a < b)` (`cmpg >= 0`), NOT `a >= b` (`cmpl >= 0`)!
        assert_eq!(p_lt.negated_exact(), p_not_lt);
        assert_ne!(p_lt.negated_exact(), p_ge);
        assert!(p_not_lt.on_nan());
        assert!(!p_ge.on_nan());
        assert!(!p_lt.on_nan());
    }

    #[test]
    fn arithmetic_canonicalises_sub_const_and_commutes_const_to_right() {
        let prog = empty_program();
        let mut b = IrBuilder::new(MethodId(0), MethodMeta::default());
        let e = b.new_block(CodeUnit(0));
        b.set_entry(e);
        let p = b.new_param(TypeHint::Int32);
        let k5 = b.new_value(TypeHint::Int32);
        b.push_inst(
            e,
            Op::Const {
                dst: k5,
                value: ConstValue::I32(5),
            },
            CodeUnit(0),
        );
        let sub = b.new_value(TypeHint::Int32);
        b.push_inst(
            e,
            Op::Binary {
                dst: sub,
                op: BinOp::Sub,
                kind: NumKind::Int,
                lhs: p,
                rhs: k5,
            },
            CodeUnit(1),
        );
        let add = b.new_value(TypeHint::Int32);
        b.push_inst(
            e,
            Op::Binary {
                dst: add,
                op: BinOp::Add,
                kind: NumKind::Int,
                lhs: k5,
                rhs: sub,
            },
            CodeUnit(2),
        );
        b.set_term(e, Terminator::Return(Some(add)), Some(CodeUnit(3)));
        let ir = b.finish().unwrap();

        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let mut fuel = Fuel::new(10_000);
        let c = canonicalise(&ir, &ctx, &mut fuel).unwrap();
        assert_eq!(c.blocks.len(), 1);
        assert_eq!(c.blocks[0].insts.len(), 2);
        // `p - 5` became `p + (-5)`.
        assert!(matches!(
            c.blocks[0].insts[0].op,
            CanonOp::Binary {
                op: BinOp::Add,
                kind: NumKind::Int,
                lhs: CanonOperand::Val(_),
                rhs: CanonOperand::Const(CanonConst::I32(-5)),
                ..
            }
        ));
        // `5 + sub` became `sub + 5`.
        assert!(matches!(
            c.blocks[0].insts[1].op,
            CanonOp::Binary {
                op: BinOp::Add,
                kind: NumKind::Int,
                lhs: CanonOperand::Val(_),
                rhs: CanonOperand::Const(CanonConst::I32(5)),
                ..
            }
        ));
    }

    #[test]
    fn non_commutative_sub_does_not_swap_const_on_left() {
        let prog = empty_program();
        let mut b = IrBuilder::new(MethodId(0), MethodMeta::default());
        let e = b.new_block(CodeUnit(0));
        b.set_entry(e);
        let p = b.new_param(TypeHint::Int32);
        let k5 = b.new_value(TypeHint::Int32);
        b.push_inst(
            e,
            Op::Const {
                dst: k5,
                value: ConstValue::I32(5),
            },
            CodeUnit(0),
        );
        let rsub = b.new_value(TypeHint::Int32);
        b.push_inst(
            e,
            Op::Binary {
                dst: rsub,
                op: BinOp::Sub,
                kind: NumKind::Int,
                lhs: k5,
                rhs: p,
            },
            CodeUnit(1),
        );
        b.set_term(e, Terminator::Return(Some(rsub)), Some(CodeUnit(2)));
        let ir = b.finish().unwrap();

        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let mut fuel = Fuel::new(10_000);
        let c = canonicalise(&ir, &ctx, &mut fuel).unwrap();
        assert!(matches!(
            c.blocks[0].insts[0].op,
            CanonOp::Binary {
                op: BinOp::Sub,
                kind: NumKind::Int,
                lhs: CanonOperand::Const(CanonConst::I32(5)),
                rhs: CanonOperand::Val(_),
                ..
            }
        ));
    }

    #[test]
    fn if_chain_collapses_into_switch() {
        let prog = empty_program();
        let mut b = IrBuilder::new(MethodId(0), MethodMeta::default());
        let b0 = b.new_block(CodeUnit(0));
        let b1 = b.new_block(CodeUnit(1));
        let t1 = b.new_block(CodeUnit(2));
        let t2 = b.new_block(CodeUnit(3));
        let def = b.new_block(CodeUnit(4));
        b.set_entry(b0);
        let p = b.new_param(TypeHint::Int32);
        let c1 = b.new_value(TypeHint::Int32);
        b.push_inst(
            b0,
            Op::Const {
                dst: c1,
                value: ConstValue::I32(10),
            },
            CodeUnit(0),
        );
        let c2 = b.new_value(TypeHint::Int32);
        b.push_inst(
            b0,
            Op::Const {
                dst: c2,
                value: ConstValue::I32(20),
            },
            CodeUnit(0),
        );
        let r1 = b.new_value(TypeHint::Int32);
        b.push_inst(
            t1,
            Op::Const {
                dst: r1,
                value: ConstValue::I32(1),
            },
            CodeUnit(2),
        );
        let r2 = b.new_value(TypeHint::Int32);
        b.push_inst(
            t2,
            Op::Const {
                dst: r2,
                value: ConstValue::I32(2),
            },
            CodeUnit(3),
        );
        let r0 = b.new_value(TypeHint::Int32);
        b.push_inst(
            def,
            Op::Const {
                dst: r0,
                value: ConstValue::I32(0),
            },
            CodeUnit(4),
        );
        b.set_term(
            b0,
            Terminator::If {
                cond: Cond::Eq,
                lhs: p,
                rhs: Some(c1),
                then_: t1,
                else_: b1,
            },
            Some(CodeUnit(0)),
        );
        b.set_term(
            b1,
            Terminator::If {
                cond: Cond::Eq,
                lhs: p,
                rhs: Some(c2),
                then_: t2,
                else_: def,
            },
            Some(CodeUnit(1)),
        );
        b.set_term(t1, Terminator::Return(Some(r1)), Some(CodeUnit(2)));
        b.set_term(t2, Terminator::Return(Some(r2)), Some(CodeUnit(3)));
        b.set_term(def, Terminator::Return(Some(r0)), Some(CodeUnit(4)));
        let ir = b.finish().unwrap();

        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let mut fuel = Fuel::new(10_000);
        let c = canonicalise(&ir, &ctx, &mut fuel).unwrap();
        assert!(matches!(
            &c.blocks[c.entry.index()].term,
            CanonTerm::Switch { cases, .. } if cases.len() == 2 && cases.contains_key(&10) && cases.contains_key(&20)
        ));
    }

    #[test]
    fn check_cast_with_unknown_subtype_is_kept_negative_test() {
        let mut p = Program::new();
        p.finish().unwrap();
        // `TypeId(999)` is unknown -> `is_subtype` answers `Unknown` -> cast must NOT be removed!
        let mut b = IrBuilder::new(MethodId(0), MethodMeta::default());
        let e = b.new_block(CodeUnit(0));
        b.set_entry(e);
        let arg = b.new_param(TypeHint::Ref);
        let cast = b.new_value(TypeHint::Exact(TypeId(999)));
        b.push_inst(
            e,
            Op::CheckCast {
                dst: cast,
                obj: arg,
                ty: TypeId(999),
            },
            CodeUnit(0),
        );
        b.set_term(e, Terminator::Return(Some(cast)), Some(CodeUnit(1)));
        let ir = b.finish().unwrap();

        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &p,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: Some(&[Some(TypeId(888)), Some(TypeId(999))]),
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let mut fuel = Fuel::new(10_000);
        let c = canonicalise(&ir, &ctx, &mut fuel).unwrap();
        assert_eq!(c.blocks[0].insts.len(), 1);
        assert!(matches!(c.blocks[0].insts[0].op, CanonOp::CheckCast { .. }));
    }

    #[test]
    fn null_check_separated_by_call_is_kept_negative_test() {
        let prog = empty_program();
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0)],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    CanonInst {
                        op: CanonOp::NullCheck {
                            obj: CanonOperand::Val(CanonValueId(0)),
                        },
                        prov: "b0@0".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Static,
                            target: CanonMethod::Raw(MethodId(1)),
                            args: vec![],
                        },
                        prov: "b0@1".into(),
                    },
                    CanonInst {
                        op: CanonOp::ArrayLength {
                            dst: CanonValueId(1),
                            array: CanonOperand::Val(CanonValueId(0)),
                        },
                        prov: "b0@2".into(),
                    },
                ],
                term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
                term_prov: "b0@3".into(),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 2,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![None, None],
        };
        c.rebuild_indices();
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let mut fuel = Fuel::new(10_000);
        let cache = CanonCache::new(ctx.program);
        canonicalise_null_checks(&mut c, &ctx, &cache, &mut false, &mut fuel).unwrap();
        assert_eq!(c.blocks[0].insts.len(), 3);
        assert!(matches!(c.blocks[0].insts[0].op, CanonOp::NullCheck { .. }));
    }

    #[test]
    fn non_jdk_value_of_is_not_treated_as_pure_and_kept_by_dce() {
        let prog = empty_program();
        // Custom external `com.example.Counter.valueOf(I)Ljava/lang/Integer;` has
        // `is_std_box_value_of: false` -> `can_throw() == true` -> must NOT be removed by DCE.
        let custom_op = CanonOp::Invoke {
            dst: Some(CanonValueId(1)),
            kind: CanonInvokeKind::Static,
            target: CanonMethod::External {
                class: TypeId(99),
                name: "valueOf".into(),
                desc: "(I)Ljava/lang/Integer;".into(),
                is_std_box_value_of: false,
            },
            args: vec![CanonOperand::Const(CanonConst::I32(1))],
        };
        assert!(custom_op.can_throw());
        assert!(!custom_op.is_pure());

        let std_box_op = CanonOp::Invoke {
            dst: Some(CanonValueId(2)),
            kind: CanonInvokeKind::Static,
            target: CanonMethod::External {
                class: TypeId(100),
                name: "valueOf".into(),
                desc: "(I)Ljava/lang/Integer;".into(),
                is_std_box_value_of: true,
            },
            args: vec![CanonOperand::Const(CanonConst::I32(1))],
        };
        assert!(!std_box_op.can_throw());
        assert!(std_box_op.is_pure());

        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    CanonInst {
                        op: custom_op,
                        prov: "b0@0".into(),
                    },
                    CanonInst {
                        op: std_box_op,
                        prov: "b0@1".into(),
                    },
                ],
                term: CanonTerm::Return(None),
                term_prov: "b0@2".into(),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 3,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![None; 3],
        };
        c.rebuild_indices();
        let mut fuel = Fuel::new(10_000);
        eliminate_dead_code(&mut c, &mut fuel).unwrap();
        // Unused `std_box_op` is removed, while `custom_op` is preserved!
        assert_eq!(c.blocks[0].insts.len(), 1);
        assert!(matches!(
            &c.blocks[0].insts[0].op,
            CanonOp::Invoke {
                target: CanonMethod::External {
                    is_std_box_value_of: false,
                    ..
                },
                ..
            }
        ));
        let _ = prog;
    }

    #[test]
    fn program_key_distinguishes_instances_and_clear_canon_cache_resets_tls() {
        let mut p1 = Program::new();
        let k1_pre = ProgramKey::of(&p1);
        p1.finish().unwrap();
        let k1_post = ProgramKey::of(&p1);
        assert_ne!(k1_pre, k1_post);

        let mut p2 = Program::new();
        p2.finish().unwrap();
        assert_ne!(k1_post, ProgramKey::of(&p2));

        let fw = dexrs_decompile::embedded_framework().expect("embedded framework");
        let mut p3 = Program::new();
        let k3_no_fw = ProgramKey::of(&p3);
        p3.set_framework(&fw).unwrap();
        let k3_fw = ProgramKey::of(&p3);
        assert_ne!(k3_no_fw, k3_fw);

        with_canon_cache(&p1, |cache| {
            let _ = cache.resolve_field_id(&p1, FieldId(0));
            assert_eq!(cache.fields.borrow().len(), 1);
        });
        clear_canon_cache();
        with_canon_cache(&p1, |cache| {
            assert_eq!(cache.fields.borrow().len(), 0);
        });
    }

    #[test]
    fn empty_and_oob_method_ir_returns_invalid_ir_error_without_panic() {
        let prog = empty_program();
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: true,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let empty_ir = MethodIr {
            method: MethodId(0),
            meta: MethodMeta::default(),
            entry: BlockId(0),
            blocks: Vec::new(),
            insts: Vec::new(),
            values: Vec::new(),
            operands: Vec::new(),
            params: vec![ValueId(0)],
            switch_tables: Vec::new(),
            array_data: Vec::new(),
            texts: Vec::new(),
            externs: Vec::new(),
            extern_fields: Vec::new(),
            local_bindings: Vec::new(),
            locals_ended: 0,
        };
        let mut fuel = Fuel::new(10_000);
        assert!(matches!(
            canonicalise(&empty_ir, &ctx, &mut fuel),
            Err(CanonError::InvalidIr(_))
        ));
    }

    #[test]
    fn trim_handler_phis_keeps_preds_aligned_across_multiple_dropped_blocks() {
        let prog = empty_program();
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        // b0 (non-throwing, catch -> b3), b1 (non-throwing, catch -> b3), b2 (throwing, catch -> b3)
        // b3 (handler): phi [10, 20, 30]; return phi
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0)],
            blocks: vec![
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::Goto(CanonBlockId(1)),
                    term_prov: "b0".into(),
                    catches: vec![CanonCatch {
                        ty: None,
                        handler: CanonBlockId(3),
                    }],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::Goto(CanonBlockId(2)),
                    term_prov: "b1".into(),
                    catches: vec![CanonCatch {
                        ty: None,
                        handler: CanonBlockId(3),
                    }],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::ArrayLength {
                            dst: CanonValueId(1),
                            array: CanonOperand::Val(CanonValueId(0)),
                        },
                        prov: "b2".into(),
                    }],
                    term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
                    term_prov: "b2".into(),
                    catches: vec![CanonCatch {
                        ty: None,
                        handler: CanonBlockId(3),
                    }],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![CanonPhi {
                        dst: CanonValueId(2),
                        args: vec![
                            CanonOperand::Const(CanonConst::I32(10)),
                            CanonOperand::Const(CanonConst::I32(20)),
                            CanonOperand::Const(CanonConst::I32(30)),
                        ],
                    }],
                    exception: Some(CanonValueId(3)),
                    insts: vec![],
                    term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(2)))),
                    term_prov: "b3".into(),
                    catches: vec![],
                    preds: vec![],
                },
            ],
            value_count: 4,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![None; 4],
        };
        c.rebuild_indices();
        let mut fuel = Fuel::new(10_000);
        canonicalise_catches_and_monitors(&mut c, &ctx, &mut false, &mut fuel).unwrap();
        // Only b2's catch remains, so handler b3 must have preds=[b2] and phi.args=[30]!
        assert_eq!(c.blocks[3].preds.len(), 1);
        assert_eq!(c.blocks[3].preds[0].block, CanonBlockId(2));
        assert_eq!(
            c.blocks[3].phis[0].args,
            vec![CanonOperand::Const(CanonConst::I32(30))]
        );
    }

    #[test]
    fn simplify_cfg_merges_long_chain_in_one_round_and_handles_empty_goto_cycle() {
        // 1. 100-block straight-line chain merges into 1 block in a single `simplify_cfg` pass.
        let mut blocks = Vec::new();
        for i in 0..100u32 {
            blocks.push(CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![CanonInst {
                    op: CanonOp::NullCheck {
                        obj: CanonOperand::Val(CanonValueId(0)),
                    },
                    prov: CanonProv::BlockAt(BlockId(i), CodeUnit(0)),
                }],
                term: if i + 1 < 100 {
                    CanonTerm::Goto(CanonBlockId(i + 1))
                } else {
                    CanonTerm::Return(None)
                },
                term_prov: CanonProv::BlockAt(BlockId(i), CodeUnit(1)),
                catches: vec![],
                preds: vec![],
            });
        }
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0)],
            blocks,
            value_count: 1,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![None],
        };
        c.rebuild_indices();
        let mut fuel = Fuel::new(100_000);
        simplify_cfg(&mut c, &mut false, &mut fuel).unwrap();
        assert_eq!(c.blocks.len(), 1);
        assert_eq!(c.blocks[0].insts.len(), 100);

        // 2. Empty `Goto` cycle (`while (true) {}`) terminates in O(B) with tight fuel.
        let mut cyc = CanonIr {
            entry: CanonBlockId(0),
            params: vec![],
            blocks: vec![
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::Goto(CanonBlockId(1)),
                    term_prov: "b0".into(),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::Goto(CanonBlockId(0)),
                    term_prov: "b1".into(),
                    catches: vec![],
                    preds: vec![],
                },
            ],
            value_count: 0,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![],
        };
        cyc.rebuild_indices();
        let mut fuel2 = Fuel::new(10_000);
        assert!(simplify_cfg(&mut cyc, &mut false, &mut fuel2).is_some());
    }

    #[test]
    fn try_blocks_split_before_each_throwing_instruction() {
        let check = |v: u32| CanonInst {
            op: CanonOp::NullCheck {
                obj: CanonOperand::Val(CanonValueId(v)),
            },
            prov: "c".into(),
        };
        let block = |insts, phis, exception, catches, term| CanonBlock {
            phis,
            exception,
            insts,
            term,
            term_prov: "t".into(),
            catches,
            preds: vec![],
        };
        let handler = vec![CanonCatch {
            ty: None,
            handler: CanonBlockId(2),
        }];
        // `try { b0: check v0; b1: check v0, check v1 } catch { b2: phi(v0, v1) }`.
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![
                block(
                    vec![check(0)],
                    vec![],
                    None,
                    handler.clone(),
                    CanonTerm::Goto(CanonBlockId(1)),
                ),
                block(
                    vec![check(0), check(1)],
                    vec![],
                    None,
                    handler.clone(),
                    CanonTerm::Return(None),
                ),
                block(
                    vec![],
                    vec![CanonPhi {
                        dst: CanonValueId(3),
                        args: vec![
                            CanonOperand::Val(CanonValueId(0)),
                            CanonOperand::Val(CanonValueId(1)),
                        ],
                    }],
                    Some(CanonValueId(2)),
                    vec![],
                    CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(3)))),
                ),
            ],
            value_count: 4,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![None; 4],
        };
        let mut fuel = Fuel::new(10_000);
        assert_eq!(split_try_blocks(&mut c, &mut fuel), Some(true));
        assert_eq!(split_try_blocks(&mut c, &mut fuel), Some(false));
        assert_eq!(c.blocks.len(), 4);
        assert!(c.blocks.iter().all(|b| b.insts.len() <= 1));
        assert_eq!(c.blocks[3].catches, handler);
        assert_eq!(c.blocks[1].term, CanonTerm::Goto(CanonBlockId(3)));
        // Both parts of `b1` hand the handler what `b1` handed it.
        let args: Vec<_> = (c.blocks[2].preds.iter().map(|p| p.block.0))
            .zip(c.blocks[2].phis[0].args.iter().cloned())
            .collect();
        let val = |v: u32| CanonOperand::Val(CanonValueId(v));
        assert_eq!(args, [(0, val(0)), (1, val(1)), (3, val(1))]);
    }

    #[test]
    fn non_null_dataflow_is_fueled_and_fast_on_long_chain() {
        let prog = empty_program();
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let n = 400u32;
        let mut blocks = Vec::with_capacity(n as usize + 1);
        for i in 0..n {
            blocks.push(CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![CanonInst {
                    op: CanonOp::NewInstance {
                        dst: CanonValueId(i + 1),
                        ty: TypeId(1),
                    },
                    prov: CanonProv::BlockAt(BlockId(i), CodeUnit(0)),
                }],
                term: CanonTerm::Goto(CanonBlockId(i + 1)),
                term_prov: CanonProv::BlockAt(BlockId(i), CodeUnit(1)),
                catches: vec![],
                preds: vec![],
            });
        }
        blocks.push(CanonBlock {
            phis: vec![],
            exception: None,
            insts: vec![],
            term: CanonTerm::Return(None),
            term_prov: "end".into(),
            catches: vec![],
            preds: vec![],
        });
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0)],
            blocks,
            value_count: n as usize + 1,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![None; n as usize + 1],
        };
        c.rebuild_indices();
        // Tight fuel trips cleanly.
        let cache = CanonCache::new(ctx.program);
        let mut tight = Fuel::new(50);
        assert!(canonicalise_conditions(&mut c, &ctx, &cache, &mut false, &mut tight).is_none());
        // Ample fuel finishes cleanly without O(B^2) allocation.
        let mut ample = Fuel::new(100_000);
        assert!(canonicalise_conditions(&mut c, &ctx, &cache, &mut false, &mut ample).is_some());
    }

    #[test]
    fn expand_array_ops_does_not_sink_object_put_with_unproven_type_past_call() {
        let fw = dexrs_decompile::embedded_framework().expect("embedded framework");
        let mut prog = Program::new();
        prog.set_framework(&fw).unwrap();
        prog.finish().unwrap();
        let str_arr_ty = prog
            .symbols()
            .lookup_type("[Ljava/lang/String;")
            .unwrap_or_else(|| prog.throwable_type());
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        // `v1 = new [Ljava/lang/String;[2]; v1[0] = p0 (unknown type); sideEffect(); v1[1] = "ok";`
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0)],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    CanonInst {
                        op: CanonOp::NewArray {
                            dst: CanonValueId(1),
                            ty: str_arr_ty,
                            len: CanonOperand::Const(CanonConst::I32(2)),
                        },
                        prov: "new".into(),
                    },
                    CanonInst {
                        op: CanonOp::ArrayPut {
                            kind: ElemKind::Object,
                            array: CanonOperand::Val(CanonValueId(1)),
                            index: CanonOperand::Const(CanonConst::I32(0)),
                            value: CanonOperand::Val(CanonValueId(0)),
                        },
                        prov: "put0".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Static,
                            target: CanonMethod::Raw(MethodId(5)),
                            args: vec![],
                        },
                        prov: "call".into(),
                    },
                ],
                term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
                term_prov: "ret".into(),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 2,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![None, Some(str_arr_ty)],
        };
        c.rebuild_indices();
        let mut fuel = Fuel::new(10_000);
        let cache = CanonCache::new(ctx.program);
        let changed = expand_array_ops(&mut c, &ctx, &cache, &mut fuel).unwrap();
        assert!(!changed);
        // `put0` must remain BEFORE `call` (ArrayStoreException exactness)!
        assert!(matches!(c.blocks[0].insts[1].op, CanonOp::ArrayPut { .. }));
        assert!(matches!(c.blocks[0].insts[2].op, CanonOp::Invoke { .. }));
    }

    #[test]
    fn constants_rule_3_4_and_shadowed_catch_rule_3_13_and_monitor_rule_3_12() {
        let prog = empty_program();
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        // §3.4: Text constant inlined to `CanonConst::Str`.
        let mut b = IrBuilder::new(MethodId(0), MethodMeta::default());
        let e = b.new_block(CodeUnit(0));
        b.set_entry(e);
        let tid = b.add_text(vec![u16::from(b'h'), u16::from(b'i')]);
        let v = b.new_value(TypeHint::Ref);
        b.push_inst(
            e,
            Op::Const {
                dst: v,
                value: ConstValue::Text(tid),
            },
            CodeUnit(0),
        );
        b.set_term(e, Terminator::Return(Some(v)), Some(CodeUnit(1)));
        let ir = b.finish().unwrap();
        let mut fuel = Fuel::new(10_000);
        let c = canonicalise(&ir, &ctx, &mut fuel).unwrap();
        assert!(c.blocks[0].insts.is_empty());
        assert_eq!(
            c.blocks[0].term,
            CanonTerm::Return(Some(CanonOperand::Const(CanonConst::Str(Rc::from([
                b'h' as u16,
                b'i' as u16,
            ])))))
        );

        // §3.13: shadowed catch after catch-all is dropped.
        let mut c2 = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0)],
            blocks: vec![
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::ArrayLength {
                            dst: CanonValueId(1),
                            array: CanonOperand::Val(CanonValueId(0)),
                        },
                        prov: "len".into(),
                    }],
                    term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
                    term_prov: "ret".into(),
                    catches: vec![
                        CanonCatch {
                            ty: None,
                            handler: CanonBlockId(1),
                        },
                        CanonCatch {
                            ty: Some(TypeId(5)),
                            handler: CanonBlockId(2),
                        },
                    ],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: Some(CanonValueId(2)),
                    insts: vec![],
                    term: CanonTerm::Return(Some(CanonOperand::Const(CanonConst::I32(0)))),
                    term_prov: "h1".into(),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: Some(CanonValueId(3)),
                    insts: vec![],
                    term: CanonTerm::Return(Some(CanonOperand::Const(CanonConst::I32(1)))),
                    term_prov: "h2".into(),
                    catches: vec![],
                    preds: vec![],
                },
            ],
            value_count: 4,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![None; 4],
        };
        c2.rebuild_indices();
        canonicalise_catches_and_monitors(&mut c2, &ctx, &mut false, &mut fuel).unwrap();
        assert_eq!(c2.blocks[0].catches.len(), 1);
        assert_eq!(c2.blocks[0].catches[0].handler, CanonBlockId(1));

        // §3.12: guarded MonitorExit catch cleared when monitor handler releases same lock.
        let mut c3 = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0)],
            blocks: vec![
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::MonitorExit {
                            obj: CanonOperand::Val(CanonValueId(0)),
                        },
                        prov: "exit".into(),
                    }],
                    term: CanonTerm::Return(None),
                    term_prov: "ret".into(),
                    catches: vec![CanonCatch {
                        ty: None,
                        handler: CanonBlockId(1),
                    }],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: Some(CanonValueId(1)),
                    insts: vec![CanonInst {
                        op: CanonOp::MonitorExit {
                            obj: CanonOperand::Val(CanonValueId(0)),
                        },
                        prov: "hexit".into(),
                    }],
                    term: CanonTerm::Throw(CanonOperand::Val(CanonValueId(1))),
                    term_prov: "hthrow".into(),
                    catches: vec![],
                    preds: vec![],
                },
            ],
            value_count: 2,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![None; 2],
        };
        c3.rebuild_indices();
        canonicalise_catches_and_monitors(&mut c3, &ctx, &mut false, &mut fuel).unwrap();
        assert!(c3.blocks[0].catches.is_empty());
    }

    #[test]
    fn string_builder_step4_does_not_sink_append_string_buffer_and_step5_does_not_fuse_param_sb() {
        let fw = dexrs_decompile::embedded_framework().expect("embedded framework");
        let mut prog = Program::new();
        prog.set_framework(&fw).unwrap();
        prog.finish().unwrap();
        let sb_ty = prog
            .symbols()
            .lookup_type("Ljava/lang/StringBuilder;")
            .unwrap();
        let sbuf_ty = prog
            .symbols()
            .lookup_type("Ljava/lang/StringBuffer;")
            .unwrap();
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };

        // 1. Step 4 must NOT sink `sb.append(StringBuffer)(p0)` past `p0.append("X")`!
        let mut c1 = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0)],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    CanonInst {
                        op: CanonOp::NewInstance {
                            dst: CanonValueId(1),
                            ty: sb_ty,
                        },
                        prov: "new".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target: CanonMethod::External {
                                class: sb_ty,
                                name: "<init>".into(),
                                desc: "()V".into(),
                                is_std_box_value_of: false,
                            },
                            args: vec![CanonOperand::Val(CanonValueId(1))],
                        },
                        prov: "init".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Virtual,
                            target: CanonMethod::External {
                                class: sb_ty,
                                name: "append".into(),
                                desc: "(Ljava/lang/StringBuffer;)Ljava/lang/StringBuilder;".into(),
                                is_std_box_value_of: false,
                            },
                            args: vec![
                                CanonOperand::Val(CanonValueId(1)),
                                CanonOperand::Val(CanonValueId(0)),
                            ],
                        },
                        prov: "app_buf".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Virtual,
                            target: CanonMethod::External {
                                class: sbuf_ty,
                                name: "append".into(),
                                desc: "(Ljava/lang/String;)Ljava/lang/StringBuffer;".into(),
                                is_std_box_value_of: false,
                            },
                            args: vec![
                                CanonOperand::Val(CanonValueId(0)),
                                CanonOperand::Const(CanonConst::Str(Rc::from([u16::from(b'X')]))),
                            ],
                        },
                        prov: "mutate_buf".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: Some(CanonValueId(2)),
                            kind: CanonInvokeKind::Virtual,
                            target: CanonMethod::External {
                                class: sb_ty,
                                name: "toString".into(),
                                desc: "()Ljava/lang/String;".into(),
                                is_std_box_value_of: false,
                            },
                            args: vec![CanonOperand::Val(CanonValueId(1))],
                        },
                        prov: "tostr".into(),
                    },
                ],
                term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(2)))),
                term_prov: "ret".into(),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 3,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(sbuf_ty), Some(sb_ty), None],
        };
        c1.rebuild_indices();
        let mut fuel = Fuel::new(100_000);
        let cache = CanonCache::new(ctx.program);
        canonicalise_string_builders(&mut c1, &ctx, &cache, &mut fuel).unwrap();
        // `app_buf` must remain BEFORE `mutate_buf`!
        let pos_app = c1.blocks[0]
            .insts
            .iter()
            .position(|i| i.prov == CanonProv::Static("app_buf"))
            .unwrap();
        let pos_mut = c1.blocks[0]
            .insts
            .iter()
            .position(|i| i.prov == CanonProv::Static("mutate_buf"))
            .unwrap();
        assert!(
            pos_app < pos_mut,
            "append(StringBuffer) must not be sunk past StringBuffer mutation"
        );

        // 2. Step 5 must NOT fuse parameter `sb1.toString()` into a fresh `sb2`!
        let mut c2 = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: Some(CanonValueId(2)),
                            kind: CanonInvokeKind::Virtual,
                            target: CanonMethod::External {
                                class: sb_ty,
                                name: "toString".into(),
                                desc: "()Ljava/lang/String;".into(),
                                is_std_box_value_of: false,
                            },
                            args: vec![CanonOperand::Val(CanonValueId(0))],
                        },
                        prov: "sb1_tostr".into(),
                    },
                    CanonInst {
                        op: CanonOp::NewInstance {
                            dst: CanonValueId(3),
                            ty: sb_ty,
                        },
                        prov: "new_sb2".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target: CanonMethod::External {
                                class: sb_ty,
                                name: "<init>".into(),
                                desc: "()V".into(),
                                is_std_box_value_of: false,
                            },
                            args: vec![CanonOperand::Val(CanonValueId(3))],
                        },
                        prov: "init_sb2".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Virtual,
                            target: CanonMethod::External {
                                class: sb_ty,
                                name: "append".into(),
                                desc: "(Ljava/lang/String;)Ljava/lang/StringBuilder;".into(),
                                is_std_box_value_of: false,
                            },
                            args: vec![
                                CanonOperand::Val(CanonValueId(3)),
                                CanonOperand::Val(CanonValueId(2)),
                            ],
                        },
                        prov: "app_s1".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Virtual,
                            target: CanonMethod::External {
                                class: sb_ty,
                                name: "append".into(),
                                desc: "(Ljava/lang/String;)Ljava/lang/StringBuilder;".into(),
                                is_std_box_value_of: false,
                            },
                            args: vec![
                                CanonOperand::Val(CanonValueId(3)),
                                CanonOperand::Val(CanonValueId(1)),
                            ],
                        },
                        prov: "app_extra".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: Some(CanonValueId(4)),
                            kind: CanonInvokeKind::Virtual,
                            target: CanonMethod::External {
                                class: sb_ty,
                                name: "toString".into(),
                                desc: "()Ljava/lang/String;".into(),
                                is_std_box_value_of: false,
                            },
                            args: vec![CanonOperand::Val(CanonValueId(3))],
                        },
                        prov: "sb2_tostr".into(),
                    },
                ],
                term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(4)))),
                term_prov: "ret".into(),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 5,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(sb_ty), None, None, Some(sb_ty), None],
        };
        c2.rebuild_indices();
        canonicalise_string_builders(&mut c2, &ctx, &cache, &mut fuel).unwrap();
        // `sb1_tostr` and `new_sb2` must still exist (parameter `sb1` must NOT be mutated!).
        assert!(
            c2.blocks[0]
                .insts
                .iter()
                .any(|i| i.prov == CanonProv::Static("sb1_tostr"))
        );
        assert!(
            c2.blocks[0]
                .insts
                .iter()
                .any(|i| i.prov == CanonProv::Static("new_sb2"))
        );
    }

    #[test]
    fn checked_arg_index_handles_reversed_r8_check_not_null() {
        let mut syms = dexrs_model::Symbols::new();
        let intr = syms
            .intern_type("Lkotlin/jvm/internal/Intrinsics;")
            .unwrap();
        let obj = syms.intern_type("Ljava/lang/Object;").unwrap();
        let str_ty = syms.intern_type("Ljava/lang/String;").unwrap();
        let void_ty = syms.intern_type("V").unwrap();
        let name = syms.intern_string("checkNotNull").unwrap();
        let p_normal = syms.intern_proto(void_ty, &[obj, str_ty]).unwrap();
        let p_reversed = syms.intern_proto(void_ty, &[str_ty, obj]).unwrap();
        let p_single = syms.intern_proto(void_ty, &[obj]).unwrap();
        let p_non_void = syms.intern_proto(obj, &[str_ty, obj]).unwrap();
        let m_normal = syms.intern_method(intr, name, p_normal).unwrap();
        let m_reversed = syms.intern_method(intr, name, p_reversed).unwrap();
        let m_single = syms.intern_method(intr, name, p_single).unwrap();
        let m_non_void = syms.intern_method(intr, name, p_non_void).unwrap();

        assert_eq!(checked_arg_index(&syms, m_normal), 0);
        assert_eq!(checked_arg_index(&syms, m_reversed), 1);
        assert_eq!(checked_arg_index(&syms, m_single), 0);
        assert_eq!(checked_arg_index(&syms, m_non_void), 0);
    }

    #[test]
    fn nothing_truncate_only_accepts_knve_or_final_synthetic_tail() {
        let mut syms = dexrs_model::Symbols::new();
        let knve_ty = syms
            .intern_type("Lkotlin/KotlinNothingValueException;")
            .unwrap();
        let custom_ty = syms
            .intern_type("Ljava/lang/IllegalStateException;")
            .unwrap();
        let void_ty = syms.intern_type("V").unwrap();
        let init_name = syms.intern_string("<init>").unwrap();
        let void_proto = syms.intern_proto(void_ty, &[]).unwrap();
        let knve_ctor = syms.intern_method(knve_ty, init_name, void_proto).unwrap();
        let custom_ctor = syms
            .intern_method(custom_ty, init_name, void_proto)
            .unwrap();
        let call_stub = CanonInst {
            op: CanonOp::Invoke {
                dst: None,
                kind: CanonInvokeKind::Static,
                target: CanonMethod::Raw(knve_ctor),
                args: vec![],
            },
            prov: "nothing_call".into(),
        };

        // 1. Exact `new KotlinNothingValueException(); <init>(); throw` -> allowed.
        let knve_blk = CanonBlock {
            preds: vec![],
            exception: None,
            phis: vec![],
            insts: vec![
                call_stub.clone(),
                CanonInst {
                    op: CanonOp::NewInstance {
                        dst: CanonValueId(1),
                        ty: knve_ty,
                    },
                    prov: "new".into(),
                },
                CanonInst {
                    op: CanonOp::Invoke {
                        dst: None,
                        kind: CanonInvokeKind::Direct,
                        target: CanonMethod::Raw(knve_ctor),
                        args: vec![CanonOperand::Val(CanonValueId(1))],
                    },
                    prov: "init".into(),
                },
            ],
            term: CanonTerm::Throw(CanonOperand::Val(CanonValueId(1))),
            term_prov: "throw".into(),
            catches: vec![],
        };
        assert!(can_truncate_nothing_tail(
            &knve_blk,
            0,
            false,
            Some(knve_ty),
            None,
            &syms
        ));

        // 2. `fail(); throw CustomException()` -> MUST NOT truncate!
        let custom_blk = CanonBlock {
            preds: vec![],
            exception: None,
            phis: vec![],
            insts: vec![
                call_stub.clone(),
                CanonInst {
                    op: CanonOp::NewInstance {
                        dst: CanonValueId(1),
                        ty: custom_ty,
                    },
                    prov: "new".into(),
                },
                CanonInst {
                    op: CanonOp::Invoke {
                        dst: None,
                        kind: CanonInvokeKind::Direct,
                        target: CanonMethod::Raw(custom_ctor),
                        args: vec![CanonOperand::Val(CanonValueId(1))],
                    },
                    prov: "init".into(),
                },
            ],
            term: CanonTerm::Throw(CanonOperand::Val(CanonValueId(1))),
            term_prov: "throw".into(),
            catches: vec![],
        };
        assert!(!can_truncate_nothing_tail(
            &custom_blk,
            0,
            true,
            Some(knve_ty),
            None,
            &syms
        ));

        // 3. `fail(); return 42` -> MUST NOT truncate!
        let ret42_blk = CanonBlock {
            preds: vec![],
            exception: None,
            phis: vec![],
            insts: vec![call_stub.clone()],
            term: CanonTerm::Return(Some(CanonOperand::Const(CanonConst::I32(42)))),
            term_prov: "ret42".into(),
            catches: vec![],
        };
        assert!(!can_truncate_nothing_tail(
            &ret42_blk,
            0,
            true,
            Some(knve_ty),
            None,
            &syms
        ));

        // 4. `fail(); return;` -> allowed ONLY when `is_final_or_static`.
        let void_tail_blk = CanonBlock {
            preds: vec![],
            exception: None,
            phis: vec![],
            insts: vec![call_stub],
            term: CanonTerm::Return(None),
            term_prov: "ret".into(),
            catches: vec![],
        };
        assert!(can_truncate_nothing_tail(
            &void_tail_blk,
            0,
            true,
            Some(knve_ty),
            None,
            &syms
        ));
        assert!(!can_truncate_nothing_tail(
            &void_tail_blk,
            0,
            false,
            Some(knve_ty),
            None,
            &syms
        ));
    }

    #[test]
    fn sink_pure_new_instance_across_if_diamond_into_join_init() {
        let fw = dexrs_decompile::embedded_framework().expect("embedded framework");
        let mut prog = Program::new();
        prog.set_framework(&fw).unwrap();
        prog.finish().unwrap();
        let sb_ty = prog
            .symbols()
            .lookup_type("Ljava/lang/StringBuilder;")
            .unwrap();
        let str_ty = prog.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        // b0: v3 = NewInstance(SB); if (p0 != 0) b1 else b2
        // b1: goto b3 (passing p1)
        // b2: goto b3 (passing p2)
        // b3: v4 = phi(p1, p2); SB.<init>(v3, v4); return v3
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1), CanonValueId(2)],
            blocks: vec![
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::NewInstance {
                            dst: CanonValueId(3),
                            ty: sb_ty,
                        },
                        prov: "new_sb".into(),
                    }],
                    term: CanonTerm::If {
                        pred: CanonPred::Int(Cond::Ne),
                        lhs: CanonOperand::Val(CanonValueId(0)),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_: CanonBlockId(1),
                        else_: CanonBlockId(2),
                    },
                    term_prov: "if".into(),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::Goto(CanonBlockId(3)),
                    term_prov: "g1".into(),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::Goto(CanonBlockId(3)),
                    term_prov: "g2".into(),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![CanonPhi {
                        dst: CanonValueId(4),
                        args: vec![
                            CanonOperand::Val(CanonValueId(1)),
                            CanonOperand::Val(CanonValueId(2)),
                        ],
                    }],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target: CanonMethod::External {
                                class: sb_ty,
                                name: Rc::from("<init>"),
                                desc: Rc::from("(Ljava/lang/String;)V"),
                                is_std_box_value_of: false,
                            },
                            args: vec![
                                CanonOperand::Val(CanonValueId(3)),
                                CanonOperand::Val(CanonValueId(4)),
                            ],
                        },
                        prov: "init_sb".into(),
                    }],
                    term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(3)))),
                    term_prov: "ret".into(),
                    catches: vec![],
                    preds: vec![],
                },
            ],
            value_count: 5,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![None, Some(str_ty), Some(str_ty), Some(sb_ty), Some(str_ty)],
        };
        c.rebuild_indices();
        let cache = CanonCache::new(&prog);
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        let changed = sink_pure_new_instances(&mut c, &ctx, &cache, &mut clean, &mut fuel).unwrap();
        assert!(
            changed,
            "NewInstance should sink across If diamond into join"
        );
        assert!(
            c.blocks[0].insts.is_empty(),
            "b0 should no longer hold NewInstance"
        );
        assert!(
            matches!(c.blocks[3].insts.first().map(|i| &i.op), Some(CanonOp::NewInstance { dst, .. }) if *dst == CanonValueId(3)),
            "join block should have NewInstance right before <init>"
        );
    }

    #[test]
    fn constructor_prologue_sinks_static_get_across_object_init() {
        let fw = dexrs_decompile::embedded_framework().expect("embedded framework");
        let mut prog = Program::new();
        prog.set_framework(&fw).unwrap();
        prog.finish().unwrap();
        let obj_ty = prog.object_type();
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: Some(obj_ty),
            is_instance_method: true,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        // Wait: calling_class must differ from Object to be a strict superclass `<init>`.
        let str_ty = prog.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let ctx = CanonCtx {
            calling_class: Some(str_ty),
            ..ctx
        };
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0)],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    CanonInst {
                        op: CanonOp::StaticGet {
                            dst: CanonValueId(1),
                            kind: ElemKind::Object,
                            field: CanonField::External {
                                class: str_ty,
                                name: Rc::from("CASE_INSENSITIVE_ORDER"),
                                desc: Rc::from("Ljava/util/Comparator;"),
                            },
                        },
                        prov: "sget".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target: CanonMethod::External {
                                class: obj_ty,
                                name: Rc::from("<init>"),
                                desc: Rc::from("()V"),
                                is_std_box_value_of: false,
                            },
                            args: vec![CanonOperand::Val(CanonValueId(0))],
                        },
                        prov: "super_init".into(),
                    },
                ],
                term: CanonTerm::Return(None),
                term_prov: "ret".into(),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 2,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(str_ty), None],
        };
        c.rebuild_indices();
        let cache = CanonCache::new(&prog);
        let mut fuel = Fuel::new(100_000);
        let mut clean = true;
        let changed =
            canonicalise_field_accesses(&mut c, &ctx, &cache, true, &mut clean, &mut fuel).unwrap();
        assert!(
            changed,
            "StaticGet before Object.<init>() must sink after Object.<init>()"
        );
        assert_eq!(c.blocks[0].insts[0].prov, CanonProv::Static("super_init"));
        assert_eq!(c.blocks[0].insts[1].prov, CanonProv::Static("sget"));
    }

    #[test]
    fn sink_check_cast_from_arm_into_null_phi_join() {
        let fw = dexrs_decompile::embedded_framework().expect("embedded framework");
        let mut prog = Program::new();
        prog.set_framework(&fw).unwrap();
        prog.finish().unwrap();
        let obj_ty = prog.object_type();
        let str_ty = prog.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        // b0: if (p0 != 0) b1 else b2
        // b1: v2 = CheckCast(p1, String); goto b3
        // b2: goto b3 (passing null = 0)
        // b3: v3 = phi(v2, 0); return v3
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::If {
                        pred: CanonPred::Int(Cond::Ne),
                        lhs: CanonOperand::Val(CanonValueId(0)),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_: CanonBlockId(1),
                        else_: CanonBlockId(2),
                    },
                    term_prov: "if".into(),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::CheckCast {
                            dst: CanonValueId(2),
                            obj: CanonOperand::Val(CanonValueId(1)),
                            ty: str_ty,
                        },
                        prov: "cast".into(),
                    }],
                    term: CanonTerm::Goto(CanonBlockId(3)),
                    term_prov: "g1".into(),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::Goto(CanonBlockId(3)),
                    term_prov: "g2".into(),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![CanonPhi {
                        dst: CanonValueId(3),
                        args: vec![
                            CanonOperand::Val(CanonValueId(2)),
                            CanonOperand::Const(CanonConst::I32(0)),
                        ],
                    }],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(3)))),
                    term_prov: "ret".into(),
                    catches: vec![],
                    preds: vec![],
                },
            ],
            value_count: 4,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![None, Some(obj_ty), Some(str_ty), Some(str_ty)],
        };
        c.rebuild_indices();
        let cache = CanonCache::new(&prog);
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        let changed = eliminate_safe_casts(&mut c, &ctx, &cache, &mut clean, &mut fuel).unwrap();
        assert!(
            changed,
            "trailing CheckCast in arm feeding (val, null) phi should sink into join"
        );
        assert!(
            c.blocks[1].insts.is_empty(),
            "arm b1 should no longer hold CheckCast"
        );
        assert!(
            matches!(c.blocks[3].insts.first().map(|i| &i.op), Some(CanonOp::CheckCast { ty, .. }) if *ty == str_ty),
            "join block b3 should now hold CheckCast(String) at index 0"
        );
    }

    #[test]
    fn check_cast_not_sunk_from_diamond_arm_when_catches_non_empty() {
        let fw = dexrs_decompile::embedded_framework().expect("embedded framework");
        let mut prog = Program::new();
        prog.set_framework(&fw).unwrap();
        prog.finish().unwrap();
        let obj_ty = prog.object_type();
        let str_ty = prog.symbols().lookup_type("Ljava/lang/String;").unwrap();
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let catch_all = vec![CanonCatch {
            ty: None,
            handler: CanonBlockId(4),
        }];
        // b0: if (p0 != 0) b1 else b2
        // b1 (catches -> b4): v2 = CheckCast(p1, String); goto b3
        // b2: goto b3 (passing null = 0)
        // b3 (catches -> b4): v3 = phi(v2, 0); return v3
        // b4 (catch handler): v4 = phi(b1: 1, b3: 2); return null
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0), CanonValueId(1)],
            blocks: vec![
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::If {
                        pred: CanonPred::Int(Cond::Ne),
                        lhs: CanonOperand::Val(CanonValueId(0)),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_: CanonBlockId(1),
                        else_: CanonBlockId(2),
                    },
                    term_prov: "if".into(),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::CheckCast {
                            dst: CanonValueId(2),
                            obj: CanonOperand::Val(CanonValueId(1)),
                            ty: str_ty,
                        },
                        prov: "cast".into(),
                    }],
                    term: CanonTerm::Goto(CanonBlockId(3)),
                    term_prov: "g1".into(),
                    catches: catch_all.clone(),
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::Goto(CanonBlockId(3)),
                    term_prov: "g2".into(),
                    catches: vec![],
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![CanonPhi {
                        dst: CanonValueId(3),
                        args: vec![
                            CanonOperand::Val(CanonValueId(2)),
                            CanonOperand::Const(CanonConst::I32(0)),
                        ],
                    }],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(3)))),
                    term_prov: "ret".into(),
                    catches: catch_all,
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![CanonPhi {
                        dst: CanonValueId(4),
                        args: vec![
                            CanonOperand::Const(CanonConst::I32(1)),
                            CanonOperand::Const(CanonConst::I32(2)),
                        ],
                    }],
                    exception: None,
                    insts: vec![],
                    term: CanonTerm::Return(Some(CanonOperand::Const(CanonConst::I32(0)))),
                    term_prov: "catch_ret".into(),
                    catches: vec![],
                    preds: vec![],
                },
            ],
            value_count: 5,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![None, Some(obj_ty), Some(str_ty), Some(str_ty), None],
        };
        c.rebuild_indices();
        let cache = CanonCache::new(&prog);
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        let changed = eliminate_safe_casts(&mut c, &ctx, &cache, &mut clean, &mut fuel).unwrap();
        assert!(
            !changed,
            "CheckCast must NOT sink across diamond when catches are non-empty"
        );
        assert_eq!(
            c.blocks[1].insts.len(),
            1,
            "arm b1 must keep its CheckCast when catches are non-empty"
        );
        assert!(
            c.blocks[3].insts.is_empty(),
            "join block b3 must not receive sunk CheckCast when catches are non-empty"
        );
    }

    #[test]
    fn sink_new_instance_past_pure_primitive_array_init_only() {
        let fw = dexrs_decompile::embedded_framework().expect("embedded framework");
        let path = dexrs_testkit::fixtures_dir().join("java-arrays.dex");
        let artifact = dexrs_container::Artifact::open(&path).unwrap();
        let entries = artifact.dex_entries().unwrap();
        let mut prog = Program::new();
        prog.set_framework(&fw).unwrap();
        for entry in &entries {
            let dex = entry.open().unwrap();
            prog.add_dex(&entry.to_string(), dex, dexrs_model::Role::Primary)
                .unwrap();
        }
        prog.finish().unwrap();
        let syms = prog.symbols();
        // Use a framework class whose `<clinit>` is not known init-free (`java.lang.Thread`).
        let unk_ty = syms.lookup_type("Ljava/lang/Thread;").unwrap();
        let prim_arr_ty = syms
            .lookup_type("[I")
            .or_else(|| syms.lookup_type("[B"))
            .or_else(|| syms.lookup_type("[F"))
            .expect("fixture interns a primitive array type");
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let cache = CanonCache::new(&prog);
        assert!(
            !cache.class_is_init_free(&prog, &no_ref, unk_ty),
            "Thread must not be treated as init-free"
        );

        // Positive: `NewInstance(Thread); arr = new float[2]; arr[0] = 1; arr[1] = 2; Thread.<init>(v)`
        // sinks `NewInstance(Thread)` right before `<init>` because the array ops are pure/non-throwing.
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    CanonInst {
                        op: CanonOp::NewInstance {
                            dst: CanonValueId(0),
                            ty: unk_ty,
                        },
                        prov: "new".into(),
                    },
                    CanonInst {
                        op: CanonOp::NewArray {
                            dst: CanonValueId(1),
                            ty: prim_arr_ty,
                            len: CanonOperand::Const(CanonConst::I32(2)),
                        },
                        prov: "arr".into(),
                    },
                    CanonInst {
                        op: CanonOp::ArrayPut {
                            kind: ElemKind::Int,
                            array: CanonOperand::Val(CanonValueId(1)),
                            index: CanonOperand::Const(CanonConst::I32(0)),
                            value: CanonOperand::Const(CanonConst::I32(1_065_353_216)),
                        },
                        prov: "p0".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target: CanonMethod::External {
                                class: unk_ty,
                                name: "<init>".into(),
                                desc: "()V".into(),
                                is_std_box_value_of: false,
                            },
                            args: vec![CanonOperand::Val(CanonValueId(0))],
                        },
                        prov: "init".into(),
                    },
                ],
                term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(0)))),
                term_prov: "ret".into(),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 2,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(unk_ty), Some(prim_arr_ty)],
        };
        c.rebuild_indices();
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        let changed = sink_pure_new_instances(&mut c, &ctx, &cache, &mut clean, &mut fuel).unwrap();
        assert!(
            changed,
            "NewInstance must sink past pure constant-sized primitive NewArray+ArrayPut"
        );
        assert!(matches!(
            c.blocks[0].insts[2].op,
            CanonOp::NewInstance { .. }
        ));

        // Negative: do NOT sink an unknown-clinit `NewInstance` past an effectful call!
        let mut c_neg = CanonIr {
            entry: CanonBlockId(0),
            params: vec![],
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    CanonInst {
                        op: CanonOp::NewInstance {
                            dst: CanonValueId(0),
                            ty: unk_ty,
                        },
                        prov: "new".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Static,
                            target: CanonMethod::External {
                                class: unk_ty,
                                name: "yield".into(),
                                desc: "()V".into(),
                                is_std_box_value_of: false,
                            },
                            args: vec![],
                        },
                        prov: "call".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target: CanonMethod::External {
                                class: unk_ty,
                                name: "<init>".into(),
                                desc: "()V".into(),
                                is_std_box_value_of: false,
                            },
                            args: vec![CanonOperand::Val(CanonValueId(0))],
                        },
                        prov: "init".into(),
                    },
                ],
                term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(0)))),
                term_prov: "ret".into(),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 1,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(unk_ty)],
        };
        c_neg.rebuild_indices();
        let mut clean2 = true;
        let changed_neg =
            sink_pure_new_instances(&mut c_neg, &ctx, &cache, &mut clean2, &mut fuel).unwrap();
        assert!(
            !changed_neg,
            "unknown-clinit NewInstance must NOT sink past an effectful call"
        );
    }

    #[test]
    fn string_builder_step4c_packs_linear_same_catch_try_chain() {
        let fw = dexrs_decompile::embedded_framework().expect("embedded framework");
        let mut prog = Program::new();
        prog.set_framework(&fw).unwrap();
        prog.finish().unwrap();
        let syms = prog.symbols();
        let sb_ty = syms.lookup_type("Ljava/lang/StringBuilder;").unwrap();
        let str_ty = syms.lookup_type("Ljava/lang/String;").unwrap();
        let obj_ty = prog.object_type();
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let cache = CanonCache::new(&prog);
        let catch_all = vec![CanonCatch {
            ty: None,
            handler: CanonBlockId(4),
        }];
        // b0: sb = NewInstance(SB); goto b1         [catch -> b4]
        // b1: SB.<init>(sb, "a"); goto b2           [catch -> b4]
        // b2: s = obj.toString(); goto b3           [catch -> b4]
        // b3: sb.append(s); r = sb.toString(); ret r [catch -> b4]
        // b4: exc = v4; throw exc
        let mut c = CanonIr {
            entry: CanonBlockId(0),
            params: vec![CanonValueId(0)],
            blocks: vec![
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::NewInstance {
                            dst: CanonValueId(1),
                            ty: sb_ty,
                        },
                        prov: "new".into(),
                    }],
                    term: CanonTerm::Goto(CanonBlockId(1)),
                    term_prov: "g0".into(),
                    catches: catch_all.clone(),
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target: CanonMethod::External {
                                class: sb_ty,
                                name: "<init>".into(),
                                desc: "(Ljava/lang/String;)V".into(),
                                is_std_box_value_of: false,
                            },
                            args: vec![
                                CanonOperand::Val(CanonValueId(1)),
                                CanonOperand::Const(CanonConst::Str(std::rc::Rc::from([
                                    u16::from(b'a'),
                                ]))),
                            ],
                        },
                        prov: "init".into(),
                    }],
                    term: CanonTerm::Goto(CanonBlockId(2)),
                    term_prov: "g1".into(),
                    catches: catch_all.clone(),
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::Invoke {
                            dst: Some(CanonValueId(2)),
                            kind: CanonInvokeKind::Virtual,
                            target: CanonMethod::External {
                                class: obj_ty,
                                name: "toString".into(),
                                desc: "()Ljava/lang/String;".into(),
                                is_std_box_value_of: false,
                            },
                            args: vec![CanonOperand::Val(CanonValueId(0))],
                        },
                        prov: "tostr_arg".into(),
                    }],
                    term: CanonTerm::Goto(CanonBlockId(3)),
                    term_prov: "g2".into(),
                    catches: catch_all.clone(),
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![
                        CanonInst {
                            op: CanonOp::Invoke {
                                dst: None,
                                kind: CanonInvokeKind::Virtual,
                                target: CanonMethod::External {
                                    class: sb_ty,
                                    name: "append".into(),
                                    desc: "(Ljava/lang/String;)Ljava/lang/StringBuilder;".into(),
                                    is_std_box_value_of: false,
                                },
                                args: vec![
                                    CanonOperand::Val(CanonValueId(1)),
                                    CanonOperand::Val(CanonValueId(2)),
                                ],
                            },
                            prov: "app".into(),
                        },
                        CanonInst {
                            op: CanonOp::Invoke {
                                dst: Some(CanonValueId(3)),
                                kind: CanonInvokeKind::Virtual,
                                target: CanonMethod::External {
                                    class: sb_ty,
                                    name: "toString".into(),
                                    desc: "()Ljava/lang/String;".into(),
                                    is_std_box_value_of: false,
                                },
                                args: vec![CanonOperand::Val(CanonValueId(1))],
                            },
                            prov: "tostr".into(),
                        },
                    ],
                    term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(3)))),
                    term_prov: "ret".into(),
                    catches: catch_all,
                    preds: vec![],
                },
                CanonBlock {
                    phis: vec![],
                    exception: Some(CanonValueId(4)),
                    insts: vec![],
                    term: CanonTerm::Throw(CanonOperand::Val(CanonValueId(4))),
                    term_prov: "thr".into(),
                    catches: vec![],
                    preds: vec![],
                },
            ],
            value_count: 5,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(obj_ty), Some(sb_ty), Some(str_ty), Some(str_ty), None],
        };
        c.rebuild_indices();
        let mut fuel = Fuel::new(100_000);
        let changed = canonicalise_string_builders(&mut c, &ctx, &cache, &mut fuel).unwrap();
        assert!(
            changed,
            "Step 4c must pack fresh StringBuilder ops inside a linear same-catch try chain"
        );
        assert!(c.blocks[0].insts.is_empty(), "b0 NewInstance moved to b3");
        assert!(c.blocks[1].insts.is_empty(), "b1 <init> moved to b3");
        assert_eq!(
            c.blocks[2].insts.len(),
            1,
            "b2 throwing operand eval stays in b2"
        );
        assert_eq!(
            c.blocks[3].insts.len(),
            4,
            "b3 now holds NewInstance, <init>, append, toString"
        );
    }

    /// Builds a minimal valid DEX 035 containing a single class `LTest;` (super `Ljava/lang/Object;`)
    /// with one static direct method `access$000(I)I` carrying `method_access` flags.
    fn build_single_static_method_dex(method_access: u32) -> Vec<u8> {
        fn push_uleb128(buf: &mut Vec<u8>, mut v: u32) {
            loop {
                let mut byte = (v & 0x7F) as u8;
                v >>= 7;
                if v != 0 {
                    byte |= 0x80;
                }
                buf.push(byte);
                if v == 0 {
                    break;
                }
            }
        }
        // Sorted strings:
        // 0: "I"
        // 1: "II"
        // 2: "LTest;"
        // 3: "Ljava/lang/Object;"
        // 4: "access$000"
        let strings = ["I", "II", "LTest;", "Ljava/lang/Object;", "access$000"];
        // Type IDs (sorted by string idx):
        // 0: "I" (str 0)
        // 1: "LTest;" (str 2)
        // 2: "Ljava/lang/Object;" (str 3)
        let type_str_idxs: [u32; 3] = [0, 2, 3];
        // Proto 0: shorty "II" (str 1), ret "I" (ty 0), params ["I" (ty 0)]
        // Method 0: class "LTest;" (ty 1), proto 0, name "access$000" (str 4)

        let string_ids_off = 0x70usize;
        let type_ids_off = string_ids_off + 4 * strings.len();
        let proto_ids_off = type_ids_off + 4 * type_str_idxs.len();
        let method_ids_off = proto_ids_off + 12;
        let class_defs_off = method_ids_off + 8;
        let mut data_off = class_defs_off + 32;
        // Align to 4.
        data_off = (data_off + 3) & !3;

        let mut buf = vec![0u8; data_off];

        // TypeList for proto 0 params: [ty 0].
        let type_list_off = buf.len() as u32;
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        while !buf.len().is_multiple_of(4) {
            buf.push(0);
        }

        // String data items.
        let mut string_data_offs = Vec::with_capacity(strings.len());
        for s in strings {
            string_data_offs.push(buf.len() as u32);
            push_uleb128(&mut buf, s.len() as u32);
            buf.extend_from_slice(s.as_bytes());
            buf.push(0);
        }

        // Class data item: 0 static fields, 0 instance fields, 1 direct method, 0 virtual methods.
        let class_data_off = buf.len() as u32;
        push_uleb128(&mut buf, 0);
        push_uleb128(&mut buf, 0);
        push_uleb128(&mut buf, 1);
        push_uleb128(&mut buf, 0);
        // direct_method[0]: method_idx_diff = 0, access_flags = method_access, code_off = 0
        push_uleb128(&mut buf, 0);
        push_uleb128(&mut buf, method_access);
        push_uleb128(&mut buf, 0);

        while !buf.len().is_multiple_of(4) {
            buf.push(0);
        }
        let map_off = buf.len() as u32;
        // Map list: header, string_ids, type_ids, proto_ids, method_ids, class_defs, type_list,
        // string_data, class_data, map_list = 10 items.
        let map_entries: [(u16, u32, u32); 10] = [
            (0x0000, 1, 0),
            (0x0001, strings.len() as u32, string_ids_off as u32),
            (0x0002, type_str_idxs.len() as u32, type_ids_off as u32),
            (0x0003, 1, proto_ids_off as u32),
            (0x0005, 1, method_ids_off as u32),
            (0x0006, 1, class_defs_off as u32),
            (0x1001, 1, type_list_off),
            (0x2002, strings.len() as u32, string_data_offs[0]),
            (0x2000, 1, class_data_off),
            (0x1000, 1, map_off),
        ];
        buf.extend_from_slice(&(map_entries.len() as u32).to_le_bytes());
        for (ty, size, off) in map_entries {
            buf.extend_from_slice(&ty.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(&size.to_le_bytes());
            buf.extend_from_slice(&off.to_le_bytes());
        }

        let file_size = buf.len() as u32;
        let data_size = file_size - data_off as u32;

        // Fill tables.
        for (i, off) in string_data_offs.iter().enumerate() {
            let p = string_ids_off + 4 * i;
            buf[p..p + 4].copy_from_slice(&off.to_le_bytes());
        }
        for (i, &sidx) in type_str_idxs.iter().enumerate() {
            let p = type_ids_off + 4 * i;
            buf[p..p + 4].copy_from_slice(&sidx.to_le_bytes());
        }
        buf[proto_ids_off..proto_ids_off + 4].copy_from_slice(&1u32.to_le_bytes()); // shorty "II"
        buf[proto_ids_off + 4..proto_ids_off + 8].copy_from_slice(&0u32.to_le_bytes()); // ret "I"
        buf[proto_ids_off + 8..proto_ids_off + 12].copy_from_slice(&type_list_off.to_le_bytes());

        buf[method_ids_off..method_ids_off + 2].copy_from_slice(&1u16.to_le_bytes()); // class LTest;
        buf[method_ids_off + 2..method_ids_off + 4].copy_from_slice(&0u16.to_le_bytes()); // proto 0
        buf[method_ids_off + 4..method_ids_off + 8].copy_from_slice(&4u32.to_le_bytes()); // name access$000

        // ClassDef for LTest;: class_idx=1, access=PUBLIC(1), super=2 (Object), ifaces=0,
        // source_file=NO_INDEX, annots=0, class_data=class_data_off, static_values=0.
        buf[class_defs_off..class_defs_off + 4].copy_from_slice(&1u32.to_le_bytes());
        buf[class_defs_off + 4..class_defs_off + 8].copy_from_slice(&1u32.to_le_bytes());
        buf[class_defs_off + 8..class_defs_off + 12].copy_from_slice(&2u32.to_le_bytes());
        buf[class_defs_off + 12..class_defs_off + 16].copy_from_slice(&0u32.to_le_bytes());
        buf[class_defs_off + 16..class_defs_off + 20].copy_from_slice(&u32::MAX.to_le_bytes());
        buf[class_defs_off + 20..class_defs_off + 24].copy_from_slice(&0u32.to_le_bytes());
        buf[class_defs_off + 24..class_defs_off + 28]
            .copy_from_slice(&class_data_off.to_le_bytes());
        buf[class_defs_off + 28..class_defs_off + 32].copy_from_slice(&0u32.to_le_bytes());

        // Header.
        buf[0..8].copy_from_slice(b"dex\n035\0");
        buf[32..36].copy_from_slice(&file_size.to_le_bytes());
        buf[36..40].copy_from_slice(&0x70u32.to_le_bytes());
        buf[40..44].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        buf[52..56].copy_from_slice(&map_off.to_le_bytes());
        buf[56..60].copy_from_slice(&(strings.len() as u32).to_le_bytes());
        buf[60..64].copy_from_slice(&(string_ids_off as u32).to_le_bytes());
        buf[64..68].copy_from_slice(&(type_str_idxs.len() as u32).to_le_bytes());
        buf[68..72].copy_from_slice(&(type_ids_off as u32).to_le_bytes());
        buf[72..76].copy_from_slice(&1u32.to_le_bytes());
        buf[76..80].copy_from_slice(&(proto_ids_off as u32).to_le_bytes());
        buf[88..92].copy_from_slice(&1u32.to_le_bytes());
        buf[92..96].copy_from_slice(&(method_ids_off as u32).to_le_bytes());
        buf[96..100].copy_from_slice(&1u32.to_le_bytes());
        buf[100..104].copy_from_slice(&(class_defs_off as u32).to_le_bytes());
        buf[104..108].copy_from_slice(&data_size.to_le_bytes());
        buf[108..112].copy_from_slice(&(data_off as u32).to_le_bytes());

        // Compute Adler32 checksum over bytes 12..end.
        let mut a: u32 = 1;
        let mut b_sum: u32 = 0;
        for &byte in &buf[12..] {
            a = (a + u32::from(byte)) % 65_521;
            b_sum = (b_sum + a) % 65_521;
        }
        let adler = (b_sum << 16) | a;
        buf[8..12].copy_from_slice(&adler.to_le_bytes());
        buf
    }

    #[test]
    fn static_synchronized_synthetic_method_is_not_inlined() {
        use dexrs_format::access::AccessFlags;

        let run_case = |flags: AccessFlags| -> bool {
            let bytes = build_single_static_method_dex(flags.bits());
            let dex = dexrs_format::Dex::open(&bytes).expect("open minimal dex");
            let mut prog = Program::new();
            prog.add_dex("test.dex", dex, dexrs_model::Role::Primary)
                .expect("add_dex");
            prog.finish().expect("finish");
            let cls_ty = prog.symbols().lookup_type("LTest;").unwrap();
            let mid = prog.class(cls_ty).unwrap().methods[0].id;

            // Callee IR: `return -p0;` (1 pure Unary op).
            let mut cb = IrBuilder::new(mid, MethodMeta::default());
            let ce = cb.new_block(CodeUnit(0));
            cb.set_entry(ce);
            let cp = cb.new_param(TypeHint::Int32);
            let neg = cb.new_value(TypeHint::Int32);
            cb.push_inst(
                ce,
                Op::Unary {
                    dst: neg,
                    op: UnOp::NegInt,
                    src: cp,
                },
                CodeUnit(0),
            );
            cb.set_term(ce, Terminator::Return(Some(neg)), Some(CodeUnit(1)));
            let callee_ir = cb.finish().unwrap();

            let ref_fn = |req: MethodId| -> Option<MethodIr> {
                if req == mid {
                    Some(callee_ir.clone())
                } else {
                    None
                }
            };
            let ctx = CanonCtx {
                program: &prog,
                calling_class: Some(cls_ty),
                is_instance_method: false,
                is_clinit: false,
                reference: &ref_fn,
                value_types: None,
                inst_provs: None,
                term_provs: None,
                kotlin: None,
                unit_cache: None,
            };

            let mut c = CanonIr {
                entry: CanonBlockId(0),
                params: vec![CanonValueId(0)],
                blocks: vec![CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::Invoke {
                            dst: Some(CanonValueId(1)),
                            kind: CanonInvokeKind::Static,
                            target: CanonMethod::Defined(mid),
                            args: vec![CanonOperand::Val(CanonValueId(0))],
                        },
                        prov: "call".into(),
                    }],
                    term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
                    term_prov: "ret".into(),
                    catches: vec![],
                    preds: vec![],
                }],
                value_count: 2,
                def_block: vec![],
                def_is_entry: vec![],
                value_types: vec![None, None],
            };
            c.rebuild_indices();
            let cache = CanonCache::new(&prog);
            let mut fuel = Fuel::new(100_000);
            inline_accessors(&mut c, &ctx, &cache, false, &mut fuel).unwrap()
        };

        // Baseline: non-synchronized static synthetic method IS inlined.
        let plain = AccessFlags::STATIC | AccessFlags::SYNTHETIC;
        assert!(
            run_case(plain),
            "non-synchronized static synthetic accessor should be inlined"
        );

        // ACC_SYNCHRONIZED static synthetic method MUST NOT be inlined.
        let sync = AccessFlags::STATIC | AccessFlags::SYNTHETIC | AccessFlags::SYNCHRONIZED;
        assert!(
            !run_case(sync),
            "static ACC_SYNCHRONIZED synthetic method must NOT be inlined"
        );

        // ACC_DECLARED_SYNCHRONIZED static synthetic method MUST NOT be inlined.
        let decl_sync =
            AccessFlags::STATIC | AccessFlags::SYNTHETIC | AccessFlags::DECLARED_SYNCHRONIZED;
        assert!(
            !run_case(decl_sync),
            "static ACC_DECLARED_SYNCHRONIZED synthetic method must NOT be inlined"
        );
    }

    #[test]
    fn callee_entry_null_checks_param_accepts_init_free_alloc_and_rejects_effectful_prefix() {
        use dexrs_format::access::AccessFlags;

        let bytes =
            build_single_static_method_dex((AccessFlags::PUBLIC | AccessFlags::STATIC).bits());
        let dex = dexrs_format::Dex::open(&bytes).expect("open minimal dex");
        let mut prog = Program::new();
        prog.add_dex("test.dex", dex, dexrs_model::Role::Primary)
            .expect("add_dex");
        prog.finish().expect("finish");
        let cls_ty = prog.symbols().lookup_type("LTest;").unwrap();
        let obj_ty = prog.object_type();
        let mid = prog.class(cls_ty).unwrap().methods[0].id;
        let lift_none = |_: MethodId| None;
        let kp = dexrs_kotlin::plan(
            &prog,
            &dexrs_kotlin::KotlinOptions::default(),
            &lift_none,
            &mut Fuel::new(200_000),
        );

        let check_callee = |callee_ir: MethodIr| -> bool {
            let ref_fn = |req: MethodId| (req == mid).then(|| callee_ir.clone());
            let ctx = CanonCtx {
                program: &prog,
                calling_class: Some(cls_ty),
                is_instance_method: false,
                is_clinit: false,
                reference: &ref_fn,
                value_types: None,
                inst_provs: None,
                term_provs: None,
                kotlin: Some(&kp),
                unit_cache: None,
            };
            let cache = CanonCache::new(&prog);
            callee_entry_null_checks_param(&ctx, &cache, &kp, mid, 0, &[])
        };

        // Positive: `new Object; invoke-virtual p0.m()` -> init-free alloc followed by direct deref.
        let mut pb = IrBuilder::new(mid, MethodMeta::default());
        let pe = pb.new_block(CodeUnit(0));
        pb.set_entry(pe);
        let p0 = pb.new_param(TypeHint::Ref);
        let alloc = pb.new_value(TypeHint::Exact(obj_ty));
        pb.push_inst(
            pe,
            Op::NewInstance {
                dst: alloc,
                ty: obj_ty,
            },
            CodeUnit(0),
        );
        let ops = pb.operands(&[p0]);
        pb.push_inst(
            pe,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Virtual,
                target: InvokeTarget::Method(mid),
                args: ops,
            },
            CodeUnit(2),
        );
        pb.set_term(pe, Terminator::Return(None), Some(CodeUnit(4)));
        assert!(
            check_callee(pb.finish().unwrap()),
            "init-free NewInstance followed by direct dereference of param 0 must prove NPE"
        );

        // Negative: static call before dereferencing `p0` must NOT prove NPE.
        let mut nb = IrBuilder::new(mid, MethodMeta::default());
        let ne = nb.new_block(CodeUnit(0));
        nb.set_entry(ne);
        let np0 = nb.new_param(TypeHint::Ref);
        let empty_ops = nb.operands(&[]);
        nb.push_inst(
            ne,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(mid),
                args: empty_ops,
            },
            CodeUnit(0),
        );
        let nops = nb.operands(&[np0]);
        nb.push_inst(
            ne,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Virtual,
                target: InvokeTarget::Method(mid),
                args: nops,
            },
            CodeUnit(2),
        );
        nb.set_term(ne, Terminator::Return(None), Some(CodeUnit(4)));
        assert!(
            !check_callee(nb.finish().unwrap()),
            "side-effecting static call before deref must NOT allow eliminating caller NullCheck"
        );
    }

    #[test]
    fn callee_entry_null_checks_param_rejects_synchronized_and_non_static_callees() {
        use dexrs_format::access::AccessFlags;

        let run_case = |flags: AccessFlags| -> bool {
            let bytes = build_single_static_method_dex(flags.bits());
            let dex = dexrs_format::Dex::open(&bytes).expect("open minimal dex");
            let mut prog = Program::new();
            prog.add_dex("test.dex", dex, dexrs_model::Role::Primary)
                .expect("add_dex");
            prog.finish().expect("finish");
            let cls_ty = prog.symbols().lookup_type("LTest;").unwrap();
            let mid = prog.class(cls_ty).unwrap().methods[0].id;
            let lift_none = |_: MethodId| None;
            let kp = dexrs_kotlin::plan(
                &prog,
                &dexrs_kotlin::KotlinOptions::default(),
                &lift_none,
                &mut Fuel::new(200_000),
            );

            // Callee unconditionally dereferences `p0` as its very first instruction.
            let mut b = IrBuilder::new(mid, MethodMeta::default());
            let entry = b.new_block(CodeUnit(0));
            b.set_entry(entry);
            let p0 = b.new_param(TypeHint::Ref);
            let ops = b.operands(&[p0]);
            b.push_inst(
                entry,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(mid),
                    args: ops,
                },
                CodeUnit(0),
            );
            b.set_term(entry, Terminator::Return(None), Some(CodeUnit(2)));
            let callee_ir = b.finish().unwrap();

            let ref_fn = |req: MethodId| (req == mid).then(|| callee_ir.clone());
            let ctx = CanonCtx {
                program: &prog,
                calling_class: Some(cls_ty),
                is_instance_method: false,
                is_clinit: false,
                reference: &ref_fn,
                value_types: None,
                inst_provs: None,
                term_provs: None,
                kotlin: Some(&kp),
                unit_cache: None,
            };
            let cache = CanonCache::new(&prog);
            callee_entry_null_checks_param(&ctx, &cache, &kp, mid, 0, &[])
        };

        let plain_static = AccessFlags::PUBLIC | AccessFlags::STATIC;
        let sync_static = plain_static | AccessFlags::SYNCHRONIZED;
        let decl_sync_static = plain_static | AccessFlags::DECLARED_SYNCHRONIZED;
        let non_static = AccessFlags::PUBLIC;

        assert!(
            run_case(plain_static),
            "plain static callee dereferencing p0 must permit caller NullCheck elision"
        );
        assert!(
            !run_case(sync_static),
            "static ACC_SYNCHRONIZED callee must NOT permit caller NullCheck elision"
        );
        assert!(
            !run_case(decl_sync_static),
            "static ACC_DECLARED_SYNCHRONIZED callee must NOT permit caller NullCheck elision"
        );
        assert!(
            !run_case(non_static),
            "non-static callee must NOT permit caller NullCheck elision"
        );
    }

    #[test]
    fn callee_entry_null_checks_param_proves_acyclic_diamond_and_rejects_cycle() {
        use dexrs_format::access::AccessFlags;

        let bytes =
            build_single_static_method_dex((AccessFlags::PUBLIC | AccessFlags::STATIC).bits());
        let dex = dexrs_format::Dex::open(&bytes).expect("open minimal dex");
        let mut prog = Program::new();
        prog.add_dex("test.dex", dex, dexrs_model::Role::Primary)
            .expect("add_dex");
        prog.finish().expect("finish");
        let cls_ty = prog.symbols().lookup_type("LTest;").unwrap();
        let mid = prog.class(cls_ty).unwrap().methods[0].id;
        let lift_none = |_: MethodId| None;
        let kp = dexrs_kotlin::plan(
            &prog,
            &dexrs_kotlin::KotlinOptions::default(),
            &lift_none,
            &mut Fuel::new(200_000),
        );

        let check_callee = |callee_ir: MethodIr| -> bool {
            let ref_fn = |req: MethodId| (req == mid).then(|| callee_ir.clone());
            let ctx = CanonCtx {
                program: &prog,
                calling_class: Some(cls_ty),
                is_instance_method: false,
                is_clinit: false,
                reference: &ref_fn,
                value_types: None,
                inst_provs: None,
                term_provs: None,
                kotlin: Some(&kp),
                unit_cache: None,
            };
            let cache = CanonCache::new(&prog);
            callee_entry_null_checks_param(&ctx, &cache, &kp, mid, 0, &[])
        };

        // Acyclic `$default`-style diamond: `if (mask != 0) { const } -> join: p0.m()`.
        let mut db = IrBuilder::new(mid, MethodMeta::default());
        let entry = db.new_block(CodeUnit(0));
        let then_b = db.new_block(CodeUnit(4));
        let else_b = db.new_block(CodeUnit(8));
        let join = db.new_block(CodeUnit(12));
        db.set_entry(entry);
        let p0 = db.new_param(TypeHint::Ref);
        let mask = db.new_param(TypeHint::Int32);
        db.set_term(
            entry,
            Terminator::If {
                cond: Cond::Ne,
                lhs: mask,
                rhs: None,
                then_: then_b,
                else_: else_b,
            },
            Some(CodeUnit(2)),
        );
        let c1 = db.new_value(TypeHint::Int32);
        db.push_inst(
            then_b,
            Op::Const {
                dst: c1,
                value: ConstValue::I32(1),
            },
            CodeUnit(4),
        );
        db.set_term(then_b, Terminator::Goto(join), Some(CodeUnit(6)));
        db.set_term(else_b, Terminator::Goto(join), Some(CodeUnit(8)));
        let ops = db.operands(&[p0]);
        db.push_inst(
            join,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Virtual,
                target: InvokeTarget::Method(mid),
                args: ops,
            },
            CodeUnit(12),
        );
        db.set_term(join, Terminator::Return(None), Some(CodeUnit(14)));
        assert!(
            check_callee(db.finish().unwrap()),
            "acyclic $default-style diamond converging on p0 deref must prove true"
        );

        // Cyclic CFG: `if (mask != 0) goto entry else deref p0` must fail closed.
        let mut cb = IrBuilder::new(mid, MethodMeta::default());
        let ce = cb.new_block(CodeUnit(0));
        let cd = cb.new_block(CodeUnit(4));
        cb.set_entry(ce);
        let cp0 = cb.new_param(TypeHint::Ref);
        let cmask = cb.new_param(TypeHint::Int32);
        cb.set_term(
            ce,
            Terminator::If {
                cond: Cond::Ne,
                lhs: cmask,
                rhs: None,
                then_: ce,
                else_: cd,
            },
            Some(CodeUnit(2)),
        );
        let cops = cb.operands(&[cp0]);
        cb.push_inst(
            cd,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Virtual,
                target: InvokeTarget::Method(mid),
                args: cops,
            },
            CodeUnit(4),
        );
        cb.set_term(cd, Terminator::Return(None), Some(CodeUnit(6)));
        assert!(
            !check_callee(cb.finish().unwrap()),
            "cyclic CFG before deref must NOT prove true"
        );
    }

    /// Writes a minimal valid DEX 035 from explicit string/type/proto/field/method/class specs
    /// (with optional `EnclosingClass` + `InnerClass` system annotations on a class).
    fn finish_dex_adler32(buf: &mut [u8]) {
        let mut a: u32 = 1;
        let mut b: u32 = 0;
        for &byte in &buf[12..] {
            a = (a + u32::from(byte)) % 65_521;
            b = (b + a) % 65_521;
        }
        buf[8..12].copy_from_slice(&((b << 16) | a).to_le_bytes());
    }

    fn push_uleb128(buf: &mut Vec<u8>, mut v: u32) {
        loop {
            let mut byte = (v & 0x7F) as u8;
            v >>= 7;
            if v != 0 {
                byte |= 0x80;
            }
            buf.push(byte);
            if v == 0 {
                break;
            }
        }
    }

    /// Builds a minimal valid DEX 035 with `LOuter;` and nested `LOuter$Nested;` where
    /// `LOuter$Nested;` has `ClassDef::access = PUBLIC` (no `ACC_STATIC`), `EnclosingClass =
    /// LOuter;`, `InnerClass { accessFlags = inner_flags, name = "Nested" }`, 1 or 2 `final
    /// synthetic` instance fields of type `LOuter;` (first named `field_name`), and
    /// `<init>(LOuter;)V`.
    fn build_nested_class_dex(inner_flags: u8, field_name: &str, second_field: bool) -> Vec<u8> {
        // Build sorted string table.
        let mut strings: Vec<&str> = vec![
            "<init>",
            "LOuter$Nested;",
            "LOuter;",
            "Ldalvik/annotation/EnclosingClass;",
            "Ldalvik/annotation/InnerClass;",
            "Ljava/lang/Object;",
            "Nested",
            "V",
            "VL",
            "accessFlags",
            "name",
            "value",
            field_name,
        ];
        if second_field {
            strings.push("z_extra");
        }
        strings.sort_unstable();
        strings.dedup();
        let sidx = |s: &str| strings.iter().position(|&x| x == s).unwrap() as u32;

        // Sorted type table (sorted by string index).
        let mut type_names = [
            "LOuter$Nested;",
            "LOuter;",
            "Ldalvik/annotation/EnclosingClass;",
            "Ldalvik/annotation/InnerClass;",
            "Ljava/lang/Object;",
            "V",
        ];
        type_names.sort_by_key(|s| sidx(s));
        let tidx = |s: &str| type_names.iter().position(|&x| x == s).unwrap() as u32;

        // Proto 0: `()V`, Proto 1: `(LOuter;)V`
        // Fields on LOuter$Nested; (type LOuter;): sorted by name_idx.
        let mut field_names: Vec<&str> = vec![field_name];
        if second_field {
            field_names.push("z_extra");
        }
        field_names.sort_by_key(|s| sidx(s));

        // Methods:
        // 0: LOuter$Nested;.<init>(LOuter;)V
        // 1: Ljava/lang/Object;.<init>()V
        let nested_ty = tidx("LOuter$Nested;");
        let outer_ty = tidx("LOuter;");
        let obj_ty = tidx("Ljava/lang/Object;");
        let void_ty = tidx("V");
        let encl_ann_ty = tidx("Ldalvik/annotation/EnclosingClass;");
        let inner_ann_ty = tidx("Ldalvik/annotation/InnerClass;");

        let string_ids_off = 0x70usize;
        let type_ids_off = string_ids_off + 4 * strings.len();
        let proto_ids_off = type_ids_off + 4 * type_names.len();
        let field_ids_off = proto_ids_off + 12 * 2;
        let method_ids_off = field_ids_off + 8 * field_names.len();
        let class_defs_off = method_ids_off + 8 * 2;
        let mut data_off = class_defs_off + 32 * 2;
        data_off = (data_off + 3) & !3;

        let mut data: Vec<u8> = Vec::new();
        let mut str_data_offs: Vec<u32> = Vec::new();
        for &s in &strings {
            str_data_offs.push((data_off + data.len()) as u32);
            push_uleb128(&mut data, s.len() as u32);
            data.extend_from_slice(s.as_bytes());
            data.push(0);
        }
        while (data_off + data.len()) % 4 != 0 {
            data.push(0);
        }

        // type_list for proto 1: `[LOuter;]`
        let type_list_off = (data_off + data.len()) as u32;
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&(outer_ty as u16).to_le_bytes());
        while (data_off + data.len()) % 4 != 0 {
            data.push(0);
        }

        // Minimal code_item for LOuter$Nested;.<init>(LOuter;)V: `return-void` (0x000e)
        let code_off = (data_off + data.len()) as u32;
        data.extend_from_slice(&2u16.to_le_bytes()); // registers_size
        data.extend_from_slice(&2u16.to_le_bytes()); // ins_size
        data.extend_from_slice(&0u16.to_le_bytes()); // outs_size
        data.extend_from_slice(&0u16.to_le_bytes()); // tries_size
        data.extend_from_slice(&0u32.to_le_bytes()); // debug_info_off
        data.extend_from_slice(&1u32.to_le_bytes()); // insns_size
        data.extend_from_slice(&0x000eu16.to_le_bytes()); // return-void
        while (data_off + data.len()) % 4 != 0 {
            data.push(0);
        }

        // annotation_item 0: EnclosingClass { value = LOuter; }
        let ann0_off = (data_off + data.len()) as u32;
        data.push(2); // VISIBILITY_SYSTEM
        push_uleb128(&mut data, encl_ann_ty);
        push_uleb128(&mut data, 1);
        push_uleb128(&mut data, sidx("value"));
        data.push(0x18); // VALUE_TYPE (1 byte)
        data.push(outer_ty as u8);

        // annotation_item 1: InnerClass { accessFlags = inner_flags, name = "Nested" }
        let ann1_off = (data_off + data.len()) as u32;
        data.push(2); // VISIBILITY_SYSTEM
        push_uleb128(&mut data, inner_ann_ty);
        push_uleb128(&mut data, 2);
        push_uleb128(&mut data, sidx("accessFlags"));
        data.push(0x04); // VALUE_INT (1 byte)
        data.push(inner_flags);
        push_uleb128(&mut data, sidx("name"));
        data.push(0x17); // VALUE_STRING (1 byte)
        data.push(sidx("Nested") as u8);
        while (data_off + data.len()) % 4 != 0 {
            data.push(0);
        }

        // annotation_set_item for LOuter$Nested;
        let ann_set_off = (data_off + data.len()) as u32;
        data.extend_from_slice(&2u32.to_le_bytes());
        data.extend_from_slice(&ann0_off.to_le_bytes());
        data.extend_from_slice(&ann1_off.to_le_bytes());

        // annotations_directory_item for LOuter$Nested;
        let ann_dir_off = (data_off + data.len()) as u32;
        data.extend_from_slice(&ann_set_off.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());

        // class_data_item for LOuter$Nested;
        let nested_class_data_off = (data_off + data.len()) as u32;
        push_uleb128(&mut data, 0); // static_fields
        push_uleb128(&mut data, field_names.len() as u32); // instance_fields
        push_uleb128(&mut data, 1); // direct_methods
        push_uleb128(&mut data, 0); // virtual_methods
        let field_flags = 0x0010u32 | 0x1000u32; // FINAL | SYNTHETIC
        for i in 0..field_names.len() {
            push_uleb128(&mut data, u32::from(i != 0)); // field_idx_diff
            push_uleb128(&mut data, field_flags);
        }
        // direct method 0: LOuter$Nested;.<init>(LOuter;)V
        push_uleb128(&mut data, 0); // method_idx_diff = 0
        push_uleb128(&mut data, 0x0001 | 0x10000); // PUBLIC | CONSTRUCTOR
        push_uleb128(&mut data, code_off);
        while (data_off + data.len()) % 4 != 0 {
            data.push(0);
        }

        // map_list
        let map_off = (data_off + data.len()) as u32;
        let map_items: [(u16, u32, u32); 9] = [
            (0x0000, 1, 0),
            (0x0001, strings.len() as u32, string_ids_off as u32),
            (0x0002, type_names.len() as u32, type_ids_off as u32),
            (0x0003, 2, proto_ids_off as u32),
            (0x0004, field_names.len() as u32, field_ids_off as u32),
            (0x0005, 2, method_ids_off as u32),
            (0x0006, 2, class_defs_off as u32),
            (0x2002, strings.len() as u32, str_data_offs[0]),
            (0x1000, 1, map_off),
        ];
        data.extend_from_slice(&(map_items.len() as u32).to_le_bytes());
        for (ty, sz, off) in map_items {
            data.extend_from_slice(&ty.to_le_bytes());
            data.extend_from_slice(&0u16.to_le_bytes());
            data.extend_from_slice(&sz.to_le_bytes());
            data.extend_from_slice(&off.to_le_bytes());
        }

        let file_size = (data_off + data.len()) as u32;
        let data_size = data.len() as u32;
        let mut buf = vec![0u8; file_size as usize];
        buf[data_off..].copy_from_slice(&data);

        for (i, &off) in str_data_offs.iter().enumerate() {
            let p = string_ids_off + 4 * i;
            buf[p..p + 4].copy_from_slice(&off.to_le_bytes());
        }
        for (i, &tn) in type_names.iter().enumerate() {
            let p = type_ids_off + 4 * i;
            buf[p..p + 4].copy_from_slice(&sidx(tn).to_le_bytes());
        }
        // Proto 0: `()V`, Proto 1: `(LOuter;)V`
        buf[proto_ids_off..proto_ids_off + 4].copy_from_slice(&sidx("V").to_le_bytes());
        buf[proto_ids_off + 4..proto_ids_off + 8].copy_from_slice(&void_ty.to_le_bytes());
        buf[proto_ids_off + 8..proto_ids_off + 12].copy_from_slice(&0u32.to_le_bytes());
        buf[proto_ids_off + 12..proto_ids_off + 16].copy_from_slice(&sidx("VL").to_le_bytes());
        buf[proto_ids_off + 16..proto_ids_off + 20].copy_from_slice(&void_ty.to_le_bytes());
        buf[proto_ids_off + 20..proto_ids_off + 24].copy_from_slice(&type_list_off.to_le_bytes());

        // Fields on LOuter$Nested; of type LOuter;
        for (i, &fnm) in field_names.iter().enumerate() {
            let p = field_ids_off + 8 * i;
            buf[p..p + 2].copy_from_slice(&(nested_ty as u16).to_le_bytes());
            buf[p + 2..p + 4].copy_from_slice(&(outer_ty as u16).to_le_bytes());
            buf[p + 4..p + 8].copy_from_slice(&sidx(fnm).to_le_bytes());
        }

        // Methods: 0 = LOuter$Nested;.<init>(LOuter;)V, 1 = Ljava/lang/Object;.<init>()V
        let init_sidx = sidx("<init>");
        buf[method_ids_off..method_ids_off + 2].copy_from_slice(&(nested_ty as u16).to_le_bytes());
        buf[method_ids_off + 2..method_ids_off + 4].copy_from_slice(&1u16.to_le_bytes());
        buf[method_ids_off + 4..method_ids_off + 8].copy_from_slice(&init_sidx.to_le_bytes());
        buf[method_ids_off + 8..method_ids_off + 10]
            .copy_from_slice(&(obj_ty as u16).to_le_bytes());
        buf[method_ids_off + 10..method_ids_off + 12].copy_from_slice(&0u16.to_le_bytes());
        buf[method_ids_off + 12..method_ids_off + 16].copy_from_slice(&init_sidx.to_le_bytes());

        // ClassDef 0: LOuter;
        buf[class_defs_off..class_defs_off + 4].copy_from_slice(&outer_ty.to_le_bytes());
        buf[class_defs_off + 4..class_defs_off + 8].copy_from_slice(&1u32.to_le_bytes());
        buf[class_defs_off + 8..class_defs_off + 12].copy_from_slice(&obj_ty.to_le_bytes());
        buf[class_defs_off + 16..class_defs_off + 20].copy_from_slice(&u32::MAX.to_le_bytes());

        // ClassDef 1: LOuter$Nested; (ClassDef::access = PUBLIC only; ACC_STATIC lives in InnerClass!)
        let c1 = class_defs_off + 32;
        buf[c1..c1 + 4].copy_from_slice(&nested_ty.to_le_bytes());
        buf[c1 + 4..c1 + 8].copy_from_slice(&1u32.to_le_bytes());
        buf[c1 + 8..c1 + 12].copy_from_slice(&obj_ty.to_le_bytes());
        buf[c1 + 16..c1 + 20].copy_from_slice(&u32::MAX.to_le_bytes());
        buf[c1 + 20..c1 + 24].copy_from_slice(&ann_dir_off.to_le_bytes());
        buf[c1 + 24..c1 + 28].copy_from_slice(&nested_class_data_off.to_le_bytes());

        // Header.
        buf[0..8].copy_from_slice(b"dex\n035\0");
        buf[32..36].copy_from_slice(&file_size.to_le_bytes());
        buf[36..40].copy_from_slice(&0x70u32.to_le_bytes());
        buf[40..44].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        buf[52..56].copy_from_slice(&map_off.to_le_bytes());
        buf[56..60].copy_from_slice(&(strings.len() as u32).to_le_bytes());
        buf[60..64].copy_from_slice(&(string_ids_off as u32).to_le_bytes());
        buf[64..68].copy_from_slice(&(type_names.len() as u32).to_le_bytes());
        buf[68..72].copy_from_slice(&(type_ids_off as u32).to_le_bytes());
        buf[72..76].copy_from_slice(&2u32.to_le_bytes());
        buf[76..80].copy_from_slice(&(proto_ids_off as u32).to_le_bytes());
        buf[80..84].copy_from_slice(&(field_names.len() as u32).to_le_bytes());
        buf[84..88].copy_from_slice(&(field_ids_off as u32).to_le_bytes());
        buf[88..92].copy_from_slice(&2u32.to_le_bytes());
        buf[92..96].copy_from_slice(&(method_ids_off as u32).to_le_bytes());
        buf[96..100].copy_from_slice(&2u32.to_le_bytes());
        buf[100..104].copy_from_slice(&(class_defs_off as u32).to_le_bytes());
        buf[104..108].copy_from_slice(&data_size.to_le_bytes());
        buf[108..112].copy_from_slice(&(data_off as u32).to_le_bytes());

        finish_dex_adler32(&mut buf);
        buf
    }

    #[test]
    fn arg_proves_owner_initialized_rejects_static_nested_val_capture_and_ambiguous_fields() {
        let run_case = |inner_flags: u8, field_name: &str, second_field: bool| -> bool {
            let bytes = build_nested_class_dex(inner_flags, field_name, second_field);
            let dex = dexrs_format::Dex::open(&bytes).expect("open nested dex");
            let mut prog = Program::new();
            prog.add_dex("nested.dex", dex, dexrs_model::Role::Primary)
                .expect("add_dex");
            prog.finish().expect("finish");

            let syms = prog.symbols();
            let outer_ty = syms.lookup_type("LOuter;").unwrap();
            let nested_ty = syms.lookup_type("LOuter$Nested;").unwrap();
            let obj_ty = syms.lookup_type("Ljava/lang/Object;").unwrap();
            let void_ty = syms.lookup_type("V").unwrap();
            let fid = syms.lookup_field(nested_ty, field_name, outer_ty).unwrap();
            let nested_ctor = prog.class(nested_ty).unwrap().methods[0].id;
            let obj_init_proto = syms.lookup_proto(void_ty, &[]).unwrap();
            let obj_init = syms
                .lookup_method(obj_ty, "<init>", obj_init_proto)
                .unwrap();

            // Verify real DEX invariant: ACC_STATIC is never on ClassDef::access, only ClassDecl::access!
            assert!(!prog.class(nested_ty).unwrap().access.is_static());
            assert_eq!(
                prog.class_decl(nested_ty).unwrap().access.is_static(),
                (inner_flags & 0x08) != 0
            );

            // Build `LOuter$Nested;.<init>(LOuter;)` IR assigning `this.<fid> = p1` before `super.<init>()`.
            let mut cb = IrBuilder::new(nested_ctor, MethodMeta::default());
            let ce = cb.new_block(CodeUnit(0));
            cb.set_entry(ce);
            let c_this = cb.new_param(TypeHint::Exact(nested_ty));
            let c_outer = cb.new_param(TypeHint::Exact(outer_ty));
            cb.push_inst(
                ce,
                Op::InstancePut {
                    kind: ElemKind::Object,
                    obj: c_this,
                    field: fid,
                    value: c_outer,
                },
                CodeUnit(0),
            );
            let sup_args = cb.operands(&[c_this]);
            cb.push_inst(
                ce,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(obj_init),
                    args: sup_args,
                },
                CodeUnit(2),
            );
            cb.set_term(ce, Terminator::Return(None), Some(CodeUnit(4)));
            let ctor_ir = cb.finish().unwrap();

            let ref_fn = |req: MethodId| (req == nested_ctor).then(|| ctor_ir.clone());
            let ctx = CanonCtx {
                program: &prog,
                calling_class: Some(nested_ty),
                is_instance_method: true,
                is_clinit: false,
                reference: &ref_fn,
                value_types: None,
                inst_provs: None,
                term_provs: None,
                kotlin: None,
                unit_cache: None,
            };
            let c = CanonIr {
                entry: CanonBlockId(0),
                params: vec![CanonValueId(0)],
                blocks: vec![CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![CanonInst {
                        op: CanonOp::InstanceGet {
                            dst: CanonValueId(1),
                            kind: ElemKind::Object,
                            obj: CanonOperand::Val(CanonValueId(0)),
                            field: CanonField::Defined(fid),
                        },
                        prov: "iget".into(),
                    }],
                    term: CanonTerm::Return(None),
                    term_prov: "ret".into(),
                    catches: vec![],
                    preds: vec![],
                }],
                value_count: 2,
                def_block: vec![],
                def_is_entry: vec![],
                value_types: vec![Some(nested_ty), Some(outer_ty)],
            };
            let mut fuel = Fuel::new(100_000);
            arg_proves_owner_initialized(
                &c,
                &ctx,
                0,
                1,
                &CanonOperand::Val(CanonValueId(1)),
                outer_ty,
                &mut fuel,
            )
            .unwrap()
        };

        // 1. `static class Nested` (ACC_STATIC on InnerClass annotation) MUST return false!
        assert!(
            !run_case(0x09, "a", false),
            "static class Nested final synthetic field must NOT be treated as this$0"
        );
        // 2. Non-static inner class with unique R8-renamed `a` assigned before `super.<init>`: true.
        assert!(
            run_case(0x01, "a", false),
            "non-static inner class unique synthetic field assigned before super.<init> proves outer init"
        );
        // 3. `val$*` / `arg$*` capture MUST return false even on a non-static inner class!
        assert!(
            !run_case(0x01, "val$other", false),
            "val$* capture field must NOT be treated as this$0"
        );
        assert!(
            !run_case(0x01, "arg$0", false),
            "arg$* capture field must NOT be treated as this$0"
        );
        // 4. Ambiguous: 2 final synthetic fields of type `LOuter;` MUST return false!
        assert!(
            !run_case(0x01, "a", true),
            "inner class with multiple final synthetic fields of outer type must NOT be treated as this$0"
        );
    }

    /// Builds a minimal valid DEX 035 with enum `LE;` (`private static final $VALUES:[LE;`,
    /// `values()[LE;`, `hook()V`), helper `LS;` (`s([LE;)LW;`), and wrapper `LW;`
    /// (`private final a:[LE;`, `<init>([LE;)V`, `extra()[LE;`).
    fn build_enum_entries_dex() -> Vec<u8> {
        let mut strings: Vec<&str> = vec![
            "<init>",
            "$VALUES",
            "LE;",
            "LS;",
            "LW;",
            "Ljava/lang/Enum;",
            "Ljava/lang/Object;",
            "L",
            "LL",
            "V",
            "VL",
            "[LE;",
            "a",
            "extra",
            "hook",
            "s",
            "values",
        ];
        strings.sort_unstable();
        let sidx = |s: &str| strings.iter().position(|&x| x == s).unwrap() as u32;

        let mut type_names = [
            "LE;",
            "LS;",
            "LW;",
            "Ljava/lang/Enum;",
            "Ljava/lang/Object;",
            "V",
            "[LE;",
        ];
        type_names.sort_by_key(|s| sidx(s));
        let tidx = |s: &str| type_names.iter().position(|&x| x == s).unwrap() as u32;

        let e_ty = tidx("LE;");
        let s_ty = tidx("LS;");
        let w_ty = tidx("LW;");
        let enum_ty = tidx("Ljava/lang/Enum;");
        let obj_ty = tidx("Ljava/lang/Object;");
        let void_ty = tidx("V");
        let arr_ty = tidx("[LE;");

        // Protos (must be sorted by ret_ty, then params!):
        // 0: ()V        (ret=V, params=[])
        // 1: ([LE;)V    (ret=V, params=[[LE;])
        // 2: ()[LE;     (ret=[LE;, params=[])
        // 3: ([LE;)LW;  (ret=LW;, params=[[LE;])
        let mut protos: Vec<(&str, u32, Option<u32>)> = vec![
            ("V", void_ty, None),
            ("VL", void_ty, Some(arr_ty)),
            ("L", arr_ty, None),
            ("LL", w_ty, Some(arr_ty)),
        ];
        protos.sort_by_key(|&(_, ret, param)| (ret, param));
        let pidx = |ret: u32, param: Option<u32>| {
            protos
                .iter()
                .position(|&(_, r, p)| r == ret && p == param)
                .unwrap() as u16
        };
        let p_void = pidx(void_ty, None);
        let p_arr_void = pidx(void_ty, Some(arr_ty));
        let p_get_arr = pidx(arr_ty, None);
        let p_arr_to_w = pidx(w_ty, Some(arr_ty));

        // Fields (sorted by class_idx, name_idx, type_idx):
        let mut fields: Vec<(u32, u32, &str)> =
            vec![(e_ty, arr_ty, "$VALUES"), (w_ty, arr_ty, "a")];
        fields.sort_by_key(|&(c, t, n)| (c, sidx(n), t));
        let fidx = |c: u32, n: &str| {
            fields
                .iter()
                .position(|&(fc, _, fnm)| fc == c && fnm == n)
                .unwrap() as u32
        };

        // Methods (sorted by class_idx, name_idx, proto_idx):
        let mut methods: Vec<(u32, u16, &str)> = vec![
            (e_ty, p_void, "hook"),
            (e_ty, p_get_arr, "values"),
            (s_ty, p_arr_to_w, "s"),
            (w_ty, p_arr_void, "<init>"),
            (w_ty, p_get_arr, "extra"),
        ];
        methods.sort_by_key(|&(c, p, n)| (c, sidx(n), p));
        let midx = |c: u32, n: &str| {
            methods
                .iter()
                .position(|&(mc, _, mnm)| mc == c && mnm == n)
                .unwrap() as u32
        };

        let string_ids_off = 0x70usize;
        let type_ids_off = string_ids_off + 4 * strings.len();
        let proto_ids_off = type_ids_off + 4 * type_names.len();
        let field_ids_off = proto_ids_off + 12 * protos.len();
        let method_ids_off = field_ids_off + 8 * fields.len();
        let class_defs_off = method_ids_off + 8 * methods.len();
        let mut data_off = class_defs_off + 32 * 3;
        data_off = (data_off + 3) & !3;

        let mut data: Vec<u8> = Vec::new();
        let mut str_data_offs: Vec<u32> = Vec::new();
        for &s in &strings {
            str_data_offs.push((data_off + data.len()) as u32);
            push_uleb128(&mut data, s.len() as u32);
            data.extend_from_slice(s.as_bytes());
            data.push(0);
        }
        while (data_off + data.len()) % 4 != 0 {
            data.push(0);
        }

        // type_list `[ [LE; ]`
        let arr_param_list_off = (data_off + data.len()) as u32;
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&(arr_ty as u16).to_le_bytes());
        while (data_off + data.len()) % 4 != 0 {
            data.push(0);
        }

        // Minimal dummy code_item so `md.code.is_some()` is true for every method.
        let code_off = (data_off + data.len()) as u32;
        data.extend_from_slice(&2u16.to_le_bytes());
        data.extend_from_slice(&2u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&0x000eu16.to_le_bytes());
        while (data_off + data.len()) % 4 != 0 {
            data.push(0);
        }

        // class_data for LE;
        let e_cd_off = (data_off + data.len()) as u32;
        push_uleb128(&mut data, 1); // static_fields: $VALUES
        push_uleb128(&mut data, 0); // instance_fields
        push_uleb128(&mut data, 2); // direct_methods: hook, values
        push_uleb128(&mut data, 0); // virtual_methods
        push_uleb128(&mut data, fidx(e_ty, "$VALUES"));
        push_uleb128(&mut data, 0x0002 | 0x0008 | 0x0010 | 0x1000); // PRIVATE | STATIC | FINAL | SYNTHETIC
        let m_hook = midx(e_ty, "hook");
        let m_values = midx(e_ty, "values");
        assert!(m_hook < m_values);
        push_uleb128(&mut data, m_hook);
        push_uleb128(&mut data, 0x0001 | 0x0008); // PUBLIC | STATIC
        push_uleb128(&mut data, code_off);
        push_uleb128(&mut data, m_values - m_hook);
        push_uleb128(&mut data, 0x0001 | 0x0008); // PUBLIC | STATIC
        push_uleb128(&mut data, code_off);

        // class_data for LS;
        let s_cd_off = (data_off + data.len()) as u32;
        push_uleb128(&mut data, 0);
        push_uleb128(&mut data, 0);
        push_uleb128(&mut data, 1); // direct_methods: s
        push_uleb128(&mut data, 0);
        push_uleb128(&mut data, midx(s_ty, "s"));
        push_uleb128(&mut data, 0x0001 | 0x0008); // PUBLIC | STATIC
        push_uleb128(&mut data, code_off);

        // class_data for LW;
        let w_cd_off = (data_off + data.len()) as u32;
        push_uleb128(&mut data, 0);
        push_uleb128(&mut data, 1); // instance_fields: a
        push_uleb128(&mut data, 1); // direct_methods: <init>
        push_uleb128(&mut data, 1); // virtual_methods: extra
        push_uleb128(&mut data, fidx(w_ty, "a"));
        push_uleb128(&mut data, 0x0002 | 0x0010); // PRIVATE | FINAL
        push_uleb128(&mut data, midx(w_ty, "<init>"));
        push_uleb128(&mut data, 0x0001 | 0x10000); // PUBLIC | CONSTRUCTOR
        push_uleb128(&mut data, code_off);
        push_uleb128(&mut data, midx(w_ty, "extra"));
        push_uleb128(&mut data, 0x0001); // PUBLIC
        push_uleb128(&mut data, code_off);
        while (data_off + data.len()) % 4 != 0 {
            data.push(0);
        }

        let map_off = (data_off + data.len()) as u32;
        let map_items: [(u16, u32, u32); 9] = [
            (0x0000, 1, 0),
            (0x0001, strings.len() as u32, string_ids_off as u32),
            (0x0002, type_names.len() as u32, type_ids_off as u32),
            (0x0003, protos.len() as u32, proto_ids_off as u32),
            (0x0004, fields.len() as u32, field_ids_off as u32),
            (0x0005, methods.len() as u32, method_ids_off as u32),
            (0x0006, 3, class_defs_off as u32),
            (0x2002, strings.len() as u32, str_data_offs[0]),
            (0x1000, 1, map_off),
        ];
        data.extend_from_slice(&(map_items.len() as u32).to_le_bytes());
        for (ty, sz, off) in map_items {
            data.extend_from_slice(&ty.to_le_bytes());
            data.extend_from_slice(&0u16.to_le_bytes());
            data.extend_from_slice(&sz.to_le_bytes());
            data.extend_from_slice(&off.to_le_bytes());
        }

        let file_size = (data_off + data.len()) as u32;
        let data_size = data.len() as u32;
        let mut buf = vec![0u8; file_size as usize];
        buf[data_off..].copy_from_slice(&data);

        for (i, &off) in str_data_offs.iter().enumerate() {
            let p = string_ids_off + 4 * i;
            buf[p..p + 4].copy_from_slice(&off.to_le_bytes());
        }
        for (i, &tn) in type_names.iter().enumerate() {
            let p = type_ids_off + 4 * i;
            buf[p..p + 4].copy_from_slice(&sidx(tn).to_le_bytes());
        }
        for (i, &(shorty, ret, param)) in protos.iter().enumerate() {
            let p = proto_ids_off + 12 * i;
            buf[p..p + 4].copy_from_slice(&sidx(shorty).to_le_bytes());
            buf[p + 4..p + 8].copy_from_slice(&ret.to_le_bytes());
            let po = if param.is_some() {
                arr_param_list_off
            } else {
                0
            };
            buf[p + 8..p + 12].copy_from_slice(&po.to_le_bytes());
        }
        for (i, &(c, t, n)) in fields.iter().enumerate() {
            let p = field_ids_off + 8 * i;
            buf[p..p + 2].copy_from_slice(&(c as u16).to_le_bytes());
            buf[p + 2..p + 4].copy_from_slice(&(t as u16).to_le_bytes());
            buf[p + 4..p + 8].copy_from_slice(&sidx(n).to_le_bytes());
        }
        for (i, &(c, pr, n)) in methods.iter().enumerate() {
            let p = method_ids_off + 8 * i;
            buf[p..p + 2].copy_from_slice(&(c as u16).to_le_bytes());
            buf[p + 2..p + 4].copy_from_slice(&pr.to_le_bytes());
            buf[p + 4..p + 8].copy_from_slice(&sidx(n).to_le_bytes());
        }

        // ClassDefs: LE; (PUBLIC | FINAL | ENUM = 0x4011), LS;, LW;
        let cls_specs: [(u32, u32, u32, u32); 3] = [
            (e_ty, 0x4011, enum_ty, e_cd_off),
            (s_ty, 0x0001, obj_ty, s_cd_off),
            (w_ty, 0x0011, obj_ty, w_cd_off),
        ];
        for (i, (cty, acc, sup, cd)) in cls_specs.into_iter().enumerate() {
            let p = class_defs_off + 32 * i;
            buf[p..p + 4].copy_from_slice(&cty.to_le_bytes());
            buf[p + 4..p + 8].copy_from_slice(&acc.to_le_bytes());
            buf[p + 8..p + 12].copy_from_slice(&sup.to_le_bytes());
            buf[p + 16..p + 20].copy_from_slice(&u32::MAX.to_le_bytes());
            buf[p + 24..p + 28].copy_from_slice(&cd.to_le_bytes());
        }

        buf[0..8].copy_from_slice(b"dex\n035\0");
        buf[32..36].copy_from_slice(&file_size.to_le_bytes());
        buf[36..40].copy_from_slice(&0x70u32.to_le_bytes());
        buf[40..44].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        buf[52..56].copy_from_slice(&map_off.to_le_bytes());
        buf[56..60].copy_from_slice(&(strings.len() as u32).to_le_bytes());
        buf[60..64].copy_from_slice(&(string_ids_off as u32).to_le_bytes());
        buf[64..68].copy_from_slice(&(type_names.len() as u32).to_le_bytes());
        buf[68..72].copy_from_slice(&(type_ids_off as u32).to_le_bytes());
        buf[72..76].copy_from_slice(&(protos.len() as u32).to_le_bytes());
        buf[76..80].copy_from_slice(&(proto_ids_off as u32).to_le_bytes());
        buf[80..84].copy_from_slice(&(fields.len() as u32).to_le_bytes());
        buf[84..88].copy_from_slice(&(field_ids_off as u32).to_le_bytes());
        buf[88..92].copy_from_slice(&(methods.len() as u32).to_le_bytes());
        buf[92..96].copy_from_slice(&(method_ids_off as u32).to_le_bytes());
        buf[96..100].copy_from_slice(&3u32.to_le_bytes());
        buf[100..104].copy_from_slice(&(class_defs_off as u32).to_le_bytes());
        buf[104..108].copy_from_slice(&data_size.to_le_bytes());
        buf[108..112].copy_from_slice(&(data_off as u32).to_le_bytes());

        finish_dex_adler32(&mut buf);
        buf
    }

    #[test]
    fn canonicalise_enum_entries_rejects_null_mutation_intervening_call_and_unsafe_wrapper() {
        let bytes = build_enum_entries_dex();
        let dex = dexrs_format::Dex::open(&bytes).expect("open enum entries dex");
        let mut prog = Program::new();
        prog.add_dex("enum.dex", dex, dexrs_model::Role::Primary)
            .expect("add_dex");
        prog.finish().expect("finish");

        let syms = prog.symbols();
        let e_ty = syms.lookup_type("LE;").unwrap();
        let s_ty = syms.lookup_type("LS;").unwrap();
        let w_ty = syms.lookup_type("LW;").unwrap();
        let arr_ty = syms.lookup_type("[LE;").unwrap();
        let void_ty = syms.lookup_type("V").unwrap();

        let values_fid = syms.lookup_field(e_ty, "$VALUES", arr_ty).unwrap();
        let w_arr_fid = syms.lookup_field(w_ty, "a", arr_ty).unwrap();

        let p_void = syms.lookup_proto(void_ty, &[]).unwrap();
        let p_arr_void = syms.lookup_proto(void_ty, &[arr_ty]).unwrap();
        let p_get_arr = syms.lookup_proto(arr_ty, &[]).unwrap();
        let p_arr_to_w = syms.lookup_proto(w_ty, &[arr_ty]).unwrap();

        let m_hook = syms.lookup_method(e_ty, "hook", p_void).unwrap();
        let m_values = syms.lookup_method(e_ty, "values", p_get_arr).unwrap();
        let m_s = syms.lookup_method(s_ty, "s", p_arr_to_w).unwrap();
        let m_w_ctor = syms.lookup_method(w_ty, "<init>", p_arr_void).unwrap();
        let m_w_extra = syms.lookup_method(w_ty, "extra", p_get_arr).unwrap();

        // Build `E.values()`: `return (E[]) $VALUES.clone();`
        let obj_ty = syms.lookup_type("Ljava/lang/Object;").unwrap();
        let values_ir = {
            let mut b = IrBuilder::new(m_values, MethodMeta::default());
            let blk = b.new_block(CodeUnit(0));
            b.set_entry(blk);
            let g = b.new_value(TypeHint::Exact(arr_ty));
            b.push_inst(
                blk,
                Op::StaticGet {
                    dst: g,
                    kind: ElemKind::Object,
                    field: dexrs_ir::FieldTarget::Field(values_fid),
                },
                CodeUnit(0),
            );
            let cl = b.new_value(TypeHint::Ref);
            let cl_args = b.operands(&[g]);
            let clone_ext = b.add_extern(dexrs_ir::ExternMethod {
                class: obj_ty,
                name: "clone".into(),
                descriptor: "()Ljava/lang/Object;".into(),
            });
            b.push_inst(
                blk,
                Op::Invoke {
                    dst: Some(cl),
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Extern(clone_ext),
                    args: cl_args,
                },
                CodeUnit(2),
            );
            let cc = b.new_value(TypeHint::Exact(arr_ty));
            b.push_inst(
                blk,
                Op::CheckCast {
                    dst: cc,
                    obj: cl,
                    ty: arr_ty,
                },
                CodeUnit(4),
            );
            b.set_term(blk, Terminator::Return(Some(cc)), Some(CodeUnit(6)));
            b.finish().unwrap()
        };

        // Build `S.s(E[])`: `W w = new W(p0); return w;`
        let s_ir = {
            let mut b = IrBuilder::new(m_s, MethodMeta::default());
            let blk = b.new_block(CodeUnit(0));
            b.set_entry(blk);
            let p0 = b.new_param(TypeHint::Exact(arr_ty));
            let w = b.new_value(TypeHint::Exact(w_ty));
            b.push_inst(blk, Op::NewInstance { dst: w, ty: w_ty }, CodeUnit(0));
            let ctor_args = b.operands(&[w, p0]);
            b.push_inst(
                blk,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(m_w_ctor),
                    args: ctor_args,
                },
                CodeUnit(2),
            );
            b.set_term(blk, Terminator::Return(Some(w)), Some(CodeUnit(4)));
            b.finish().unwrap()
        };

        // Build `W.<init>(E[])`: `this.a = p1;`
        let w_ctor_ir = {
            let mut b = IrBuilder::new(m_w_ctor, MethodMeta::default());
            let blk = b.new_block(CodeUnit(0));
            b.set_entry(blk);
            let this_v = b.new_param(TypeHint::Exact(w_ty));
            let p1 = b.new_param(TypeHint::Exact(arr_ty));
            b.push_inst(
                blk,
                Op::InstancePut {
                    kind: ElemKind::Object,
                    obj: this_v,
                    field: w_arr_fid,
                    value: p1,
                },
                CodeUnit(0),
            );
            b.set_term(blk, Terminator::Return(None), Some(CodeUnit(2)));
            b.finish().unwrap()
        };

        // Three variants of `W.extra()`: read-only (safe), leaks `this.a` (unsafe), mutates `this.a[0]` (unsafe).
        let w_extra_readonly = {
            let mut b = IrBuilder::new(m_w_extra, MethodMeta::default());
            let blk = b.new_block(CodeUnit(0));
            b.set_entry(blk);
            let this_v = b.new_param(TypeHint::Exact(w_ty));
            let arr = b.new_value(TypeHint::Exact(arr_ty));
            b.push_inst(
                blk,
                Op::InstanceGet {
                    dst: arr,
                    kind: ElemKind::Object,
                    obj: this_v,
                    field: w_arr_fid,
                },
                CodeUnit(0),
            );
            let len_v = b.new_value(TypeHint::Int32);
            b.push_inst(
                blk,
                Op::ArrayLength {
                    dst: len_v,
                    array: arr,
                },
                CodeUnit(2),
            );
            let nul = b.new_value(TypeHint::Ref);
            b.push_inst(
                blk,
                Op::Const {
                    dst: nul,
                    value: ConstValue::I32(0),
                },
                CodeUnit(4),
            );
            b.set_term(blk, Terminator::Return(Some(nul)), Some(CodeUnit(6)));
            b.finish().unwrap()
        };
        let w_extra_leaks = {
            let mut b = IrBuilder::new(m_w_extra, MethodMeta::default());
            let blk = b.new_block(CodeUnit(0));
            b.set_entry(blk);
            let this_v = b.new_param(TypeHint::Exact(w_ty));
            let arr = b.new_value(TypeHint::Exact(arr_ty));
            b.push_inst(
                blk,
                Op::InstanceGet {
                    dst: arr,
                    kind: ElemKind::Object,
                    obj: this_v,
                    field: w_arr_fid,
                },
                CodeUnit(0),
            );
            b.set_term(blk, Terminator::Return(Some(arr)), Some(CodeUnit(2)));
            b.finish().unwrap()
        };
        let w_extra_mutates = {
            let mut b = IrBuilder::new(m_w_extra, MethodMeta::default());
            let blk = b.new_block(CodeUnit(0));
            b.set_entry(blk);
            let this_v = b.new_param(TypeHint::Exact(w_ty));
            let arr = b.new_value(TypeHint::Exact(arr_ty));
            b.push_inst(
                blk,
                Op::InstanceGet {
                    dst: arr,
                    kind: ElemKind::Object,
                    obj: this_v,
                    field: w_arr_fid,
                },
                CodeUnit(0),
            );
            let z = b.new_value(TypeHint::Int32);
            b.push_inst(
                blk,
                Op::Const {
                    dst: z,
                    value: ConstValue::I32(0),
                },
                CodeUnit(2),
            );
            b.push_inst(
                blk,
                Op::ArrayPut {
                    kind: ElemKind::Object,
                    array: arr,
                    index: z,
                    value: z,
                },
                CodeUnit(4),
            );
            b.set_term(blk, Terminator::Return(Some(z)), Some(CodeUnit(6)));
            b.finish().unwrap()
        };

        let run_case = |insts: Vec<CanonOp>, value_count: usize, extra_ir: &MethodIr| -> bool {
            let ref_fn = |req: MethodId| -> Option<MethodIr> {
                if req == m_values {
                    Some(values_ir.clone())
                } else if req == m_s {
                    Some(s_ir.clone())
                } else if req == m_w_ctor {
                    Some(w_ctor_ir.clone())
                } else if req == m_w_extra {
                    Some(extra_ir.clone())
                } else {
                    None
                }
            };
            let ctx = CanonCtx {
                program: &prog,
                calling_class: Some(e_ty),
                is_instance_method: false,
                is_clinit: true,
                reference: &ref_fn,
                value_types: None,
                inst_provs: None,
                term_provs: None,
                kotlin: None,
                unit_cache: None,
            };
            let cache = CanonCache::new(&prog);
            let mut c = CanonIr {
                entry: CanonBlockId(0),
                params: vec![],
                blocks: vec![CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: insts
                        .into_iter()
                        .map(|op| CanonInst {
                            op,
                            prov: "i".into(),
                        })
                        .collect(),
                    term: CanonTerm::Return(None),
                    term_prov: "ret".into(),
                    catches: vec![],
                    preds: vec![],
                }],
                value_count,
                def_block: vec![],
                def_is_entry: vec![],
                value_types: vec![None; value_count],
            };
            let mut fuel = Fuel::new(100_000);
            canonicalise_enum_entries_values_copy(&mut c, &ctx, &cache, &mut fuel).unwrap()
        };

        let base_ops = vec![
            CanonOp::NewArray {
                dst: CanonValueId(0),
                ty: arr_ty,
                len: CanonOperand::Const(CanonConst::I32(1)),
            },
            CanonOp::StaticPut {
                kind: ElemKind::Object,
                field: CanonField::Defined(values_fid),
                value: CanonOperand::Val(CanonValueId(0)),
            },
            CanonOp::Invoke {
                dst: Some(CanonValueId(1)),
                kind: CanonInvokeKind::Static,
                target: CanonMethod::Defined(m_values),
                args: vec![],
            },
            CanonOp::Invoke {
                dst: Some(CanonValueId(2)),
                kind: CanonInvokeKind::Static,
                target: CanonMethod::Defined(m_s),
                args: vec![CanonOperand::Val(CanonValueId(1))],
            },
        ];

        // 1. Positive baseline: fresh non-null array + read-only wrapper -> folds!
        assert!(
            run_case(base_ops.clone(), 3, &w_extra_readonly),
            "fresh non-null $VALUES with read-only wrapper should fold s(values()) -> s($VALUES)"
        );

        // 2. Negative: `$VALUES = null` (`Const(0)`) -> MUST NOT fold!
        assert!(
            !run_case(
                vec![
                    CanonOp::StaticPut {
                        kind: ElemKind::Object,
                        field: CanonField::Defined(values_fid),
                        value: CanonOperand::Const(CanonConst::I32(0)),
                    },
                    CanonOp::Invoke {
                        dst: Some(CanonValueId(0)),
                        kind: CanonInvokeKind::Static,
                        target: CanonMethod::Defined(m_values),
                        args: vec![],
                    },
                    CanonOp::Invoke {
                        dst: Some(CanonValueId(1)),
                        kind: CanonInvokeKind::Static,
                        target: CanonMethod::Defined(m_s),
                        args: vec![CanonOperand::Val(CanonValueId(0))],
                    },
                ],
                2,
                &w_extra_readonly,
            ),
            "null $VALUES must NOT fold (values() throws NPE)"
        );

        // 3. Negative: `$VALUES` overwritten with `Const(0)` null before `values()` -> MUST NOT fold!
        let mut overwritten_null = base_ops.clone();
        overwritten_null.insert(
            2,
            CanonOp::StaticPut {
                kind: ElemKind::Object,
                field: CanonField::Defined(values_fid),
                value: CanonOperand::Const(CanonConst::I32(0)),
            },
        );
        assert!(
            !run_case(overwritten_null, 3, &w_extra_readonly),
            "overwriting $VALUES with null before values() must invalidate values_store"
        );

        // 4. Negative: intervening effectful `Invoke` between `values_store` and `values()` -> MUST NOT fold!
        let mut intervening_call = base_ops.clone();
        intervening_call.insert(
            2,
            CanonOp::Invoke {
                dst: None,
                kind: CanonInvokeKind::Static,
                target: CanonMethod::Defined(m_hook),
                args: vec![],
            },
        );
        assert!(
            !run_case(intervening_call, 3, &w_extra_readonly),
            "intervening Invoke between $VALUES store and s(values()) must invalidate values_store"
        );

        // 5. Negative: `arr_v` mutated via `ArrayPut` AFTER `s(values())` -> MUST NOT fold!
        let mut mutated_after = base_ops.clone();
        mutated_after.push(CanonOp::ArrayPut {
            kind: ElemKind::Object,
            array: CanonOperand::Val(CanonValueId(0)),
            index: CanonOperand::Const(CanonConst::I32(0)),
            value: CanonOperand::Const(CanonConst::I32(0)),
        });
        assert!(
            !run_case(mutated_after, 3, &w_extra_readonly),
            "mutating arr_v after s(values()) must prevent folding"
        );

        // 6. Negative: wrapper `LW;` returns/exposes its `private final` array field -> MUST NOT fold!
        assert!(
            !run_case(base_ops.clone(), 3, &w_extra_leaks),
            "wrapper that returns its private final array field must NOT satisfy enum_entries_keeps_array"
        );

        // 7. Negative: wrapper `LW;` mutates elements of its `private final` array field -> MUST NOT fold!
        assert!(
            !run_case(base_ops, 3, &w_extra_mutates),
            "wrapper that mutates its private final array field must NOT satisfy enum_entries_keeps_array"
        );
    }

    #[test]
    fn ctor_field_forwarding_invalidates_on_alias_put_and_delegating_init() {
        let bytes = build_nested_class_dex(0x01, "this$0", false);
        let dex = dexrs_format::Dex::open(&bytes).expect("open nested dex");
        let mut prog = Program::new();
        prog.add_dex("ctor.dex", dex, dexrs_model::Role::Primary)
            .expect("add_dex");
        prog.finish().expect("finish");

        let syms = prog.symbols();
        let outer_ty = syms.lookup_type("LOuter;").unwrap();
        let nested_ty = syms.lookup_type("LOuter$Nested;").unwrap();
        let fid = syms.lookup_field(nested_ty, "this$0", outer_ty).unwrap();
        let nested_ctor = prog.class(nested_ty).unwrap().methods[0].id;
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: Some(nested_ty),
            is_instance_method: true,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };

        // Case 1: `this.this$0 = p1; alias.this$0 = p2; r = this.this$0;` — MUST NOT forward `p1`!
        let mut ir1 = IrBuilder::new(nested_ctor, MethodMeta::default());
        let b1 = ir1.new_block(CodeUnit(0));
        ir1.set_entry(b1);
        let this_v = ir1.new_param(TypeHint::Exact(nested_ty));
        let p1 = ir1.new_param(TypeHint::Exact(outer_ty));
        let p2 = ir1.new_param(TypeHint::Exact(outer_ty));
        let alias = ir1.new_param(TypeHint::Exact(nested_ty));
        ir1.push_inst(
            b1,
            Op::InstancePut {
                kind: ElemKind::Object,
                obj: this_v,
                field: fid,
                value: p1,
            },
            CodeUnit(0),
        );
        ir1.push_inst(
            b1,
            Op::InstancePut {
                kind: ElemKind::Object,
                obj: alias,
                field: fid,
                value: p2,
            },
            CodeUnit(2),
        );
        let got1 = ir1.new_value(TypeHint::Exact(outer_ty));
        ir1.push_inst(
            b1,
            Op::InstanceGet {
                dst: got1,
                kind: ElemKind::Object,
                obj: this_v,
                field: fid,
            },
            CodeUnit(4),
        );
        ir1.set_term(b1, Terminator::Return(Some(got1)), Some(CodeUnit(6)));
        let mut fuel = Fuel::new(100_000);
        let c1 = canonicalise(&ir1.finish().unwrap(), &ctx, &mut fuel).unwrap();
        assert!(
            c1.blocks[0]
                .insts
                .iter()
                .any(|i| matches!(i.op, CanonOp::InstanceGet { field: CanonField::Defined(f), .. } if f == fid)),
            "InstancePut through another SSA value must invalidate Step 2c forwarding"
        );

        // Case 2: `this.this$0 = p1; this.<init>(p2); r = this.this$0;` — MUST NOT forward `p1`!
        let mut ir2 = IrBuilder::new(nested_ctor, MethodMeta::default());
        let b2 = ir2.new_block(CodeUnit(0));
        ir2.set_entry(b2);
        let this_v2 = ir2.new_param(TypeHint::Exact(nested_ty));
        let p1_2 = ir2.new_param(TypeHint::Exact(outer_ty));
        let p2_2 = ir2.new_param(TypeHint::Exact(outer_ty));
        ir2.push_inst(
            b2,
            Op::InstancePut {
                kind: ElemKind::Object,
                obj: this_v2,
                field: fid,
                value: p1_2,
            },
            CodeUnit(0),
        );
        let del_args = ir2.operands(&[this_v2, p2_2]);
        ir2.push_inst(
            b2,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(nested_ctor),
                args: del_args,
            },
            CodeUnit(2),
        );
        let got2 = ir2.new_value(TypeHint::Exact(outer_ty));
        ir2.push_inst(
            b2,
            Op::InstanceGet {
                dst: got2,
                kind: ElemKind::Object,
                obj: this_v2,
                field: fid,
            },
            CodeUnit(4),
        );
        ir2.set_term(b2, Terminator::Return(Some(got2)), Some(CodeUnit(6)));
        let mut fuel2 = Fuel::new(100_000);
        let c2 = canonicalise(&ir2.finish().unwrap(), &ctx, &mut fuel2).unwrap();
        assert!(
            c2.blocks[0]
                .insts
                .iter()
                .any(|i| matches!(i.op, CanonOp::InstanceGet { field: CanonField::Defined(f), .. } if f == fid)),
            "delegating this.<init>(...) must clear Step 2c forwarding"
        );
    }

    #[test]
    fn class_is_init_free_accepts_pure_companion_and_jdk_exceptions_and_rejects_effectful_clinit() {
        let path = dexrs_testkit::fixtures_dir().join("kotlin-classes.dex");
        let bytes = std::fs::read(&path).expect("read kotlin-classes.dex");
        let dex = dexrs_format::Dex::open(&bytes).expect("open kotlin-classes.dex");
        let mut prog = Program::new();
        prog.add_dex("kotlin-classes.dex", dex, dexrs_model::Role::Primary)
            .expect("add_dex");
        prog.finish().expect("finish");

        let syms = prog.symbols();
        let obj_ty = prog.object_type();
        let obj_init = syms
            .method_ids()
            .find(|&m| {
                syms.get_method(m).is_some_and(|ms| {
                    ms.class == obj_ty && syms.get_string(ms.name) == Some("<init>")
                })
            })
            .unwrap();

        // Find any class in `kotlin-classes.dex` that declares `<clinit>` and extends `Object`,
        // plus any class with `<init>()` extending `Object` to act as a companion.
        let (owner_ty, owner_clinit) = prog
            .classes()
            .find_map(|cd| {
                if cd.superclass != Some(obj_ty) || !cd.interfaces.is_empty() {
                    return None;
                }
                let clinit = cd.methods.iter().find(|m| {
                    syms.get_method(m.id).and_then(|s| syms.get_string(s.name)) == Some("<clinit>")
                })?;
                Some((cd.ty, clinit.id))
            })
            .expect("class with <clinit> in kotlin-classes.dex");
        let (comp_ty, comp_init) = prog
            .classes()
            .find_map(|cd| {
                if cd.ty == owner_ty || cd.superclass != Some(obj_ty) || !cd.interfaces.is_empty() {
                    return None;
                }
                if cd.methods.iter().any(|m| {
                    syms.get_method(m.id).and_then(|s| syms.get_string(s.name)) == Some("<clinit>")
                }) {
                    return None;
                }
                let init = cd.methods.iter().find(|m| {
                    syms.get_method(m.id).and_then(|s| syms.get_string(s.name)) == Some("<init>")
                })?;
                Some((cd.ty, init.id))
            })
            .expect("init-free companion class in kotlin-classes.dex");

        // Pure `<init>` calling `Object.<init>()` on `comp_ty`.
        let mut init_b = IrBuilder::new(comp_init, MethodMeta::default());
        let ib = init_b.new_block(CodeUnit(0));
        init_b.set_entry(ib);
        let ithis = init_b.new_param(TypeHint::Exact(comp_ty));
        let iargs = init_b.operands(&[ithis]);
        init_b.push_inst(
            ib,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(obj_init),
                args: iargs,
            },
            CodeUnit(0),
        );
        init_b.set_term(ib, Terminator::Return(None), Some(CodeUnit(2)));
        let pure_init_ir = init_b.finish().unwrap();

        // Positive 1: `owner_ty.<clinit>()` allocates pure `comp_ty` + calls pure `<init>()` -> init-free!
        let mut cl_b = IrBuilder::new(owner_clinit, MethodMeta::default());
        let cb = cl_b.new_block(CodeUnit(0));
        cl_b.set_entry(cb);
        let nv = cl_b.new_value(TypeHint::Exact(comp_ty));
        cl_b.push_inst(
            cb,
            Op::NewInstance {
                dst: nv,
                ty: comp_ty,
            },
            CodeUnit(0),
        );
        let cargs = cl_b.operands(&[nv]);
        cl_b.push_inst(
            cb,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(comp_init),
                args: cargs,
            },
            CodeUnit(2),
        );
        cl_b.set_term(cb, Terminator::Return(None), Some(CodeUnit(4)));
        let pure_clinit_ir = cl_b.finish().unwrap();

        let cache_pos = CanonCache::new(&prog);
        let ref_pos = |req: MethodId| -> Option<MethodIr> {
            if req == owner_clinit {
                Some(pure_clinit_ir.clone())
            } else if req == comp_init {
                Some(pure_init_ir.clone())
            } else {
                None
            }
        };
        assert!(
            cache_pos.class_is_init_free(&prog, &ref_pos, owner_ty),
            "pure Companion/singleton <clinit> must be recognized as init-free"
        );

        // Positive 2: Well-known JDK exceptions (if referenced in DEX) are init-free!
        if let Some(iae) = syms.lookup_type("Ljava/lang/IllegalArgumentException;") {
            assert!(cache_pos.class_is_init_free(&prog, &ref_pos, iae));
        }

        // Negative 1: `<clinit>` that throws -> NOT init-free!
        let mut bad_cl = IrBuilder::new(owner_clinit, MethodMeta::default());
        let bcb = bad_cl.new_block(CodeUnit(0));
        bad_cl.set_entry(bcb);
        let null_v = bad_cl.new_value(TypeHint::Exact(owner_ty));
        bad_cl.push_inst(
            bcb,
            Op::Const {
                dst: null_v,
                value: ConstValue::I32(0),
            },
            CodeUnit(0),
        );
        bad_cl.set_term(bcb, Terminator::Throw(null_v), Some(CodeUnit(2)));
        let bad_clinit_ir = bad_cl.finish().unwrap();

        let cache_neg = CanonCache::new(&prog);
        let ref_neg = |req: MethodId| (req == owner_clinit).then(|| bad_clinit_ir.clone());
        assert!(
            !cache_neg.class_is_init_free(&prog, &ref_neg, owner_ty),
            "throwing <clinit> must NOT be treated as init-free"
        );

        // Negative 2: `<clinit>` allocates `comp_ty` whose `<init>` is NOT pure (throws) -> NOT init-free!
        let mut bad_init = IrBuilder::new(comp_init, MethodMeta::default());
        let bib = bad_init.new_block(CodeUnit(0));
        bad_init.set_entry(bib);
        let bthis = bad_init.new_param(TypeHint::Exact(comp_ty));
        bad_init.set_term(bib, Terminator::Throw(bthis), Some(CodeUnit(0)));
        let bad_init_ir = bad_init.finish().unwrap();

        let cache_neg2 = CanonCache::new(&prog);
        let ref_neg2 = |req: MethodId| -> Option<MethodIr> {
            if req == owner_clinit {
                Some(pure_clinit_ir.clone())
            } else if req == comp_init {
                Some(bad_init_ir.clone())
            } else {
                None
            }
        };
        assert!(
            !cache_neg2.class_is_init_free(&prog, &ref_neg2, owner_ty),
            "Companion with non-pure <init> must NOT be treated as init-free"
        );
    }

    #[test]
    fn class_ctors_always_init_owner_positive_and_negative() {
        let dex_bytes = build_nested_class_dex(0x01, "this$0", false);
        let dex = dexrs_format::Dex::open(&dex_bytes).expect("open nested dex");
        let mut prog = Program::new();
        prog.add_dex("builder.dex", dex, dexrs_model::Role::Primary)
            .expect("add_dex");
        prog.finish().expect("finish");

        let syms = prog.symbols();
        let outer_ty = syms.lookup_type("LOuter;").unwrap();
        let nested_ty = syms.lookup_type("LOuter$Nested;").unwrap();
        let nested_ctor = prog.class(nested_ty).unwrap().methods[0].id;
        let obj_init = syms
            .method_ids()
            .find(|&m| {
                syms.get_method(m).is_some_and(|ms| {
                    ms.class == prog.object_type() && syms.get_string(ms.name) == Some("<init>")
                })
            })
            .unwrap();

        // Positive: `Nested.<init>()` executes `NewInstance(Outer)` before any escaping op.
        let mut b_pos = IrBuilder::new(nested_ctor, MethodMeta::default());
        let bp = b_pos.new_block(CodeUnit(0));
        b_pos.set_entry(bp);
        let this_p = b_pos.new_param(TypeHint::Exact(nested_ty));
        let nv = b_pos.new_value(TypeHint::Exact(outer_ty));
        b_pos.push_inst(
            bp,
            Op::NewInstance {
                dst: nv,
                ty: outer_ty,
            },
            CodeUnit(0),
        );
        let oargs = b_pos.operands(&[this_p]);
        b_pos.push_inst(
            bp,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(obj_init),
                args: oargs,
            },
            CodeUnit(2),
        );
        b_pos.set_term(bp, Terminator::Return(None), Some(CodeUnit(4)));
        let pos_ir = b_pos.finish().unwrap();

        let ref_pos = |req: MethodId| (req == nested_ctor).then(|| pos_ir.clone());
        let ctx_pos = CanonCtx {
            program: &prog,
            calling_class: Some(nested_ty),
            is_instance_method: true,
            is_clinit: false,
            reference: &ref_pos,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let mut fuel = Fuel::new(100_000);
        assert!(
            class_ctors_always_init_owner(nested_ty, outer_ty, &ctx_pos, &mut fuel).unwrap(),
            "constructor triggering Outer.<clinit>() before any escaping op must return true"
        );

        // Negative: `Nested.<init>()` calls `Object.<init>(this)` BEFORE `NewInstance(Outer)`
        // (an escaping invoke happens before `Outer.<clinit>()`) -> MUST return false!
        let mut b_neg = IrBuilder::new(nested_ctor, MethodMeta::default());
        let bn = b_neg.new_block(CodeUnit(0));
        b_neg.set_entry(bn);
        let this_n = b_neg.new_param(TypeHint::Exact(nested_ty));
        let nargs = b_neg.operands(&[this_n]);
        b_neg.push_inst(
            bn,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(obj_init),
                args: nargs,
            },
            CodeUnit(0),
        );
        let nv2 = b_neg.new_value(TypeHint::Exact(outer_ty));
        b_neg.push_inst(
            bn,
            Op::NewInstance {
                dst: nv2,
                ty: outer_ty,
            },
            CodeUnit(2),
        );
        b_neg.set_term(bn, Terminator::Return(None), Some(CodeUnit(4)));
        let neg_ir = b_neg.finish().unwrap();

        let ref_neg = |req: MethodId| (req == nested_ctor).then(|| neg_ir.clone());
        let ctx_neg = CanonCtx {
            program: &prog,
            calling_class: Some(nested_ty),
            is_instance_method: true,
            is_clinit: false,
            reference: &ref_neg,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let mut fuel2 = Fuel::new(100_000);
        assert!(
            !class_ctors_always_init_owner(nested_ty, outer_ty, &ctx_neg, &mut fuel2).unwrap(),
            "constructor with an Invoke before Outer.<clinit>() must return false"
        );
    }

    #[test]
    fn check_cast_hoist_across_null_guard_and_phi_arm_safe_cast() {
        let dex_bytes = build_nested_class_dex(0x01, "this$0", false);
        let dex = dexrs_format::Dex::open(&dex_bytes).expect("open dex");
        let mut prog = Program::new();
        prog.add_dex("cast.dex", dex, dexrs_model::Role::Primary)
            .expect("add_dex");
        prog.finish().expect("finish");

        let syms = prog.symbols();
        let outer_ty = syms.lookup_type("LOuter;").unwrap();
        let obj_ty = prog.object_type();
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: Some(outer_ty),
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let cache = CanonCache::new(&prog);

        // Positive 1: Catch-free `if (p0 == null) goto b_null else b_nn; b_nn: v1 = (Outer) p0; return v1`
        // -> hoisted into `b0` before `If`!
        let make_null_guard = |nn_catches: Vec<CanonCatch>, extra_before: bool| -> CanonIr {
            let mut nn_insts = Vec::new();
            if extra_before {
                nn_insts.push(CanonInst {
                    op: CanonOp::NullCheck {
                        obj: CanonOperand::Val(CanonValueId(0)),
                    },
                    prov: "nc".into(),
                });
            }
            nn_insts.push(CanonInst {
                op: CanonOp::CheckCast {
                    dst: CanonValueId(1),
                    obj: CanonOperand::Val(CanonValueId(0)),
                    ty: outer_ty,
                },
                prov: "cc".into(),
            });
            let mut c = CanonIr {
                params: vec![CanonValueId(0)],
                entry: CanonBlockId(0),
                blocks: vec![
                    CanonBlock {
                        phis: vec![],
                        exception: None,
                        insts: vec![],
                        term: CanonTerm::If {
                            pred: CanonPred::Int(Cond::Eq),
                            lhs: CanonOperand::Val(CanonValueId(0)),
                            rhs: CanonOperand::Const(CanonConst::I32(0)),
                            then_: CanonBlockId(1),
                            else_: CanonBlockId(2),
                        },
                        term_prov: "if".into(),
                        catches: vec![],
                        preds: vec![],
                    },
                    CanonBlock {
                        phis: vec![],
                        exception: None,
                        insts: vec![],
                        term: CanonTerm::Return(Some(CanonOperand::Const(CanonConst::I32(0)))),
                        term_prov: "null".into(),
                        catches: vec![],
                        preds: vec![],
                    },
                    CanonBlock {
                        phis: vec![],
                        exception: None,
                        insts: nn_insts,
                        term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
                        term_prov: "nn".into(),
                        catches: nn_catches,
                        preds: vec![],
                    },
                ],
                value_count: 2,
                def_block: vec![],
                def_is_entry: vec![],
                value_types: vec![Some(obj_ty), Some(outer_ty)],
            };
            c.rebuild_indices();
            c
        };

        let mut c_pos = make_null_guard(vec![], false);
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        assert!(eliminate_safe_casts(&mut c_pos, &ctx, &cache, &mut clean, &mut fuel).unwrap());
        assert!(
            matches!(
                c_pos.blocks[0].insts.last().map(|x| &x.op),
                Some(CanonOp::CheckCast { ty, .. }) if *ty == outer_ty
            ),
            "leading CheckCast in catch-free non-null arm must be hoisted into b0"
        );
        assert!(c_pos.blocks[2].insts.is_empty());

        // Negative 1: Intervening instruction before CheckCast -> MUST NOT hoist!
        let mut c_extra = make_null_guard(vec![], true);
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        assert!(!eliminate_safe_casts(&mut c_extra, &ctx, &cache, &mut clean, &mut fuel).unwrap());
        assert!(c_extra.blocks[0].insts.is_empty());

        // Negative 2: Non-empty catches on non-null arm -> MUST NOT hoist!
        let mut c_catch = make_null_guard(
            vec![CanonCatch {
                ty: None,
                handler: CanonBlockId(1),
            }],
            false,
        );
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        assert!(!eliminate_safe_casts(&mut c_catch, &ctx, &cache, &mut clean, &mut fuel).unwrap());
        assert!(c_catch.blocks[0].insts.is_empty());

        // Positive 2 (phi-arm safe cast): `p = phi [Outer, null]` + `CheckCast(p, Outer)` -> eliminated!
        let make_phi_cast = |arm1_ty: TypeId| -> CanonIr {
            let mut c = CanonIr {
                params: vec![CanonValueId(0), CanonValueId(1)],
                entry: CanonBlockId(0),
                blocks: vec![
                    CanonBlock {
                        phis: vec![],
                        exception: None,
                        insts: vec![],
                        term: CanonTerm::If {
                            pred: CanonPred::Int(Cond::Eq),
                            lhs: CanonOperand::Val(CanonValueId(0)),
                            rhs: CanonOperand::Const(CanonConst::I32(0)),
                            then_: CanonBlockId(1),
                            else_: CanonBlockId(2),
                        },
                        term_prov: "if".into(),
                        catches: vec![],
                        preds: vec![],
                    },
                    CanonBlock {
                        phis: vec![],
                        exception: None,
                        insts: vec![],
                        term: CanonTerm::Goto(CanonBlockId(3)),
                        term_prov: "g1".into(),
                        catches: vec![],
                        preds: vec![],
                    },
                    CanonBlock {
                        phis: vec![],
                        exception: None,
                        insts: vec![],
                        term: CanonTerm::Goto(CanonBlockId(3)),
                        term_prov: "g2".into(),
                        catches: vec![],
                        preds: vec![],
                    },
                    CanonBlock {
                        phis: vec![CanonPhi {
                            dst: CanonValueId(2),
                            args: vec![
                                CanonOperand::Val(CanonValueId(0)),
                                CanonOperand::Val(CanonValueId(1)),
                            ],
                        }],
                        exception: None,
                        insts: vec![CanonInst {
                            op: CanonOp::CheckCast {
                                dst: CanonValueId(3),
                                obj: CanonOperand::Val(CanonValueId(2)),
                                ty: outer_ty,
                            },
                            prov: "cc".into(),
                        }],
                        term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(3)))),
                        term_prov: "ret".into(),
                        catches: vec![],
                        preds: vec![],
                    },
                ],
                value_count: 4,
                def_block: vec![],
                def_is_entry: vec![],
                value_types: vec![Some(outer_ty), Some(arm1_ty), None, Some(outer_ty)],
            };
            c.rebuild_indices();
            c
        };

        let mut c_phi_ok = make_phi_cast(outer_ty);
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        assert!(eliminate_safe_casts(&mut c_phi_ok, &ctx, &cache, &mut clean, &mut fuel).unwrap());
        assert!(
            c_phi_ok.blocks[3].insts.is_empty(),
            "CheckCast on phi whose every arm is subtype of target must be eliminated"
        );

        // Negative 3: `p = phi [Outer, Object]` + `CheckCast(p, Outer)` -> MUST be kept!
        let mut c_phi_bad = make_phi_cast(obj_ty);
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        assert!(
            !eliminate_safe_casts(&mut c_phi_bad, &ctx, &cache, &mut clean, &mut fuel).unwrap()
        );
        assert_eq!(
            c_phi_bad.blocks[3].insts.len(),
            1,
            "CheckCast on phi with Object arm must NOT be eliminated"
        );
    }

    #[test]
    fn string_to_string_and_adjacent_const_sb_append_positive_and_negative() {
        let mut prog = Program::new();
        prog.finish().expect("finish");
        let syms = prog.symbols();
        // Use a small real DEX that references StringBuilder & String.
        let bytes = build_enum_entries_dex();
        let dex = dexrs_format::Dex::open(&bytes).expect("open dex");
        let mut prog = Program::new();
        prog.add_dex("sb.dex", dex, dexrs_model::Role::Primary)
            .expect("add_dex");
        prog.finish().expect("finish");
        let obj_ty = prog.object_type();
        let _ = syms;

        // Construct a CanonIr with external StringBuilder/String targets using a synthetic cache.
        let mut cache = CanonCache::new(&prog);
        let sb_ty = TypeId(100);
        let str_ty = TypeId(101);
        cache.sb_ty = Some(sb_ty);
        cache.str_ty = Some(str_ty);
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let ext = |cls: TypeId, name: &str, desc: &str| CanonMethod::External {
            class: cls,
            name: Rc::from(name),
            desc: Rc::from(desc),
            is_std_box_value_of: false,
        };
        let utf16 = |s: &str| {
            CanonOperand::Const(CanonConst::Str(Rc::from(
                s.encode_utf16().collect::<Vec<_>>(),
            )))
        };

        // Positive 1 + 2: `new SB().append("a").append(33).append(')').toString().toString()`
        // -> `new SB(); <init>("a33)"); toString()` (no redundant `String.toString()`!).
        let mut c_pos = CanonIr {
            params: vec![],
            entry: CanonBlockId(0),
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    CanonInst {
                        op: CanonOp::NewInstance {
                            dst: CanonValueId(0),
                            ty: sb_ty,
                        },
                        prov: "new".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target: ext(sb_ty, "<init>", "()V"),
                            args: vec![CanonOperand::Val(CanonValueId(0))],
                        },
                        prov: "init".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Virtual,
                            target: ext(
                                sb_ty,
                                "append",
                                "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
                            ),
                            args: vec![CanonOperand::Val(CanonValueId(0)), utf16("a")],
                        },
                        prov: "a1".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Virtual,
                            target: ext(sb_ty, "append", "(I)Ljava/lang/StringBuilder;"),
                            args: vec![
                                CanonOperand::Val(CanonValueId(0)),
                                CanonOperand::Const(CanonConst::I32(33)),
                            ],
                        },
                        prov: "a2".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Virtual,
                            target: ext(sb_ty, "append", "(C)Ljava/lang/StringBuilder;"),
                            args: vec![
                                CanonOperand::Val(CanonValueId(0)),
                                CanonOperand::Const(CanonConst::I32(i32::from(b')'))),
                            ],
                        },
                        prov: "a3".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: Some(CanonValueId(1)),
                            kind: CanonInvokeKind::Virtual,
                            target: ext(sb_ty, "toString", "()Ljava/lang/String;"),
                            args: vec![CanonOperand::Val(CanonValueId(0))],
                        },
                        prov: "ts1".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: Some(CanonValueId(2)),
                            kind: CanonInvokeKind::Virtual,
                            target: ext(str_ty, "toString", "()Ljava/lang/String;"),
                            args: vec![CanonOperand::Val(CanonValueId(1))],
                        },
                        prov: "ts2".into(),
                    },
                ],
                term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(2)))),
                term_prov: "ret".into(),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 3,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(sb_ty), Some(str_ty), Some(str_ty)],
        };
        c_pos.rebuild_indices();
        let mut fuel = Fuel::new(100_000);
        for _ in 0..4 {
            if !canonicalise_string_builders(&mut c_pos, &ctx, &cache, &mut fuel).unwrap() {
                break;
            }
        }
        assert_eq!(
            c_pos.blocks[0].insts.len(),
            3,
            "expected [NewInstance, <init>(\"a33)\"), SB.toString()], got {:?}",
            c_pos.blocks[0].insts
        );
        assert_eq!(
            c_pos.blocks[0].term,
            CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
            "redundant String.toString() on SB.toString() must be eliminated"
        );
        let init_arg = match &c_pos.blocks[0].insts[1].op {
            CanonOp::Invoke { args, .. } => args.get(1).cloned(),
            _ => None,
        };
        assert_eq!(init_arg, Some(utf16("a33)")));

        // Negative: `p0.toString()` on an unproven parameter `String p0` (may be null!) MUST be kept!
        let mut c_neg = CanonIr {
            params: vec![CanonValueId(0)],
            entry: CanonBlockId(0),
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![CanonInst {
                    op: CanonOp::Invoke {
                        dst: Some(CanonValueId(1)),
                        kind: CanonInvokeKind::Virtual,
                        target: ext(obj_ty, "toString", "()Ljava/lang/String;"),
                        args: vec![CanonOperand::Val(CanonValueId(0))],
                    },
                    prov: "ts".into(),
                }],
                term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
                term_prov: "ret".into(),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 2,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(str_ty), Some(str_ty)],
        };
        c_neg.rebuild_indices();
        let mut fuel2 = Fuel::new(100_000);
        assert!(!canonicalise_string_builders(&mut c_neg, &ctx, &cache, &mut fuel2).unwrap());
        assert_eq!(
            c_neg.blocks[0].insts.len(),
            1,
            "toString() on possibly-null parameter must NOT be eliminated"
        );
    }

    #[test]
    fn multi_op_accessor_inlines_and_first_eff_clinit_guard_blocks_unsafe_order() {
        use dexrs_format::access::AccessFlags;

        let flags = (AccessFlags::STATIC | AccessFlags::SYNTHETIC).bits();
        let bytes = build_single_static_method_dex(flags);
        let dex = dexrs_format::Dex::open(&bytes).expect("open minimal dex");
        let mut prog = Program::new();
        prog.add_dex("acc.dex", dex, dexrs_model::Role::Primary)
            .expect("add_dex");
        prog.finish().expect("finish");

        let cls_ty = prog.symbols().lookup_type("LTest;").unwrap();
        let mid = prog.class(cls_ty).unwrap().methods[0].id;
        let fake_fid = FieldId(0);

        // Positive: synthetic static compound-assignment accessor (`InstanceGet` + `Add` + `InstancePut` = 2 primary ops).
        let mut cb = IrBuilder::new(mid, MethodMeta::default());
        let ce = cb.new_block(CodeUnit(0));
        cb.set_entry(ce);
        let cp = cb.new_param(TypeHint::Exact(cls_ty));
        let cur_v = cb.new_value(TypeHint::Int32);
        cb.push_inst(
            ce,
            Op::InstanceGet {
                dst: cur_v,
                kind: ElemKind::Int,
                obj: cp,
                field: fake_fid,
            },
            CodeUnit(0),
        );
        let one_v = cb.new_value(TypeHint::Int32);
        cb.push_inst(
            ce,
            Op::Const {
                dst: one_v,
                value: ConstValue::I32(1),
            },
            CodeUnit(1),
        );
        let next_v = cb.new_value(TypeHint::Int32);
        cb.push_inst(
            ce,
            Op::Binary {
                dst: next_v,
                op: BinOp::Add,
                kind: NumKind::Int,
                lhs: cur_v,
                rhs: one_v,
            },
            CodeUnit(2),
        );
        cb.push_inst(
            ce,
            Op::InstancePut {
                kind: ElemKind::Int,
                obj: cp,
                field: fake_fid,
                value: next_v,
            },
            CodeUnit(3),
        );
        cb.set_term(ce, Terminator::Return(Some(next_v)), Some(CodeUnit(4)));
        let callee_ir = cb.finish().unwrap();

        let ref_fn = |req: MethodId| (req == mid).then(|| callee_ir.clone());
        let ctx = CanonCtx {
            program: &prog,
            calling_class: Some(cls_ty),
            is_instance_method: false,
            is_clinit: false,
            reference: &ref_fn,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let mut c = CanonIr {
            params: vec![CanonValueId(0)],
            entry: CanonBlockId(0),
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![CanonInst {
                    op: CanonOp::Invoke {
                        dst: Some(CanonValueId(1)),
                        kind: CanonInvokeKind::Static,
                        target: CanonMethod::Defined(mid),
                        args: vec![CanonOperand::Val(CanonValueId(0))],
                    },
                    prov: "call".into(),
                }],
                term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
                term_prov: "ret".into(),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 2,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![Some(cls_ty), None],
        };
        c.rebuild_indices();
        let cache = CanonCache::new(&prog);
        let mut fuel = Fuel::new(100_000);
        assert!(
            inline_accessors(&mut c, &ctx, &cache, false, &mut fuel).unwrap(),
            "2-primary-op compound assignment synthetic accessor should be inlined"
        );
        assert_eq!(c.blocks[0].insts.len(), 3);

        // Negative: 4 primary ops exceeds cap of 3 -> MUST NOT be recognized as accessor_body!
        let mut cb4 = IrBuilder::new(mid, MethodMeta::default());
        let ce4 = cb4.new_block(CodeUnit(0));
        cb4.set_entry(ce4);
        let cp4 = cb4.new_param(TypeHint::Exact(cls_ty));
        let mut last_v = cp4;
        for step in 0..4u32 {
            let v = cb4.new_value(TypeHint::Int32);
            cb4.push_inst(
                ce4,
                Op::InstanceGet {
                    dst: v,
                    kind: ElemKind::Int,
                    obj: cp4,
                    field: fake_fid,
                },
                CodeUnit(step),
            );
            last_v = v;
        }
        cb4.set_term(ce4, Terminator::Return(Some(last_v)), Some(CodeUnit(5)));
        let callee4 = cb4.finish().unwrap();
        let ref4 = |req: MethodId| (req == mid).then(|| callee4.clone());
        let ctx4 = CanonCtx {
            reference: &ref4,
            ..ctx
        };
        let mut fuel4 = Fuel::new(100_000);
        assert!(
            accessor_body(mid, &ctx4, &cache, &mut fuel4)
                .unwrap()
                .is_none(),
            "4-primary-op body must NOT be accepted as an accessor"
        );
    }

    #[test]
    fn sink_const_new_array_and_negative_negative_or_dynamic_len() {
        let dex_bytes = build_nested_class_dex(0x01, "this$0", false);
        let dex = dexrs_format::Dex::open(&dex_bytes).expect("open dex");
        let mut prog = Program::new();
        prog.add_dex("arr.dex", dex, dexrs_model::Role::Primary)
            .expect("add_dex");
        prog.finish().expect("finish");
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: None,
            is_instance_method: false,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let cache = CanonCache::new(&prog);

        let make_arr_ir = |len: CanonOperand| -> CanonIr {
            let mut c = CanonIr {
                params: vec![CanonValueId(0)],
                entry: CanonBlockId(0),
                blocks: vec![CanonBlock {
                    phis: vec![],
                    exception: None,
                    insts: vec![
                        CanonInst {
                            op: CanonOp::NewArray {
                                dst: CanonValueId(1),
                                ty: prog.object_type(),
                                len,
                            },
                            prov: "na".into(),
                        },
                        CanonInst {
                            op: CanonOp::Invoke {
                                dst: Some(CanonValueId(2)),
                                kind: CanonInvokeKind::Static,
                                target: CanonMethod::Defined(MethodId(0)),
                                args: vec![],
                            },
                            prov: "call".into(),
                        },
                        CanonInst {
                            op: CanonOp::ArrayPut {
                                kind: ElemKind::Object,
                                array: CanonOperand::Val(CanonValueId(1)),
                                index: CanonOperand::Const(CanonConst::I32(0)),
                                value: CanonOperand::Val(CanonValueId(2)),
                            },
                            prov: "ap".into(),
                        },
                    ],
                    term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
                    term_prov: "ret".into(),
                    catches: vec![],
                    preds: vec![],
                }],
                value_count: 3,
                def_block: vec![],
                def_is_entry: vec![],
                value_types: vec![None, None, None],
            };
            c.rebuild_indices();
            c
        };

        // Positive: `NewArray(1)` sinks past unrelated `Invoke` right before `ArrayPut`.
        let mut c_pos = make_arr_ir(CanonOperand::Const(CanonConst::I32(1)));
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        assert!(sink_pure_new_instances(&mut c_pos, &ctx, &cache, &mut clean, &mut fuel).unwrap());
        assert!(matches!(
            c_pos.blocks[0].insts[0].op,
            CanonOp::Invoke { .. }
        ));
        assert!(matches!(
            c_pos.blocks[0].insts[1].op,
            CanonOp::NewArray { .. }
        ));

        // Negative 1: `NewArray(-1)` throws `NegativeArraySizeException` -> MUST NOT sink!
        let mut c_neg = make_arr_ir(CanonOperand::Const(CanonConst::I32(-1)));
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        assert!(!sink_pure_new_instances(&mut c_neg, &ctx, &cache, &mut clean, &mut fuel).unwrap());
        assert!(matches!(
            c_neg.blocks[0].insts[0].op,
            CanonOp::NewArray { .. }
        ));

        // Negative 2: `NewArray(p0)` dynamic length may throw -> MUST NOT sink!
        let mut c_dyn = make_arr_ir(CanonOperand::Val(CanonValueId(0)));
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        assert!(!sink_pure_new_instances(&mut c_dyn, &ctx, &cache, &mut clean, &mut fuel).unwrap());
        assert!(matches!(
            c_dyn.blocks[0].insts[0].op,
            CanonOp::NewArray { .. }
        ));

        // Termination check: `NewArray(1)` immediately followed by `NewInstance` + `<init>(arr)`
        // must NOT oscillate with Step 1!
        let mut c_pair = CanonIr {
            params: vec![],
            entry: CanonBlockId(0),
            blocks: vec![CanonBlock {
                phis: vec![],
                exception: None,
                insts: vec![
                    CanonInst {
                        op: CanonOp::NewArray {
                            dst: CanonValueId(0),
                            ty: prog.object_type(),
                            len: CanonOperand::Const(CanonConst::I32(1)),
                        },
                        prov: "na".into(),
                    },
                    CanonInst {
                        op: CanonOp::NewInstance {
                            dst: CanonValueId(1),
                            ty: prog.object_type(),
                        },
                        prov: "ni".into(),
                    },
                    CanonInst {
                        op: CanonOp::Invoke {
                            dst: None,
                            kind: CanonInvokeKind::Direct,
                            target: CanonMethod::External {
                                class: prog.object_type(),
                                name: Rc::from("<init>"),
                                desc: Rc::from("([Ljava/lang/Object;)V"),
                                is_std_box_value_of: false,
                            },
                            args: vec![
                                CanonOperand::Val(CanonValueId(1)),
                                CanonOperand::Val(CanonValueId(0)),
                            ],
                        },
                        prov: "init".into(),
                    },
                ],
                term: CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
                term_prov: "ret".into(),
                catches: vec![],
                preds: vec![],
            }],
            value_count: 2,
            def_block: vec![],
            def_is_entry: vec![],
            value_types: vec![None, None],
        };
        c_pair.rebuild_indices();
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        assert!(
            !sink_pure_new_instances(&mut c_pair, &ctx, &cache, &mut clean, &mut fuel).unwrap(),
            "NewArray before NewInstance+<init>(arr) must converge immediately without ping-pong"
        );
    }

    #[test]
    fn object_init_hoist_across_if_positive_and_negative() {
        let dex_bytes = build_nested_class_dex(0x01, "this$0", false);
        let dex = dexrs_format::Dex::open(&dex_bytes).expect("open dex");
        let mut prog = Program::new();
        prog.add_dex("objinit.dex", dex, dexrs_model::Role::Primary)
            .expect("add_dex");
        prog.finish().expect("finish");
        let outer_ty = prog.symbols().lookup_type("LOuter;").unwrap();
        let obj_ty = prog.object_type();
        let obj_init_target = CanonMethod::External {
            class: obj_ty,
            name: Rc::from("<init>"),
            desc: Rc::from("()V"),
            is_std_box_value_of: false,
        };
        let no_ref = |_: MethodId| None;
        let ctx = CanonCtx {
            program: &prog,
            calling_class: Some(outer_ty),
            is_instance_method: true,
            is_clinit: false,
            reference: &no_ref,
            value_types: None,
            inst_provs: None,
            term_provs: None,
            kotlin: None,
            unit_cache: None,
        };
        let cache = CanonCache::new(&prog);

        let make_ctor = |arm2_has_init: bool, arm2_has_catch: bool| -> CanonIr {
            let init_inst = CanonInst {
                op: CanonOp::Invoke {
                    dst: None,
                    kind: CanonInvokeKind::Direct,
                    target: obj_init_target.clone(),
                    args: vec![CanonOperand::Val(CanonValueId(0))],
                },
                prov: "sup".into(),
            };
            let arm2_insts = if arm2_has_init {
                vec![init_inst.clone()]
            } else {
                vec![]
            };
            let arm2_catches = if arm2_has_catch {
                vec![CanonCatch {
                    ty: None,
                    handler: CanonBlockId(1),
                }]
            } else {
                vec![]
            };
            let mut c = CanonIr {
                params: vec![CanonValueId(0), CanonValueId(1)],
                entry: CanonBlockId(0),
                blocks: vec![
                    CanonBlock {
                        phis: vec![],
                        exception: None,
                        insts: vec![],
                        term: CanonTerm::If {
                            pred: CanonPred::Int(Cond::Eq),
                            lhs: CanonOperand::Val(CanonValueId(1)),
                            rhs: CanonOperand::Const(CanonConst::I32(1)),
                            then_: CanonBlockId(1),
                            else_: CanonBlockId(2),
                        },
                        term_prov: "if".into(),
                        catches: vec![],
                        preds: vec![],
                    },
                    CanonBlock {
                        phis: vec![],
                        exception: None,
                        insts: vec![init_inst],
                        term: CanonTerm::Return(None),
                        term_prov: "r1".into(),
                        catches: vec![],
                        preds: vec![],
                    },
                    CanonBlock {
                        phis: vec![],
                        exception: None,
                        insts: arm2_insts,
                        term: CanonTerm::Return(None),
                        term_prov: "r2".into(),
                        catches: arm2_catches,
                        preds: vec![],
                    },
                ],
                value_count: 2,
                def_block: vec![],
                def_is_entry: vec![],
                value_types: vec![Some(outer_ty), None],
            };
            c.rebuild_indices();
            c
        };

        // Positive: both arms start with `Object.<init>(this)` -> hoisted to `b0`.
        let mut c_pos = make_ctor(true, false);
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        assert!(
            canonicalise_field_accesses(&mut c_pos, &ctx, &cache, true, &mut clean, &mut fuel)
                .unwrap()
        );
        assert_eq!(c_pos.blocks[0].insts.len(), 1);
        assert!(c_pos.blocks[1].insts.is_empty());
        assert!(c_pos.blocks[2].insts.is_empty());

        // Negative 1: only one arm has `Object.<init>(this)` -> MUST NOT hoist!
        let mut c_one = make_ctor(false, false);
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        assert!(
            !canonicalise_field_accesses(&mut c_one, &ctx, &cache, true, &mut clean, &mut fuel)
                .unwrap()
        );
        assert!(c_one.blocks[0].insts.is_empty());

        // Negative 2: one arm has a catch handler -> MUST NOT hoist!
        let mut c_cat = make_ctor(true, true);
        let mut clean = true;
        let mut fuel = Fuel::new(100_000);
        assert!(
            !canonicalise_field_accesses(&mut c_cat, &ctx, &cache, true, &mut clean, &mut fuel)
                .unwrap()
        );
        assert!(c_cat.blocks[0].insts.is_empty());
    }
}

pub(crate) fn zz(c: char) -> bool { // ZZTOG
    static F: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    F.get_or_init(|| std::env::var("W7OFF").unwrap_or_default()).contains(c)
}
#[allow(dead_code)]
fn zz_old_keeps(
    callee: MethodId,
    ctx: &CanonCtx<'_>,
    cache: &CanonCache,
    fuel: &mut Fuel,
) -> Option<bool> {
    if let Some(&hit) = cache.enum_entries_keeps_array.borrow().get(&callee) {
        return Some(hit);
    }
    let check = (|| -> Option<bool> {
        let Some(ir) = (ctx.reference)(callee) else {
            return Some(false);
        };
        fuel.consume(ir.insts.len() as u64 + ir.blocks.len() as u64 + 1)
            .ok()?;
        let [param] = ir.params.as_slice() else {
            return Some(false);
        };
        let symbols = ctx.program.symbols();
        let collect_casts =
            |ir: &MethodIr, root: dexrs_ir::ValueId| -> BTreeSet<dexrs_ir::ValueId> {
                let mut vals = BTreeSet::from([root]);
                loop {
                    let mut grew = false;
                    for b in &ir.blocks {
                        for id in &b.insts {
                            if let Some(inst) = ir.inst(*id) {
                                if let Op::CheckCast { dst, obj, .. } = &inst.op {
                                    if vals.contains(obj) {
                                        grew |= vals.insert(*dst);
                                    }
                                }
                            }
                        }
                    }
                    if !grew {
                        break;
                    }
                }
                vals
            };
        let p_vals = collect_casts(&ir, *param);
        for blk in &ir.blocks {
            if blk.term.uses().iter().flatten().any(|u| p_vals.contains(u)) {
                return Some(false);
            }
        }
        let mut target: Option<(MethodId, usize)> = None;
        for blk in &ir.blocks {
            for &id in &blk.insts {
                let Some(inst) = ir.inst(id) else {
                    return Some(false);
                };
                if !ir.uses_of(inst).any(|u| p_vals.contains(&u)) {
                    continue;
                }
                if matches!(inst.op, Op::CheckCast { .. }) {
                    continue;
                }
                match &inst.op {
                    Op::Invoke {
                        kind: InvokeKind::Direct,
                        target: InvokeTarget::Method(ctor_mid),
                        args,
                        dst: None,
                    } if target.is_none()
                        && symbols
                            .get_method(*ctor_mid)
                            .and_then(|ms| symbols.get_string(ms.name))
                            == Some("<init>") =>
                    {
                        let op_args = ir.operands_of(*args);
                        let at: Vec<usize> = (0..op_args.len())
                            .filter(|idx| op_args.get(*idx).is_some_and(|v| p_vals.contains(v)))
                            .collect();
                        let fresh = op_args.first().and_then(|r| ir.value(*r)).is_some_and(|r| {
                            matches!(
                                r.def,
                                dexrs_ir::Def::Inst(def_id)
                                    if matches!(ir.inst(def_id).map(|x| &x.op), Some(Op::NewInstance { .. }))
                            )
                        });
                        match at.as_slice() {
                            [arg_idx] if *arg_idx > 0 && fresh => {
                                target = Some((*ctor_mid, *arg_idx));
                            }
                            _ => return Some(false),
                        }
                    }
                    _ => return Some(false),
                }
            }
        }
        let Some((ctor, arg_idx)) = target else {
            return Some(false);
        };
        let Some(class_ty) = symbols.get_method(ctor).map(|ms| ms.class) else {
            return Some(false);
        };
        let Some(cls_def) = ctx.program.class(class_ty) else {
            return Some(false);
        };
        let Some(cir) = (ctx.reference)(ctor) else {
            return Some(false);
        };
        fuel.consume(cir.insts.len() as u64 + cir.blocks.len() as u64 + 1)
            .ok()?;
        let Some(&this) = cir.params.first() else {
            return Some(false);
        };
        let Some(&ctor_param) = cir.params.get(arg_idx) else {
            return Some(false);
        };
        let q_vals = collect_casts(&cir, ctor_param);
        for blk in &cir.blocks {
            if blk.term.uses().iter().flatten().any(|u| q_vals.contains(u)) {
                return Some(false);
            }
        }
        let mut kept_fields: BTreeSet<FieldId> = BTreeSet::new();
        let mut ctor_init_puts: BTreeSet<dexrs_ir::InstId> = BTreeSet::new();
        for blk in &cir.blocks {
            for &id in &blk.insts {
                let Some(inst) = cir.inst(id) else {
                    return Some(false);
                };
                if !cir.uses_of(inst).any(|u| q_vals.contains(&u)) {
                    continue;
                }
                if matches!(inst.op, Op::CheckCast { .. }) {
                    continue;
                }
                match &inst.op {
                    Op::InstancePut {
                        obj, field, value, ..
                    } if *obj == this && q_vals.contains(value) && !q_vals.contains(obj) => {
                        let own = symbols.get_field(*field).map(|fs| fs.class) == Some(class_ty);
                        let kept = ctx
                            .program
                            .field_def(*field)
                            .and_then(|(cls_def, fi)| cls_def.fields.get(fi))
                            .is_some_and(|fd| {
                                !fd.is_static && fd.access.is_private() && fd.access.is_final()
                            });
                        if !(own && kept) {
                            return Some(false);
                        }
                        kept_fields.insert(*field);
                        ctor_init_puts.insert(id);
                    }
                    _ => return Some(false),
                }
            }
        }
        if kept_fields.is_empty() {
            return Some(false);
        }

        // Inspect ALL methods of `class_ty`, verifying that NO method mutates elements
        // (`ArrayPut` / `FillArrayData`), overwrites (`InstancePut`), returns (`Return`), or
        // leaks any of `kept_fields` (only `ArrayGet` / `ArrayLength` / `CheckCast` / `Phi` /
        // `IfNull` / dead null-check reads, or bounded static read-only helpers such as
        // Kotlin's `ArraysKt.getOrNull`, are allowed).
        for md in &cls_def.methods {
            if md.access.is_native() {
                return Some(false);
            }
            if md.code.is_none() {
                continue;
            }
            let mir_owned;
            let mir: &MethodIr = if md.id == ctor {
                &cir
            } else {
                let Some(m) = (ctx.reference)(md.id) else {
                    return Some(false);
                };
                fuel.consume(m.insts.len() as u64 + m.blocks.len() as u64 + 1)
                    .ok()?;
                mir_owned = m;
                &mir_owned
            };
            let mut loaded: BTreeSet<dexrs_ir::ValueId> = BTreeSet::new();
            for blk in &mir.blocks {
                for &id in &blk.insts {
                    let Some(inst) = mir.inst(id) else {
                        return Some(false);
                    };
                    match &inst.op {
                        Op::InstancePut { field, .. } if kept_fields.contains(field) => {
                            if !(md.id == ctor && ctor_init_puts.contains(&id)) {
                                return Some(false);
                            }
                        }
                        Op::InstanceGet { dst, field, .. } if kept_fields.contains(field) => {
                            loaded.insert(*dst);
                        }
                        _ => {}
                    }
                }
            }
            if !values_are_readonly_non_escaping(mir, loaded, ctx, fuel, 2)? {
                return Some(false);
            }
        }
        Some(true)
    })()?;
    let mut map = cache.enum_entries_keeps_array.borrow_mut();
    if map.len() < MAX_CACHE_ENTRIES {
        map.insert(callee, check);
    }
    Some(check)
}
