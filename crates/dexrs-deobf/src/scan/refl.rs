//! What reflective field handles denote (`docs/DEOBF.md` §4.3, §4.4, §8.1): the scan's view of
//! a `Field`, an `Unsafe` offset, an `Atomic*FieldUpdater` or a `VarHandle` value, resolved
//! through §8.1 where the class and the name are constants, narrowed by the class and the
//! name where only they are, and traced to the static that holds it where it is read from
//! one (a *holder*, resolved by the merge from the holder's stores in its `<clinit>`).

use dexrs_ir::{ConstValue, Def, Fuel, InvokeKind, MethodIr, Op, ValueId};
use dexrs_model::{FieldId, Program, StringId};

use super::ir::{Denote, def_inst, denote_class, invoke_names};
use crate::reflect::{self, LookupScope, ReflectOrigin, ReflectRefusal};

/// The most definitions a trace follows (phis and casts).
const TRACE_LIMIT: usize = 64;

/// What a reflective handle may denote among the program's fields.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Target {
    /// No program field: a framework field, a primitive or array class, `null`.
    Nothing,
    /// Exactly this resolved program field (§8.1).
    Exact(FieldId),
    /// The fields of the classes `classes` denotes, and of their supertypes when `inherited`
    /// (`getField` finds inherited public fields; an `Unsafe` operand of static type T may
    /// be an instance of T's subclasses and carries the fields of T's superclasses), named
    /// `name` when it is `Some`, static ones per `statics`, instance ones when `instances`.
    Set {
        /// The classes.
        classes: Denote,
        /// Whether the supertypes of the classes count too.
        inherited: bool,
        /// The fields' name, when a constant names it.
        name: Option<StringId>,
        /// Which static fields count.
        statics: Statics,
        /// Whether instance fields count.
        instances: bool,
    },
    /// What the static holder F (a `Field`, offset, updater or `VarHandle` static) holds,
    /// of this sort; the merge resolves it from F's stores, or takes the write's fallback.
    Holder(FieldId, Sort),
}

impl Target {
    /// Every field of every class, static and instance: an unknown `Field`.
    pub(crate) const ALL: Self = Self::Set {
        classes: Denote::All,
        inherited: false,
        name: None,
        statics: Statics::Yes,
        instances: true,
    };
}

/// Which static fields a [`Target::Set`] covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Statics {
    /// None.
    No,
    /// All of them.
    Yes,
    /// Only when the program names `Unsafe.staticFieldOffset` or `staticFieldBase` (§4.3).
    IfOffsets,
}

/// The sort of handle a holder static holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Sort {
    /// A `java.lang.reflect.Field`.
    Field,
    /// A `long` from `Unsafe.objectFieldOffset`.
    Offset,
    /// An `Atomic*FieldUpdater`.
    Updater,
    /// A `VarHandle`.
    VarHandle,
}

/// The value kinds of fields, by width as `Unsafe` reads them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Width {
    /// Any field.
    Any,
    /// `boolean`, `byte`, `char`, `short`, `int`, `float`.
    W32,
    /// `long`, `double`.
    W64,
    /// A reference.
    Ref,
}

impl Width {
    /// Whether a field of type `desc` is of this kind.
    pub(crate) fn admits(self, desc: &str) -> bool {
        match self {
            Self::Any => true,
            Self::W32 => matches!(desc, "Z" | "B" | "C" | "S" | "I" | "F"),
            Self::W64 => matches!(desc, "J" | "D"),
            Self::Ref => desc.starts_with('L') || desc.starts_with('['),
        }
    }
}

/// Which fields of its target an operation writes (§4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Filter {
    /// The value kind it writes.
    pub width: Width,
    /// Only `volatile` fields (`Atomic*FieldUpdater`, P18).
    pub volatile_only: bool,
    /// Only fields that are not `final` (`VarHandle` write modes, P18).
    pub non_final: bool,
}

impl Filter {
    /// Every field.
    pub(crate) const ANY: Self = Self {
        width: Width::Any,
        volatile_only: false,
        non_final: false,
    };
}

/// A reflective, method-handle, `Unsafe`, field-updater or `VarHandle` write (§4.3).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Write {
    /// What kind of write it is.
    pub kind: crate::facts::WriteKind,
    /// The fields it may write.
    pub target: Target,
    /// What a [`Target::Holder`] stands for when the merge cannot resolve the holder.
    pub fallback: Target,
    /// Which fields of the target it writes.
    pub filter: Filter,
}

