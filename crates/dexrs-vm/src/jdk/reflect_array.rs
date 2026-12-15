//! Pure-Rust JLS `java.lang.reflect.Array` (`newInstance`, `getLength`, `get`, `set`) shared
//! by both `EvalMode::PureFold` (`string-decrypt`) and `EvalMode::Sandbox` (`dexrs eval`).

use super::{Host, JdkMember, MAX_SIZE_ARG, arg, int};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{ArrData, BoxKind, EvalValue, Obj};

type R = EvalResult<Option<EvalValue>>;

/// Emulates `java.lang.reflect.Array` static methods in pure Rust.
pub(crate) fn reflect_array_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    match (m.name, m.descriptor) {
        ("newInstance", "(Ljava/lang/Class;I)Ljava/lang/Object;") => {
            let cls_arg = arg(args, 0)?;
            if cls_arg.is_null() {
                return refuse(
                    Reason::Throws,
                    "NullPointerException: componentType == null",
                );
            }
            let EvalValue::Class(comp_desc) = cls_arg else {
                return match cls_arg {
                    EvalValue::Opaque(_) => {
                        refuse(Reason::Opaque, "Array.newInstance opaque class")
                    }
                    _ => refuse(Reason::Unmodelled, "Array.newInstance non-Class"),
                };
            };
            if &**comp_desc == "V" {
                return refuse(
                    Reason::Throws,
                    "IllegalArgumentException: Cannot create void array",
                );
            }
            let n = int(args, 1)?;
            alloc_1d(host, comp_desc, n).map(Some)
        }
        ("newInstance", "(Ljava/lang/Class;[I)Ljava/lang/Object;") => {
            let cls_arg = arg(args, 0)?;
            if cls_arg.is_null() {
                return refuse(
                    Reason::Throws,
                    "NullPointerException: componentType == null",
                );
            }
            let EvalValue::Class(comp_desc) = cls_arg else {
                return match cls_arg {
                    EvalValue::Opaque(_) => {
                        refuse(Reason::Opaque, "Array.newInstance opaque class")
                    }
                    _ => refuse(Reason::Unmodelled, "Array.newInstance non-Class"),
                };
            };
            if &**comp_desc == "V" {
                return refuse(
                    Reason::Throws,
                    "IllegalArgumentException: Cannot create void array",
                );
            }
            let dims_arg = arg(args, 1)?;
            if dims_arg.is_null() {
                return refuse(Reason::Throws, "NullPointerException: dimensions == null");
            }
            let EvalValue::Ref(dims_id) = dims_arg else {
                return match dims_arg {
                    EvalValue::Opaque(_) => refuse(Reason::Opaque, "Array.newInstance opaque dims"),
                    _ => refuse(Reason::Unmodelled, "Array.newInstance non-int[] dims"),
                };
            };
            let dims: Vec<i32> = match host.heap().get(*dims_id) {
                Some(Obj::Array(a)) => match &a.data {
                    ArrData::I(xs) => xs.clone(),
                    _ => return refuse(Reason::Unmodelled, "Array.newInstance non-int[] dims"),
                },
                _ => return refuse(Reason::Unmodelled, "Array.newInstance non-int[] dims"),
            };
            if dims.is_empty() {
                return refuse(Reason::Throws, "IllegalArgumentException: empty dimensions");
            }
            let existing_dims = comp_desc.bytes().take_while(|&b| b == b'[').count();
            if existing_dims + dims.len() > 255 {
                return refuse(
                    Reason::Throws,
                    "IllegalArgumentException: array dimensions exceed 255",
                );
            }
            if dims.len() > 8 {
                return refuse(Reason::Size, "Array.newInstance multi-dim depth");
            }
            for &d in &dims {
                if d < 0 {
                    return refuse(Reason::Throws, "NegativeArraySizeException: negative size");
                }
            }
            // Pre-check cumulative multi-dimensional node/element count before allocating.
            let max_elems = MAX_SIZE_ARG.min(host.opts().max_table_size as usize);
            let mut total_nodes: usize = 0;
            let mut level_count: usize = 1;
            for &d in &dims {
                let len = d as usize;
                if len > max_elems {
                    return refuse(Reason::Size, "Array.newInstance");
                }
                level_count = level_count.saturating_mul(len);
                total_nodes = total_nodes.saturating_add(level_count);
                if level_count > max_elems || total_nodes > max_elems {
                    return refuse(Reason::Size, "Array.newInstance multi-dim size");
                }
                if len == 0 {
                    break;
                }
            }
            let comp = comp_desc.clone();
            alloc_nd(host, &comp, &dims).map(Some)
        }
        ("getLength", "(Ljava/lang/Object;)I") => {
            let arr_arg = arg(args, 0)?;
            if arr_arg.is_null() {
                return refuse(Reason::Throws, "NullPointerException: array == null");
            }
            let EvalValue::Ref(id) = arr_arg else {
                return match arr_arg {
                    EvalValue::Opaque(_) => refuse(Reason::Opaque, "Array.getLength opaque"),
                    _ => refuse(
                        Reason::Throws,
                        "IllegalArgumentException: Argument is not an array",
                    ),
                };
            };
            match host.heap().get(*id) {
                Some(Obj::Array(a)) => Ok(Some(EvalValue::I32(a.data.len() as i32))),
                Some(_) => refuse(
                    Reason::Throws,
                    "IllegalArgumentException: Argument is not an array",
                ),
                None => refuse(Reason::Unmodelled, "dangling Array.getLength"),
            }
        }
        ("get", "(Ljava/lang/Object;I)Ljava/lang/Object;") => {
            let arr_arg = arg(args, 0)?;
            if arr_arg.is_null() {
                return refuse(Reason::Throws, "NullPointerException: array == null");
            }
            let idx = int(args, 1)?;
            let EvalValue::Ref(id) = arr_arg else {
                return match arr_arg {
                    EvalValue::Opaque(_) => refuse(Reason::Opaque, "Array.get opaque"),
                    _ => refuse(
                        Reason::Throws,
                        "IllegalArgumentException: Argument is not an array",
                    ),
                };
            };
            let Some(Obj::Array(a)) = host.heap().get(*id) else {
                return refuse(
                    Reason::Throws,
                    "IllegalArgumentException: Argument is not an array",
                );
            };
            let len = a.data.len();
            if idx < 0 || (idx as usize) >= len {
                return refuse(
                    Reason::Throws,
                    "ArrayIndexOutOfBoundsException: Array.get OOB",
                );
            }
            let i = idx as usize;
            let boxed = match &a.data {
                ArrData::Z(v) => v.get(i).map(|&x| (BoxKind::Boolean, i64::from(x))),
                ArrData::B(v) => v.get(i).map(|&x| (BoxKind::Byte, i64::from(x))),
                ArrData::C(v) => v.get(i).map(|&x| (BoxKind::Char, i64::from(x))),
                ArrData::S(v) => v.get(i).map(|&x| (BoxKind::Short, i64::from(x))),
                ArrData::I(v) => v.get(i).map(|&x| (BoxKind::Int, i64::from(x))),
                ArrData::J(v) => v.get(i).map(|&x| (BoxKind::Long, x)),
                ArrData::F(v) => v.get(i).map(|&x| (BoxKind::Float, i64::from(x as i32))),
                ArrData::D(v) => v.get(i).map(|&x| (BoxKind::Double, x as i64)),
                ArrData::L(v) => {
                    return Ok(Some(v.get(i).cloned().unwrap_or(EvalValue::Null)));
                }
            };
            if let Some((kind, bits)) = boxed {
                let bid = host.heap_mut().alloc(Obj::Boxed(kind, bits))?;
                return Ok(Some(EvalValue::Ref(bid)));
            }
            Ok(Some(EvalValue::Null))
        }
        ("set", "(Ljava/lang/Object;ILjava/lang/Object;)V") => {
            let arr_arg = arg(args, 0)?.clone();
            if arr_arg.is_null() {
                return refuse(Reason::Throws, "NullPointerException: array == null");
            }
            let idx = int(args, 1)?;
            let val = arg(args, 2)?.clone();
            let EvalValue::Ref(id) = arr_arg else {
                return match arr_arg {
                    EvalValue::Opaque(_) => refuse(Reason::Opaque, "Array.set opaque"),
                    _ => refuse(
                        Reason::Throws,
                        "IllegalArgumentException: Argument is not an array",
                    ),
                };
            };
            let unboxed = match &val {
                EvalValue::Ref(vid) => match host.heap().get(*vid) {
                    Some(Obj::Boxed(k, bits)) => Some((*k, *bits)),
                    _ => None,
                },
                _ => None,
            };
            let Some(Obj::Array(a)) = host.heap_mut().get_mut(id) else {
                return refuse(
                    Reason::Throws,
                    "IllegalArgumentException: Argument is not an array",
                );
            };
            let len = a.data.len();
            if idx < 0 || (idx as usize) >= len {
                return refuse(
                    Reason::Throws,
                    "ArrayIndexOutOfBoundsException: Array.set OOB",
                );
            }
            let i = idx as usize;
            match &mut a.data {
                ArrData::L(v) => {
                    if let Some(slot) = v.get_mut(i) {
                        *slot = val;
                    }
                    Ok(None)
                }
                ArrData::Z(v) => match unboxed {
                    Some((BoxKind::Boolean, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = bits != 0;
                        }
                        Ok(None)
                    }
                    _ => refuse(
                        Reason::Throws,
                        "IllegalArgumentException: argument type mismatch",
                    ),
                },
                ArrData::B(v) => match unboxed {
                    Some((BoxKind::Byte, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = bits as i8;
                        }
                        Ok(None)
                    }
                    _ => refuse(
                        Reason::Throws,
                        "IllegalArgumentException: argument type mismatch",
                    ),
                },
                ArrData::C(v) => match unboxed {
                    Some((BoxKind::Char, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = bits as u16;
                        }
                        Ok(None)
                    }
                    _ => refuse(
                        Reason::Throws,
                        "IllegalArgumentException: argument type mismatch",
                    ),
                },
                ArrData::S(v) => match unboxed {
                    Some((BoxKind::Short, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = bits as i16;
                        }
                        Ok(None)
                    }
                    Some((BoxKind::Byte, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = i16::from(bits as i8);
                        }
                        Ok(None)
                    }
                    _ => refuse(
                        Reason::Throws,
                        "IllegalArgumentException: argument type mismatch",
                    ),
                },
                ArrData::I(v) => match unboxed {
                    Some((BoxKind::Int, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = bits as i32;
                        }
                        Ok(None)
                    }
                    Some((BoxKind::Byte, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = i32::from(bits as i8);
                        }
                        Ok(None)
                    }
                    Some((BoxKind::Short, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = i32::from(bits as i16);
                        }
                        Ok(None)
                    }
                    Some((BoxKind::Char, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = i32::from(bits as u16);
                        }
                        Ok(None)
                    }
                    _ => refuse(
                        Reason::Throws,
                        "IllegalArgumentException: argument type mismatch",
                    ),
                },
                ArrData::J(v) => match unboxed {
                    Some((BoxKind::Long, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = bits;
                        }
                        Ok(None)
                    }
                    Some((BoxKind::Int, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = i64::from(bits as i32);
                        }
                        Ok(None)
                    }
                    Some((BoxKind::Short, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = i64::from(bits as i16);
                        }
                        Ok(None)
                    }
                    Some((BoxKind::Byte, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = i64::from(bits as i8);
                        }
                        Ok(None)
                    }
                    Some((BoxKind::Char, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = i64::from(bits as u16);
                        }
                        Ok(None)
                    }
                    _ => refuse(
                        Reason::Throws,
                        "IllegalArgumentException: argument type mismatch",
                    ),
                },
                ArrData::F(v) => match unboxed {
                    Some((BoxKind::Float, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = bits as u32;
                        }
                        Ok(None)
                    }
                    _ => refuse(
                        Reason::Throws,
                        "IllegalArgumentException: argument type mismatch",
                    ),
                },
                ArrData::D(v) => match unboxed {
                    Some((BoxKind::Double, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = bits as u64;
                        }
                        Ok(None)
                    }
                    Some((BoxKind::Float, bits)) => {
                        if let Some(slot) = v.get_mut(i) {
                            *slot = f64::from(f32::from_bits(bits as u32)).to_bits();
                        }
                        Ok(None)
                    }
                    _ => refuse(
                        Reason::Throws,
                        "IllegalArgumentException: argument type mismatch",
                    ),
                },
            }
        }
        _ => refuse(Reason::Unmodelled, "Array member"),
    }
}

