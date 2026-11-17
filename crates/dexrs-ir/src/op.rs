//! IR instructions and their operations.
//!
//! An IR instruction is an [`Inst`]: one [`Op`] over SSA values, the block that holds it
//! and the code unit it was lifted from. The decoder's `dexrs_insn::Insn` is a Dalvik
//! instruction, a different thing. Dalvik's `move*`, `move-result*` and `nop` have no
//! `Op`: moves rename, a `move-result*` folds into the invoke or `filled-new-array` that
//! produced the result, and nops vanish.

use core::ops::Range;

use dexrs_insn::CodeUnit;
use dexrs_model::{FieldId, MethodId, Prim, ProtoId, StringId, TypeId};

use crate::ids::{
    ArrayDataId, BlockId, CallSiteId, ExternFieldId, ExternId, MethodHandleId, TextId, ValueId,
};
use crate::value::RegWidth;

/// One IR instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Inst {
    /// What the instruction does.
    pub op: Op,
    /// The block whose [`insts`](crate::Block::insts) list holds the instruction.
    pub block: BlockId,
    /// The code unit of the Dalvik instruction it was lifted from. A phi or an
    /// `Exception` carries the start of its block.
    pub at: CodeUnit,
}

/// The operation of an [`Inst`]. Every operand is a [`ValueId`]; literals are
/// [`Const`](Op::Const) values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    /// `dst` is the constant `value` (`const*`, `const-string*`, `const-class`,
    /// `const-method-handle`, `const-method-type`).
    Const {
        /// The defined value.
        dst: ValueId,
        /// The constant.
        value: ConstValue,
    },
    /// `dst` is the argument for the edge control came through: one argument per entry of
    /// the block's [`preds`](crate::Block::preds), in that order.
    Phi {
        /// The defined value.
        dst: ValueId,
        /// The arguments.
        args: Operands,
    },
    /// `dst` is the exception the handler block caught. It is the first instruction after
    /// the phis of a handler block and appears nowhere else.
    Exception {
        /// The defined value.
        dst: ValueId,
    },
    /// `dst = op src`: a negation, a bitwise not or a conversion.
    Unary {
        /// The defined value.
        dst: ValueId,
        /// The operation.
        op: UnOp,
        /// The operand.
        src: ValueId,
    },
    /// `dst = lhs op rhs` over numbers of `kind`. The `/lit8` and `/lit16` forms take a
    /// [`Const`](Op::Const) operand, `rsub-int` a constant `lhs`.
    Binary {
        /// The defined value.
        dst: ValueId,
        /// The operation.
        op: BinOp,
        /// The kind of the operands and the result; the shift amount of a `long` shift is
        /// an `int`.
        kind: NumKind,
        /// The left operand.
        lhs: ValueId,
        /// The right operand.
        rhs: ValueId,
    },
    /// `dst` is -1, 0 or 1 as `lhs` is less than, equal to or greater than `rhs`
    /// (`cmp*`).
    Compare {
        /// The defined value, an `int`.
        dst: ValueId,
        /// The comparison.
        op: CmpOp,
        /// The left operand.
        lhs: ValueId,
        /// The right operand.
        rhs: ValueId,
    },
    /// `dst` is 1 if `obj` is an instance of `ty`, else 0.
    InstanceOf {
        /// The defined value, a `boolean`.
        dst: ValueId,
        /// The tested reference.
        obj: ValueId,
        /// The type tested against.
        ty: TypeId,
    },
    /// `dst` is `obj` cast to `ty`: a new value, to which the register is rebound.
    CheckCast {
        /// The defined value.
        dst: ValueId,
        /// The cast reference.
        obj: ValueId,
        /// The target type.
        ty: TypeId,
    },
    /// `dst` is the length of `array`.
    ArrayLength {
        /// The defined value, an `int`.
        dst: ValueId,
        /// The array.
        array: ValueId,
    },
    /// `dst` is a new, uninitialized instance of `ty`.
    NewInstance {
        /// The defined value.
        dst: ValueId,
        /// The class.
        ty: TypeId,
    },
    /// `dst` is a new array of type `ty` with `len` elements.
    NewArray {
        /// The defined value.
        dst: ValueId,
        /// The array type (not the element type).
        ty: TypeId,
        /// The length.
        len: ValueId,
    },
    /// A new array of type `ty` holding `elems`; `dst` is `Some` only when a
    /// `move-result-object` consumed it.
    FilledNewArray {
        /// The defined value, if the result is used.
        dst: Option<ValueId>,
        /// The array type.
        ty: TypeId,
        /// The elements.
        elems: Operands,
    },
    /// Stores the contents of [`MethodIr::array_data`](crate::MethodIr::array_data) entry
    /// `data` into `array`.
    FillArrayData {
        /// The filled array.
        array: ValueId,
        /// The payload contents.
        data: ArrayDataId,
    },
    /// `dst = array[index]` (`aget*`).
    ArrayGet {
        /// The defined value.
        dst: ValueId,
        /// The access width.
        kind: ElemKind,
        /// The array.
        array: ValueId,
        /// The index.
        index: ValueId,
    },
    /// `array[index] = value` (`aput*`).
    ArrayPut {
        /// The access width.
        kind: ElemKind,
        /// The array.
        array: ValueId,
        /// The index.
        index: ValueId,
        /// The stored value.
        value: ValueId,
    },
    /// `dst = obj.field` (`iget*`).
    InstanceGet {
        /// The defined value.
        dst: ValueId,
        /// The access width.
        kind: ElemKind,
        /// The object.
        obj: ValueId,
        /// The field.
        field: FieldId,
    },
    /// `obj.field = value` (`iput*`).
    InstancePut {
        /// The access width.
        kind: ElemKind,
        /// The object.
        obj: ValueId,
        /// The field.
        field: FieldId,
        /// The stored value.
        value: ValueId,
    },
    /// `dst = field` (`sget*`).
    StaticGet {
        /// The defined value.
        dst: ValueId,
        /// The access width.
        kind: ElemKind,
        /// The field: a program field, or a framework field without a `FieldId`
        /// (deobfuscation stage only).
        field: FieldTarget,
    },
    /// `field = value` (`sput*`).
    StaticPut {
        /// The access width.
        kind: ElemKind,
        /// The field.
        field: FieldId,
        /// The stored value.
        value: ValueId,
    },
    /// A call. `dst` is `Some` only when a `move-result*` consumed the result.
    Invoke {
        /// The result, if it is used.
        dst: Option<ValueId>,
        /// The invoke instruction's kind.
        kind: InvokeKind,
        /// What is called.
        target: InvokeTarget,
        /// The arguments, the receiver first for every kind but `Static` and `Custom`.
        args: Operands,
    },
    /// Acquires the monitor of `obj`.
    MonitorEnter {
        /// The object.
        obj: ValueId,
    },
    /// Releases the monitor of `obj`.
    MonitorExit {
        /// The object.
        obj: ValueId,
    },
}