/// A reflective lookup (§4.4): what the obtained handle may denote, and the fallback for a
/// holder (the lookups are made on `Class` values, so holders arise only through
/// `unreflect*`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Lookup {
    /// The fields the handle may denote.
    pub target: Target,
    /// What a holder stands for when unresolved.
    pub fallback: Target,
}

/// How a field lookup searches (§8.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldSearch {
    /// `getField`: public fields of the class, its superclasses and superinterfaces.
    Public,
    /// `getDeclaredField`, `newUpdater`: the fields the class itself declares.
    Declared,
    /// `MethodHandles.Lookup.find{,Static}{Getter,Setter,VarHandle}`: the first of the class
    /// and its superclasses that declares the name (`findFieldOfType`,
    /// [`reflect::find_lookup_field`]).
    Superclasses,
}

/// The value a holder static's store puts there: its sort and target (`None` for a value
/// that is no handle the scan recognises).
pub(crate) type Stored = Option<(Sort, Target)>;

/// The resolver over one method's IR.
pub(crate) struct Resolver<'a, 'p> {
    program: &'a Program<'p>,
    ir: &'a MethodIr,
    /// Whether §3.6 P18 holds from the run's `min-sdk` on.
    p18: bool,
}

/// The method an invoke defining `v` calls: class, name, its arguments, and its kind.
struct InvokeDef<'a> {
    class: &'a str,
    name: &'a str,
    args: &'a [ValueId],
    kind: InvokeKind,
}

impl<'a, 'p> Resolver<'a, 'p> {
    /// A resolver over `ir`; `p18` says whether §3.6 P18 holds from the run's `min-sdk` on.
    pub(crate) fn new(program: &'a Program<'p>, ir: &'a MethodIr, p18: bool) -> Self {
        Self { program, ir, p18 }
    }

    /// The defining value of `v` through casts (phis are not followed: a handle merged from
    /// two lookups is traced as unknown, which is sound).
    fn origin(&self, v: ValueId) -> ValueId {
        let mut cur = v;
        for _ in 0..TRACE_LIMIT {
            match def_inst(self.ir, cur).map(|(_, i)| i.op) {
                Some(Op::CheckCast { obj, .. }) => cur = obj,
                _ => return cur,
            }
        }
        cur
    }

