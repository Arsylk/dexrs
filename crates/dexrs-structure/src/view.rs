//! The declared type of a variable without a debug type (`docs/STRUCTURE.md` §2 step 6):
//! the interface its uses need when they all agree, rather than the class its definition
//! has.
//!
//! d8 `--release` and R8 drop the local variable table, so a variable takes the type of
//! its definition (`ArrayList list = new ArrayList()`), and javac compiles its calls as
//! `invoke-virtual` on the class where the original called the interface
//! (`invoke-interface List.add`). When every use of the variable's values is the receiver
//! of a method of an interface, an argument or a returned or stored value whose slot
//! accepts that interface (a slot erased to `Object` only when its generic type is
//! `Object` too, not a type variable the call binds to the class), or a reference
//! comparison, and the definitions are
//! classes that implement it, the variable is declared with the most specific such
//! interface, its type arguments those the definition's type sees it with.

use std::collections::{BTreeSet, HashMap};

use dexrs_ast::JType;
use dexrs_ir::{InvokeKind, InvokeTarget, Op, Terminator, ValueId};
use dexrs_model::{Subtype, TypeId};
use dexrs_types::{Type, UseAt, UseSite};

use crate::cx::{Cx, Special};
use crate::error::Result;

/// Where each value is used: the instruction or terminator and the operand's index.
pub(crate) struct UseIndex {
    uses: HashMap<ValueId, Vec<UseSite>>,
    /// Whether the method calls any interface method.
    interface_calls: bool,
}

impl UseIndex {
    /// One pass over the method; none past the first one when it calls no interface
    /// method, since no variable then takes an interface type.
    pub fn new(cx: &mut Cx<'_, '_>) -> Result<Self> {
        let ir = cx.ir;
        cx.charge(ir.insts.len() as u64 + 1)?;
        let interface_calls = ir.insts.iter().any(|x| {
            matches!(
                x.op,
                Op::Invoke {
                    kind: InvokeKind::Interface,
                    ..
                }
            )
        });
        let mut uses: HashMap<ValueId, Vec<UseSite>> = HashMap::new();
        if !interface_calls {
            return Ok(Self {
                uses,
                interface_calls,
            });
        }
        cx.charge(ir.insts.len() as u64 + ir.blocks.len() as u64 + 1)?;
        for b in ir.block_ids() {
            let Some(block) = ir.block(b) else { continue };
            for (i, inst) in ir.insts_of(b) {
                for (k, u) in ir.uses_of(inst).enumerate() {
                    uses.entry(u).or_default().push(UseSite {
                        at: UseAt::Inst(i),
                        slot: k as u32,
                    });
                }
            }
            for (k, u) in block.term.uses().into_iter().enumerate() {
                if let Some(u) = u {
                    uses.entry(u).or_default().push(UseSite {
                        at: UseAt::Term(b),
                        slot: k as u32,
                    });
                }
            }
        }
        Ok(Self {
            uses,
            interface_calls,
        })
    }

    /// Whether the method calls any interface method.
    pub fn has_interface_calls(&self) -> bool {
        self.interface_calls
    }

    fn of(&self, v: ValueId) -> &[UseSite] {
        self.uses.get(&v).map_or(&[], Vec::as_slice)
    }
}

/// What one use asks of the declared type.
enum Need {
    /// The receiver of a method of this interface.
    Interface(TypeId),
    /// A slot of this reference type.
    Slot(TypeId),
    /// Nothing (a reference comparison, a phi of the same variable).
    Nothing,
}