impl Op {
    /// The value the operation defines, if any.
    #[must_use]
    pub const fn dst(&self) -> Option<ValueId> {
        match *self {
            Self::Const { dst, .. }
            | Self::Phi { dst, .. }
            | Self::Exception { dst }
            | Self::Unary { dst, .. }
            | Self::Binary { dst, .. }
            | Self::Compare { dst, .. }
            | Self::InstanceOf { dst, .. }
            | Self::CheckCast { dst, .. }
            | Self::ArrayLength { dst, .. }
            | Self::NewInstance { dst, .. }
            | Self::NewArray { dst, .. }
            | Self::ArrayGet { dst, .. }
            | Self::InstanceGet { dst, .. }
            | Self::StaticGet { dst, .. } => Some(dst),
            Self::FilledNewArray { dst, .. } | Self::Invoke { dst, .. } => dst,
            Self::FillArrayData { .. }
            | Self::ArrayPut { .. }
            | Self::InstancePut { .. }
            | Self::StaticPut { .. }
            | Self::MonitorEnter { .. }
            | Self::MonitorExit { .. } => None,
        }
    }

    /// The operands held in the operation itself, in the order its fields list them;
    /// [`list`](Self::list) gives the operands held in the pool.
    #[must_use]
    pub const fn fixed_uses(&self) -> [Option<ValueId>; 3] {
        match *self {
            Self::Unary { src, .. } => [Some(src), None, None],
            Self::Binary { lhs, rhs, .. } | Self::Compare { lhs, rhs, .. } => {
                [Some(lhs), Some(rhs), None]
            }
            Self::InstanceOf { obj, .. }
            | Self::CheckCast { obj, .. }
            | Self::InstanceGet { obj, .. }
            | Self::MonitorEnter { obj }
            | Self::MonitorExit { obj } => [Some(obj), None, None],
            Self::ArrayLength { array, .. } | Self::FillArrayData { array, .. } => {
                [Some(array), None, None]
            }
            Self::NewArray { len, .. } => [Some(len), None, None],
            Self::ArrayGet { array, index, .. } => [Some(array), Some(index), None],
            Self::ArrayPut {
                array,
                index,
                value,
                ..
            } => [Some(array), Some(index), Some(value)],
            Self::InstancePut { obj, value, .. } => [Some(obj), Some(value), None],
            Self::StaticPut { value, .. } => [Some(value), None, None],
            Self::Const { .. }
            | Self::Phi { .. }
            | Self::Exception { .. }
            | Self::NewInstance { .. }
            | Self::FilledNewArray { .. }
            | Self::StaticGet { .. }
            | Self::Invoke { .. } => [None, None, None],
        }
    }

    /// The operands held in the operand pool: a phi's arguments, the elements of a
    /// `filled-new-array`, the arguments of an invoke.
    #[must_use]
    pub const fn list(&self) -> Option<Operands> {
        match *self {
            Self::Phi { args, .. } | Self::Invoke { args, .. } => Some(args),
            Self::FilledNewArray { elems, .. } => Some(elems),
            _ => None,
        }
    }

    /// Whether this is a [`Phi`](Self::Phi).
    #[must_use]
    pub const fn is_phi(&self) -> bool {
        matches!(self, Self::Phi { .. })
    }

