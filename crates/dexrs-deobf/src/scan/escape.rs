//! The per-method half of §10.6's read conditions (`docs/DEOBF.md`): where the contents of an
//! instance array field may be written or leak, and which instance calls a method makes on
//! its own `this` (`Eval.scanInstanceArrayEscapes`), for the construction-only resolution of
//! the merge (`KeyData.resolveConstructionOnly`).
//!
//! A value *holds* field `f` when it is an array read from an instance field `f` of array
//! type (`iget`), or an element of one that is itself an array (`aget` with dimensions
//! left), traced through `check-cast` and phis. Each use of such a value other than a read
//! (`aget`, `array-length`, `instance-of`, a branch, a `check-cast` or a phi, which carry
//! it on) writes or leaks the contents: an `aput` or `fill-array-data` into it, a store of
//! it into a field or an array, a `filled-new-array` element, a return, a `throw`, a
//! `monitor-enter`/`monitor-exit`, and an argument of any call except a read-only position of
//! a framework member on §4.4's list. On SSA values the trace is exact per value, where the
//! plugin's register aliasing was flow-insensitive; both err only towards an escape.
//!
//! Bound: a value holds at most [`MAX_HOLDS`] (field, from-`this`) pairs. Past it (a long
//! chain of joins over many fields would make the trace quadratic) the method is not traced:
//! every array field it reads counts as written or leaked, not from `this`.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ir::{DomTree, Fuel, InvokeKind, InvokeTarget, MethodIr, Op, Terminator, ValueId};
use dexrs_model::{FieldId, MethodId, Program};

use super::ir::this_values;
use super::method::MethodScanner;

/// What the escape scan recorded of one method (§10.6).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct EscapeScan {
    /// The instance calls it makes (not constructors): the method named, the invoke kind,
    /// and whether the receiver is the method's own `this`. Sorted, without duplicates.
    pub calls: Vec<(MethodId, InvokeKind, bool)>,
    /// The instance array fields whose contents it may write or leak, each with whether
    /// the array was read from the method's own `this` (only such a write or leak by a
    /// construction-only method is harmless). Sorted, without duplicates.
    pub escapes: Vec<(FieldId, bool)>,
}

/// The most (field, from-`this`) pairs one value may hold before the method is not traced.
pub(crate) const MAX_HOLDS: usize = 64;

/// The array dimensions a field of type `desc` holds (`0` for no array).
fn dims(desc: &str) -> u32 {
    desc.bytes().take_while(|&b| b == b'[').count() as u32
}

/// The resolved instance array field an `iget` reads, with its dimensions.
fn array_field(program: &Program<'_>, field: FieldId) -> Option<(FieldId, u32)> {
    let s = program.symbols();
    let (c, k) = program.resolve_field_def(field)?;
    let fd = program.get_class_by_id(c)?.fields.get(k)?;
    let d = s.get_field(fd.id).map_or(0, |fs| dims(s.type_desc(fs.ty)));
    (!fd.is_static && d > 0).then_some((fd.id, d))
}

