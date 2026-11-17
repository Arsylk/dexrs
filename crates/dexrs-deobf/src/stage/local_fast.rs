//! Local arrays (`docs/DEOBF.md` §5.5) where the array's definition and the instruction that
//! reads it lie on a straight chain of blocks (each entered only from the one before it by a
//! normal edge, none on a cycle; the lifter splits a try range before every throwing
//! instruction, so `new byte[24]; fill; b[5]` spans several): every path from the one to the
//! other runs along the chain, so the stores that count are those between the two on it, and
//! a method with thousands of such reads pays for each in proportion to the read's own
//! distance rather than to the method's size. Everywhere else [`crate::local::known_array`] decides; the rules
//! are the same (one definition, constant in-bounds stores of known values before the read,
//! nothing else taking the array in between, no return, throw or comparison of it in the
//! block), and so is the result.

use std::collections::BTreeSet;

use dexrs_ir::{Fuel, InstId, Op, Terminator, ValueId};
use dexrs_plugin::{WireArray, WireValue};

use super::Cleaner;
use crate::local::KnownArray;

/// What the chain shortcut found.
enum Chain {
    /// The definition and the read are not on a straight chain: the general analysis
    /// decides.
    NotOne,
    /// The contents, `None` when they are not known.
    Contents(Option<KnownArray>),
}

impl Cleaner<'_, '_> {
    /// The contents of local array `v` at instruction `at` (§5.5) through
    /// [`crate::local::known_array`], or the same-block path above when it applies.
    pub(super) fn local_array(
        &self,
        v: ValueId,
        at: InstId,
        max_len: usize,
        fuel: &mut Fuel,
    ) -> Option<KnownArray> {
        // A value resting on a device range is no constant to a local array (§11.1): the
        // array's contents, and every fold, root call, writer argument or request built from
        // them, would carry no assumption.
        let known = |u: ValueId| match self.known.get(u.index()) {
            Some(Some(super::Known::Value(w))) if self.taint_of(u).is_none() => Some(w.clone()),
            _ => None,
        };
        match self.same_block_array(v, at, max_len, &known, fuel) {
            Chain::Contents(answer) => {
                // Debug builds check the shortcut against the general analysis, on fuel of
                // their own, so that release and debug charge the same.
                #[cfg(debug_assertions)]
                if !fuel.is_exhausted() {
                    let mut own = Fuel::new(u64::MAX / 2);
                    let full = crate::local::known_array(
                        &self.flow,
                        self.cx.program.symbols(),
                        v,
                        at,
                        &known,
                        max_len,
                        &mut own,
                    );
                    assert_eq!(answer, full, "the chain shortcut of §5.5 disagrees");
                }
                answer
            }
            Chain::NotOne => crate::local::known_array(
                &self.flow,
                self.cx.program.symbols(),
                v,
                at,
                &known,
                max_len,
                fuel,
            ),
        }
    }

    /// The contents when the array's single definition and `at` lie on a straight chain of
    /// blocks (see the module documentation), the definition first.
    fn same_block_array(
        &self,
        v: ValueId,
        at: InstId,
        max_len: usize,
        known: &dyn Fn(ValueId) -> Option<WireValue>,
        fuel: &mut Fuel,
    ) -> Chain {
        self.chain_of(v, at, fuel)
            .map_or(Chain::NotOne, |(def, chain, ai, pi)| {
                Chain::Contents(self.same_block_contents(def, &chain, ai, pi, max_len, known, fuel))
            })
    }

    /// The array's single definition, the chain of blocks from its block to `at`'s, and the
    /// two positions, when the chain is straight.
    pub(super) fn chain_of(
        &self,
        v: ValueId,
        at: InstId,
        fuel: &mut Fuel,
    ) -> Option<(InstId, Vec<dexrs_ir::BlockId>, usize, usize)> {
        let flow = &self.flow;
        let def = super::slots::single_def(self, v, fuel)?;
        let (ab, ai) = flow.position(def)?;
        let (pb, pi) = flow.position(at)?;
        if ab == pb && ai >= pi {
            return None;
        }
        // The chain, from the definition's block to the read's, walked back from the read.
        let mut chain = vec![pb];
        let mut b = pb;
        while b != ab {
            if chain.len() > 64 {
                return None;
            }
            let block = self.ir.block(b)?;
            let [pred] = &block.preds[..] else {
                return None;
            };
            if pred.edge.is_catch()
                || !matches!(self.ir.block(pred.block)?.term, Terminator::Goto(t) if t == b)
            {
                return None;
            }
            b = pred.block;
            chain.push(b);
        }
        fuel.consume(chain.len() as u64).ok()?;
        if chain.iter().any(|&c| flow.on_cycle(c)) {
            return None;
        }
        chain.reverse();
        Some((def, chain, ai, pi))
    }