/// The interface type `values`, the values of one variable without a debug type, are
/// declared with, when their uses agree on one (see the module); `None` keeps the type
/// of their definitions.
pub(crate) fn interface_view(
    cx: &mut Cx<'_, '_>,
    index: &UseIndex,
    values: &[ValueId],
) -> Result<Option<JType>> {
    let ir = cx.ir;
    // A debug type is the source's own declaration.
    if values.iter().any(|&v| {
        cx.table
            .owner(v)
            .and_then(|l| ir.local(l))
            .is_some_and(|r| r.ty.is_some())
    }) {
        return Ok(None);
    }
    // The definitions: classes (or `null`), all of one type.
    let mut def: Option<&Type> = None;
    for &v in values {
        match cx.ty(v) {
            Type::Null => {}
            t @ Type::Class { .. } => match def {
                None => def = Some(t),
                Some(d) if d == t => {}
                Some(_) => return Ok(None),
            },
            _ => return Ok(None),
        }
    }
    let Some(def) = def else { return Ok(None) };
    let Type::Class {
        ty: def_class,
        args,
    } = def
    else {
        return Ok(None);
    };
    let own: BTreeSet<ValueId> = values.iter().copied().collect();
    let mut interfaces: BTreeSet<TypeId> = BTreeSet::new();
    let mut slots: BTreeSet<TypeId> = BTreeSet::new();
    let copies = cx.table.copies();
    for &v in values {
        if copies.iter().any(|c| c.value == v) {
            return Ok(None);
        }
        let sites = index.of(v);
        cx.charge(sites.len() as u64 + 1)?;
        for site in sites {
            if cx.table.repair_at(*site).is_some() {
                return Ok(None);
            }
            match need(cx, *site, &own) {
                Some(Need::Interface(t)) => {
                    interfaces.insert(t);
                }
                Some(Need::Slot(t)) => {
                    slots.insert(t);
                }
                Some(Need::Nothing) => {}
                None => return Ok(None),
            }
        }
    }
    let program = cx.program;
    let sub = |a: TypeId, b: TypeId| a == b || program.is_subtype(a, b) == Subtype::Yes;
    cx.charge((interfaces.len() * (interfaces.len() + slots.len() + 1)) as u64 + 1)?;
    // The most specific interface the receivers name.
    let Some(&view) = interfaces
        .iter()
        .find(|&&i| interfaces.iter().all(|&j| sub(i, j)))
    else {
        return Ok(None);
    };
    if view == *def_class || !sub(*def_class, view) || slots.iter().any(|&s| !sub(view, s)) {
        return Ok(None);
    }
    // The interface's type arguments as the definition's type sees it (a class that
    // implements `Visitor<String>` is a `Visitor<String>`); raw only where the definition
    // is raw already or the interface is not generic, so that no call on the variable
    // returns a less specific type than it did.
    let sigs = cx.conv.sigs;
    let view_args = if let Some(a) = sigs.as_super(def, view) {
        a
    } else {
        let generic = |t: TypeId| sigs.class(t).map(|c| !c.type_params.is_empty());
        let raw_def = args.is_empty() && generic(*def_class) == Some(true);
        if !raw_def && generic(view) != Some(false) {
            return Ok(None);
        }
        Box::default()
    };
    let ty = Type::Class {
        ty: view,
        args: view_args,
    };
    Ok(Some(cx.conv.jtype(&ty)))
}

/// What the use at `site` asks of its value's declared type; `None` when it asks for the
/// definition's class (a method of a class, a field of it, a cast, ...).
fn need(cx: &Cx<'_, '_>, site: UseSite, own: &BTreeSet<ValueId>) -> Option<Need> {
    let ir = cx.ir;
    let symbols = cx.symbols();
    match site.at {
        UseAt::Term(b) => {
            let block = ir.block(b)?;
            match block.term {
                Terminator::Return(_) => {
                    let m = symbols.get_method(ir.method)?;
                    let proto = symbols.get_proto(m.proto)?;
                    let generic = cx.conv.sigs.method(ir.method).map(|g| &g.ret);
                    slot(cx, proto.ret, generic)
                }
                Terminator::If { .. } => Some(Need::Nothing),
                _ => None,
            }
        }
        UseAt::Inst(i) => {
            let inst = ir.inst(i)?;
            let k = site.slot as usize;
            match inst.op {
                Op::Phi { dst, .. } if own.contains(&dst) => Some(Need::Nothing),
                Op::Invoke {
                    kind,
                    target: InvokeTarget::Method(m),
                    ..
                } => {
                    let sym = symbols.get_method(m)?;
                    let proto = symbols.get_proto(sym.proto)?;
                    let instance = kind != InvokeKind::Static;
                    // The `<init>` of an allocation is part of the `new` that defines it.
                    if instance && k == 0 && matches!(cx.special(i), Special::NewInit(_)) {
                        return Some(Need::Nothing);
                    }
                    if instance && k == 0 {
                        return (kind == InvokeKind::Interface)
                            .then_some(Need::Interface(sym.class));
                    }
                    let at = if instance { k.checked_sub(1)? } else { k };
                    let generic = cx.conv.sigs.method(m).and_then(|g| g.params.get(at));
                    slot(cx, *proto.params.get(at)?, generic)
                }
                // The stored value, not the object written to (operand 0 of an instance
                // field store).
                Op::InstancePut { field, .. } if k == 1 => field_slot(cx, field),
                Op::StaticPut { field, .. } if k == 0 => field_slot(cx, field),
                _ => None,
            }
        }
    }
}

/// A slot of erased type `t` whose generic type is `generic` (when the unit's
/// signatures know it): a reference type asks for it, anything else for the definition's
/// class. A slot erased to `Object` accepts any interface only when its generic type is
/// `Object` itself; a type variable (`List<String>.add`, `Map<K, List<V>>.put`) may be
/// bound to the definition's class, which the variable then keeps.
fn slot(cx: &Cx<'_, '_>, t: TypeId, generic: Option<&Type>) -> Option<Need> {
    let symbols = cx.symbols();
    if !symbols.is_reference(t) || symbols.is_array(t) {
        return None;
    }
    if Some(t) != cx.conv.object {
        return Some(Need::Slot(t));
    }
    match generic {
        Some(Type::Class { ty, .. }) if Some(*ty) == cx.conv.object => Some(Need::Nothing),
        _ => None,
    }
}

/// The slot of a stored field ([`slot`]).
fn field_slot(cx: &Cx<'_, '_>, f: dexrs_model::FieldId) -> Option<Need> {
    let sym = cx.symbols().get_field(f)?;
    slot(cx, sym.ty, cx.conv.sigs.field(f).map(|g| &g.ty))
}