/// Scans method `ir` (of `scanner`) for §10.6; `is_static` says whether it has no `this`.
/// One unit of fuel per instruction and terminator visited, in every round of the trace,
/// and per pair a phi or copy carries ([`MAX_HOLDS`] bounds them). `None` when the fuel runs
/// out.
pub(crate) fn scan(
    program: &Program<'_>,
    ir: &MethodIr,
    scanner: &MethodScanner<'_, '_>,
    is_static: bool,
    fuel: &mut Fuel,
) -> Option<EscapeScan> {
    let s = program.symbols();
    let mut out = EscapeScan::default();
    let this: BTreeSet<ValueId> = if is_static {
        BTreeSet::new()
    } else {
        this_values(ir)
    };
    fuel.consume(ir.blocks.len() as u64 + 1).ok()?;
    let dom = DomTree::new(ir);
    let rpo = dom.rpo();
    // The fields each value holds (with whether it was read from `this`), with the
    // dimensions left; grown to a fixpoint (each value's map only grows, bounded by the
    // method's fields and their dimensions, and by MAX_HOLDS).
    let mut holds: Vec<BTreeMap<(FieldId, bool), u32>> = vec![BTreeMap::new(); ir.values.len()];
    let mut overflow = false;
    'fix: loop {
        let mut changed = false;
        for &b in rpo {
            let Some(block) = ir.block(b) else { continue };
            for &i in &block.insts {
                fuel.consume(1).ok()?;
                let Some(inst) = ir.inst(i) else { continue };
                let add: Vec<((FieldId, bool), u32)> = match inst.op {
                    Op::InstanceGet { obj, field, .. } => {
                        let Some((f, d)) = array_field(program, field) else {
                            continue;
                        };
                        vec![((f, this.contains(&obj)), d)]
                    }
                    Op::ArrayGet { array, .. } => holds
                        .get(array.index())
                        .map(|m| {
                            m.iter()
                                .filter(|&(_, &d)| d > 1)
                                .map(|(f, d)| (*f, d - 1))
                                .collect()
                        })
                        .unwrap_or_default(),
                    Op::CheckCast { obj, .. } => holds
                        .get(obj.index())
                        .map(|m| m.iter().map(|(f, d)| (*f, *d)).collect())
                        .unwrap_or_default(),
                    Op::Phi { args, .. } => {
                        let mut acc = Vec::new();
                        for &a in ir.operands_of(args) {
                            if let Some(m) = holds.get(a.index()) {
                                acc.extend(m.iter().map(|(f, d)| (*f, *d)));
                            }
                        }
                        acc
                    }
                    _ => continue,
                };
                fuel.consume(add.len() as u64).ok()?;
                let Some(dst) = inst.op.dst() else { continue };
                let Some(cur) = holds.get_mut(dst.index()) else {
                    continue;
                };
                for (f, d) in add {
                    let e = cur.entry(f).or_insert(0);
                    if *e < d {
                        *e = d;
                        changed = true;
                    }
                }
                if cur.len() > MAX_HOLDS {
                    overflow = true;
                    break 'fix;
                }
            }
        }
        if !changed {
            break;
        }
    }
    if overflow {
        // Not traced: every array field the method reads may be written or leaked.
        holds = Vec::new();
        for inst in &ir.insts {
            fuel.consume(1).ok()?;
            if let Op::InstanceGet { field, .. } = inst.op {
                if let Some((f, _)) = array_field(program, field) {
                    out.escapes.push((f, false));
                }
            }
        }
    }
    let escape = |out: &mut EscapeScan, v: ValueId| {
        if let Some(m) = holds.get(v.index()) {
            out.escapes.extend(m.keys().copied());
        }
    };
    for &b in rpo {
        let Some(block) = ir.block(b) else { continue };
        for &i in &block.insts {
            fuel.consume(1).ok()?;
            let Some(inst) = ir.inst(i) else { continue };
            match inst.op {
                Op::ArrayPut { array, value, .. } => {
                    escape(&mut out, array);
                    escape(&mut out, value);
                }
                Op::FillArrayData { array, .. } => escape(&mut out, array),
                Op::StaticPut { value, .. } | Op::InstancePut { value, .. } => {
                    escape(&mut out, value);
                }
                Op::FilledNewArray { elems, .. } => {
                    for &e in ir.operands_of(elems) {
                        escape(&mut out, e);
                    }
                }
                Op::MonitorEnter { obj } | Op::MonitorExit { obj } => escape(&mut out, obj),
                Op::Invoke {
                    kind, target, args, ..
                } => {
                    let args = ir.operands_of(args);
                    if let (InvokeTarget::Method(m), false) = (
                        target,
                        matches!(kind, InvokeKind::Static | InvokeKind::Custom),
                    ) {
                        let name = s
                            .get_method(m)
                            .and_then(|ms| s.get_string(ms.name))
                            .unwrap_or("");
                        if name != "<init>" {
                            let on_this = args.first().is_some_and(|r| this.contains(r));
                            out.calls.push((m, kind, on_this));
                        }
                    }
                    for &a in args {
                        if holds.get(a.index()).is_some_and(|m| !m.is_empty())
                            && !scanner.read_only_call(kind, target, args, a)
                        {
                            escape(&mut out, a);
                        }
                    }
                }
                _ => {}
            }
        }
        fuel.consume(1).ok()?;
        match block.term {
            Terminator::Return(Some(v)) | Terminator::Throw(v) => escape(&mut out, v),
            _ => {}
        }
    }
    out.calls.sort_unstable_by_key(|&(m, k, t)| (m, k as u8, t));
    out.calls.dedup();
    out.escapes.sort_unstable();
    out.escapes.dedup();
    Some(out)
}