    /// The contents for [`same_block_array`](Self::same_block_array).
    #[allow(
        clippy::too_many_arguments,
        reason = "the definition, the read and their positions"
    )]
    fn same_block_contents(
        &self,
        def: InstId,
        chain: &[dexrs_ir::BlockId],
        ai: usize,
        pi: usize,
        max_len: usize,
        known: &dyn Fn(ValueId) -> Option<WireValue>,
        fuel: &mut Fuel,
    ) -> Option<KnownArray> {
        let ir = self.ir;
        let symbols = self.cx.program.symbols();
        let (arr, mut elems) = match ir.inst(def)?.op {
            Op::NewArray { dst, ty, len } => {
                let n = match known(len)? {
                    WireValue::Int(n) if n >= 0 => usize::try_from(n).ok()?,
                    _ => return None,
                };
                if n > max_len {
                    return None;
                }
                fuel.consume(n as u64).ok()?;
                (dst, zeroed(symbols.type_desc(ty), n)?)
            }
            Op::FilledNewArray {
                dst: Some(dst),
                ty,
                elems,
            } => {
                let ops = ir.operands_of(elems);
                fuel.consume(ops.len() as u64).ok()?;
                let mut out = zeroed(symbols.type_desc(ty), ops.len())?;
                for (i, &e) in ops.iter().enumerate() {
                    set(&mut out, i, known(e)?)?;
                }
                (dst, out)
            }
            _ => return None,
        };
        let aliases: BTreeSet<ValueId> = super::slots::aliases_of(self, arr, fuel)?;
        let mut between: Vec<InstId> = Vec::new();
        let last = chain.len().saturating_sub(1);
        for (k, &c) in chain.iter().enumerate() {
            let block = ir.block(c)?;
            match block.term {
                Terminator::Return(Some(r)) | Terminator::Throw(r) if aliases.contains(&r) => {
                    return None;
                }
                Terminator::If { lhs, rhs, .. }
                    if aliases.contains(&lhs) || rhs.is_some_and(|r| aliases.contains(&r)) =>
                {
                    return None;
                }
                _ => {}
            }
            let from = if k == 0 { ai + 1 } else { 0 };
            let to = if k == last { pi } else { block.insts.len() };
            between.extend(block.insts.get(from..to)?);
        }
        fuel.consume(between.len() as u64 + 1).ok()?;
        for x in between {
            let inst = ir.inst(x)?;
            if !ir.uses_of(inst).any(|u| aliases.contains(&u)) {
                continue;
            }
            match inst.op {
                Op::ArrayPut {
                    array,
                    index,
                    value,
                    ..
                } if aliases.contains(&array)
                    && !aliases.contains(&value)
                    && !aliases.contains(&index) =>
                {
                    let i = match known(index)? {
                        WireValue::Int(i) if i >= 0 => usize::try_from(i).ok()?,
                        _ => return None,
                    };
                    set(&mut elems, i, known(value)?)?;
                }
                Op::FillArrayData { array, data } if aliases.contains(&array) => {
                    let payload = ir.array_data_at(data)?;
                    fuel.consume(payload.len() as u64).ok()?;
                    fill(&mut elems, payload)?;
                }
                Op::ArrayGet { array, index, .. }
                    if aliases.contains(&array) && !aliases.contains(&index) => {}
                Op::ArrayLength { .. } | Op::CheckCast { .. } | Op::Phi { .. } => {}
                Op::Invoke { .. } => {
                    if !super::slots::reads_only(self, symbols, inst, &aliases)? {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        // The read itself runs once per execution of the chain (no cycle passes through it),
        // so its earlier executions are no path from the definition to it.
        Some(KnownArray {
            value: WireValue::Array(elems),
            def,
            aliases,
        })
    }
}

/// A zeroed array of type `desc` with `n` elements.
fn zeroed(desc: &str, n: usize) -> Option<WireArray> {
    Some(match desc.strip_prefix('[')? {
        "Z" => WireArray::Boolean(vec![false; n]),
        "B" => WireArray::Byte(vec![0; n]),
        "C" => WireArray::Char(vec![0; n]),
        "S" => WireArray::Short(vec![0; n]),
        "I" => WireArray::Int(vec![0; n]),
        "J" => WireArray::Long(vec![0; n]),
        "F" => WireArray::Float(vec![0; n]),
        "D" => WireArray::Double(vec![0; n]),
        c if c.starts_with('L') || c.starts_with('[') => WireArray::Ref {
            ty: desc.into(),
            items: vec![WireValue::Null(c.into()); n],
        },
        _ => return None,
    })
}

/// Stores `w` at `i`, as `aput` narrows; `None` when out of bounds or of another kind.
fn set(a: &mut WireArray, i: usize, w: WireValue) -> Option<()> {
    let int = |w: &WireValue| -> Option<i32> {
        match w {
            WireValue::Int(v) => Some(*v),
            WireValue::Boolean(v) => Some(i32::from(*v)),
            WireValue::Byte(v) => Some(i32::from(*v)),
            WireValue::Char(v) => Some(i32::from(*v)),
            WireValue::Short(v) => Some(i32::from(*v)),
            WireValue::Float(v) => Some(*v as i32),
            _ => None,
        }
    };
    match a {
        WireArray::Boolean(v) => *v.get_mut(i)? = int(&w)? & 1 != 0,
        WireArray::Byte(v) => *v.get_mut(i)? = int(&w)? as i8,
        WireArray::Char(v) => *v.get_mut(i)? = int(&w)? as u16,
        WireArray::Short(v) => *v.get_mut(i)? = int(&w)? as i16,
        WireArray::Int(v) => *v.get_mut(i)? = int(&w)?,
        WireArray::Float(v) => *v.get_mut(i)? = int(&w)? as u32,
        WireArray::Long(v) => match w {
            WireValue::Long(x) => *v.get_mut(i)? = x,
            WireValue::Double(x) => *v.get_mut(i)? = x as i64,
            _ => return None,
        },
        WireArray::Double(v) => match w {
            WireValue::Long(x) => *v.get_mut(i)? = x as u64,
            WireValue::Double(x) => *v.get_mut(i)? = x,
            _ => return None,
        },
        WireArray::Ref { ty, items } => {
            let component = ty.strip_prefix('[')?;
            // A null (the null constant, as `null` or as the integer 0) is the array's
            // typed null; any other value must fit the component type, or the store throws
            // `ArrayStoreException` in the original and the contents are not known.
            let w = match w {
                WireValue::Null(_) | WireValue::Int(0) => WireValue::Null(component.into()),
                other if fits(&other, component) => other,
                _ => return None,
            };
            *items.get_mut(i)? = w;
        }
    }
    Some(())
}

/// Whether a non-null value of the value form may be stored into an array of `component`,
/// decided without the program's hierarchy (a string, `Class`, box or array by its JDK
/// supertypes); `false` when only the hierarchy could tell.
fn fits(w: &WireValue, component: &str) -> bool {
    let class_fits =
        |class: &str| class == component || crate::jdk::is_jdk_supertype(class, component);
    match w {
        WireValue::String(_) => class_fits("Ljava/lang/String;"),
        WireValue::Class(_) => class_fits("Ljava/lang/Class;"),
        WireValue::Object { ty, .. } => class_fits(ty),
        WireValue::Array(a) => {
            let d = a.descriptor();
            matches!(
                component,
                "Ljava/lang/Object;" | "Ljava/lang/Cloneable;" | "Ljava/io/Serializable;"
            ) || crate::value::array_fits(&d, component)
        }
        _ => false,
    }
}

/// Applies `fill-array-data` `d`.
fn fill(a: &mut WireArray, d: &dexrs_ir::ArrayData) -> Option<()> {
    let n = d.len();
    let width = match a {
        WireArray::Boolean(_) | WireArray::Byte(_) => 1,
        WireArray::Char(_) | WireArray::Short(_) => 2,
        WireArray::Int(_) | WireArray::Float(_) => 4,
        WireArray::Long(_) | WireArray::Double(_) => 8,
        WireArray::Ref { .. } => return None,
    };
    if usize::from(d.element_width) != width || n > a.len() {
        return None;
    }
    for i in 0..n {
        let raw = d.value(i)?;
        let w = match a {
            WireArray::Long(_) => WireValue::Long(raw as i64),
            WireArray::Double(_) => WireValue::Double(raw),
            _ => WireValue::Int(raw as u32 as i32),
        };
        set(a, i, w)?;
    }
    Some(())
}
