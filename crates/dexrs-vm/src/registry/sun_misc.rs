//! `sun.misc.Unsafe`: `allocateInstance`, and `int`, `long`, `boolean` and reference access to
//! the fields of an app's objects and to array elements.
//!
//! An offset is no address. The instance fields the program declares, those of the topmost
//! superclass first, have one 8-byte slot each after the object header, so that a field has the
//! same offset in every subclass. Array elements are where ART has them. An access that is not
//! exactly one field or element of its own type is refused.

use std::rc::Rc;

use dexrs_model::{FieldId, TypeId};

use super::builtins::make_native;
use super::support::{Handled, IAE, NPE, arg, int, long, ret_int, void};
use super::{ClassDef, NativeHandle};
use crate::android_sandbox::AndroidObj;
use crate::eval::{Evaluator, binary_name};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::sandbox::MissingEnvKind;
use crate::value::{EvalValue, MemberHandle, Obj, ObjId, is_reference};

const UNSAFE: &str = "Lsun/misc/Unsafe;";
const SLOT: usize = 8;

#[derive(Debug)]
struct Unsafe;

native_object!(Unsafe, _s => UNSAFE);

fn the_unsafe(ev: &mut Evaluator<'_, '_>) -> EvalResult<EvalValue> {
    ev.charge(1)?;
    ev.singleton("Unsafe", |ev| ev.alloc_native(make_native(Unsafe)))
}

/// Argument 1, a `Class`, as its descriptor.
fn class_arg(ev: &mut Evaluator<'_, '_>, args: &[EvalValue]) -> EvalResult<Rc<str>> {
    match args.get(1) {
        Some(EvalValue::Class(c)) => Ok(Rc::clone(c)),
        Some(EvalValue::Opaque(_)) => refuse(Reason::Opaque, "opaque Class"),
        Some(v) if v.is_null() => ev.throw_java(NPE, None),
        _ => refuse(Reason::Unmodelled, "not a Class"),
    }
}

/// `allocateInstance(Class)`: the class is initialised, no constructor runs.
fn allocate_instance(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    _: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let class = class_arg(ev, args)?;
    let ty = ev.cx().program.symbols().lookup_type(&class);
    let ty = ty.filter(|&ty| ev.is_program_class(ty));
    if !class.starts_with('L') || ev.is_abstract_or_interface_framework_class(&class) {
        let name = binary_name(&class).unwrap_or_default();
        return ev.throw_java(
            "Ljava/lang/InstantiationException;",
            Some(&format!("java.lang.Class<{name}> cannot be instantiated")),
        );
    }
    let Some(ty) = ty else {
        let detail = format!("framework class {class} without its constructor");
        ev.record_missing_env(MissingEnvKind::Method, UNSAFE, name, desc, detail);
        return refuse(Reason::Unmodelled, "allocateInstance of a framework class");
    };
    ev.new_instance(ty).map(Some)
}

/// The instance fields the program declares in `ty` and its superclasses, by slot.
fn layout(ev: &mut Evaluator<'_, '_>, ty: TypeId) -> EvalResult<Vec<FieldId>> {
    let program = ev.cx().program;
    let mut chain = vec![ty];
    for class in program.superclass_chain(ty) {
        ev.charge(1)?;
        chain.push(class);
    }
    let mut fields = Vec::new();
    for class in chain.into_iter().rev().filter_map(|c| program.class(c)) {
        ev.charge(class.fields.len() as u64)?;
        fields.extend(class.fields.iter().filter(|f| !f.is_static).map(|f| f.id));
    }
    Ok(fields)
}

/// `objectFieldOffset(Field)`.
fn object_field_offset(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    _: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let id = ev.object_id(&arg(args, 1))?;
    let (is_static, field) = match (ev.heap.get(id), ev.android_obj_by_id(id)) {
        (
            Some(Obj::Member {
                handle: MemberHandle::Field(f),
                ..
            }),
            _,
        ) => (f.is_static(), f.id.map(|id| (f.declaring, id))),
        (_, Some(AndroidObj::FrameworkField { is_static, .. })) => (*is_static, None),
        _ => return refuse(Reason::Unmodelled, "not a Field"),
    };
    if is_static {
        return ev.throw_java(IAE, Some("valid for instance fields only"));
    }
    if let Some((declaring, field)) = field {
        if let Some(slot) = layout(ev, declaring)?.iter().position(|&f| f == field) {
            return Ok(Some(EvalValue::I64((SLOT * (slot + 1)) as i64)));
        }
    }
    ev.record_missing_env(
        MissingEnvKind::Method,
        UNSAFE,
        name,
        desc,
        "a field of a framework class",
    );
    refuse(Reason::Unmodelled, "offset of a framework field")
}

/// The offset of element 0 and the size of an element of type `component` (ART's
/// `mirror::Array::DataOffset` and `Primitive::ComponentSize`).
fn array_layout(component: &str) -> (i32, i32) {
    match component {
        "Z" | "B" => (12, 1),
        "S" | "C" => (12, 2),
        "J" | "D" => (16, 8),
        _ => (12, 4),
    }
}

/// `arrayBaseOffset(Class)` and `arrayIndexScale(Class)`.
fn array_offset(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    _: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let class = class_arg(ev, args)?;
    let Some(component) = class.strip_prefix('[') else {
        return ev.throw_java(IAE, Some("Valid for array classes only"));
    };
    let (base, scale) = array_layout(component);
    ret_int(if name == "arrayBaseOffset" {
        base
    } else {
        scale
    })
}

