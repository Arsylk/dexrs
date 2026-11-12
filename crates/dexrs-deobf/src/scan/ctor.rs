//! The constructor scan of §4.7 (`docs/DEOBF.md`): what each constructor stores into the
//! final instance `String` fields of its class within its straight-line prefix, and whether
//! it lets `this` escape before the next constructor's call.
//!
//! A prefix instruction before the store whose catch handlers all rethrow is in the prefix
//! (§4.5), but a handler runs before the rethrow: one that uses `this` (reads `this.f`,
//! stores `this` somewhere, passes it on) observes or publishes the instance before the
//! store, so the constructor then establishes nothing. Whether a call can reach program
//! code is the merge's question, answered once per call from the init graph.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use dexrs_ir::{BlockId, Fuel, InstId, InvokeTarget, MethodIr, Op, ValueId};
use dexrs_model::{ClassDef, FieldId, InvokeKind, Program, Resolution};

use super::ir::straight_prefix;
use super::method::MethodScanner;
use super::{CtorScan, Establish, SuperCall};
use crate::prefix::can_throw;

/// The final instance `String` fields `cd` declares, in field order.
pub(crate) fn string_finals(program: &Program<'_>, cd: &ClassDef) -> Vec<FieldId> {
    let s = program.symbols();
    cd.fields
        .iter()
        .filter(|f| {
            !f.is_static
                && f.access.is_final()
                && s.get_field(f.id)
                    .is_some_and(|fs| s.type_desc(fs.ty) == "Ljava/lang/String;")
        })
        .map(|f| f.id)
        .collect()
}

/// The constructor call of an `invoke-direct <init>` on `this`: the class's own (through
/// `this(..)`) or its superclass's.
fn ctor_call(program: &Program<'_>, cd: &ClassDef, m: dexrs_model::MethodId) -> (bool, SuperCall) {
    match program.resolve_method(m, InvokeKind::Direct) {
        Resolution::Defined { class, def }
        | Resolution::DefinedInSuper {
            found: class, def, ..
        } => match program.get_class_by_id(class) {
            Some(c) if program.role(c.dex) == dexrs_model::Role::Primary => {
                match c.methods.get(def) {
                    Some(md) => (c.ty == cd.ty, SuperCall::Program(md.id)),
                    None => (false, SuperCall::Other),
                }
            }
            _ => (false, SuperCall::Other),
        },
        _ => {
            let s = program.symbols();
            let object = s
                .get_method(m)
                .is_some_and(|ms| s.type_desc(ms.class) == "Ljava/lang/Object;");
            (
                false,
                if object {
                    SuperCall::Object
                } else {
                    SuperCall::Other
                },
            )
        }
    }
}