    /// Whether this is an [`Exception`](Self::Exception).
    #[must_use]
    pub const fn is_exception(&self) -> bool {
        matches!(self, Self::Exception { .. })
    }

    /// The name of the operation as the listing prints it: `const`, `phi`, `binary`,
    /// `aget`, `invoke`, ...
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Const { .. } => "const",
            Self::Phi { .. } => "phi",
            Self::Exception { .. } => "exception",
            Self::Unary { .. } => "unary",
            Self::Binary { .. } => "binary",
            Self::Compare { .. } => "compare",
            Self::InstanceOf { .. } => "instance-of",
            Self::CheckCast { .. } => "check-cast",
            Self::ArrayLength { .. } => "array-length",
            Self::NewInstance { .. } => "new-instance",
            Self::NewArray { .. } => "new-array",
            Self::FilledNewArray { .. } => "filled-new-array",
            Self::FillArrayData { .. } => "fill-array-data",
            Self::ArrayGet { .. } => "aget",
            Self::ArrayPut { .. } => "aput",
            Self::InstanceGet { .. } => "iget",
            Self::InstancePut { .. } => "iput",
            Self::StaticGet { .. } => "sget",
            Self::StaticPut { .. } => "sput",
            Self::Invoke { .. } => "invoke",
            Self::MonitorEnter { .. } => "monitor-enter",
            Self::MonitorExit { .. } => "monitor-exit",
        }
    }

    /// Replaces the defined value and every fixed operand with `f` of it, stopping at the
    /// first `None` and returning the value it was given. Pool operands are not touched.
    pub(crate) fn try_map_values(
        &mut self,
        mut f: impl FnMut(ValueId) -> Option<ValueId>,
    ) -> Result<(), ValueId> {
        let mut map = |v: &mut ValueId| -> Result<(), ValueId> {
            *v = f(*v).ok_or(*v)?;
            Ok(())
        };
        match self {
            Self::Const { dst, .. }
            | Self::Phi { dst, .. }
            | Self::Exception { dst }
            | Self::NewInstance { dst, .. }
            | Self::StaticGet { dst, .. } => map(dst),
            Self::Unary { dst, src, .. } => {
                map(dst)?;
                map(src)
            }
            Self::Binary { dst, lhs, rhs, .. } | Self::Compare { dst, lhs, rhs, .. } => {
                map(dst)?;
                map(lhs)?;
                map(rhs)
            }
            Self::InstanceOf { dst, obj, .. }
            | Self::CheckCast { dst, obj, .. }
            | Self::InstanceGet { dst, obj, .. } => {
                map(dst)?;
                map(obj)
            }
            Self::ArrayLength { dst, array } => {
                map(dst)?;
                map(array)
            }
            Self::NewArray { dst, len, .. } => {
                map(dst)?;
                map(len)
            }
            Self::FilledNewArray { dst, .. } | Self::Invoke { dst, .. } => match dst {
                Some(d) => map(d),
                None => Ok(()),
            },
            Self::FillArrayData { array, .. } => map(array),
            Self::ArrayGet {
                dst, array, index, ..
            } => {
                map(dst)?;
                map(array)?;
                map(index)
            }
            Self::ArrayPut {
                array,
                index,
                value,
                ..
            } => {
                map(array)?;
                map(index)?;
                map(value)
            }
            Self::InstancePut { obj, value, .. } => {
                map(obj)?;
                map(value)
            }
            Self::StaticPut { value, .. } => map(value),
            Self::MonitorEnter { obj } | Self::MonitorExit { obj } => map(obj),
        }
    }

    /// Points the pool operands of the operation at `ops`; a no-op for operations
    /// without pool operands.
    pub(crate) fn set_list(&mut self, ops: Operands) {
        match self {
            Self::Phi { args, .. } | Self::Invoke { args, .. } => *args = ops,
            Self::FilledNewArray { elems, .. } => *elems = ops,
            _ => {}
        }
    }
}

/// The constant of a [`Const`](Op::Const).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConstValue {
    /// A 32-bit pattern (`const/4`, `const/16`, `const`, `const/high16`): an `int`, a
    /// `float`, a narrower integer, or `null` when it is 0 and used as a reference.
    I32(i32),
    /// A 64-bit pattern (`const-wide*`): a `long` or a `double`.
    I64(i64),
    /// A string (`const-string`, `const-string/jumbo`).
    String(StringId),
    /// A string the program's pool does not hold, from
    /// [`MethodIr::texts`](crate::MethodIr::texts): a `java.lang.String` constant like
    /// [`String`](Self::String). Only the deobfuscation stage creates it
    /// (`docs/DEOBF.md` §2.1); [`MethodIr::const_string`](crate::MethodIr::const_string)
    /// reads both alike.
    Text(TextId),
    /// A class object (`const-class`).
    Class(TypeId),
    /// A method handle (`const-method-handle`).
    MethodHandle(MethodHandleId),
    /// A method type (`const-method-type`).
    MethodType(ProtoId),
}

