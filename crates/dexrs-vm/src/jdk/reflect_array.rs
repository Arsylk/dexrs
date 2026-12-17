//! Pure-Rust JLS `java.lang.reflect.Array` (`newInstance`, `getLength`, `get`, `set`) shared
//! by both `EvalMode::PureFold` (`string-decrypt`) and `EvalMode::Sandbox` (`dexrs eval`).

use super::{Host, JdkMember, MAX_SIZE_ARG, arg, int};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{ArrData, BoxKind, EvalValue, Obj};

type R = EvalResult<Option<EvalValue>>;

/// A primitive value of a typed `Array.getX` / `setX`, by its JLS kind.
#[derive(Clone, Copy)]
enum Prim {
    Z(bool),
    B(i8),
    C(u16),
    S(i16),
    I(i32),
    J(i64),
    F(f32),
    D(f64),
}

/// The JLS widening rank of a numeric primitive kind (`byte < short < int < long < float <
/// double`, `char` widening like `short` but not from it). `None` for `boolean`.
const fn rank(code: u8) -> Option<u8> {
    match code {
        b'B' => Some(0),
        b'S' | b'C' => Some(1),
        b'I' => Some(2),
        b'J' => Some(3),
        b'F' => Some(4),
        b'D' => Some(5),
        _ => None,
    }
}

/// Whether a `from` value widens (or is identical) to `to` under JLS §5.1.2.
const fn widens(from: u8, to: u8) -> bool {
    if from == to {
        return true;
    }
    match (from, to) {
        (b'Z', _) | (_, b'Z' | b'B' | b'C') | (b'C', b'S') => false,
        _ => match (rank(from), rank(to)) {
            (Some(a), Some(b)) => a < b,
            _ => false,
        },
    }
}

impl Prim {
    const fn code(self) -> u8 {
        match self {
            Self::Z(_) => b'Z',
            Self::B(_) => b'B',
            Self::C(_) => b'C',
            Self::S(_) => b'S',
            Self::I(_) => b'I',
            Self::J(_) => b'J',
            Self::F(_) => b'F',
            Self::D(_) => b'D',
        }
    }

    fn as_i64(self) -> i64 {
        match self {
            Self::Z(b) => i64::from(b),
            Self::B(v) => i64::from(v),
            Self::C(v) => i64::from(v),
            Self::S(v) => i64::from(v),
            Self::I(v) => i64::from(v),
            Self::J(v) => v,
            Self::F(v) => v as i64,
            Self::D(v) => v as i64,
        }
    }

    #[allow(
        clippy::cast_precision_loss,
        reason = "JLS §5.1.2 widening to float rounds"
    )]
    fn as_f64(self) -> f64 {
        match self {
            Self::F(v) => f64::from(v),
            Self::D(v) => v,
            Self::J(v) => v as f64,
            other => other.as_i64() as f64,
        }
    }

    /// This value widened to kind `to` (`Some` only when [`widens`] allows it).
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "JLS §5.1.2 widening: integral to float/double rounds to nearest"
    )]
    fn widen(self, to: u8) -> Option<Self> {
        if !widens(self.code(), to) {
            return None;
        }
        Some(match to {
            b'Z' => self,
            b'B' => Self::B(self.as_i64() as i8),
            b'C' => Self::C(self.as_i64() as u16),
            b'S' => Self::S(self.as_i64() as i16),
            b'I' => Self::I(self.as_i64() as i32),
            b'J' => Self::J(self.as_i64()),
            b'F' => match self {
                Self::J(v) => Self::F(v as f32),
                Self::F(_) => self,
                other => Self::F(other.as_i64() as f32),
            },
            b'D' => Self::D(self.as_f64()),
            _ => return None,
        })
    }

    /// The `EvalValue` register form of this value.
    fn to_value(self) -> EvalValue {
        match self {
            Self::Z(b) => EvalValue::I32(i32::from(b)),
            Self::B(v) => EvalValue::I32(i32::from(v)),
            Self::C(v) => EvalValue::I32(i32::from(v)),
            Self::S(v) => EvalValue::I32(i32::from(v)),
            Self::I(v) => EvalValue::I32(v),
            Self::J(v) => EvalValue::I64(v),
            Self::F(v) => EvalValue::I32(v.to_bits() as i32),
            Self::D(v) => EvalValue::I64(v.to_bits() as i64),
        }
    }
}

/// The element kind code (`Z`, `B`, ..., `D`) of a primitive array, `None` for `Object[]`.
const fn elem_code(data: &ArrData) -> Option<u8> {
    Some(match data {
        ArrData::Z(_) => b'Z',
        ArrData::B(_) => b'B',
        ArrData::C(_) => b'C',
        ArrData::S(_) => b'S',
        ArrData::I(_) => b'I',
        ArrData::J(_) => b'J',
        ArrData::F(_) => b'F',
        ArrData::D(_) => b'D',
        ArrData::L(_) => return None,
    })
}

/// The value at `i` of a primitive array.
fn elem_at(data: &ArrData, i: usize) -> Option<Prim> {
    Some(match data {
        ArrData::Z(v) => Prim::Z(*v.get(i)?),
        ArrData::B(v) => Prim::B(*v.get(i)?),
        ArrData::C(v) => Prim::C(*v.get(i)?),
        ArrData::S(v) => Prim::S(*v.get(i)?),
        ArrData::I(v) => Prim::I(*v.get(i)?),
        ArrData::J(v) => Prim::J(*v.get(i)?),
        ArrData::F(v) => Prim::F(f32::from_bits(*v.get(i)?)),
        ArrData::D(v) => Prim::D(f64::from_bits(*v.get(i)?)),
        ArrData::L(_) => return None,
    })
}