    /// The invoke that defines `v` (through casts).
    fn invoke_def(&self, v: ValueId) -> Option<InvokeDef<'a>> {
        let v = self.origin(v);
        let (_, inst) = def_inst(self.ir, v)?;
        let Op::Invoke {
            kind,
            target,
            args,
            dst,
        } = inst.op
        else {
            return None;
        };
        if dst != Some(v) {
            return None;
        }
        let c = invoke_names(self.program, target)?;
        Some(InvokeDef {
            class: c.class,
            name: c.name,
            args: self.ir.operands_of(args),
            kind,
        })
    }

    /// The resolved static field `v` is read from, when an `sget` defines it.
    fn holder(&self, v: ValueId) -> Option<FieldId> {
        let v = self.origin(v);
        let (_, inst) = def_inst(self.ir, v)?;
        let Op::StaticGet {
            field: dexrs_ir::FieldTarget::Field(field),
            ..
        } = inst.op
        else {
            return None;
        };
        let (cid, k) = self.program.resolve_field_def(field)?;
        let fd = self.program.get_class_by_id(cid)?.fields.get(k)?;
        fd.is_static.then_some(fd.id)
    }

    /// The constant string `v` holds (through casts), as UTF-16 code units.
    fn const_text(&self, v: ValueId) -> Option<Box<[u16]>> {
        let v = self.origin(v);
        self.ir
            .const_string(self.program.symbols(), v)
            .map(Into::into)
    }

    /// Whether `v` is the `null` constant.
    fn is_null(&self, v: ValueId) -> bool {
        let v = self.origin(v);
        match self.ir.value(v).map(|x| x.def) {
            Some(Def::Inst(_)) => matches!(
                def_inst(self.ir, v).map(|(_, i)| i.op),
                Some(Op::Const {
                    value: ConstValue::I32(0),
                    ..
                })
            ),
            _ => false,
        }
    }

    /// The fields of the classes `class` (a `Class` value) denotes named by the constant
    /// `name` (or any name when it is not a constant), searched by `search`: resolved
    /// through §8.1 when the class is one and the name a constant; otherwise the fields of
    /// those classes, and of their supertypes unless `search` is
    /// [`FieldSearch::Declared`]. `None` when the fuel runs out.
    pub(crate) fn named(
        &self,
        class: Option<ValueId>,
        name: Option<ValueId>,
        search: FieldSearch,
        statics: Statics,
        instances: bool,
        fuel: &mut Fuel,
    ) -> Option<Target> {
        let p = self.program;
        let s = p.symbols();
        let classes = class.map_or(Denote::All, |c| denote_class(p, self.ir, c));
        let text = name.and_then(|n| self.const_text(n));
        let name_id = match &text {
            Some(t) => match String::from_utf16(t) {
                // A name the program interns no string for names no program field.
                Ok(text) => match s.lookup_string(&text) {
                    Some(id) => Some(id),
                    None => return Some(Target::Nothing),
                },
                Err(_) => None,
            },
            None => None,
        };
        let inherited = search != FieldSearch::Declared;
        match classes {
            Denote::Nothing => Some(Target::Nothing),
            Denote::One(t) => {
                if let Some(t_text) = &text {
                    let desc = s.type_desc(t);
                    let found = match search {
                        FieldSearch::Public => {
                            reflect::find_field(p, desc, t_text, LookupScope::Public, fuel)
                        }
                        FieldSearch::Declared => {
                            reflect::find_field(p, desc, t_text, LookupScope::Declared, fuel)
                        }
                        FieldSearch::Superclasses => {
                            reflect::find_lookup_field(p, desc, t_text, fuel)
                        }
                    };
                    match found {
                        Ok(f) => {
                            return Some(match (f.origin, f.id) {
                                (ReflectOrigin::Program, Some(id)) => Target::Exact(id),
                                (ReflectOrigin::Framework, _) => Target::Nothing,
                                (ReflectOrigin::Program, None) => Target::Set {
                                    classes,
                                    inherited,
                                    name: name_id,
                                    statics,
                                    instances,
                                },
                            });
                        }
                        Err(ReflectRefusal::Budget) => return None,
                        Err(_) => {}
                    }
                }
                Some(Target::Set {
                    classes,
                    inherited,
                    name: name_id,
                    statics,
                    instances,
                })
            }
            // `getField` on `x.getClass()` may find a field of an interface a subclass
            // implements, a `Lookup` one of a superclass of a class implementing an
            // interface T: every class, narrowed by the name.
            Denote::Sub(_) if inherited => Some(Target::Set {
                classes: Denote::All,
                inherited: false,
                name: name_id,
                statics,
                instances,
            }),
            Denote::Sub(_) | Denote::All => Some(Target::Set {
                classes,
                inherited: false,
                name: name_id,
                statics,
                instances,
            }),
        }
    }

    /// What the `java.lang.reflect.Field` value `v` may denote. `None` when the fuel runs
    /// out.
    pub(crate) fn field(&self, v: ValueId, fuel: &mut Fuel) -> Option<Target> {
        if self.is_null(v) {
            return Some(Target::Nothing);
        }
        if let Some(h) = self.holder(v) {
            return Some(Target::Holder(h, Sort::Field));
        }
        // An element of `getFields()` or `getDeclaredFields()`.
        let o = self.origin(v);
        if let Some((_, inst)) = def_inst(self.ir, o) {
            if let Op::ArrayGet { array, .. } = inst.op {
                return Some(match self.invoke_def(array) {
                    Some(d)
                        if d.class == "Ljava/lang/Class;"
                            && matches!(d.name, "getFields" | "getDeclaredFields") =>
                    {
                        let classes = d
                            .args
                            .first()
                            .map_or(Denote::All, |&c| denote_class(self.program, self.ir, c));
                        let inherited = d.name == "getFields";
                        Target::Set {
                            classes: match classes {
                                Denote::Sub(_) if inherited => Denote::All,
                                c => c,
                            },
                            inherited,
                            name: None,
                            statics: Statics::Yes,
                            instances: true,
                        }
                    }
                    _ => Target::ALL,
                });
            }
        }
        let Some(d) = self.invoke_def(v) else {
            return Some(Target::ALL);
        };
        let arg = |k: usize| d.args.get(k).copied();
        match (d.class, d.name) {
            ("Ljava/lang/Class;", "getField" | "getDeclaredField") => {
                let search = if d.name == "getField" {
                    FieldSearch::Public
                } else {
                    FieldSearch::Declared
                };
                self.named(arg(0), arg(1), search, Statics::Yes, true, fuel)
            }
            _ => Some(Target::ALL),
        }
    }

    /// What the `Unsafe` offset `v` (a `long`) may denote: the field of an
    /// `objectFieldOffset(f)`, or the holder it is read from; `unknown` when it is neither.
    /// `None` when the fuel runs out.
    pub(crate) fn offset(&self, v: ValueId, unknown: Target, fuel: &mut Fuel) -> Option<Target> {
        if let Some(h) = self.holder(v) {
            return Some(Target::Holder(h, Sort::Offset));
        }
        match self.invoke_def(v) {
            Some(d) if is_unsafe(d.class) && d.name == "objectFieldOffset" && d.args.len() == 2 => {
                match d.args.get(1) {
                    Some(&f) => self.field(f, fuel),
                    None => Some(unknown),
                }
            }
            _ => Some(unknown),
        }
    }

    /// What the `Atomic*FieldUpdater` value `v` may denote (volatile instance fields only,
    /// P18): its `newUpdater` resolved through §8.1 and narrowed by its constant name, or
    /// the holder it is read from; every field otherwise. `None` when the fuel runs out.
    pub(crate) fn updater(&self, v: ValueId, fuel: &mut Fuel) -> Option<Target> {
        if let Some(h) = self.holder(v) {
            return Some(Target::Holder(h, Sort::Updater));
        }
        match self.invoke_def(v) {
            Some(d) if is_updater(d.class) && d.name == "newUpdater" => {
                let name_at = if d.class.contains("Reference") { 2 } else { 1 };
                self.named(
                    d.args.first().copied(),
                    d.args.get(name_at).copied(),
                    FieldSearch::Declared,
                    updater_statics(self.p18),
                    true,
                    fuel,
                )
            }
            _ => Some(updater_unknown(self.p18)),
        }
    }

    /// What the `VarHandle` value `v` may denote: a `findVarHandle` (instance fields) or
    /// `findStaticVarHandle` (static fields) resolved through §8.1 with `Lookup`'s search
    /// (the class, then its superclasses) and narrowed by its constant name, an
    /// `unreflectVarHandle` of a `Field`, or the holder it is read from; every field
    /// otherwise. `None` when the fuel runs out.
    pub(crate) fn var_handle(&self, v: ValueId, fuel: &mut Fuel) -> Option<Target> {
        if let Some(h) = self.holder(v) {
            return Some(Target::Holder(h, Sort::VarHandle));
        }
        let Some(d) = self.invoke_def(v) else {
            return Some(Target::ALL);
        };
        let arg = |k: usize| d.args.get(k).copied();
        // The lookup's methods take the lookup first.
        let first = usize::from(d.kind != InvokeKind::Static);
        match (d.class, d.name) {
            ("Ljava/lang/invoke/MethodHandles$Lookup;", "findVarHandle") => self.named(
                arg(first),
                arg(first + 1),
                FieldSearch::Superclasses,
                Statics::No,
                true,
                fuel,
            ),
            ("Ljava/lang/invoke/MethodHandles$Lookup;", "findStaticVarHandle") => self.named(
                arg(first),
                arg(first + 1),
                FieldSearch::Superclasses,
                Statics::Yes,
                false,
                fuel,
            ),
            ("Ljava/lang/invoke/MethodHandles$Lookup;", "unreflectVarHandle") => {
                arg(first).map_or(Some(Target::ALL), |f| self.field(f, fuel))
            }
            // Array-element and byte-view handles write array contents (§4.4).
            (
                "Ljava/lang/invoke/MethodHandles;",
                "arrayElementVarHandle" | "byteArrayViewVarHandle" | "byteBufferViewVarHandle",
            ) => Some(Target::Nothing),
            _ => Some(Target::ALL),
        }
    }

    /// What a value stored into a holder static is: a `Field`, an offset, an updater or a
    /// `VarHandle` the scan can trace (with its target), or `None`. `None` in the outer
    /// option when the fuel runs out.
    pub(crate) fn stored(&self, v: ValueId, desc: &str, fuel: &mut Fuel) -> Option<Stored> {
        if self.is_null(v) {
            let sort = match desc {
                "Ljava/lang/reflect/Field;" => Sort::Field,
                "Ljava/lang/invoke/VarHandle;" => Sort::VarHandle,
                d if is_updater(d) => Sort::Updater,
                _ => return Some(None),
            };
            return Some(Some((sort, Target::Nothing)));
        }
        Some(match desc {
            "Ljava/lang/reflect/Field;" => Some((Sort::Field, self.field(v, fuel)?)),
            "Ljava/lang/invoke/VarHandle;" => Some((Sort::VarHandle, self.var_handle(v, fuel)?)),
            d if is_updater(d) => Some((Sort::Updater, self.updater(v, fuel)?)),
            "J" => match self.offset(v, Target::Nothing, fuel)? {
                // A long the scan does not trace to `objectFieldOffset` is no offset it knows.
                Target::Nothing => None,
                t => Some((Sort::Offset, t)),
            },
            _ => None,
        })
    }

    /// The classes an `Unsafe` operand `obj` may be an instance of (§4.3): its static type
    /// T, T's superclasses and T's subclasses; every class when T is `Object`, an interface
    /// or unknown.
    pub(crate) fn instance_classes(&self, obj: Option<ValueId>) -> (Denote, bool) {
        let p = self.program;
        let s = p.symbols();
        let ty = obj.and_then(|o| super::ir::value_type(self.ir, o));
        match ty {
            Some(t) if s.is_class(t) && s.type_desc(t) != "Ljava/lang/Object;" => {
                let iface = p.class(t).map_or_else(
                    || p.class_decl(t).is_none_or(|d| d.access.is_interface()),
                    dexrs_model::ClassDef::is_interface,
                );
                if iface {
                    (Denote::All, false)
                } else {
                    (Denote::Sub(t), true)
                }
            }
            Some(t) if s.is_array(t) => (Denote::Nothing, false),
            _ => (Denote::All, false),
        }
    }
}