impl ConstValue {
    /// The register width of the constant: a pair for [`I64`](Self::I64), one register
    /// otherwise.
    #[must_use]
    pub const fn width(self) -> RegWidth {
        match self {
            Self::I64(_) => RegWidth::Pair,
            _ => RegWidth::Single,
        }
    }
}

/// The operation of a [`Unary`](Op::Unary): Dalvik's `neg-*`, `not-*` and conversions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnOp {
    /// `neg-int`.
    NegInt,
    /// `not-int`.
    NotInt,
    /// `neg-long`.
    NegLong,
    /// `not-long`.
    NotLong,
    /// `neg-float`.
    NegFloat,
    /// `neg-double`.
    NegDouble,
    /// `int-to-long`.
    IntToLong,
    /// `int-to-float`.
    IntToFloat,
    /// `int-to-double`.
    IntToDouble,
    /// `long-to-int`.
    LongToInt,
    /// `long-to-float`.
    LongToFloat,
    /// `long-to-double`.
    LongToDouble,
    /// `float-to-int`.
    FloatToInt,
    /// `float-to-long`.
    FloatToLong,
    /// `float-to-double`.
    FloatToDouble,
    /// `double-to-int`.
    DoubleToInt,
    /// `double-to-long`.
    DoubleToLong,
    /// `double-to-float`.
    DoubleToFloat,
    /// `int-to-byte`.
    IntToByte,
    /// `int-to-char`.
    IntToChar,
    /// `int-to-short`.
    IntToShort,
}

impl UnOp {
    /// Every operation, in Dalvik opcode order (`0x7b` to `0x8f`).
    pub const ALL: [Self; 21] = [
        Self::NegInt,
        Self::NotInt,
        Self::NegLong,
        Self::NotLong,
        Self::NegFloat,
        Self::NegDouble,
        Self::IntToLong,
        Self::IntToFloat,
        Self::IntToDouble,
        Self::LongToInt,
        Self::LongToFloat,
        Self::LongToDouble,
        Self::FloatToInt,
        Self::FloatToLong,
        Self::FloatToDouble,
        Self::DoubleToInt,
        Self::DoubleToLong,
        Self::DoubleToFloat,
        Self::IntToByte,
        Self::IntToChar,
        Self::IntToShort,
    ];

    /// The name the listing prints: `neg.int`, `not.long`, `int-to-long`, ...
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::NegInt => "neg.int",
            Self::NotInt => "not.int",
            Self::NegLong => "neg.long",
            Self::NotLong => "not.long",
            Self::NegFloat => "neg.float",
            Self::NegDouble => "neg.double",
            Self::IntToLong => "int-to-long",
            Self::IntToFloat => "int-to-float",
            Self::IntToDouble => "int-to-double",
            Self::LongToInt => "long-to-int",
            Self::LongToFloat => "long-to-float",
            Self::LongToDouble => "long-to-double",
            Self::FloatToInt => "float-to-int",
            Self::FloatToLong => "float-to-long",
            Self::FloatToDouble => "float-to-double",
            Self::DoubleToInt => "double-to-int",
            Self::DoubleToLong => "double-to-long",
            Self::DoubleToFloat => "double-to-float",
            Self::IntToByte => "int-to-byte",
            Self::IntToChar => "int-to-char",
            Self::IntToShort => "int-to-short",
        }
    }

    /// The primitive type of the operand.
    #[must_use]
    pub const fn operand(self) -> Prim {
        match self {
            Self::NegInt
            | Self::NotInt
            | Self::IntToLong
            | Self::IntToFloat
            | Self::IntToDouble
            | Self::IntToByte
            | Self::IntToChar
            | Self::IntToShort => Prim::Int,
            Self::NegLong
            | Self::NotLong
            | Self::LongToInt
            | Self::LongToFloat
            | Self::LongToDouble => Prim::Long,
            Self::NegFloat | Self::FloatToInt | Self::FloatToLong | Self::FloatToDouble => {
                Prim::Float
            }
            Self::NegDouble | Self::DoubleToInt | Self::DoubleToLong | Self::DoubleToFloat => {
                Prim::Double
            }
        }
    }

    /// The primitive type of the result.
    #[must_use]
    pub const fn result(self) -> Prim {
        match self {
            Self::NegInt
            | Self::NotInt
            | Self::LongToInt
            | Self::FloatToInt
            | Self::DoubleToInt => Prim::Int,
            Self::NegLong
            | Self::NotLong
            | Self::IntToLong
            | Self::FloatToLong
            | Self::DoubleToLong => Prim::Long,
            Self::NegFloat | Self::IntToFloat | Self::LongToFloat | Self::DoubleToFloat => {
                Prim::Float
            }
            Self::NegDouble | Self::IntToDouble | Self::LongToDouble | Self::FloatToDouble => {
                Prim::Double
            }
            Self::IntToByte => Prim::Byte,
            Self::IntToChar => Prim::Char,
            Self::IntToShort => Prim::Short,
        }
    }
}

