//! Generic compiled fast path for pure-scalar arithmetic methods.
//!
//! Compiles eligible [`MethodIr`] bodies (scalar constants, unary/binary/compare ops, phis,
//! branches, switches, scalar/void returns) into a compact flat instruction stream over a
//! raw `u64` register file. Preserves exact Java arithmetic/shift/NaN/division-by-zero
//! semantics, exact per-block fuel accounting, and falls back transparently to the general
//! interpreter whenever any operand is `Opaque`, `Par`, or a reference.

use std::rc::Rc;

use dexrs_ir::{BinOp, CmpOp, Cond, ConstValue, EdgeKind, MethodIr, NumKind, Op, Terminator, UnOp};
use dexrs_model::MethodId;

use super::arith::{canon_f32, canon_f64, d2i, d2l, f2i, f2l};
use super::{Evaluator, LiveFrame};
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{EvalValue, is_reference};

#[derive(Clone, Copy, Debug)]
enum ScalarRet {
    Void,
    I32,
    I64,
}

#[derive(Clone, Copy, Debug)]
enum FastOp {
    Const32 {
        dst: u32,
        val: i32,
    },
    Const64 {
        dst: u32,
        val: i64,
    },
    Unary {
        dst: u32,
        op: UnOp,
        src: u32,
    },
    Binary {
        dst: u32,
        op: BinOp,
        kind: NumKind,
        lhs: u32,
        rhs: u32,
        at: u32,
    },
    Compare {
        dst: u32,
        op: CmpOp,
        lhs: u32,
        rhs: u32,
    },
}

#[derive(Clone, Debug)]
enum FastTerm {
    Goto {
        target: usize,
        edge: EdgeKind,
    },
    If {
        cond: Cond,
        lhs: u32,
        rhs: Option<u32>,
        then_: usize,
        else_: usize,
    },
    Switch {
        key: u32,
        cases: Vec<(i32, usize)>,
        default: usize,
    },
    Return(Option<u32>),
}

#[derive(Clone, Debug)]
struct FastBlock {
    /// Predecessor `(block_idx, edge_kind)` paired 1:1 with `phi_copies[pred_pos]`.
    preds: Vec<(usize, EdgeKind)>,
    /// For each predecessor position, the `(dst, src)` slot copies to execute on entry.
    phi_copies: Vec<Vec<(u32, u32)>>,
    ops: Vec<FastOp>,
    term: FastTerm,
    /// Exact fuel cost of executing `ops` plus the terminator (phis are added per edge).
    base_cost: u64,
}

/// Precompiled flat representation of a pure-scalar method.
#[derive(Clone, Debug)]
pub(crate) struct FastScalarFn {
    num_values: usize,
    params: Vec<u32>,
    entry: usize,
    ret: ScalarRet,
    blocks: Vec<FastBlock>,
}