/// Which statics an updater may write: none, since `newUpdater` accepts no static field
/// (§3.6 P18); every one where P18 does not hold (`p18`, its fallback).
pub(crate) fn updater_statics(p18: bool) -> Statics {
    if p18 { Statics::No } else { Statics::Yes }
}

/// The fallback of an updater write whose updater cannot be traced: every field the updater
/// rule allows.
pub(crate) fn updater_unknown(p18: bool) -> Target {
    Target::Set {
        classes: Denote::All,
        inherited: false,
        name: None,
        statics: updater_statics(p18),
        instances: true,
    }
}

/// Whether `class` is an `Unsafe` class.
pub(crate) fn is_unsafe(class: &str) -> bool {
    matches!(class, "Lsun/misc/Unsafe;" | "Ljdk/internal/misc/Unsafe;")
}

/// Whether `class` is one of the three field updaters.
pub(crate) fn is_updater(class: &str) -> bool {
    matches!(
        class,
        "Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;"
            | "Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;"
            | "Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;"
    )
}

/// The value kind an updater class writes.
pub(crate) fn updater_width(class: &str) -> Width {
    if class.contains("Integer") {
        Width::W32
    } else if class.contains("Long") {
        Width::W64
    } else {
        Width::Ref
    }
}

/// The value kind an `Unsafe` member that writes memory writes, by its name (`putInt`,
/// `compareAndSwapObject`, `getAndAddLong`, ...): raw-memory members write any.
pub(crate) fn unsafe_width(name: &str) -> Width {
    let kinds = [
        ("Object", Width::Ref),
        ("Reference", Width::Ref),
        ("Long", Width::W64),
        ("Double", Width::W64),
        ("Int", Width::W32),
        ("Boolean", Width::W32),
        ("Byte", Width::W32),
        ("Short", Width::W32),
        ("Char", Width::W32),
        ("Float", Width::W32),
    ];
    kinds
        .iter()
        .find(|(k, _)| name.contains(k))
        .map_or(Width::Any, |(_, w)| *w)
}

/// Whether the program text `text` is `staticFieldOffset` or `staticFieldBase` (§4.3: a
/// `const-string` equal to either name counts as naming them).
pub(crate) fn names_static_offset(text: &str) -> bool {
    matches!(text, "staticFieldOffset" | "staticFieldBase")
}