/// The operation of a [`Binary`](Op::Binary).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinOp {
    /// `add`.
    Add,
    /// `sub`, and `rsub` with the operands swapped.
    Sub,
    /// `mul`.
    Mul,
    /// `div`.
    Div,
    /// `rem`.
    Rem,
    /// `and`, integral kinds only.
    And,
    /// `or`, integral kinds only.
    Or,
    /// `xor`, integral kinds only.
    Xor,
    /// `shl`, integral kinds only; the shift amount is an `int`.
    Shl,
    /// `shr` (arithmetic), integral kinds only; the shift amount is an `int`.
    Shr,
    /// `ushr` (logical), integral kinds only; the shift amount is an `int`.
    Ushr,
}

impl BinOp {
    /// Every operation.
    pub const ALL: [Self; 11] = [
        Self::Add,
        Self::Sub,
        Self::Mul,
        Self::Div,
        Self::Rem,
        Self::And,
        Self::Or,
        Self::Xor,
        Self::Shl,
        Self::Shr,
        Self::Ushr,
    ];

    /// The Dalvik name: `add`, `sub`, ..., `ushr`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Sub => "sub",
            Self::Mul => "mul",
            Self::Div => "div",
            Self::Rem => "rem",
            Self::And => "and",
            Self::Or => "or",
            Self::Xor => "xor",
            Self::Shl => "shl",
            Self::Shr => "shr",
            Self::Ushr => "ushr",
        }
    }

    /// Whether Dalvik has the operation only for `int` and `long`.
    #[must_use]
    pub const fn is_integral_only(self) -> bool {
        matches!(
            self,
            Self::And | Self::Or | Self::Xor | Self::Shl | Self::Shr | Self::Ushr
        )
    }

    /// Whether this is a shift, whose right operand is an `int` whatever the kind.
    #[must_use]
    pub const fn is_shift(self) -> bool {
        matches!(self, Self::Shl | Self::Shr | Self::Ushr)
    }
}

/// The kind of the numbers a [`Binary`](Op::Binary) works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NumKind {
    /// `int`.
    Int,
    /// `long`.
    Long,
    /// `float`.
    Float,
    /// `double`.
    Double,
}

impl NumKind {
    /// Every kind.
    pub const ALL: [Self; 4] = [Self::Int, Self::Long, Self::Float, Self::Double];

    /// The Java name: `int`, `long`, `float` or `double`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Int => "int",
            Self::Long => "long",
            Self::Float => "float",
            Self::Double => "double",
        }
    }

    /// The primitive type.
    #[must_use]
    pub const fn prim(self) -> Prim {
        match self {
            Self::Int => Prim::Int,
            Self::Long => Prim::Long,
            Self::Float => Prim::Float,
            Self::Double => Prim::Double,
        }
    }

    /// The register width: a pair for `long` and `double`.
    #[must_use]
    pub const fn width(self) -> RegWidth {
        match self {
            Self::Long | Self::Double => RegWidth::Pair,
            Self::Int | Self::Float => RegWidth::Single,
        }
    }
}

/// The operation of a [`Compare`](Op::Compare).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CmpOp {
    /// `cmpl-float`: -1 when either operand is NaN.
    CmplFloat,
    /// `cmpg-float`: 1 when either operand is NaN.
    CmpgFloat,
    /// `cmpl-double`: -1 when either operand is NaN.
    CmplDouble,
    /// `cmpg-double`: 1 when either operand is NaN.
    CmpgDouble,
    /// `cmp-long`.
    CmpLong,
}

impl CmpOp {
    /// Every comparison, in Dalvik opcode order.
    pub const ALL: [Self; 5] = [
        Self::CmplFloat,
        Self::CmpgFloat,
        Self::CmplDouble,
        Self::CmpgDouble,
        Self::CmpLong,
    ];

    /// The name the listing prints: `cmpl.float`, `cmpg.float`, `cmpl.double`,
    /// `cmpg.double` or `cmp.long`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::CmplFloat => "cmpl.float",
            Self::CmpgFloat => "cmpg.float",
            Self::CmplDouble => "cmpl.double",
            Self::CmpgDouble => "cmpg.double",
            Self::CmpLong => "cmp.long",
        }
    }

    /// The primitive type of both operands.
    #[must_use]
    pub const fn operand(self) -> Prim {
        match self {
            Self::CmplFloat | Self::CmpgFloat => Prim::Float,
            Self::CmplDouble | Self::CmpgDouble => Prim::Double,
            Self::CmpLong => Prim::Long,
        }
    }
}

/// The Dalvik access width of an array or field access: the suffix of `aget*`, `aput*`,
/// `iget*`, `iput*`, `sget*` and `sput*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ElemKind {
    /// No suffix: an `int` or a `float`.
    Int,
    /// `-wide`: a `long` or a `double`.
    Wide,
    /// `-object`: a reference.
    Object,
    /// `-boolean`.
    Boolean,
    /// `-byte`.
    Byte,
    /// `-char`.
    Char,
    /// `-short`.
    Short,
}

impl ElemKind {
    /// Every kind.
    pub const ALL: [Self; 7] = [
        Self::Int,
        Self::Wide,
        Self::Object,
        Self::Boolean,
        Self::Byte,
        Self::Char,
        Self::Short,
    ];