fn alloc_1d(host: &mut dyn Host, comp_desc: &str, n: i32) -> EvalResult<EvalValue> {
    if n < 0 {
        return refuse(Reason::Throws, "NegativeArraySizeException: negative size");
    }
    let len = n as usize;
    if len > MAX_SIZE_ARG || len > host.opts().max_table_size as usize {
        return refuse(Reason::Size, "Array.newInstance");
    }
    host.charge(len as u64)?;
    let arr_desc = format!("[{comp_desc}");
    let data = ArrData::zeroed(&arr_desc, len)
        .ok_or(Refusal::new(Reason::Unmodelled, "Array.newInstance type"))?;
    host.heap_mut().array(&arr_desc, data)
}

fn alloc_nd(host: &mut dyn Host, comp_desc: &str, dims: &[i32]) -> EvalResult<EvalValue> {
    let Some((&first, rest)) = dims.split_first() else {
        return refuse(Reason::Unmodelled, "Array.newInstance empty dims");
    };
    if rest.is_empty() {
        return alloc_1d(host, comp_desc, first);
    }
    let len = first as usize;
    if len > MAX_SIZE_ARG || len > host.opts().max_table_size as usize {
        return refuse(Reason::Size, "Array.newInstance");
    }
    host.charge(len as u64)?;
    let mut arr_desc = String::with_capacity(comp_desc.len() + dims.len());
    for _ in 0..dims.len() {
        arr_desc.push('[');
    }
    arr_desc.push_str(comp_desc);
    let mut elems = Vec::with_capacity(len);
    for _ in 0..len {
        elems.push(alloc_nd(host, comp_desc, rest)?);
    }
    host.heap_mut().array(&arr_desc, ArrData::L(elems))
}
