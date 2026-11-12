//! Local arrays (`docs/DEOBF.md` §5.5): the contents of an array value of the method being
//! cleaned at an instruction, when they are known.
//!
//! They are known only when the value, traced through phis and `check-cast`, has exactly
//! one definition A dominating the instruction P (a `new-array` of a constant non-negative
//! length, or a `filled-new-array` of known elements); every `fill-array-data` and `aput` on
//! it that can execute on a path from A to P has a constant in-bounds index and a known
//! value and dominates P; and on every path from A to P it reaches nothing but those
//! stores, `aget`, `array-length` and the read-only JDK members of §4.4. The contents are
//! then the stores applied in dominance order. The plugin's rule (every `aput` on the
//! variable in program order, unresolved ones skipped) is not ported (§14).
//!
//! P's own earlier executions are on such a path too when P can run again before A does (P
//! lies on a cycle that does not pass A: a call in a loop over an array built before it). P
//! is then held to the same rule: only a read of the array keeps its contents known, so a
//! call that may write it (a stateful decoder's `next(state)`) never sees the first
//! iteration's contents on every iteration.

#![allow(
    clippy::many_single_char_names,
    reason = "index, value and array names as the contract writes them"
)]

use std::collections::{BTreeSet, HashMap};

use dexrs_ir::{Fuel, InstId, InvokeTarget, MethodIr, Op, Terminator, ValueId};
use dexrs_model::Symbols;
use dexrs_plugin::{WireArray, WireValue};

use crate::flow::Flow;

/// Known contents of a local array at an instruction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownArray {
    /// The contents, as an array in the value form.
    pub value: WireValue,
    /// The definition A.
    pub def: InstId,
    /// Every value that may hold the array (A's value, its casts and the phis of them).
    pub aliases: BTreeSet<ValueId>,
}

/// Whether a call of `class.name` with descriptor `desc` only reads its array parameter
/// `param`: the read-only list of §4.4 (`isReadOnlyArrayConsumer`, `Eval.java:568`).
/// Parameters are counted without the receiver, the first one being 0 for a static and an
/// instance member alike; a parameter that is not an array is never on the list.
///
/// By member: every array parameter of `Arrays.copyOf*`, `equals`, `hashCode`, `toString`,
/// `deepToString`, `binarySearch`, `deepEquals`, `deepHashCode` and of `android.util.Base64`;
/// the array of the `String` constructors, `String.valueOf` and `copyValueOf`, and of
/// `BigInteger(byte[])`; the source of `System.arraycopy`; `MessageDigest.update`,
/// `isEqual` and `digest(byte[])` (not `digest(byte[], int, int)`, which writes its
/// buffer); the source (parameter 0) of `java.util.Base64`'s encoders and decoders (their
/// two-array forms write parameter 1); and the input (parameter 0) of `Cipher.doFinal` and
/// `update` (not `doFinal(byte[], int)`, whose array is the output).
#[must_use]
pub fn read_only_consumer(class: &str, name: &str, desc: &str, param: usize) -> bool {
    let is_array = dexrs_ir::split_method_descriptor(desc)
        .is_some_and(|(params, _)| params.get(param).is_some_and(|p| p.starts_with('[')));
    if !is_array {
        return false;
    }
    match (class, name) {
        ("Ljava/util/Arrays;", n) => matches!(
            n,
            "copyOf"
                | "copyOfRange"
                | "equals"
                | "hashCode"
                | "toString"
                | "deepToString"
                | "binarySearch"
                | "deepEquals"
                | "deepHashCode"
        ),
        ("Ljava/lang/String;", "<init>" | "valueOf" | "copyValueOf")
        | ("Ljava/lang/System;", "arraycopy")
        | ("Ljava/util/Base64$Encoder;" | "Ljava/util/Base64$Decoder;", _) => param == 0,
        ("Ljava/math/BigInteger;", "<init>")
        | ("Ljava/security/MessageDigest;", "update" | "isEqual")
        | ("Landroid/util/Base64;", _) => true,
        ("Ljava/security/MessageDigest;", "digest") => desc == "([B)[B",
        ("Ljavax/crypto/Cipher;", "doFinal" | "update") => param == 0 && desc != "([BI)I",
        _ => false,
    }
}