    /// The name the listing prints after the operation: `int`, `wide`, `object`,
    /// `boolean`, `byte`, `char` or `short`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Int => "int",
            Self::Wide => "wide",
            Self::Object => "object",
            Self::Boolean => "boolean",
            Self::Byte => "byte",
            Self::Char => "char",
            Self::Short => "short",
        }
    }

    /// The register width of the accessed value: a pair for [`Wide`](Self::Wide).
    #[must_use]
    pub const fn width(self) -> RegWidth {
        match self {
            Self::Wide => RegWidth::Pair,
            _ => RegWidth::Single,
        }
    }
}

/// The kind of an invoke instruction: `dexrs-model`'s, so the IR and the model's
/// resolution and cross references speak of invokes in one type. `Polymorphic` goes with
/// [`InvokeTarget::Polymorphic`], `Custom` with [`InvokeTarget::CallSite`], every other
/// kind with [`InvokeTarget::Method`] or [`InvokeTarget::Extern`].
pub use dexrs_model::InvokeKind;

/// What an [`Invoke`](Op::Invoke) calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InvokeTarget {
    /// A method, for every kind but `Polymorphic` and `Custom`.
    Method(MethodId),
    /// A signature-polymorphic method (`MethodHandle.invoke` and friends) called with the
    /// prototype `proto` of the call site.
    Polymorphic {
        /// The polymorphic method.
        method: MethodId,
        /// The prototype the arguments and the result follow.
        proto: ProtoId,
    },
    /// A call site bootstrapped by `invoke-custom`.
    CallSite(CallSiteId),
    /// A framework method without a `MethodId`, from
    /// [`MethodIr::externs`](crate::MethodIr::externs), for every kind but `Polymorphic`
    /// and `Custom`: a call of the class-set method its entry names. Only the
    /// deobfuscation stage creates it (`docs/DEOBF.md` §2.1).
    Extern(ExternId),
}

impl InvokeTarget {
    /// The called method, `None` for a call site or an extern.
    #[must_use]
    pub const fn method(self) -> Option<MethodId> {
        match self {
            Self::Method(m) | Self::Polymorphic { method: m, .. } => Some(m),
            Self::CallSite(_) | Self::Extern(_) => None,
        }
    }
}

/// A framework method that has no `MethodId`: the target of an
/// [`InvokeTarget::Extern`] call (`docs/IR.md` §1, `docs/DEOBF.md` §2.1).
///
/// The method resolves from `class` with `name` and `descriptor` by JVM method
/// resolution over the class set (the class, its superclass chain, then its
/// superinterfaces); `class` is the class the call prints against, which may be a
/// subclass of the one that declares the method.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExternMethod {
    /// The class the call names.
    pub class: TypeId,
    /// The method's name.
    pub name: Box<str>,
    /// The method's descriptor, such as `(I)Ljava/lang/String;`.
    pub descriptor: Box<str>,
}

impl ExternMethod {
    /// The parameter descriptors and the return descriptor of
    /// [`descriptor`](Self::descriptor), see [`split_method_descriptor`].
    #[must_use]
    pub fn descriptor_parts(&self) -> Option<(Vec<&str>, &str)> {
        split_method_descriptor(&self.descriptor)
    }
}

/// What a [`StaticGet`](Op::StaticGet) reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FieldTarget {
    /// A field of the program's symbols.
    Field(FieldId),
    /// A framework static field without a `FieldId`, from
    /// [`MethodIr::extern_fields`](crate::MethodIr::extern_fields): a read of the class-set
    /// field its entry names. Only the deobfuscation stage creates it (`docs/DEOBF.md` §2.1),
    /// for a reflective read it makes direct when the program never references the field.
    Extern(ExternFieldId),
}

impl FieldTarget {
    /// The field id, `None` for an extern field.
    #[must_use]
    pub const fn field(self) -> Option<FieldId> {
        match self {
            Self::Field(f) => Some(f),
            Self::Extern(_) => None,
        }
    }
}

impl From<FieldId> for FieldTarget {
    fn from(f: FieldId) -> Self {
        Self::Field(f)
    }
}

/// A framework static field that has no `FieldId`: the target of a
/// [`FieldTarget::Extern`] read (`docs/IR.md` §1, `docs/DEOBF.md` §2.1).
///
/// The field resolves from `class` with `name` and `descriptor` by JVM field resolution
/// over the class set (the class, its superinterfaces, then its superclass chain); `class`
/// is the class the read prints against.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExternField {
    /// The class the read names.
    pub class: TypeId,
    /// The field's name.
    pub name: Box<str>,
    /// The field's type descriptor, such as `Ljava/math/MathContext;`.
    pub descriptor: Box<str>,
}

impl ExternField {
    /// Whether [`descriptor`](Self::descriptor) is one well-formed field type descriptor
    /// (JVMS §4.3.2), by the rules of [`split_method_descriptor`].
    #[must_use]
    pub fn descriptor_is_well_formed(&self) -> bool {
        field_type_len(&self.descriptor) == Some(self.descriptor.len())
    }
}