impl FastScalarFn {
    /// Attempts to compile `ir` into a pure-scalar fast path. Returns `None` if the method
    /// contains any non-scalar op, call, heap access, or exception handler.
    pub(crate) fn try_compile(ir: &MethodIr, ret_desc: &str) -> Option<Self> {
        if is_reference(ret_desc) || !ir.meta.tries.is_empty() {
            return None;
        }
        let ret = match ret_desc.as_bytes().first() {
            Some(b'V') => ScalarRet::Void,
            Some(b'J' | b'D') => ScalarRet::I64,
            _ => ScalarRet::I32,
        };
        let params: Vec<u32> = ir.params.iter().map(|v| v.index() as u32).collect();
        let mut blocks = Vec::with_capacity(ir.blocks.len());

        for b in &ir.blocks {
            let preds: Vec<(usize, EdgeKind)> =
                b.preds.iter().map(|p| (p.block.index(), p.edge)).collect();
            let mut phi_copies: Vec<Vec<(u32, u32)>> = vec![Vec::new(); preds.len()];
            let mut ops = Vec::new();

            for &inst_id in &b.insts {
                let inst = ir.inst(inst_id)?;
                match inst.op {
                    Op::Phi { dst, args } => {
                        let operands = ir.operands_of(args);
                        if operands.len() != preds.len() {
                            return None;
                        }
                        let dst_slot = dst.index() as u32;
                        for (pred_idx, &src) in operands.iter().enumerate() {
                            phi_copies
                                .get_mut(pred_idx)?
                                .push((dst_slot, src.index() as u32));
                        }
                    }
                    Op::Const { dst, value } => match value {
                        ConstValue::I32(val) => ops.push(FastOp::Const32 {
                            dst: dst.index() as u32,
                            val,
                        }),
                        ConstValue::I64(val) => ops.push(FastOp::Const64 {
                            dst: dst.index() as u32,
                            val,
                        }),
                        _ => return None,
                    },
                    Op::Unary { dst, op, src } => ops.push(FastOp::Unary {
                        dst: dst.index() as u32,
                        op,
                        src: src.index() as u32,
                    }),
                    Op::Binary {
                        dst,
                        op,
                        kind,
                        lhs,
                        rhs,
                    } => ops.push(FastOp::Binary {
                        dst: dst.index() as u32,
                        op,
                        kind,
                        lhs: lhs.index() as u32,
                        rhs: rhs.index() as u32,
                        at: inst.at.0,
                    }),
                    Op::Compare { dst, op, lhs, rhs } => ops.push(FastOp::Compare {
                        dst: dst.index() as u32,
                        op,
                        lhs: lhs.index() as u32,
                        rhs: rhs.index() as u32,
                    }),
                    _ => return None,
                }
            }

            let term = match b.term {
                Terminator::Goto(t) => FastTerm::Goto {
                    target: t.index(),
                    edge: if b.term_at.is_some() {
                        EdgeKind::Jump
                    } else {
                        EdgeKind::Fallthrough
                    },
                },
                Terminator::If {
                    cond,
                    lhs,
                    rhs,
                    then_,
                    else_,
                } => FastTerm::If {
                    cond,
                    lhs: lhs.index() as u32,
                    rhs: rhs.map(|r| r.index() as u32),
                    then_: then_.index(),
                    else_: else_.index(),
                },
                Terminator::Switch {
                    key,
                    table,
                    default,
                } => {
                    let st = ir.switch_table(table)?;
                    let cases = st.cases.iter().map(|c| (c.key, c.target.index())).collect();
                    FastTerm::Switch {
                        key: key.index() as u32,
                        cases,
                        default: default.index(),
                    }
                }
                Terminator::Return(v) => FastTerm::Return(v.map(|x| x.index() as u32)),
                Terminator::Throw(_) | Terminator::Unreachable => return None,
            };

            let base_cost = ops.len() as u64 + 1;
            blocks.push(FastBlock {
                preds,
                phi_copies,
                ops,
                term,
                base_cost,
            });
        }

        Some(Self {
            num_values: ir.values.len(),
            params,
            entry: ir.entry.index(),
            ret,
            blocks,
        })
    }
}

#[inline]
#[allow(clippy::cast_precision_loss)]
fn eval_fast_unary(op: UnOp, v: u64) -> u64 {
    let i32_v = v as i32;
    let i64_v = v as i64;
    let f32_v = f32::from_bits(v as u32);
    let f64_v = f64::from_bits(v);
    match op {
        UnOp::NegInt => (i32_v.wrapping_neg() as u32) as u64,
        UnOp::NotInt => ((!i32_v) as u32) as u64,
        UnOp::NegLong => i64_v.wrapping_neg() as u64,
        UnOp::NotLong => (!i64_v) as u64,
        UnOp::NegFloat => u64::from(canon_f32(-f32_v).to_bits()),
        UnOp::NegDouble => canon_f64(-f64_v).to_bits(),
        UnOp::IntToLong => i64::from(i32_v) as u64,
        UnOp::IntToFloat => u64::from((i32_v as f32).to_bits()),
        UnOp::IntToDouble => f64::from(i32_v).to_bits(),
        UnOp::LongToInt => (i64_v as i32 as u32) as u64,
        UnOp::LongToFloat => u64::from((i64_v as f32).to_bits()),
        UnOp::LongToDouble => (i64_v as f64).to_bits(),
        UnOp::FloatToInt => (f2i(f32_v) as u32) as u64,
        UnOp::FloatToLong => f2l(f32_v) as u64,
        UnOp::FloatToDouble => canon_f64(f64::from(f32_v)).to_bits(),
        UnOp::DoubleToInt => (d2i(f64_v) as u32) as u64,
        UnOp::DoubleToLong => d2l(f64_v) as u64,
        UnOp::DoubleToFloat => u64::from(canon_f32(f64_v as f32).to_bits()),
        UnOp::IntToByte => (i32::from(i32_v as i8) as u32) as u64,
        UnOp::IntToChar => (i32::from(i32_v as u16) as u32) as u64,
        UnOp::IntToShort => (i32::from(i32_v as i16) as u32) as u64,
    }
}