/// Scans the constructor whose IR `scanner` holds, a constructor of `cd`, for the fields
/// `strings` (§4.7). `None` when the fuel runs out.
pub(crate) fn scan_ctor(
    program: &Program<'_>,
    cd: &ClassDef,
    scanner: &MethodScanner<'_, '_>,
    strings: &[FieldId],
    fuel: &mut Fuel,
) -> Option<CtorScan> {
    let ir = scanner.ir();
    let this: &BTreeSet<ValueId> = scanner.this();
    let s = program.symbols();
    let field_of = |f: FieldId| -> Option<(bool, FieldId)> {
        let (cid, idx) = program.resolve_field_def(f)?;
        let c = program.get_class_by_id(cid)?;
        let fd = c.fields.get(idx)?;
        Some((c.ty == cd.ty, fd.id))
    };
    // Benign (§4.7, the superclass chain): `this` only as the object of own-field reads and
    // stores and as the receiver of the next constructor call, and no other edge into
    // program code (the calls are left to the merge).
    let mut benign = true;
    let mut next: Option<SuperCall> = None;
    let mut calls: Vec<(dexrs_model::MethodId, InvokeKind)> = Vec::new();
    let mut acc = super::method::Acc::new(ir.method);
    for b in ir.block_ids() {
        for (i, inst) in ir.insts_of(b) {
            fuel.consume(1).ok()?;
            if !benign {
                continue;
            }
            let mut uses_this = ir.uses_of(inst).filter(|v| this.contains(v)).count();
            match inst.op {
                Op::CheckCast { obj, .. } if this.contains(&obj) => uses_this = 0,
                Op::InstanceGet { obj, field, .. } if this.contains(&obj) => {
                    if field_of(field).is_some_and(|(own, _)| own) {
                        uses_this = 0;
                    }
                }
                Op::InstancePut {
                    obj, field, value, ..
                } if this.contains(&obj) && !this.contains(&value) => {
                    if field_of(field).is_some_and(|(own, _)| own) {
                        uses_this = 0;
                    }
                }
                Op::Invoke {
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } => {
                    let args = ir.operands_of(args);
                    let name = s
                        .get_method(m)
                        .and_then(|ms| s.get_string(ms.name))
                        .unwrap_or("");
                    if name == "<init>"
                        && args.first().is_some_and(|a| this.contains(a))
                        && next.is_none()
                    {
                        next = Some(ctor_call(program, cd, m).1);
                        if uses_this > 1 {
                            benign = false;
                        }
                        continue;
                    }
                }
                _ => {}
            }
            if uses_this > 0 {
                benign = false;
                continue;
            }
            // Any other edge into program code.
            let before = (
                acc.scan.calls.len(),
                acc.scan.inits.len(),
                acc.scan.edges.len(),
                acc.scan.direct.len(),
            );
            scanner.edges_of(i, &mut acc, fuel)?;
            let program_init = acc
                .scan
                .inits
                .get(before.1..)
                .is_some_and(|new| new.iter().any(|&t| t != cd.ty));
            if program_init || acc.scan.edges.len() > before.2 || acc.scan.direct.len() > before.3 {
                benign = false;
            } else if let Some(new) = acc.scan.calls.get(before.0..) {
                calls.extend_from_slice(new);
            }
        }
        if let Some(block) = ir.block(b) {
            if block
                .term
                .uses()
                .into_iter()
                .flatten()
                .any(|v| this.contains(&v))
            {
                benign = false;
            }
        }
    }
    if next.is_none() {
        benign = false;
    }
    if benign {
        calls.sort_unstable_by_key(|&(m, k)| (m, k as u8));
        calls.dedup();
    } else {
        calls = Vec::new();
    }
    // What the prefix establishes for each field.
    let mut establishes: BTreeMap<FieldId, Establish> = BTreeMap::new();
    if !strings.is_empty() {
        let prefix = straight_prefix(ir, true);
        let block_of = block_of(ir, fuel)?;
        let mut handlers: HashMap<BlockId, bool> = HashMap::new();
        let mut escaped = false;
        let mut super_call: Option<SuperCall> = None;
        let mut read: BTreeSet<FieldId> = BTreeSet::new();
        for &i in &prefix.insts {
            fuel.consume(1).ok()?;
            let Some(inst) = ir.inst(i) else { continue };
            // A handler of this instruction runs before anything after it: when one uses
            // `this`, the instance is observed or published before the store.
            if !escaped && can_throw(&inst.op) {
                let catches = block_of
                    .get(&i)
                    .and_then(|&b| ir.block(b))
                    .map_or(&[][..], |b| &b.catches[..]);
                for c in catches {
                    let uses = if let Some(&u) = handlers.get(&c.handler) {
                        u
                    } else {
                        let u = handler_uses_this(ir, c.handler, this, fuel)?;
                        handlers.insert(c.handler, u);
                        u
                    };
                    if uses {
                        escaped = true;
                    }
                }
            }
            match inst.op {
                Op::Invoke {
                    kind, target, args, ..
                } => {
                    let args = ir.operands_of(args);
                    let ctor = match (kind, target) {
                        (InvokeKind::Direct, InvokeTarget::Method(m))
                            if args.first().is_some_and(|a| this.contains(a))
                                && s.get_method(m).and_then(|ms| s.get_string(ms.name))
                                    == Some("<init>") =>
                        {
                            Some(ctor_call(program, cd, m))
                        }
                        _ => None,
                    };
                    match ctor {
                        Some((true, SuperCall::Program(d))) if !escaped => {
                            for &f in strings {
                                if !read.contains(&f) {
                                    establishes.entry(f).or_insert(Establish::Delegates(d));
                                }
                            }
                            if args.iter().skip(1).any(|a| this.contains(a)) {
                                escaped = true;
                            }
                        }
                        Some((false, call)) if super_call.is_none() => {
                            super_call = Some(call);
                            if args.iter().skip(1).any(|a| this.contains(a)) {
                                escaped = true;
                            }
                        }
                        _ => {
                            if args.iter().any(|a| this.contains(a)) {
                                escaped = true;
                            }
                        }
                    }
                }
                Op::InstancePut {
                    obj, field, value, ..
                } => {
                    if this.contains(&value) {
                        escaped = true;
                    }
                    if this.contains(&obj) {
                        if let Some((true, f)) = field_of(field) {
                            if strings.contains(&f) {
                                let text =
                                    ir.const_string(s, value).map(std::borrow::Cow::into_owned);
                                let est = establishes.get(&f).cloned();
                                let new = match (est, text) {
                                    (None, Some(t)) if !escaped && !read.contains(&f) => {
                                        Establish::Stores {
                                            text: t.into_boxed_slice(),
                                            after_super: super_call,
                                        }
                                    }
                                    (Some(Establish::Stores { text, after_super }), Some(t))
                                        if *text == *t =>
                                    {
                                        Establish::Stores { text, after_super }
                                    }
                                    _ => Establish::Fails,
                                };
                                establishes.insert(f, new);
                            }
                        }
                    }
                }
                Op::StaticPut { value, .. } | Op::ArrayPut { value, .. } => {
                    if this.contains(&value) {
                        escaped = true;
                    }
                }
                Op::FilledNewArray { elems, .. } => {
                    if ir.operands_of(elems).iter().any(|a| this.contains(a)) {
                        escaped = true;
                    }
                }
                Op::InstanceGet { field, .. } => {
                    if let Some((_, f)) = field_of(field) {
                        read.insert(f);
                    }
                }
                _ => {}
            }
        }
        // Every store of the field anywhere in the constructor stores the same constant into
        // its own `this`.
        for b in ir.block_ids() {
            for (_, inst) in ir.insts_of(b) {
                fuel.consume(1).ok()?;
                if let Op::InstancePut {
                    obj, field, value, ..
                } = inst.op
                {
                    let Some((_, f)) = field_of(field) else {
                        continue;
                    };
                    if !strings.contains(&f) {
                        continue;
                    }
                    let same = match establishes.get(&f) {
                        Some(Establish::Stores { text, .. }) => {
                            this.contains(&obj)
                                && ir.const_string(s, value).is_some_and(|t| *t == **text)
                        }
                        _ => false,
                    };
                    if !same {
                        establishes.insert(f, Establish::Fails);
                    }
                }
            }
        }
    }
    Some(CtorScan {
        id: ir.method,
        benign,
        calls,
        next,
        establishes: strings
            .iter()
            .map(|&f| (f, establishes.get(&f).cloned().unwrap_or(Establish::Fails)))
            .collect(),
    })
}

