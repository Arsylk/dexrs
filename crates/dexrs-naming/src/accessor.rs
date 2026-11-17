//! Trivial accessor detection (`SmartMethodNamingPass.detectAccessor` of
//! `jadx-smart-var-naming` 1.1.2), on the method's IR (`docs/PLUGINS.md` §6.4).

use std::collections::BTreeSet;

use dexrs_ir::{BlockId, MethodIr, Op, Terminator, ValueId};
use dexrs_model::{MethodId, Program};
use dexrs_plugin::Accessor;

/// The accessor method `m` is, judged from `ir`, when its body is exactly one of: `return
/// this.f` in an instance method without parameters; `return C.f` in a method without
/// parameters; `this.f = p0; return;` in an instance method with one parameter; `C.f = p0;
/// return;` in a method with one parameter. The body is the code reachable from the entry
/// through unconditional jumps: one field instruction, no handler, then a return.
pub(crate) fn detect(program: &Program<'_>, m: MethodId, ir: &MethodIr) -> Option<Accessor> {
    let (class, i) = program.method_def(m)?;
    let is_static = class.methods.get(i)?.access.is_static();
    let declared = program
        .symbols()
        .get_method(m)
        .and_then(|x| program.symbols().get_proto(x.proto))
        .map(|p| p.params.len())?;
    let (this, args): (Option<ValueId>, &[ValueId]) = if is_static {
        (None, &ir.params)
    } else {
        let (first, rest) = ir.params.split_first()?;
        (Some(*first), rest)
    };
    if args.len() != declared {
        return None;
    }
    let (op, ret) = single_instruction(ir)?;
    match (op, ret) {
        (
            Op::InstanceGet {
                dst, obj, field, ..
            },
            Some(v),
        ) if dst == v && args.is_empty() && Some(obj) == this => Some(Accessor {
            field,
            setter: false,
        }),
        (
            Op::StaticGet {
                dst,
                field: dexrs_ir::FieldTarget::Field(field),
                ..
            },
            Some(v),
        ) if dst == v && args.is_empty() => Some(Accessor {
            field,
            setter: false,
        }),
        (
            Op::InstancePut {
                obj, field, value, ..
            },
            None,
        ) if args == [value] && Some(obj) == this => Some(Accessor {
            field,
            setter: true,
        }),
        (Op::StaticPut { field, value, .. }, None) if args == [value] => Some(Accessor {
            field,
            setter: true,
        }),
        _ => None,
    }
}

/// The one instruction of `ir`'s straight-line body and the value its return gives: the
/// blocks reachable from the entry through `goto`s, none with a handler, holding exactly one
/// instruction between them and ending in a return.
fn single_instruction(ir: &MethodIr) -> Option<(Op, Option<ValueId>)> {
    let mut seen: BTreeSet<BlockId> = BTreeSet::new();
    let mut at = ir.entry;
    let mut found: Option<Op> = None;
    // Every step visits a new block, so the walk ends after the method's blocks.
    for _ in 0..=ir.blocks.len() {
        if !seen.insert(at) {
            return None;
        }
        let block = ir.block(at)?;
        if !block.catches.is_empty() {
            return None;
        }
        for &i in &block.insts {
            let op = ir.inst(i)?.op;
            if found.replace(op).is_some() {
                return None;
            }
        }
        match block.term {
            Terminator::Goto(next) => at = next,
            Terminator::Return(v) => return found.map(|op| (op, v)),
            _ => return None,
        }
    }
    None
}