#[inline]
fn eval_fast_binary(op: BinOp, kind: NumKind, lv: u64, rv: u64) -> Result<u64, &'static str> {
    Ok(match kind {
        NumKind::Int => {
            let a = lv as i32;
            let b = rv as i32;
            let res = match op {
                BinOp::Add => a.wrapping_add(b),
                BinOp::Sub => a.wrapping_sub(b),
                BinOp::Mul => a.wrapping_mul(b),
                BinOp::Div | BinOp::Rem if b == 0 => return Err("division by zero"),
                BinOp::Div => a.wrapping_div(b),
                BinOp::Rem => a.wrapping_rem(b),
                BinOp::And => a & b,
                BinOp::Or => a | b,
                BinOp::Xor => a ^ b,
                BinOp::Shl => a.wrapping_shl((b & 31) as u32),
                BinOp::Shr => a.wrapping_shr((b & 31) as u32),
                BinOp::Ushr => ((a as u32) >> ((b & 31) as u32)) as i32,
            };
            (res as u32) as u64
        }
        NumKind::Long => {
            let a = lv as i64;
            if op.is_shift() {
                let s = ((rv as i32) & 63) as u32;
                let res = match op {
                    BinOp::Shl => a.wrapping_shl(s),
                    BinOp::Shr => a.wrapping_shr(s),
                    _ => ((a as u64) >> s) as i64,
                };
                return Ok(res as u64);
            }
            let b = rv as i64;
            let res = match op {
                BinOp::Add => a.wrapping_add(b),
                BinOp::Sub => a.wrapping_sub(b),
                BinOp::Mul => a.wrapping_mul(b),
                BinOp::Div | BinOp::Rem if b == 0 => return Err("division by zero"),
                BinOp::Div => a.wrapping_div(b),
                BinOp::Rem => a.wrapping_rem(b),
                BinOp::And => a & b,
                BinOp::Or => a | b,
                BinOp::Xor => a ^ b,
                _ => return Err("long operation"),
            };
            res as u64
        }
        NumKind::Float => {
            let a = f32::from_bits(lv as u32);
            let b = f32::from_bits(rv as u32);
            let res = canon_f32(match op {
                BinOp::Add => a + b,
                BinOp::Sub => a - b,
                BinOp::Mul => a * b,
                BinOp::Div => a / b,
                BinOp::Rem => a % b,
                _ => return Err("float operation"),
            });
            u64::from(res.to_bits())
        }
        NumKind::Double => {
            let a = f64::from_bits(lv);
            let b = f64::from_bits(rv);
            let res = canon_f64(match op {
                BinOp::Add => a + b,
                BinOp::Sub => a - b,
                BinOp::Mul => a * b,
                BinOp::Div => a / b,
                BinOp::Rem => a % b,
                _ => return Err("double operation"),
            });
            res.to_bits()
        }
    })
}

#[inline]
fn eval_fast_compare(op: CmpOp, lv: u64, rv: u64) -> u64 {
    let ord = |a: f64, b: f64, nan: i32| -> i32 {
        if a.is_nan() || b.is_nan() {
            nan
        } else if a < b {
            -1
        } else {
            i32::from(a > b)
        }
    };
    let res = match op {
        CmpOp::CmpLong => (lv as i64).cmp(&(rv as i64)) as i32,
        CmpOp::CmplFloat | CmpOp::CmpgFloat => {
            let a = f64::from(f32::from_bits(lv as u32));
            let b = f64::from(f32::from_bits(rv as u32));
            ord(a, b, if op == CmpOp::CmplFloat { -1 } else { 1 })
        }
        CmpOp::CmplDouble | CmpOp::CmpgDouble => {
            let a = f64::from_bits(lv);
            let b = f64::from_bits(rv);
            ord(a, b, if op == CmpOp::CmplDouble { -1 } else { 1 })
        }
    };
    (res as u32) as u64
}