/// The contents of array value `v` at instruction `at` of `flow`'s IR (§5.5), `None` when
/// they are not known. `known` gives the values the caller proved constant (indices,
/// stored values, `filled-new-array` elements, the `new-array` length); `max_len` bounds
/// the length.
///
/// The analysis charges `fuel` one unit per value it traces and per instruction it looks
/// at, and gives `None` when the fuel runs out (the caller tells that case by
/// [`Fuel::is_exhausted`]).
#[must_use]
pub fn known_array(
    flow: &Flow<'_>,
    symbols: &Symbols,
    v: ValueId,
    at: InstId,
    known: &dyn Fn(ValueId) -> Option<WireValue>,
    max_len: usize,
    fuel: &mut Fuel,
) -> Option<KnownArray> {
    let ir = flow.ir();
    // 1. The single definition, through phis and casts.
    let def = single_def(ir, v, fuel)?;
    if !flow.dominates(def, at) {
        return None;
    }
    let def_inst = ir.inst(def)?;
    let (arr_val, mut elems) = match def_inst.op {
        Op::NewArray { dst, ty, len } => {
            let n = match known(len)? {
                WireValue::Int(n) if n >= 0 => n as usize,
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
            let desc = symbols.type_desc(ty);
            let ops = ir.operands_of(elems);
            fuel.consume(ops.len() as u64).ok()?;
            let mut out = zeroed(desc, ops.len())?;
            for (i, &e) in ops.iter().enumerate() {
                set(&mut out, i, known(e)?)?;
            }
            (dst, out)
        }
        _ => return None,
    };
    let aliases = aliases_of(ir, arr_val, fuel)?;
    // 2 and 3: the uses between A and P.
    let (Some((ab, _)), Some((pb, _))) = (flow.position(def), flow.position(at)) else {
        return None;
    };
    fuel.consume(ir.blocks.len() as u64).ok()?;
    let mid = flow.between(ab, pb);
    let mut stores: Vec<(InstId, Store)> = Vec::new();
    for (bi, block) in ir.blocks.iter().enumerate() {
        if !mid.get(bi).copied().unwrap_or(false) {
            continue;
        }
        fuel.consume(block.insts.len() as u64 + 1).ok()?;
        for &x in &block.insts {
            let Some(inst) = ir.inst(x) else { continue };
            if !uses_any(ir, inst, &aliases) || !flow.on_path(&mid, def, at, x) {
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
                        WireValue::Int(i) if i >= 0 => i as usize,
                        _ => return None,
                    };
                    if !flow.dominates(x, at) {
                        return None;
                    }
                    stores.push((x, Store::Element(i, known(value)?)));
                }
                Op::FillArrayData { array, data } if aliases.contains(&array) => {
                    if !flow.dominates(x, at) {
                        return None;
                    }
                    let payload = ir.array_data_at(data)?;
                    fuel.consume(payload.len() as u64).ok()?;
                    stores.push((x, Store::Data(payload.clone())));
                }
                Op::ArrayGet { array, index, .. }
                    if aliases.contains(&array) && !aliases.contains(&index) => {}
                Op::ArrayLength { .. } | Op::CheckCast { .. } | Op::Phi { .. } => {}
                Op::Invoke { .. } => {
                    if !invoke_reads_only(ir, symbols, inst, &aliases)? {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        if let Terminator::Return(Some(r)) | Terminator::Throw(r) = block.term {
            if aliases.contains(&r) {
                return None;
            }
        }
        if let Terminator::If { lhs, rhs, .. } = block.term {
            if aliases.contains(&lhs) || rhs.is_some_and(|r| aliases.contains(&r)) {
                return None;
            }
        }
    }
    // 4. P's earlier executions, when P can run again before A: P must only read the array.
    if let Some(p) = ir.inst(at) {
        if uses_any(ir, p, &aliases) && !reads_only(ir, symbols, p, &aliases)? {
            fuel.consume(ir.blocks.len() as u64).ok()?;
            if reruns_before(flow, def, at)? {
                return None;
            }
        }
    }
    // Apply the stores in dominance order: dominator depth, then position.
    stores.sort_by_key(|(x, _)| {
        let (b, i) = flow.position(*x).unwrap_or((dexrs_ir::BlockId(0), 0));
        (flow.depth(b), i)
    });
    for (_, s) in stores {
        match s {
            Store::Element(i, w) => set(&mut elems, i, w)?,
            Store::Data(d) => fill(&mut elems, &d)?,
        }
    }
    Some(KnownArray {
        value: WireValue::Array(elems),
        def,
        aliases,
    })
}

/// Whether instruction `inst` only reads the array whose values are `aliases`: an `aget` of
/// it (not indexed by it), `array-length`, a cast, or a call that passes it only to
/// parameters of the read-only list of §4.4. `None` when a symbol does not resolve.
fn reads_only(
    ir: &MethodIr,
    symbols: &Symbols,
    inst: &dexrs_ir::Inst,
    aliases: &BTreeSet<ValueId>,
) -> Option<bool> {
    Some(match inst.op {
        Op::ArrayGet { array, index, .. } => aliases.contains(&array) && !aliases.contains(&index),
        Op::ArrayLength { .. } | Op::CheckCast { .. } => true,
        Op::Invoke { .. } => invoke_reads_only(ir, symbols, inst, aliases)?,
        _ => false,
    })
}

/// Whether call `inst` passes the array whose values are `aliases` only to parameters of the
/// read-only list of §4.4 (never as a receiver); `None` when its method does not resolve.
fn invoke_reads_only(
    ir: &MethodIr,
    symbols: &Symbols,
    inst: &dexrs_ir::Inst,
    aliases: &BTreeSet<ValueId>,
) -> Option<bool> {
    let Op::Invoke {
        kind,
        target: InvokeTarget::Method(m),
        args,
        ..
    } = inst.op
    else {
        return Some(false);
    };
    let sym = symbols.get_method(m)?;
    let class = symbols.type_desc(sym.class);
    let name = symbols.get_string(sym.name)?;
    let desc = symbols.proto_descriptor(sym.proto);
    // Static calls have no receiver; the read-only list counts parameters.
    let skip = usize::from(kind != dexrs_model::InvokeKind::Static);
    Some(
        ir.operands_of(args)
            .iter()
            .enumerate()
            .filter(|(_, a)| aliases.contains(a))
            .all(|(k, _)| {
                k.checked_sub(skip)
                    .is_some_and(|p| read_only_consumer(class, name, &desc, p))
            }),
    )
}

/// Whether instruction `p` can execute again after it completes before `a` does: some path
/// from `p` back to `p` does not pass `a`'s normal completion. `a` dominates `p`. When both
/// are in one block, `a` comes first and runs before every later `p` of that block. Entering
/// `a`'s block otherwise runs `a`, unless an instruction before it throws: its catch edges
/// are followed. `None` when either has no position.
fn reruns_before(flow: &Flow<'_>, a: InstId, p: InstId) -> Option<bool> {
    let ir = flow.ir();
    let (ab, _) = flow.position(a)?;
    let (pb, _) = flow.position(p)?;
    if ab == pb {
        return Some(false);
    }
    let mut seen = vec![false; ir.blocks.len()];
    let mut work: Vec<dexrs_ir::BlockId> = ir
        .block(pb)
        .map(|b| b.succs.iter().map(|s| s.block).collect())
        .unwrap_or_default();
    while let Some(b) = work.pop() {
        let Some(flag) = seen.get_mut(b.index()) else {
            continue;
        };
        if *flag {
            continue;
        }
        *flag = true;
        if b == pb {
            return Some(true);
        }
        let Some(block) = ir.block(b) else { continue };
        if b == ab {
            work.extend(block.catches.iter().map(|c| c.handler));
        } else {
            work.extend(block.succs.iter().map(|s| s.block));
        }
    }
    Some(false)
}

/// A store into the array.
enum Store {
    Element(usize, WireValue),
    Data(dexrs_ir::ArrayData),
}

/// The single definition of `v` traced through phis and casts, or `None` when there is
/// not exactly one; one unit of fuel per value traced.
fn single_def(ir: &MethodIr, v: ValueId, fuel: &mut Fuel) -> Option<InstId> {
    let mut defs = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut work = vec![v];
    while let Some(x) = work.pop() {
        if !seen.insert(x) || seen.len() > 4096 {
            continue;
        }
        fuel.consume(1).ok()?;
        let i = ir.value(x)?.def.inst()?;
        match ir.inst(i)?.op {
            Op::Phi { args, .. } => work.extend(ir.operands_of(args).iter().copied()),
            Op::CheckCast { obj, .. } => work.push(obj),
            Op::NewArray { .. } | Op::FilledNewArray { .. } => {
                defs.insert(i);
            }
            _ => return None,
        }
    }
    (defs.len() == 1).then(|| defs.into_iter().next()).flatten()
}

/// The values that may hold the array defined as `v`: its casts and the phis of them. A phi
/// that also merges another value makes the contents unknown (`None`). One pass indexes the
/// casts and phis by operand (one unit of fuel per instruction), then a worklist follows
/// them.
fn aliases_of(ir: &MethodIr, v: ValueId, fuel: &mut Fuel) -> Option<BTreeSet<ValueId>> {
    fuel.consume(ir.insts.len() as u64).ok()?;
    let mut users: HashMap<ValueId, Vec<usize>> = HashMap::new();
    for (k, inst) in ir.insts.iter().enumerate() {
        match inst.op {
            Op::CheckCast { obj, .. } => users.entry(obj).or_default().push(k),
            Op::Phi { args, .. } => {
                for &a in ir.operands_of(args) {
                    users.entry(a).or_default().push(k);
                }
            }
            _ => {}
        }
    }
    let mut set = BTreeSet::from([v]);
    let mut phis = Vec::new();
    let mut work = vec![v];
    while let Some(x) = work.pop() {
        for &k in users.get(&x).map_or(&[][..], Vec::as_slice) {
            let dst = match ir.insts.get(k).map(|i| i.op) {
                Some(Op::CheckCast { dst, .. }) => dst,
                Some(Op::Phi { dst, args }) => {
                    phis.push((dst, args));
                    dst
                }
                _ => continue,
            };
            if set.insert(dst) {
                work.push(dst);
            }
        }
    }
    // Every phi that merges the array merges nothing else.
    for (dst, args) in phis {
        if !ir
            .operands_of(args)
            .iter()
            .all(|a| set.contains(a) || *a == dst)
        {
            return None;
        }
    }
    Some(set)
}

/// Whether `inst` uses a value of `set`.
fn uses_any(ir: &MethodIr, inst: &dexrs_ir::Inst, set: &BTreeSet<ValueId>) -> bool {
    ir.uses_of(inst).any(|u| set.contains(&u))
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