/// The parameter descriptors and the return descriptor of method descriptor `d`
/// (`(I[Ljava/lang/String;)V` gives `["I", "[Ljava/lang/String;"]` and `"V"`), or `None`
/// when `d` is not a well-formed method descriptor (JVMS §4.3.3): every type is a
/// primitive, a class type `L<name>;` with a non-empty name that holds none of `.`, `;`,
/// `[`, and no empty segment between `/`, or an array of at most 255 dimensions; only the
/// return type may be `V`.
#[must_use]
pub fn split_method_descriptor(d: &str) -> Option<(Vec<&str>, &str)> {
    let rest = d.strip_prefix('(')?;
    let close = rest.find(')')?;
    let (mut params_text, ret) = (rest.get(..close)?, rest.get(close + 1..)?);
    let mut params = Vec::new();
    while !params_text.is_empty() {
        let len = field_type_len(params_text)?;
        params.push(params_text.get(..len)?);
        params_text = params_text.get(len..)?;
    }
    if ret != "V" && field_type_len(ret) != Some(ret.len()) {
        return None;
    }
    Some((params, ret))
}

/// The length of the field type descriptor at the start of `s`, `None` when none starts
/// there.
fn field_type_len(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let dims = bytes.iter().take_while(|&&b| b == b'[').count();
    if dims > 255 {
        return None;
    }
    match bytes.get(dims)? {
        b'Z' | b'B' | b'S' | b'C' | b'I' | b'J' | b'F' | b'D' => Some(dims + 1),
        b'L' => {
            let body = s.get(dims + 1..)?;
            let end = body.find(';')?;
            let name = body.get(..end)?;
            let well_formed = !name.is_empty()
                && !name.contains(['.', '['])
                && name.split('/').all(|seg| !seg.is_empty());
            well_formed.then_some(dims + 1 + end + 1)
        }
        _ => None,
    }
}

/// A slice of the operand pool [`MethodIr::operands`](crate::MethodIr::operands):
/// `len` values starting at `start`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Operands {
    /// The index of the first value in the pool.
    pub start: u32,
    /// The number of values.
    pub len: u32,
}

impl Operands {
    /// No operands.
    pub const EMPTY: Self = Self { start: 0, len: 0 };

    /// The number of values.
    #[must_use]
    pub const fn len(self) -> usize {
        self.len as usize
    }

    /// Whether the slice is empty.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.len == 0
    }

    /// The pool indices of the slice, `None` when its end does not fit `usize`.
    #[must_use]
    pub fn range(self) -> Option<Range<usize>> {
        let start = self.start as usize;
        Some(start..start.checked_add(self.len as usize)?)
    }
}

/// The cases of a switch, from a `packed-switch` or `sparse-switch` payload.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct SwitchTable {
    /// The cases in strictly ascending key order.
    pub cases: Vec<SwitchCase>,
}

/// One case of a [`SwitchTable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SwitchCase {
    /// The key.
    pub key: i32,
    /// The block entered for the key.
    pub target: BlockId,
}

/// The contents of a `fill-array-data` payload.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ArrayData {
    /// The width of one element in bytes: 1, 2, 4 or 8.
    pub element_width: u16,
    /// The elements, little-endian, without the payload's padding: `len() *
    /// element_width` bytes.
    pub data: Vec<u8>,
}

impl ArrayData {
    /// The number of elements (0 for an element width of 0).
    #[must_use]
    pub fn len(&self) -> usize {
        self.data
            .len()
            .checked_div(usize::from(self.element_width))
            .unwrap_or(0)
    }