impl Evaluator<'_, '_> {
    /// Runs `def` through the compiled pure-scalar fast path when eligible and all arguments are
    /// concrete primitives (`I32`/`I64`). Returns `None` to fall back to [`Self::run_body`].
    #[allow(clippy::indexing_slicing)]
    pub(crate) fn try_run_fast_scalar(
        &mut self,
        def: MethodId,
        ir: &Rc<MethodIr>,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if ir.params.len() != args.len() {
            return None;
        }
        // Only handle concrete scalar arguments; Opaque/Par/Ref fall back to general interpreter.
        for a in args {
            if !matches!(a, EvalValue::I32(_) | EvalValue::I64(_)) {
                return None;
            }
        }
        let fast = if let Some(cached) = self.fast_scalar.get(&def) {
            cached.clone()?
        } else {
            let ret_desc = self.names(def).ok()?.ret.clone();
            let compiled = FastScalarFn::try_compile(ir, &ret_desc).map(Rc::new);
            self.fast_scalar.insert(def, compiled.clone());
            compiled?
        };

        let mut stack_buf = [0u64; 64];
        let mut heap_buf: Vec<u64>;
        let regs: &mut [u64] = if fast.num_values <= stack_buf.len() {
            &mut stack_buf[..fast.num_values]
        } else {
            heap_buf = vec![0u64; fast.num_values];
            &mut heap_buf
        };

        for (&slot, a) in fast.params.iter().zip(args) {
            regs[slot as usize] = match a {
                EvalValue::I32(v) => (*v as u32) as u64,
                EvalValue::I64(v) => *v as u64,
                _ => unreachable!(),
            };
        }

        let mut phi_tmp: Vec<(u32, u64)> = Vec::new();
        let mut block_idx = fast.entry;
        let mut from: Option<(usize, EdgeKind)> = None;

        Some(loop {
            let Some(b) = fast.blocks.get(block_idx) else {
                break refuse(Reason::Unmodelled, "fast scalar block");
            };
            if let Some((pred, edge)) = from {
                let Some(pred_pos) = b.preds.iter().position(|&(p, e)| p == pred && e == edge)
                else {
                    break refuse(Reason::Unmodelled, "fast scalar edge");
                };
                let copies = &b.phi_copies[pred_pos];
                if !copies.is_empty() {
                    if let Err(e) = self.charge(copies.len() as u64) {
                        break Err(e);
                    }
                    phi_tmp.clear();
                    for &(dst, src) in copies {
                        phi_tmp.push((dst, regs[src as usize]));
                    }
                    for &(dst, val) in &phi_tmp {
                        regs[dst as usize] = val;
                    }
                }
            }

            if let Err(e) = self.charge(b.base_cost) {
                break Err(e);
            }

            for &op in &b.ops {
                match op {
                    FastOp::Const32 { dst, val } => regs[dst as usize] = (val as u32) as u64,
                    FastOp::Const64 { dst, val } => regs[dst as usize] = val as u64,
                    FastOp::Unary { dst, op, src } => {
                        regs[dst as usize] = eval_fast_unary(op, regs[src as usize]);
                    }
                    FastOp::Binary {
                        dst,
                        op,
                        kind,
                        lhs,
                        rhs,
                        at,
                    } => match eval_fast_binary(op, kind, regs[lhs as usize], regs[rhs as usize]) {
                        Ok(v) => regs[dst as usize] = v,
                        Err("division by zero") => {
                            self.call_stack.push(LiveFrame {
                                method: def,
                                ir: Rc::clone(ir),
                                at,
                            });
                            let res = self.throw_runtime(
                                "Ljava/lang/ArithmeticException;",
                                Some("/ by zero"),
                                "division by zero",
                            );
                            self.call_stack.pop();
                            return Some(res);
                        }
                        Err(msg) => return Some(refuse(Reason::Unmodelled, msg)),
                    },
                    FastOp::Compare { dst, op, lhs, rhs } => {
                        regs[dst as usize] =
                            eval_fast_compare(op, regs[lhs as usize], regs[rhs as usize]);
                    }
                }
            }

            let (next, edge) = match &b.term {
                FastTerm::Goto { target, edge } => (*target, *edge),
                FastTerm::If {
                    cond,
                    lhs,
                    rhs,
                    then_,
                    else_,
                } => {
                    let a = regs[*lhs as usize] as i32;
                    let b_val = rhs.map_or(0, |r| regs[r as usize] as i32);
                    let taken = match cond {
                        Cond::Eq => a == b_val,
                        Cond::Ne => a != b_val,
                        Cond::Lt => a < b_val,
                        Cond::Ge => a >= b_val,
                        Cond::Gt => a > b_val,
                        Cond::Le => a <= b_val,
                    };
                    if taken {
                        (*then_, EdgeKind::IfTrue)
                    } else {
                        (*else_, EdgeKind::IfFalse)
                    }
                }
                FastTerm::Switch {
                    key,
                    cases,
                    default,
                } => {
                    let k = regs[*key as usize] as i32;
                    match cases.iter().find(|&&(ck, _)| ck == k) {
                        Some(&(_, target)) => (target, EdgeKind::Switch(k)),
                        None => (*default, EdgeKind::SwitchDefault),
                    }
                }
                FastTerm::Return(slot) => {
                    break Ok(match (fast.ret, slot) {
                        (ScalarRet::Void, _) | (_, None) => None,
                        (ScalarRet::I32, Some(s)) => Some(EvalValue::I32(regs[*s as usize] as i32)),
                        (ScalarRet::I64, Some(s)) => Some(EvalValue::I64(regs[*s as usize] as i64)),
                    });
                }
            };
            from = Some((block_idx, edge));
            block_idx = next;
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_overflow_shifts_and_div_by_zero_match_jls() {
        // INT_MIN / -1 == INT_MIN, INT_MIN % -1 == 0 (never panics)
        let min32 = (i32::MIN as u32) as u64;
        let neg1_32 = (-1i32 as u32) as u64;
        assert_eq!(
            eval_fast_binary(BinOp::Div, NumKind::Int, min32, neg1_32).unwrap() as i32,
            i32::MIN
        );
        assert_eq!(
            eval_fast_binary(BinOp::Rem, NumKind::Int, min32, neg1_32).unwrap() as i32,
            0
        );
        assert_eq!(
            eval_fast_binary(BinOp::Div, NumKind::Int, 1, 0),
            Err("division by zero")
        );

        // LONG_MIN / -1 == LONG_MIN, LONG_MIN % -1 == 0
        let min64 = i64::MIN as u64;
        let neg1_64 = -1i64 as u64;
        assert_eq!(
            eval_fast_binary(BinOp::Div, NumKind::Long, min64, neg1_64).unwrap() as i64,
            i64::MIN
        );
        assert_eq!(
            eval_fast_binary(BinOp::Rem, NumKind::Long, min64, neg1_64).unwrap() as i64,
            0
        );
        assert_eq!(
            eval_fast_binary(BinOp::Rem, NumKind::Long, 7, 0),
            Err("division by zero")
        );

        // Shifts mask by 0x1F (int) and 0x3F (long)
        assert_eq!(
            eval_fast_binary(BinOp::Shl, NumKind::Int, 1, neg1_32).unwrap() as i32,
            i32::MIN
        );
        assert_eq!(
            eval_fast_binary(BinOp::Ushr, NumKind::Int, min32, 31).unwrap() as i32,
            1
        );
        assert_eq!(
            eval_fast_binary(BinOp::Shl, NumKind::Long, 1, 63).unwrap() as i64,
            i64::MIN
        );
    }

    #[test]
    fn compare_handles_longs_and_nan_bias() {
        let nan_f32 = u64::from(f32::NAN.to_bits());
        let one_f32 = u64::from(1.0f32.to_bits());
        assert_eq!(
            eval_fast_compare(CmpOp::CmplFloat, nan_f32, one_f32) as i32,
            -1
        );
        assert_eq!(
            eval_fast_compare(CmpOp::CmpgFloat, nan_f32, one_f32) as i32,
            1
        );

        let nan_f64 = f64::NAN.to_bits();
        let one_f64 = 1.0f64.to_bits();
        assert_eq!(
            eval_fast_compare(CmpOp::CmplDouble, nan_f64, one_f64) as i32,
            -1
        );
        assert_eq!(
            eval_fast_compare(CmpOp::CmpgDouble, nan_f64, one_f64) as i32,
            1
        );

        assert_eq!(eval_fast_compare(CmpOp::CmpLong, 10, 20) as i32, -1);
        assert_eq!(eval_fast_compare(CmpOp::CmpLong, 20, 20) as i32, 0);
        assert_eq!(eval_fast_compare(CmpOp::CmpLong, 30, 20) as i32, 1);
    }

    #[test]
    fn unary_conversions_and_nan_canonicalization() {
        assert_eq!(eval_fast_unary(UnOp::IntToByte, 0xFF) as i32, -1);
        assert_eq!(eval_fast_unary(UnOp::IntToChar, 0xFFFF_FFFF) as i32, 0xFFFF);
        assert_eq!(eval_fast_unary(UnOp::IntToShort, 0x8000) as i32, -32768);
        assert_eq!(
            eval_fast_unary(UnOp::IntToLong, (-5i32 as u32) as u64) as i64,
            -5
        );
        assert_eq!(
            eval_fast_unary(UnOp::FloatToInt, u64::from(f32::NAN.to_bits())) as i32,
            0
        );
        assert_eq!(
            eval_fast_unary(UnOp::DoubleToLong, f64::INFINITY.to_bits()) as i64,
            i64::MAX
        );
    }
}
