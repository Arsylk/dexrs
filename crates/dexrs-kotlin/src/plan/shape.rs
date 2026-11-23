//! Small queries over lifted IR and the program's declarations that the runtime map's and
//! the pass facts' recognisers share.

use dexrs_ir::{ConstValue, Def, InvokeKind, InvokeTarget, MethodIr, Op, Terminator, ValueId};
use dexrs_model::{ClassDef, MethodDef, MethodId, Program, StringId, TypeId};

/// The program's view of one method: its definition and declaring class.
pub(crate) fn method_def<'p>(
    program: &'p Program<'_>,
    m: MethodId,
) -> Option<(&'p ClassDef, &'p MethodDef)> {
    let (class, i) = program.method_def(m)?;
    Some((class, class.methods.get(i)?))
}

/// The number of code units of `m`'s code, `None` without code.
pub(crate) fn code_units(program: &Program<'_>, m: &MethodDef, class: &ClassDef) -> Option<usize> {
    let off = m.code?;
    let code = program.get_dex(class.dex)?.code(off).ok()?;
    Some(code.insns.len() / 2)
}

/// `m`'s name.
pub(crate) fn name<'p>(program: &'p Program<'_>, m: MethodId) -> &'p str {
    let s = program.symbols();
    s.get_method(m)
        .and_then(|sym| s.get_string(sym.name))
        .unwrap_or("")
}

/// `m`'s prototype descriptor, `(II)I`.
pub(crate) fn proto_desc(program: &Program<'_>, m: MethodId) -> String {
    let s = program.symbols();
    s.get_method(m)
        .map(|sym| s.proto_descriptor(sym.proto))
        .unwrap_or_default()
}

/// `m`'s parameter types and return type.
pub(crate) fn signature<'p>(
    program: &'p Program<'_>,
    m: MethodId,
) -> Option<(&'p [TypeId], TypeId)> {
    let s = program.symbols();
    let p = s.get_proto(s.get_method(m)?.proto)?;
    Some((&p.params, p.ret))
}

/// The type descriptor of `t`.
pub(crate) fn desc<'p>(program: &'p Program<'_>, t: TypeId) -> &'p str {
    program.symbols().type_desc(t)
}

/// Every string constant of `ir` (`const-string`).
pub(crate) fn strings(ir: &MethodIr) -> impl Iterator<Item = StringId> + '_ {
    ir.insts.iter().filter_map(|i| match i.op {
        Op::Const {
            value: ConstValue::String(s),
            ..
        } => Some(s),
        _ => None,
    })
}

/// Every `new-instance` type of `ir`.
pub(crate) fn new_types(ir: &MethodIr) -> impl Iterator<Item = TypeId> + '_ {
    ir.insts.iter().filter_map(|i| match i.op {
        Op::NewInstance { ty, .. } => Some(ty),
        _ => None,
    })
}

/// Every call of `ir` to a method with an id: kind, callee, arguments (receiver first),
/// result.
pub(crate) fn calls(
    ir: &MethodIr,
) -> impl Iterator<Item = (InvokeKind, MethodId, &[ValueId], Option<ValueId>)> + '_ {
    ir.insts.iter().filter_map(move |i| match i.op {
        Op::Invoke {
            dst,
            kind,
            target: InvokeTarget::Method(m),
            args,
        } => Some((kind, m, ir.operands_of(args), dst)),
        _ => None,
    })
}

/// Whether a block of `ir` ends in `throw`.
pub(crate) fn throws(ir: &MethodIr) -> bool {
    ir.blocks
        .iter()
        .any(|b| matches!(b.term, Terminator::Throw(_)))
}

/// Whether a block of `ir` ends in a return.
pub(crate) fn returns(ir: &MethodIr) -> bool {
    ir.blocks
        .iter()
        .any(|b| matches!(b.term, Terminator::Return(_)))
}

/// The value of parameter `k` (`this` first for an instance method).
pub(crate) fn param(ir: &MethodIr, k: usize) -> Option<ValueId> {
    ir.params.get(k).copied()
}

/// Whether `ir` tests `v` against null (`if-eqz`/`if-nez` on it).
pub(crate) fn null_tests(ir: &MethodIr, v: ValueId) -> bool {
    ir.blocks.iter().any(|b| match b.term {
        Terminator::If { lhs, rhs: None, .. } => lhs == v,
        _ => false,
    })
}

/// The instruction defining `v`, when an ordinary instruction does.
pub(crate) fn def_op(ir: &MethodIr, v: ValueId) -> Option<&Op> {
    match ir.value(v)?.def {
        Def::Inst(i) => Some(&ir.inst(i)?.op),
        _ => None,
    }
}

/// The values `ir` returns.
pub(crate) fn returned(ir: &MethodIr) -> impl Iterator<Item = ValueId> + '_ {
    ir.blocks.iter().filter_map(|b| match b.term {
        Terminator::Return(Some(v)) => Some(v),
        _ => None,
    })
}

/// The number of instructions of `ir` other than phis, constants and moves the lifter
/// already dropped: what a "body that only does X" test counts.
pub(crate) fn effect_count(ir: &MethodIr) -> usize {
    ir.insts
        .iter()
        .filter(|i| !matches!(i.op, Op::Const { .. } | Op::Phi { .. }))
        .count()
}

/// Whether `ty`'s superclass chain (`ty` included) reaches `target`.
pub(crate) fn extends(program: &Program<'_>, ty: TypeId, target: TypeId) -> bool {
    ty == target || program.superclass_chain(ty).any(|t| t == target)
}

/// The string `s` of the program's pool.
pub(crate) fn string<'p>(program: &'p Program<'_>, s: StringId) -> &'p str {
    program.symbols().get_string(s).unwrap_or("")
}