    /// Whether there are no elements.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The bytes of each element in order.
    pub fn elements(&self) -> impl ExactSizeIterator<Item = &[u8]> + '_ {
        let width = usize::from(self.element_width).max(1);
        let n = self.len();
        self.data.chunks_exact(width).take(n)
    }

    /// Element `i` as an unsigned little-endian number, `None` past the end or for an
    /// element wider than 8 bytes.
    #[must_use]
    pub fn value(&self, i: usize) -> Option<u64> {
        let width = usize::from(self.element_width);
        if width == 0 || width > 8 {
            return None;
        }
        let start = i.checked_mul(width)?;
        let bytes = self.data.get(start..start.checked_add(width)?)?;
        Some(
            bytes
                .iter()
                .rev()
                .fold(0u64, |acc, &b| (acc << 8) | u64::from(b)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ops_report_their_definition_and_operands() {
        let op = Op::ArrayPut {
            kind: ElemKind::Wide,
            array: ValueId(1),
            index: ValueId(2),
            value: ValueId(3),
        };
        assert_eq!(op.dst(), None);
        assert_eq!(
            op.fixed_uses(),
            [Some(ValueId(1)), Some(ValueId(2)), Some(ValueId(3))]
        );
        assert_eq!(op.list(), None);
        let inv = Op::Invoke {
            dst: Some(ValueId(9)),
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(MethodId(0)),
            args: Operands { start: 2, len: 3 },
        };
        assert_eq!(inv.dst(), Some(ValueId(9)));
        assert_eq!(inv.fixed_uses(), [None, None, None]);
        assert_eq!(inv.list(), Some(Operands { start: 2, len: 3 }));
        assert_eq!(inv.name(), "invoke");
        let mut b = Op::Binary {
            dst: ValueId(0),
            op: BinOp::Add,
            kind: NumKind::Int,
            lhs: ValueId(1),
            rhs: ValueId(2),
        };
        assert_eq!(b.try_map_values(|v| Some(ValueId(v.0 * 10))), Ok(()));
        assert_eq!(b.dst(), Some(ValueId(0)));
        assert_eq!(b.fixed_uses(), [Some(ValueId(10)), Some(ValueId(20)), None]);
        assert_eq!(
            b.try_map_values(|v| (v.0 != 10).then_some(v)),
            Err(ValueId(10))
        );
    }

    #[test]
    fn unary_operations_name_their_types() {
        assert_eq!(UnOp::ALL.len(), 21);
        assert_eq!(UnOp::IntToLong.operand(), Prim::Int);
        assert_eq!(UnOp::IntToLong.result(), Prim::Long);
        assert_eq!(UnOp::DoubleToFloat.operand(), Prim::Double);
        assert_eq!(UnOp::DoubleToFloat.result(), Prim::Float);
        assert_eq!(UnOp::IntToChar.result(), Prim::Char);
        assert_eq!(UnOp::NotLong.name(), "not.long");
        assert_eq!(CmpOp::CmpLong.operand(), Prim::Long);
        assert_eq!(NumKind::Double.width(), RegWidth::Pair);
        assert_eq!(ElemKind::Wide.width(), RegWidth::Pair);
        assert_eq!(ElemKind::Object.width(), RegWidth::Single);
        assert!(BinOp::Ushr.is_shift() && BinOp::Ushr.is_integral_only());
        assert!(!BinOp::Rem.is_integral_only());
    }

    #[test]
    fn operands_and_array_data_bound_their_slices() {
        assert_eq!(Operands { start: 3, len: 2 }.range(), Some(3..5));
        assert!(Operands::EMPTY.is_empty());
        let data = ArrayData {
            element_width: 2,
            data: vec![1, 0, 0xff, 0xff, 7],
        };
        assert_eq!(data.len(), 2);
        assert_eq!(
            data.elements().collect::<Vec<_>>(),
            [&[1u8, 0][..], &[0xff, 0xff][..]]
        );
        assert_eq!(data.value(1), Some(0xffff));
        assert_eq!(data.value(2), None);
        let zero = ArrayData {
            element_width: 0,
            data: vec![1, 2],
        };
        assert_eq!(zero.len(), 0);
        assert_eq!(zero.elements().count(), 0);
        assert_eq!(zero.value(0), None);
    }

    #[test]
    fn extern_fields_check_their_descriptor() {
        let f = |d: &str| ExternField {
            class: TypeId(1),
            name: "DECIMAL64".into(),
            descriptor: d.into(),
        };
        for good in ["I", "Ljava/math/MathContext;", "[[J"] {
            assert!(f(good).descriptor_is_well_formed(), "{good}");
        }
        for bad in ["", "V", "II", "Ljava/math/MathContext", "(I)V", "L;"] {
            assert!(!f(bad).descriptor_is_well_formed(), "{bad}");
        }
        let id = crate::ids::ExternFieldId(0);
        assert_eq!(FieldTarget::Extern(id).field(), None);
        assert_eq!(FieldTarget::from(FieldId(3)).field(), Some(FieldId(3)));
    }

    #[test]
    fn method_descriptors_split_into_their_types() {
        assert_eq!(
            split_method_descriptor("(I[Ljava/lang/String;J)V"),
            Some((vec!["I", "[Ljava/lang/String;", "J"], "V"))
        );
        assert_eq!(
            split_method_descriptor("()Ljava/lang/String;"),
            Some((vec![], "Ljava/lang/String;"))
        );
        assert_eq!(
            split_method_descriptor("([[D)[I"),
            Some((vec!["[[D"], "[I"))
        );
        for bad in [
            "",
            "I",
            "(I",
            "(V)V",
            "(I)",
            "(I)VV",
            "(L;)V",
            "(Ljava/lang/String)V",
            "(Ljava.lang.String;)V",
            "(La//b;)V",
            "(Q)V",
            "()[V",
            "(I)Ljava/lang/String;x",
        ] {
            assert_eq!(split_method_descriptor(bad), None, "{bad:?}");
        }
        let deep = format!("({}I)V", "[".repeat(256));
        assert_eq!(split_method_descriptor(&deep), None);
        let ok = format!("({}I)V", "[".repeat(255));
        assert!(split_method_descriptor(&ok).is_some());
        let e = ExternMethod {
            class: TypeId(1),
            name: "setLength".into(),
            descriptor: "(I)V".into(),
        };
        assert_eq!(e.descriptor_parts(), Some((vec!["I"], "V")));
        assert_eq!(InvokeTarget::Extern(crate::ids::ExternId(0)).method(), None);
    }
}