/// What an offset into an object names.
enum Place {
    Field(FieldId),
    Element(usize),
}

/// The field or element at `offset` in `object`, and its type.
fn place(
    ev: &mut Evaluator<'_, '_>,
    object: &EvalValue,
    offset: i64,
) -> EvalResult<Option<(Place, Rc<str>)>> {
    let EvalValue::Ref(id) = object else {
        return refuse(Reason::Unmodelled, "Unsafe access without an object");
    };
    let Ok(offset) = usize::try_from(offset) else {
        return Ok(None);
    };
    match ev.heap.get(*id) {
        Some(Obj::Array(a)) => {
            let component = a.ty.strip_prefix('[').unwrap_or_default();
            let (base, scale) = array_layout(component);
            let (base, scale) = (base as usize, scale as usize);
            Ok(offset
                .checked_sub(base)
                .filter(|at| at % scale == 0 && at / scale < a.data.len())
                .map(|at| (Place::Element(at / scale), Rc::from(component))))
        }
        Some(Obj::Scratch(s)) => {
            let program = ev.cx().program;
            let symbols = program.symbols();
            let Some(ty) = symbols.lookup_type(&s.class) else {
                return Ok(None);
            };
            let slot = (offset % SLOT == 0).then(|| (offset / SLOT).checked_sub(1));
            let fields = layout(ev, ty)?;
            let field = slot.flatten().and_then(|slot| fields.get(slot).copied());
            Ok(field.and_then(|f| {
                let ty = symbols.type_desc(symbols.get_field(f)?.ty);
                Some((Place::Field(f), Rc::from(ty)))
            }))
        }
        _ => refuse(Reason::Unmodelled, "Unsafe access to a framework object"),
    }
}

/// `getInt(Object, long)`, `putInt(Object, long, int)` and their siblings. Threads take turns,
/// so the volatile and ordered forms are the plain ones.
fn access(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    _: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let object = arg(args, 1);
    let types = desc.strip_prefix("(Ljava/lang/Object;J");
    let (value, ret) = types
        .and_then(|d| d.split_once(')'))
        .ok_or(Refusal::new(Reason::Unmodelled, "Unsafe access"))?;
    let store = name.starts_with("put");
    let want = if store { value } else { ret };
    let place = place(ev, &object, long(args, 2)?)?;
    let Some((place, ty)) =
        place.filter(|(_, ty)| **ty == *want || is_reference(ty) && is_reference(want))
    else {
        return refuse(
            Reason::Unmodelled,
            "Unsafe offset of no field or element of this type",
        );
    };
    if !store {
        return match place {
            Place::Field(f) => ev.instance_get(&object, f, &ty).map(Some),
            Place::Element(i) => Ok(ev.heap.array_of(&object)?.and_then(|a| a.data.get(i))),
        };
    }
    let v = match want {
        "J" => EvalValue::I64(long(args, 3)?),
        "I" | "Z" => EvalValue::I32(int(args, 3)?),
        _ => arg(args, 3),
    };
    if is_reference(want) && !v.is_null() && !ev.fits(&v, &ty)? {
        return refuse(Reason::Unmodelled, "Unsafe store of another type");
    }
    match place {
        Place::Field(f) => ev.instance_put(&object, f, &ty, v)?,
        Place::Element(i) => {
            ev.heap.array_mut(&object)?.data.set(i, v);
        }
    }
    void()
}

class! {
    UNSAFE_CLASS = "Lsun/misc/Unsafe;" extends "Ljava/lang/Object;" implements [];
    sget "theUnsafe" "Lsun/misc/Unsafe;" => |ev, _, _, _| the_unsafe(ev);
    // A device throws `SecurityException` here for an app's class, and apps then read
    // `theUnsafe`; both ways give this object.
    static "getUnsafe" "()Lsun/misc/Unsafe;" => |ev, _, _, _, _| the_unsafe(ev).map(Some);
    fn "allocateInstance" "(Ljava/lang/Class;)Ljava/lang/Object;" => allocate_instance;
    // Not in Android's class. Using a class initialises it here anyway.
    fn "ensureClassInitialized" "(Ljava/lang/Class;)V" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
    fn "objectFieldOffset" "(Ljava/lang/reflect/Field;)J" => object_field_offset;
    fn "arrayBaseOffset" | "arrayIndexScale" "(Ljava/lang/Class;)I" => array_offset;
    fn "getInt" | "getIntVolatile" "(Ljava/lang/Object;J)I" => access;
    fn "getLong" | "getLongVolatile" "(Ljava/lang/Object;J)J" => access;
    fn "getBoolean" "(Ljava/lang/Object;J)Z" => access;
    fn "getObject" | "getObjectVolatile" "(Ljava/lang/Object;J)Ljava/lang/Object;" => access;
    fn "putInt" | "putIntVolatile" | "putOrderedInt" "(Ljava/lang/Object;JI)V" => access;
    fn "putLong" | "putLongVolatile" | "putOrderedLong" "(Ljava/lang/Object;JJ)V" => access;
    fn "putBoolean" "(Ljava/lang/Object;JZ)V" => access;
    fn "putObject" | "putObjectVolatile" | "putOrderedObject"
        "(Ljava/lang/Object;JLjava/lang/Object;)V" => access;
}

pub static ALL_CLASSES: &[&ClassDef] = &[&UNSAFE_CLASS];