/// The block of every instruction of `ir`. `None` when the fuel runs out.
fn block_of(ir: &MethodIr, fuel: &mut Fuel) -> Option<HashMap<InstId, BlockId>> {
    let mut out = HashMap::new();
    for b in ir.block_ids() {
        for (i, _) in ir.insts_of(b) {
            fuel.consume(1).ok()?;
            out.insert(i, b);
        }
    }
    Some(out)
}

/// Whether code reachable from handler block `h` (over normal and catch edges) uses a value
/// of `this` other than as the object of a `check-cast`. `None` when the fuel runs out.
fn handler_uses_this(
    ir: &MethodIr,
    h: BlockId,
    this: &BTreeSet<ValueId>,
    fuel: &mut Fuel,
) -> Option<bool> {
    let mut seen = vec![false; ir.blocks.len()];
    let mut work = vec![h];
    while let Some(b) = work.pop() {
        fuel.consume(1).ok()?;
        let Some(flag) = seen.get_mut(b.index()) else {
            continue;
        };
        if *flag {
            continue;
        }
        *flag = true;
        let Some(block) = ir.block(b) else { continue };
        for (_, inst) in ir.insts_of(b) {
            fuel.consume(1).ok()?;
            if matches!(inst.op, Op::CheckCast { obj, .. } if this.contains(&obj)) {
                continue;
            }
            if ir.uses_of(inst).any(|v| this.contains(&v)) {
                return Some(true);
            }
        }
        if block
            .term
            .uses()
            .into_iter()
            .flatten()
            .any(|v| this.contains(&v))
        {
            return Some(true);
        }
        work.extend(block.succs.iter().map(|e| e.block));
        work.extend(block.catches.iter().map(|c| c.handler));
    }
    Some(false)
}