/// Stores `p` (already of the element kind) at `i`.
fn store_at(data: &mut ArrData, i: usize, p: Prim) {
    match (data, p) {
        (ArrData::Z(v), Prim::Z(x)) => v.get_mut(i).map(|s| *s = x),
        (ArrData::B(v), Prim::B(x)) => v.get_mut(i).map(|s| *s = x),
        (ArrData::C(v), Prim::C(x)) => v.get_mut(i).map(|s| *s = x),
        (ArrData::S(v), Prim::S(x)) => v.get_mut(i).map(|s| *s = x),
        (ArrData::I(v), Prim::I(x)) => v.get_mut(i).map(|s| *s = x),
        (ArrData::J(v), Prim::J(x)) => v.get_mut(i).map(|s| *s = x),
        (ArrData::F(v), Prim::F(x)) => v.get_mut(i).map(|s| *s = x.to_bits()),
        (ArrData::D(v), Prim::D(x)) => v.get_mut(i).map(|s| *s = x.to_bits()),
        _ => None,
    };
}

/// The typed `Array.getX(Object, int)` (`code` is the result kind) and
/// `Array.setX(Object, int, x)` (`code` is the argument kind).
fn typed_access(host: &mut dyn Host, code: u8, set: bool, args: &[EvalValue]) -> R {
    let arr_arg = arg(args, 0)?.clone();
    if arr_arg.is_null() {
        return refuse(Reason::Throws, "NullPointerException: array == null");
    }
    let idx = int(args, 1)?;
    let value = if set {
        let raw = arg(args, 2)?;
        let bits = match raw {
            EvalValue::I32(v) => i64::from(*v),
            EvalValue::I64(v) => *v,
            EvalValue::Opaque(_) => return refuse(Reason::Opaque, "Array.setX opaque value"),
            _ => return refuse(Reason::Unmodelled, "Array.setX value"),
        };
        Some(match code {
            b'Z' => Prim::Z(bits != 0),
            b'B' => Prim::B(bits as i8),
            b'C' => Prim::C(bits as u16),
            b'S' => Prim::S(bits as i16),
            b'I' => Prim::I(bits as i32),
            b'J' => Prim::J(bits),
            b'F' => Prim::F(f32::from_bits(bits as u32)),
            b'D' => Prim::D(f64::from_bits(bits as u64)),
            _ => return refuse(Reason::Unmodelled, "Array.setX kind"),
        })
    } else {
        None
    };
    let EvalValue::Ref(id) = arr_arg else {
        return match arr_arg {
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "Array typed access opaque"),
            _ => refuse(
                Reason::Throws,
                "IllegalArgumentException: Argument is not an array",
            ),
        };
    };
    let Some(Obj::Array(a)) = host.heap_mut().get_mut(id) else {
        return refuse(
            Reason::Throws,
            "IllegalArgumentException: Argument is not an array",
        );
    };
    let Some(elem) = elem_code(&a.data) else {
        return refuse(
            Reason::Throws,
            "IllegalArgumentException: argument type mismatch",
        );
    };
    if idx < 0 || (idx as usize) >= a.data.len() {
        return refuse(
            Reason::Throws,
            "ArrayIndexOutOfBoundsException: Array typed access OOB",
        );
    }
    let i = idx as usize;
    if let Some(v) = value {
        let Some(w) = v.widen(elem) else {
            return refuse(
                Reason::Throws,
                "IllegalArgumentException: argument type mismatch",
            );
        };
        store_at(&mut a.data, i, w);
        return Ok(None);
    }
    let Some(w) = elem_at(&a.data, i).and_then(|e| e.widen(code)) else {
        return refuse(
            Reason::Throws,
            "IllegalArgumentException: argument type mismatch",
        );
    };
    Ok(Some(w.to_value()))
}

/// The kind code of a typed accessor name (`getInt` -> `I`, `setByte` -> `B`).
fn typed_code(name: &str) -> Option<(u8, bool)> {
    let (set, kind) = if let Some(k) = name.strip_prefix("get") {
        (false, k)
    } else {
        (true, name.strip_prefix("set")?)
    };
    let code = match kind {
        "Boolean" => b'Z',
        "Byte" => b'B',
        "Char" => b'C',
        "Short" => b'S',
        "Int" => b'I',
        "Long" => b'J',
        "Float" => b'F',
        "Double" => b'D',
        _ => return None,
    };
    Some((code, set))
}

/// `java.lang.reflect.Modifier`'s static predicates and `toString(int)`-free helpers: bit tests
/// on the JLS access-flag constants (`Modifier.java`, identical on every release).
pub(crate) fn modifier_member(_host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let flags = int(args, 0)?;
    let bit = match m.name {
        "isPublic" => 0x0001,
        "isPrivate" => 0x0002,
        "isProtected" => 0x0004,
        "isStatic" => 0x0008,
        "isFinal" => 0x0010,
        "isSynchronized" => 0x0020,
        "isVolatile" => 0x0040,
        "isTransient" => 0x0080,
        "isNative" => 0x0100,
        "isInterface" => 0x0200,
        "isAbstract" => 0x0400,
        "isStrict" => 0x0800,
        _ => return refuse(Reason::Unmodelled, "Modifier member"),
    };
    Ok(Some(EvalValue::I32(i32::from(flags & bit != 0))))
}

/// Emulates `java.lang.reflect.Array` static methods in pure Rust.
pub(crate) fn reflect_array_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    if let Some((code, set)) = typed_code(m.name) {
        return typed_access(host, code, set, args);
    }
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
