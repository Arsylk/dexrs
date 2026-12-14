//! The knowledge pass (`docs/DEOBF.md` §6): which values of the lifted IR are constant, which
//! conditions are, and which calls the evaluator completed, in one pass over the blocks in
//! reverse postorder; and the fold boundary of §6.1, §6.3 and §6.4.

use std::collections::BTreeSet;
use std::rc::Rc;

use dexrs_ir::{
    ConstValue, Def, EdgeKind, Fuel, InstId, InvokeKind, InvokeTarget, Op, Terminator, ValueId,
};
use dexrs_model::{CodeUnit, Resolution, Role};
use dexrs_plugin::{FoldKind, FoldRoot, MemberRef, WireArray, WireValue};

use super::types::{
    self, MAX_FOLD_ARRAY_ELEMS, STRING, array_fold_elements, fits, is_immutable_type, is_reference,
    materialisable, method_types, retype, same_constant, string_units, value_desc,
};
use super::{
    Anchor, CallEval, Cleaner, Decided, Folded, Known, TableRef, Taken, UseSite, program_method,
};
use crate::eval::{CallArg, Provenance, Returned, RootCall};
use crate::facts::EvalFacts;
use crate::refusal::{EvalResult, Reason, Refusal};

/// The builder classes whose observers fold by replay (§5.4).
const BUILDERS: [&str; 2] = ["Ljava/lang/StringBuilder;", "Ljava/lang/StringBuffer;"];

/// The builder members that observe without changing the builder (§5.4).
const BUILDER_OBSERVERS: [&str; 6] = [
    "toString",
    "length",
    "charAt",
    "indexOf",
    "lastIndexOf",
    "substring",
];

/// The reflective name lookups of `suppress-decoy-lookups` (§6.1).
const LOOKUPS: [(&str, &str); 7] = [
    ("Ljava/lang/Class;", "forName"),
    ("Ljava/lang/Class;", "getMethod"),
    ("Ljava/lang/Class;", "getDeclaredMethod"),
    ("Ljava/lang/Class;", "getField"),
    ("Ljava/lang/Class;", "getDeclaredField"),
    ("Ljava/lang/Class;", "getConstructor"),
    ("Ljava/lang/Class;", "getDeclaredConstructor"),
];

impl<'a> Cleaner<'a, '_> {
    /// Whole-method pure constant-return folding: for a non-synchronized static method with
    /// control flow (loops or branches) whose return value the per-instruction knowledge pass
    /// could not prove constant, evaluates the method from entry with opaque parameter values
    /// under a bounded share of `fuel`. Replaces the body with `return <const>;` only when the
    /// evaluation completes with a representable immutable constant and zero observable side
    /// effects (no stores, no written argument arrays, no opaque receiver dereferences, no
    /// non-init-pure class initialisations beyond the method's own class, and within `min-sdk`).
    pub(super) fn try_fold_whole_method(
        &mut self,
        fuel: &mut Fuel,
    ) -> EvalResult<Option<dexrs_ir::MethodIr>> {
        if !self.cx.opts.fold_helper_calls || !self.is_static || self.ir.blocks.len() <= 1 {
            return Ok(None);
        }
        let program = self.cx.program;
        let s = program.symbols();
        let Some(sym) = s.get_method(self.ir.method) else {
            return Ok(None);
        };
        if matches!(s.get_string(sym.name), Some("<clinit>" | "<init>")) {
            return Ok(None);
        }
        if let Some(decl) = program.method_decl(self.ir.method) {
            if decl.access.is_synchronized() || decl.access.is_declared_synchronized() {
                return Ok(None);
            }
        } else {
            return Ok(None);
        }
        let Some((params, ret)) = method_types(s, self.ir.method) else {
            return Ok(None);
        };
        if ret != STRING {
            return Ok(None);
        }
        let has_loop =
            (0..self.ir.blocks.len()).any(|bi| self.flow.on_cycle(dexrs_ir::BlockId(bi as u32)));
        if !has_loop {
            return Ok(None);
        }
        // Only run when the method returns a non-plain value that the knowledge pass could not
        // already prove constant (skips trivial getters and methods whose calls already folded).
        let is_plain_op = |op: &Op| {
            matches!(
                op,
                Op::Const { .. }
                    | Op::StaticGet { .. }
                    | Op::Phi { .. }
                    | Op::CheckCast { .. }
                    | Op::InstanceGet { .. }
            )
        };
        let mut ret_at: Option<CodeUnit> = None;
        for b in &self.ir.blocks {
            if let Terminator::Return(Some(v)) = b.term {
                if self.value_of(v).is_none() && !self.is_plain(v) {
                    if let Some(tat) = b.term_at {
                        let collides_plain = b.insts.iter().any(|&id| {
                            self.ir.inst(id).is_some_and(|x| {
                                x.at == tat && x.op.dst().is_some() && is_plain_op(&x.op)
                            })
                        });
                        if !collides_plain {
                            ret_at = Some(tat);
                            break;
                        }
                    }
                    if let Some(def) = self.def_inst(v).and_then(|id| self.ir.inst(id)) {
                        if !is_plain_op(&def.op) {
                            ret_at = Some(def.at);
                            break;
                        }
                    }
                }
            }
        }
        let Some(ret_at) = ret_at else {
            return Ok(None);
        };
        let share_budget = fuel.remaining() / 4;
        if share_budget == 0 {
            return Ok(None);
        }
        let mut share = Fuel::new(share_budget);
        let call = RootCall {
            site: self.ir.method,
            kind: InvokeKind::Static,
            method: self.ir.method,
            args: params.iter().map(|&p| CallArg::opaque(p)).collect(),
        };
        let out = self.ev.call(&call, &mut share);
        let used = share_budget - share.remaining();
        fuel.consume(used).map_err(Refusal::from)?;
        if out.range.is_some() {
            return Ok(None);
        }
        let Ok(Returned::Value { value, .. }) = out.result else {
            return Ok(None);
        };
        let effects = out.effects;
        if effects.stores
            || !effects.written_args.is_empty()
            || !effects.receivers.is_empty()
            || effects.api_unknown
            || u32::from(effects.max_api) > self.cx.opts.min_sdk
        {
            return Ok(None);
        }
        let mut used_framework_init = false;
        for &c in &effects.inits {
            let guaranteed_own = self.own_class.is_some_and(|own| {
                own == c || program.superclass_chain(own).take(4096).any(|s| s == c)
            });
            if guaranteed_own || self.cx.facts.init_pure(c) {
                continue;
            }
            if program.class(c).is_none() {
                used_framework_init = true;
                continue;
            }
            return Ok(None);
        }
        let w = retype(&value, ret);
        if matches!(w, WireValue::Array(_))
            || !materialisable(&w)
            || w.check().is_err()
            || !self.interned(&w)
            || !fits(&w, ret)
        {
            return Ok(None);
        }
        let start = self
            .ir
            .block(self.ir.entry)
            .map_or(CodeUnit(0), |blk| blk.start);
        let rebuilt = self.rebuild_const_return(&w, start)?;
        self.record.refusals.clear();
        if used_framework_init {
            self.record.refuse(super::FRAMEWORK_INIT_KEY);
        }
        self.record.folds.push(dexrs_plugin::FoldRecord {
            at: ret_at,
            kind: FoldKind::HelperCall,
            value: Some(w),
            root: FoldRoot::Other,
            assumption: None,
        });
        Ok(Some(rebuilt))
    }

    /// The knowledge pass: every reachable block in reverse postorder, its instructions in
    /// order, then its terminator.
    pub(super) fn knowledge(&mut self, fuel: &mut Fuel) -> EvalResult<()> {
        let rpo: Vec<_> = self.flow.dom().rpo().to_vec();
        for b in rpo {
            let Some(block) = self.ir.block(b) else {
                continue;
            };
            for &i in &block.insts {
                fuel.consume(1).map_err(Refusal::from)?;
                self.visit(i, fuel)?;
                self.charge_work(fuel)?;
            }
            self.visit_term(b);
        }
        Ok(())
    }

    /// The constant `v` is known to be, if any.
    pub(super) fn value_of(&self, v: ValueId) -> Option<&WireValue> {
        match self.known.get(v.index())? {
            Some(Known::Value(w)) => Some(w),
            _ => None,
        }
    }

    /// The constant `v` is known to be when it rests on no device range (§11.1): what a
    /// removal's proof (§7.1 (b)) may take as proven, since a removal carries no assumption.
    pub(super) fn sound_value_of(&self, v: ValueId) -> Option<&WireValue> {
        if self.taint_of(v).is_some() {
            return None;
        }
        self.value_of(v)
    }

    /// Whether anything reads `v` in the lifted IR.
    pub(super) fn has_uses(&self, v: ValueId) -> bool {
        self.uses.get(v.index()).is_some_and(|u| !u.is_empty())
    }

    pub(super) fn set_known(&mut self, v: ValueId, k: Known<'a>) {
        if let Some(slot) = self.known.get_mut(v.index()) {
            *slot = Some(k);
        }
    }

    /// Counts a static read admitted only because of `trust-statics` rule `rule` (§12.3).
    fn trust_read(&mut self, rule: crate::facts::TrustRule) {
        if let Some(key) = super::TRUST_READ_KEYS.get(rule.index()) {
            self.record.refuse(key);
        }
    }

    /// Marks `v` known through a reflective chain.
    fn set_reflected(&mut self, v: ValueId) {
        if let Some(slot) = self.via_reflection.get_mut(v.index()) {
            *slot = true;
        }
    }

    /// Whether `v` is known through a reflective chain.
    fn reflected(&self, v: ValueId) -> bool {
        self.via_reflection.get(v.index()).copied().unwrap_or(false)
    }

    /// Marks `v` plain (§6.2).
    fn set_plain(&mut self, v: ValueId) {
        if let Some(slot) = self.plain.get_mut(v.index()) {
            *slot = true;
        }
    }

    /// Whether `v` is a plain value (§6.2): never a replacement.
    pub(super) fn is_plain(&self, v: ValueId) -> bool {
        self.plain.get(v.index()).copied().unwrap_or(false)
    }

    /// The definition of `v` when an instruction defines it.
    pub(super) fn def_inst(&self, v: ValueId) -> Option<InstId> {
        match self.ir.value(v)?.def {
            Def::Inst(i) => Some(i),
            _ => None,
        }
    }

    /// One instruction.
    fn visit(&mut self, i: InstId, fuel: &mut Fuel) -> EvalResult<()> {
        let Some(inst) = self.ir.inst(i).copied() else {
            return Ok(());
        };
        // With `device-ranges`, what this instruction folds rests on the ranges its operands
        // rest on (§11.1).
        self.pending_ranges = self.operand_taint(i);
        let out = self.visit_op(i, inst, fuel);
        if let (Some(t), Some(d)) = (self.pending_ranges.take(), inst.op.dst()) {
            if !t.is_empty() && self.known.get(d.index()).is_some_and(Option::is_some) {
                if let Some(slot) = self.taint.get_mut(d.index()) {
                    *slot = Some(t);
                }
            }
        }
        out
    }

    /// One instruction's knowledge (see [`visit`](Self::visit)).
    fn visit_op(&mut self, i: InstId, inst: dexrs_ir::Inst, fuel: &mut Fuel) -> EvalResult<()> {
        let program = self.cx.program;
        let s = program.symbols();
        match inst.op {
            Op::Const { dst, value } => {
                let w = match value {
                    ConstValue::I32(x) => WireValue::Int(x),
                    ConstValue::I64(x) => WireValue::Long(x),
                    ConstValue::String(_) | ConstValue::Text(_) => {
                        let Some(units) = self.ir.const_string(s, dst) else {
                            return Ok(());
                        };
                        WireValue::String(units.into_owned().into_boxed_slice())
                    }
                    ConstValue::Class(t) => WireValue::Class(s.type_desc(t).into()),
                    ConstValue::MethodHandle(_) | ConstValue::MethodType(_) => return Ok(()),
                };
                self.set_known(dst, Known::Value(w));
                self.set_plain(dst);
            }
            Op::Phi { dst, args } => {
                let ops = self.ir.operands_of(args);
                // A backedge operand of a loop-carried constant phi (e.g. `i = 0; while (...) {
                // ...; i = 0; }`) may be an unvisited `Op::Const` later in RPO; read literal
                // `Op::Const` definitions directly as plain constants.
                let phi_const = |a: ValueId| -> Option<(WireValue, bool)> {
                    if let Some(w) = self.value_of(a) {
                        return Some((w.clone(), self.is_plain(a)));
                    }
                    let di = self.def_inst(a)?;
                    let Op::Const { value, .. } = self.ir.inst(di)?.op else {
                        return None;
                    };
                    let w = match value {
                        ConstValue::I32(x) => WireValue::Int(x),
                        ConstValue::I64(x) => WireValue::Long(x),
                        ConstValue::String(_) | ConstValue::Text(_) => {
                            let units = self.ir.const_string(s, a)?;
                            WireValue::String(units.into_owned().into_boxed_slice())
                        }
                        ConstValue::Class(t) => WireValue::Class(s.type_desc(t).into()),
                        ConstValue::MethodHandle(_) | ConstValue::MethodType(_) => return None,
                    };
                    Some((w, true))
                };
                let Some((first, _)) = ops
                    .iter()
                    .copied()
                    .filter(|&a| a != dst)
                    .find_map(phi_const)
                else {
                    return Ok(());
                };
                let mut plain = true;
                let mut all = true;
                for &a in ops {
                    if a == dst {
                        continue;
                    }
                    match phi_const(a) {
                        Some((w, p)) if same_constant(&w, &first) => {
                            plain &= p;
                        }
                        _ => {
                            all = false;
                            break;
                        }
                    }
                }
                // A phi over one constant is that constant; its uses get a constant of their
                // own when the arguments are distinct instructions, unless every argument is
                // a plain value (§6.2): then the phi is plain too and keeps its reads.
                if all && ops.iter().any(|&a| a != dst) {
                    let desc = value_desc(program, self.ir, dst)
                        .unwrap_or_default()
                        .into_owned();
                    let w = retype(&first, &desc);
                    if plain {
                        self.set_plain(dst);
                    } else if self.has_uses(dst) && !is_reference(&desc) {
                        self.try_fold(
                            dst,
                            w.clone(),
                            FoldKind::Constant,
                            FoldRoot::Other,
                            inst.at,
                            Anchor::BlockStart(inst.block),
                            &desc,
                        )?;
                    }
                    self.set_known(dst, Known::Value(w));
                }
            }
            Op::Unary { dst, op, src } if self.cx.opts.fold_consts => {
                if let Some(w) = self.value_of(src).and_then(|x| types::fold_unary(op, x)) {
                    self.fold_arith(dst, w, inst.at, i)?;
                } else {
                    self.range_unary(i, dst, op, src)?;
                }
            }
            Op::Binary {
                dst,
                op,
                kind,
                lhs,
                rhs,
            } if self.cx.opts.fold_consts => {
                let (Some(l), Some(r)) = (self.value_of(lhs), self.value_of(rhs)) else {
                    return self.range_binary(i, dst, op, kind, lhs, rhs);
                };
                if let Some(w) = types::fold_binary(op, kind, l, r) {
                    self.fold_arith(dst, w, inst.at, i)?;
                }
            }
            Op::Compare { dst, op, lhs, rhs } if self.cx.opts.fold_consts => {
                let (Some(l), Some(r)) = (self.value_of(lhs), self.value_of(rhs)) else {
                    return self.range_compare(i, dst, op, lhs, rhs);
                };
                if let Some(w) = types::fold_compare(op, l, r) {
                    self.fold_arith(dst, w, inst.at, i)?;
                }
            }
            Op::CheckCast { dst, obj, ty } => {
                // A cast of a constant that provably succeeds is the constant (the cast stays
                // unless the dead-pure sweep removes it).
                if let Some(w) = self.value_of(obj).cloned() {
                    if fits(&w, s.type_desc(ty)) && !is_prim(&w) {
                        self.set_known(dst, Known::Value(w));
                        if self.is_plain(obj) {
                            self.set_plain(dst);
                        }
                        if self.reflected(obj) {
                            self.set_reflected(dst);
                        }
                    }
                }
                if let Some(&n) = self.lengths.get(&obj) {
                    self.lengths.insert(dst, n);
                }
            }
            Op::NewArray { dst, len, .. } => {
                // `lengths` keeps no assumption: a length resting on a device range stays
                // unknown.
                if let Some(WireValue::Int(n)) = self.sound_value_of(len) {
                    if *n >= 0 {
                        self.lengths.insert(dst, *n);
                    }
                }
            }
            Op::FilledNewArray {
                dst: Some(dst),
                elems,
                ..
            } => {
                let n = i32::try_from(elems.len()).unwrap_or(i32::MAX);
                self.lengths.insert(dst, n);
            }
            Op::ArrayLength { dst, array } => {
                let n = match self.known.get(array.index()) {
                    Some(Some(Known::Table(t))) => array_len(t.value),
                    _ => self.lengths.get(&array).copied(),
                };
                if let Some(n) = n {
                    if self.cx.opts.fold_consts {
                        self.fold_arith(dst, WireValue::Int(n), inst.at, i)?;
                    }
                }
            }
            Op::ArrayGet {
                dst, array, index, ..
            } => self.visit_aget(i, dst, array, index, fuel)?,
            Op::StaticGet {
                dst,
                field: dexrs_ir::FieldTarget::Field(field),
                ..
            } => self.visit_sget(i, dst, field)?,
            Op::InstanceGet { dst, field, .. } => {
                let Some((class, idx)) = program.resolve_field_def(field) else {
                    return Ok(());
                };
                let Some(fd) = program
                    .get_class_by_id(class)
                    .and_then(|c| c.fields.get(idx))
                else {
                    return Ok(());
                };
                if fd.is_static {
                    return Ok(());
                }
                if let Some(units) = self.cx.facts.instance_string(fd.id) {
                    // A plain value (§6.2): known, never a replacement; the read stays.
                    self.set_known(dst, Known::Value(WireValue::String(units.into())));
                    self.set_plain(dst);
                }
            }
            Op::Invoke { .. } => self.visit_invoke(i, fuel)?,
            _ => {}
        }
        Ok(())
    }

    /// An arithmetic or conversion result `w` of instruction `i` (`fold-consts`).
    pub(super) fn fold_arith(
        &mut self,
        dst: ValueId,
        w: WireValue,
        at: CodeUnit,
        i: InstId,
    ) -> EvalResult<()> {
        if self.has_uses(dst) {
            let desc = value_desc(self.cx.program, self.ir, dst)
                .unwrap_or_default()
                .into_owned();
            let w = retype(&w, &desc);
            self.try_fold(
                dst,
                w,
                FoldKind::Constant,
                FoldRoot::Other,
                at,
                Anchor::After(i),
                &desc,
            )?;
        }
        self.set_known(dst, Known::Value(w));
        Ok(())
    }

    /// `aget`: an element of a static table (§4.4), of a local array (§5.5), or of an array
    /// the method builds through calls (replayed, slice.rs).
    fn visit_aget(
        &mut self,
        i: InstId,
        dst: ValueId,
        array: ValueId,
        index: ValueId,
        fuel: &mut Fuel,
    ) -> EvalResult<()> {
        let Some(at) = self.ir.inst(i).map(|x| x.at) else {
            return Ok(());
        };
        let k = match self.value_of(index) {
            Some(WireValue::Int(k)) => Some(*k),
            _ => None,
        };
        let desc = value_desc(self.cx.program, self.ir, dst)
            .unwrap_or_default()
            .into_owned();
        if let (Some(Some(Known::Table(t))), Some(k)) = (self.known.get(array.index()).cloned(), k)
        {
            let mut path = t.path.clone();
            path.push(k);
            // A nested array of the table is the facts' own value too, borrowed.
            if let Some(inner @ WireValue::Array(_)) = nested(t.value, k) {
                let inner = TableRef {
                    field: t.field,
                    member: t.member.clone(),
                    root: t.root,
                    value: inner,
                    path,
                };
                self.set_known(dst, Known::Table(Rc::new(inner)));
                return Ok(());
            }
            let Some(elem) = element(t.value, k) else {
                return Ok(());
            };
            let w = retype(&elem, &desc);
            if self.has_uses(dst) {
                let root = FoldRoot::StaticElement {
                    field: t.member.clone(),
                    indices: path,
                };
                self.try_fold(
                    dst,
                    w.clone(),
                    FoldKind::Constant,
                    root,
                    at,
                    Anchor::After(i),
                    &desc,
                )?;
            }
            if is_immutable_type(&desc) {
                self.set_known(dst, Known::Value(w));
            }
            return Ok(());
        }
        // An element read of one of the class's own static arrays in its `<clinit>` that the
        // facts recorded (§4.6): the value the simulation held at this read, whether or not
        // they recorded the read of the static itself.
        if let Some(e) = self.clinit_read_at(i, at) {
            if !matches!(e, WireValue::Array(_)) && self.reads_own_static(array) {
                if let Some(rule) = self.cx.facts.clinit_read_trust(self.ir.method, at) {
                    self.trust_read(rule);
                }
                let w = retype(e, &desc);
                if self.has_uses(dst) {
                    self.try_fold(
                        dst,
                        w.clone(),
                        FoldKind::Constant,
                        FoldRoot::Other,
                        at,
                        Anchor::After(i),
                        &desc,
                    )?;
                }
                if is_immutable_type(&desc) {
                    self.set_known(dst, Known::Value(w));
                }
                return Ok(());
            }
        }
        if let (Some(&(read, w)), Some(k)) = (self.clinit_arrays.get(&array), k) {
            // An element of the class's own static array in its `<clinit>` (§4.6): the value
            // the simulation held at this read, or the array as it was at the static's read
            // when nothing between the two can write it.
            let elem = match self.clinit_read_at(i, at) {
                Some(e) if !matches!(e, WireValue::Array(_)) => Some(e.clone()),
                _ => {
                    if self.unwritten_between(read, i) {
                        element(w, k)
                    } else {
                        None
                    }
                }
            };
            if let Some(elem) = elem.filter(|e| !matches!(e, WireValue::Array(_))) {
                let w = retype(&elem, &desc);
                if self.has_uses(dst) {
                    self.try_fold(
                        dst,
                        w.clone(),
                        FoldKind::Constant,
                        FoldRoot::Other,
                        at,
                        Anchor::After(i),
                        &desc,
                    )?;
                }
                if is_immutable_type(&desc) {
                    self.set_known(dst, Known::Value(w));
                }
            }
            return Ok(());
        }
        // An out-param decoder's array (§10.1): what its single writer stored.
        if self.has_uses(dst) && self.out_param_read(i, dst, array, k, &desc, fuel)? {
            return Ok(());
        }
        if !self.has_uses(dst) || !is_immutable_type(&desc) {
            return Ok(());
        }
        if let Some(k) = k {
            let max = self.cx.opts.max_elements();
            let ka = self.local_array(array, i, max, fuel);
            if fuel.is_exhausted() {
                return Err(Refusal::budget());
            }
            if let Some(ka) = ka {
                if let Some(elem) = element(&ka.value, k) {
                    let w = retype(&elem, &desc);
                    self.try_fold(
                        dst,
                        w.clone(),
                        FoldKind::Constant,
                        FoldRoot::Other,
                        at,
                        Anchor::After(i),
                        &desc,
                    )?;
                    self.set_known(dst, Known::Value(w));
                }
                return Ok(());
            }
        }
        if self.replayable_operand(array) {
            self.replay_value(i, dst, &desc, fuel)?;
        }
        Ok(())
    }

    /// `sget`: a program static's recorded value (§4.6), a table (§4.4), the value the
    /// `<clinit>` simulation held at this read of the class's own static (§4.6, in-`<clinit>`
    /// reads), or a primitive `TYPE` field of a box class. Every one is a plain value (§6.2):
    /// known to what is computed from it, never a replacement itself (`R` fields, `TAG`
    /// fields and opaque blobs keep their names).
    fn visit_sget(
        &mut self,
        i: InstId,
        dst: ValueId,
        field: dexrs_model::FieldId,
    ) -> EvalResult<()> {
        let program = self.cx.program;
        let s = program.symbols();
        let Some(at) = self.ir.inst(i).map(|x| x.at) else {
            return Ok(());
        };
        let (class, idx) = match program.resolve_field(field) {
            Resolution::Defined { class, def }
            | Resolution::DefinedInSuper {
                found: class, def, ..
            } => (class, def),
            Resolution::External {
                kind: dexrs_model::ExternalKind::Framework,
            } => {
                if let Some(c) = crate::reflect::primitive_type_field(program, field) {
                    self.set_known(dst, Known::Value(WireValue::Class(c.desc)));
                    self.set_plain(dst);
                }
                return Ok(());
            }
            _ => return Ok(()),
        };
        let Some(cd) = program.get_class_by_id(class) else {
            return Ok(());
        };
        let Some(fd) = cd.fields.get(idx) else {
            return Ok(());
        };
        if !fd.is_static || program.role(cd.dex) != Role::Primary {
            return Ok(());
        }
        let Some(sym) = s.get_field(fd.id) else {
            return Ok(());
        };
        let desc = s.type_desc(sym.ty).to_owned();
        let facts: &'a EvalFacts = self.cx.facts;
        let Some(w) = facts.static_value(fd.id, self.ir.method) else {
            // Inside the class's own `<clinit>`: the value the simulation held here.
            let own_clinit = self.is_own_clinit(cd.ty);
            if let Some(w) = self.clinit_read_at(i, at) {
                if let Some(rule) = facts.clinit_read_trust(self.ir.method, at) {
                    self.trust_read(rule);
                }
                match w {
                    WireValue::Array(_) => {
                        // The array as it is at this read: its length cannot change, and an
                        // element read folds from it only where nothing between can write it
                        // (`visit_aget`); otherwise the simulation's value at the element read.
                        if let Some(n) = array_len(w) {
                            self.lengths.insert(dst, n);
                        }
                        self.clinit_arrays.insert(dst, (i, w));
                    }
                    _ if is_immutable_type(&desc) => {
                        self.set_known(dst, Known::Value(retype(w, &desc)));
                        self.set_plain(dst);
                    }
                    _ => {}
                }
                return Ok(());
            }
            // Inside the class's own `<clinit>` the facts decide per instruction (§4.6): a
            // read they did not record is no refusal of a fold.
            if self.has_uses(dst) && !own_clinit {
                let reason = if facts.static_fact(fd.id).is_some() {
                    Reason::ClinitOrder
                } else {
                    Reason::Mutable
                };
                self.refuse(Refusal::new(reason, "static read"))?;
            }
            return Ok(());
        };
        if let Some(rule) = facts.read_trust(fd.id, self.ir.method) {
            self.trust_read(rule);
        }
        if let WireValue::Array(_) = w {
            let member = MemberRef::new(
                s.type_desc(cd.ty),
                s.get_string(sym.name).unwrap_or(""),
                s.type_desc(sym.ty),
            );
            // The facts' array itself, borrowed: no site copies it (§4.4).
            let t = TableRef {
                field: fd.id,
                member,
                root: w,
                value: w,
                path: Vec::new(),
            };
            self.set_known(dst, Known::Table(Rc::new(t)));
            self.set_plain(dst);
            return Ok(());
        }
        if is_immutable_type(&desc) {
            self.set_known(dst, Known::Value(retype(w, &desc)));
            self.set_plain(dst);
        }
        Ok(())
    }

    /// The value the `<clinit>` simulation held at the read at `at` of the method (§4.6),
    /// `None` for an instruction an inlined wrapper's body brought (§9), whose `at` is its
    /// call's and says nothing of the read.
    fn clinit_read_at(&self, i: InstId, at: CodeUnit) -> Option<&'a WireValue> {
        if self.inlined_insts.contains(&i) {
            return None;
        }
        self.cx.facts.clinit_read(self.ir.method, at)
    }

    /// Whether the method is the `<clinit>` of class `ty`.
    fn is_own_clinit(&self, ty: dexrs_model::TypeId) -> bool {
        let s = self.cx.program.symbols();
        s.get_method(self.ir.method)
            .is_some_and(|m| m.class == ty && s.get_string(m.name) == Some("<clinit>"))
    }

    /// Whether array value `v` (through casts) is read from a static field of the method's
    /// own class, or allocated locally in the method's own `<clinit>` (when stored into one of
    /// its own statics and proved by the `<clinit>` simulation).
    fn reads_own_static(&self, v: ValueId) -> bool {
        let program = self.cx.program;
        let own_clinit = self.own_class.is_some_and(|ty| self.is_own_clinit(ty));
        let mut cur = v;
        for _ in 0..64 {
            let Some(i) = self.def_inst(cur) else {
                return false;
            };
            match self.ir.inst(i).map(|x| x.op) {
                Some(Op::CheckCast { obj, .. }) => cur = obj,
                Some(Op::StaticGet { field, .. }) => {
                    return field
                        .field()
                        .and_then(|field| program.resolve_field_def(field))
                        .and_then(|(c, _)| program.get_class_by_id(c))
                        .is_some_and(|cd| self.is_own_clinit(cd.ty));
                }
                Some(Op::NewArray { .. } | Op::FilledNewArray { .. }) => return own_clinit,
                _ => return false,
            }
        }
        false
    }

    /// Whether instruction `b` follows `a` in `a`'s block with nothing between them that may
    /// write memory (a store, `fill-array-data` or a call).
    fn unwritten_between(&self, a: InstId, b: InstId) -> bool {
        let (Some((ab, ai)), Some((bb, bi))) = (self.flow.position(a), self.flow.position(b))
        else {
            return false;
        };
        if ab != bb || bi <= ai {
            return false;
        }
        let Some(block) = self.ir.block(ab) else {
            return false;
        };
        self.tick(bi - ai);
        block.insts.get(ai + 1..bi).is_some_and(|between| {
            between.iter().all(|&x| {
                !matches!(
                    self.ir.inst(x).map(|y| y.op),
                    Some(
                        Op::ArrayPut { .. }
                            | Op::FillArrayData { .. }
                            | Op::Invoke { .. }
                            | Op::StaticPut { .. }
                            | Op::InstancePut { .. }
                    ) | None
                )
            })
        })
    }

    /// Whether `v` is an unknown reference that an instruction the replay can run defines
    /// (an object the method builds itself).
    pub(super) fn replayable_operand(&self, v: ValueId) -> bool {
        if self.known.get(v.index()).is_some_and(Option::is_some) {
            return false;
        }
        let Some(d) = self.def_inst(v) else {
            return false;
        };
        let desc = value_desc(self.cx.program, self.ir, v).unwrap_or_default();
        is_reference(&desc)
            && self
                .ir
                .inst(d)
                .is_some_and(|x| super::slice::replayable(&x.op))
    }

    /// A call: a builder observer (§5.4), a `String` constructor whose object folds, or a
    /// root call of a program method or JDK member (§5.3), replayed when its operands are
    /// objects the method builds.
    fn visit_invoke(&mut self, i: InstId, fuel: &mut Fuel) -> EvalResult<()> {
        let program = self.cx.program;
        let s = program.symbols();
        let Some(inst) = self.ir.inst(i).copied() else {
            return Ok(());
        };
        let Op::Invoke {
            dst,
            kind,
            target: InvokeTarget::Method(m),
            args,
        } = inst.op
        else {
            return Ok(());
        };
        if matches!(kind, InvokeKind::Polymorphic | InvokeKind::Custom) {
            return Ok(());
        }
        let Some(sym) = s.get_method(m) else {
            return Ok(());
        };
        let class = s.type_desc(sym.class);
        let name = s.get_string(sym.name).unwrap_or("");
        let Some((params, ret)) = method_types(s, m) else {
            return Ok(());
        };
        let ops: Vec<ValueId> = self.ir.operands_of(args).to_vec();
        let instance = kind != InvokeKind::Static;
        if ops.len() != params.len() + usize::from(instance) {
            return Ok(());
        }
        let program_callee = program_method(program, m, kind).is_some();
        if program_callee && !self.cx.opts.fold_helper_calls {
            return Ok(());
        }
        if name == "<init>" {
            if class == STRING && kind == InvokeKind::Direct {
                self.fold_constructed_string(i, &ops, fuel)?;
            }
            return Ok(());
        }
        let live = dst.is_some_and(|d| self.has_uses(d));
        if live && BUILDERS.contains(&class) && BUILDER_OBSERVERS.contains(&name) {
            let Some(d) = dst else { return Ok(()) };
            let known = &self.known;
            let taint = &self.taint;
            // A value resting on a device range is no constant to a builder replay (§11.1).
            let known_fn = |v: ValueId| match known.get(v.index()) {
                Some(Some(Known::Value(w))) if taint.get(v.index()).is_none_or(Option::is_none) => {
                    Some(w.clone())
                }
                _ => None,
            };
            match crate::replay::replay_builder(&mut self.ev, &self.flow, i, &known_fn, fuel) {
                Ok(w) => {
                    self.try_fold(
                        d,
                        w.clone(),
                        FoldKind::Builder,
                        FoldRoot::Other,
                        inst.at,
                        Anchor::After(i),
                        ret,
                    )?;
                    if is_immutable_type(ret) {
                        self.set_known(d, Known::Value(w));
                    }
                }
                Err(r)
                    if r.reason == Reason::Unmodelled
                        && r.detail == "builder from another call"
                        && is_immutable_type(ret)
                        && ops.iter().any(|&a| self.replayable_operand(a)) =>
                {
                    // A builder returned by a pure helper call (e.g. `decrypt(...).toString()`)
                    // is not rooted at a local `new StringBuilder`, so `replay_builder`
                    // refuses it; fall back to the general object-slice replay (§5.4).
                    return self.replay_value(i, d, ret, fuel);
                }
                Err(r) => self.refuse(r)?,
            }
            return Ok(());
        }
        // A static table operand: a copy would not be the array the callee's own read of the
        // static gives (`a == TABLE`), so such a call is replayed, sharing the facts' table
        // (imported once per evaluation and charged then). A call that is not replayed costs
        // nothing, whatever the table's size: no argument is built.
        let table_arg = ops.iter().any(|a| {
            matches!(self.known.get(a.index()), Some(Some(Known::Table(_))))
                || self.foreign_arrays.contains(a)
        });
        if table_arg {
            if let Some(d) = dst.filter(|_| live && ret != "V" && is_immutable_type(ret)) {
                return self.replay_value(i, d, ret, fuel);
            }
            return Ok(());
        }
        // The root call: constants, known local arrays and opaque values.
        let mut call_args: Vec<CallArg> = Vec::with_capacity(ops.len());
        let mut wire: Vec<WireValue> = Vec::with_capacity(ops.len());
        let mut writable: Vec<bool> = Vec::with_capacity(ops.len());
        let mut has_object = false;
        let mut arrays: Vec<(InstId, u16)> = Vec::new();
        for (k, &a) in ops.iter().enumerate() {
            let pdesc = if instance && k == 0 {
                class
            } else {
                params.get(k - usize::from(instance)).copied().unwrap_or("")
            };
            if is_reference(pdesc) {
                if let Some(j) = ops.get(..k).and_then(|e| e.iter().position(|&b| b == a)) {
                    let Ok(slot) = u16::try_from(j) else {
                        return Ok(());
                    };
                    call_args.push(CallArg::same_as(slot));
                    wire.push(
                        wire.get(j)
                            .cloned()
                            .unwrap_or(WireValue::Null(pdesc.into())),
                    );
                    writable.push(writable.get(j).copied().unwrap_or(false));
                    continue;
                }
            }
            match self.known.get(a.index()).cloned().flatten() {
                Some(Known::Value(w)) => {
                    let w = retype(&w, pdesc);
                    call_args.push(CallArg::new(w.clone()));
                    wire.push(w);
                    writable.push(false);
                }
                // Handled above: never a root call's argument.
                Some(Known::Table(_)) => return Ok(()),
                None => {
                    let mut arg = None;
                    if pdesc.starts_with('[') {
                        let max = self.cx.opts.max_elements();
                        let ka = self.local_array(a, i, max, fuel);
                        if fuel.is_exhausted() {
                            return Err(Refusal::budget());
                        }
                        if let Some(ka) = ka {
                            // One array in two positions (a value and its cast) is passed
                            // once, as the evaluator must see one object.
                            if let Some(&(_, j)) = arrays.iter().find(|(d, _)| *d == ka.def) {
                                call_args.push(CallArg::same_as(j));
                                wire.push(
                                    wire.get(usize::from(j))
                                        .cloned()
                                        .unwrap_or(WireValue::Null(pdesc.into())),
                                );
                                writable
                                    .push(writable.get(usize::from(j)).copied().unwrap_or(false));
                                continue;
                            }
                            if let Ok(slot) = u16::try_from(k) {
                                arrays.push((ka.def, slot));
                            }
                            let w = !self.used_after(&ka.aliases, i, None);
                            arg = Some((ka.value, w));
                        }
                    }
                    if let Some((value, w)) = arg {
                        call_args.push(CallArg::array(value.clone(), w));
                        wire.push(value);
                        writable.push(w);
                    } else {
                        has_object |= self.replayable_operand(a);
                        call_args.push(CallArg::opaque(pdesc));
                        wire.push(WireValue::Unknown {
                            ty: pdesc.into(),
                            receiver: false,
                        });
                        writable.push(false);
                    }
                }
            }
        }
        let call = RootCall {
            site: self.ir.method,
            kind,
            method: m,
            args: call_args,
        };
        let out = self.ev.call(&call, fuel);
        // A device- or clock-dependent getter (§11.1): its range, which the knowledge pass
        // carries through the caller's arithmetic; never a refusal.
        if let Some(r) = out.range {
            if let Some(d) = dst {
                self.range_result(i, d, r, true)?;
            }
            return Ok(());
        }
        // A call declared to return `Object` or `CharSequence` is left to the fold boundary
        // (`fold-object-invokes` and the uses, §6.2); another reference type has no value
        // form.
        let ret_ok = !is_reference(ret)
            || is_immutable_type(ret)
            || ret.starts_with('[')
            || is_declared_object(ret);
        match out.result {
            Err(r) if r.reason == Reason::Budget => Err(r),
            Err(r) => {
                if r.reason == Reason::Throws {
                    self.threw.insert(i);
                }
                // A value computed from objects the method builds: replayed. A reflective
                // call declared to return `Object` (`Method.invoke`) is replayed too: its
                // value may be a string or a box its uses cast it to (§8.1, §6.2's
                // `fold-object-invokes`).
                let replayable_ret =
                    is_immutable_type(ret) || (is_declared_object(ret) && reflective(class, name));
                if live && has_object && ret != "V" && replayable_ret {
                    if let Some(d) = dst {
                        return self.replay_value(i, d, ret, fuel);
                    }
                }
                if live || dst.is_none() {
                    self.refuse(r)?;
                }
                Ok(())
            }
            Ok(returned) => {
                let effects = out.effects;
                for &slot in &effects.receivers {
                    if let Some(WireValue::Unknown { receiver, .. }) =
                        wire.get_mut(usize::from(slot))
                    {
                        *receiver = true;
                    }
                }
                let receivers: Vec<ValueId> = effects
                    .receivers
                    .iter()
                    .filter_map(|&k| ops.get(usize::from(k)).copied())
                    .collect();
                let writes_ok = effects
                    .written_args
                    .iter()
                    .all(|&k| writable.get(usize::from(k)).copied().unwrap_or(false));
                self.calls.insert(
                    i,
                    CallEval {
                        effects,
                        writes_ok,
                        receivers,
                        objects: super::SliceObjects::default(),
                        constructs: None,
                    },
                );
                let Some(d) = dst.filter(|_| live) else {
                    return Ok(());
                };
                match returned {
                    Returned::Value { value, provenance } => {
                        let fresh = match provenance {
                            Provenance::NotArray | Provenance::Fresh => true,
                            Provenance::Arg(k) => {
                                writable.get(usize::from(k)).copied().unwrap_or(false)
                            }
                            Provenance::Foreign => false,
                        };
                        if !ret_ok {
                            return self
                                .refuse(Refusal::new(Reason::Unrepresentable, "call result type"));
                        }
                        if !fresh {
                            if matches!(provenance, Provenance::Foreign)
                                && matches!(value, WireValue::Array(_))
                            {
                                self.foreign_arrays.insert(d);
                            }
                            return self
                                .refuse(Refusal::new(Reason::Unrepresentable, "array result"));
                        }
                        let root = if instance {
                            let mut rest = wire;
                            let recv = (!rest.is_empty()).then(|| rest.remove(0));
                            FoldRoot::Call {
                                class: class.into(),
                                name: name.into(),
                                descriptor: s.proto_descriptor(sym.proto).into(),
                                receiver: recv,
                                args: rest,
                            }
                        } else {
                            FoldRoot::Call {
                                class: class.into(),
                                name: name.into(),
                                descriptor: s.proto_descriptor(sym.proto).into(),
                                receiver: None,
                                args: wire,
                            }
                        };
                        // A root whose operand is a JDK object (a box's `valueOf` recipe) has no
                        // form a probe takes: such a fold is covered by execution equivalence.
                        let object_operand = match &root {
                            FoldRoot::Call { receiver, args, .. } => receiver
                                .iter()
                                .chain(args)
                                .any(|w| matches!(w, WireValue::Object { .. })),
                            _ => false,
                        };
                        let root = if root.check().is_ok() && !object_operand {
                            root
                        } else {
                            FoldRoot::Other
                        };
                        let kind =
                            if reflective(class, name) || ops.iter().any(|&a| self.reflected(a)) {
                                self.set_reflected(d);
                                FoldKind::ReflectiveChain
                            } else if program_callee {
                                FoldKind::HelperCall
                            } else {
                                FoldKind::JdkCall
                            };
                        self.try_fold(
                            d,
                            value.clone(),
                            kind,
                            root,
                            inst.at,
                            Anchor::After(i),
                            ret,
                        )?;
                        // Strings, class literals, boxes and primitives are immutable; an array is
                        // known only where §5.5 proves its contents.
                        if !matches!(value, WireValue::Array(_) | WireValue::Unknown { .. }) {
                            self.set_known(d, Known::Value(value));
                        }
                        Ok(())
                    }
                    Returned::Unrepresentable => {
                        self.refuse(Refusal::new(Reason::Unrepresentable, "call result"))
                    }
                    Returned::Void => Ok(()),
                }
            }
        }
    }

    /// `new String(..)`: the object folds to the string its constructor makes, replayed with
    /// the instructions that build its arguments (slice.rs). Every other use of the object
    /// comes after the constructor.
    fn fold_constructed_string(
        &mut self,
        i: InstId,
        ops: &[ValueId],
        fuel: &mut Fuel,
    ) -> EvalResult<()> {
        let Some(&recv) = ops.first() else {
            return Ok(());
        };
        let Some(n) = self.def_inst(recv) else {
            return Ok(());
        };
        if !matches!(self.ir.inst(n).map(|x| x.op), Some(Op::NewInstance { .. })) {
            return Ok(());
        }
        let mut live = false;
        for u in self.uses.get(recv.index()).cloned().unwrap_or_default() {
            match u {
                UseSite::Inst(x) if x == i => {}
                UseSite::Inst(x) => {
                    if !self.flow.dominates(i, x) {
                        return Ok(());
                    }
                    live = true;
                }
                UseSite::Term(b) => {
                    let Some((ib, _)) = self.flow.position(i) else {
                        return Ok(());
                    };
                    if ib != b && !self.flow.block_dominates_normally(ib, b) {
                        return Ok(());
                    }
                    live = true;
                }
            }
        }
        if !live {
            return Ok(());
        }
        let Some(at) = self.ir.inst(i).map(|x| x.at) else {
            return Ok(());
        };
        match self.replay(i, recv, STRING, fuel)? {
            Ok(r) => {
                self.record_steps(&r.steps, &r.casts);
                if let Some(w) = r.value {
                    let mut eval = r.eval;
                    eval.constructs = Some(n);
                    self.calls.insert(i, eval);
                    self.try_fold(
                        recv,
                        w.clone(),
                        FoldKind::JdkCall,
                        FoldRoot::Other,
                        at,
                        Anchor::After(i),
                        STRING,
                    )?;
                    // The constructor itself keeps its receiver.
                    if let Some(f) = self.folds.get_mut(&recv) {
                        f.except = Some(i);
                    }
                    self.set_known(recv, Known::Value(w));
                }
            }
            Err(r) => self.refuse(r)?,
        }
        Ok(())
    }

    /// Folds the value of `p` (`dst`, of type `desc`) by replaying the instructions it depends
    /// on (slice.rs).
    pub(super) fn replay_value(
        &mut self,
        p: InstId,
        dst: ValueId,
        desc: &str,
        fuel: &mut Fuel,
    ) -> EvalResult<()> {
        let Some(inst) = self.ir.inst(p).copied() else {
            return Ok(());
        };
        match self.replay(p, dst, desc, fuel)? {
            Ok(r) => {
                self.record_steps(&r.steps, &r.casts);
                let Some(w) = r.value else {
                    return Ok(());
                };
                if r.reflective {
                    self.set_reflected(dst);
                }
                let kind = match inst.op {
                    _ if r.reflective => FoldKind::ReflectiveChain,
                    Op::Invoke { target, kind, .. } => {
                        let s = self.cx.program.symbols();
                        let named = target
                            .method()
                            .and_then(|m| s.get_method(m))
                            .map(|m| (s.type_desc(m.class), s.get_string(m.name).unwrap_or("")));
                        let program_callee = target
                            .method()
                            .is_some_and(|m| program_method(self.cx.program, m, kind).is_some());
                        if named.is_some_and(|(c, n)| reflective(c, n)) {
                            FoldKind::ReflectiveChain
                        } else if program_callee {
                            FoldKind::HelperCall
                        } else {
                            FoldKind::JdkCall
                        }
                    }
                    Op::ArrayGet { .. } if r.out_param => FoldKind::OutParam,
                    _ => FoldKind::Constant,
                };
                if matches!(inst.op, Op::Invoke { .. }) {
                    self.calls.insert(p, r.eval);
                }
                self.try_fold(
                    dst,
                    w.clone(),
                    kind,
                    FoldRoot::Other,
                    inst.at,
                    Anchor::After(p),
                    desc,
                )?;
                // Known when the value cannot change: a primitive, a string, a class or a box,
                // whatever the declared type (an `Object` a reflective call returned).
                if is_immutable_type(desc) || immutable_value(&w) {
                    self.set_known(dst, Known::Value(w));
                }
                Ok(())
            }
            Err(r) => self.refuse(r),
        }
    }

    /// Records what a replay proved of the calls and casts of its slice (`Replayed::steps`,
    /// `Replayed::casts`), for those the evaluator has not judged yet: each ran to normal
    /// completion on the values it has on every execution (§5.4).
    fn record_steps(&mut self, steps: &[(InstId, CallEval)], casts: &[InstId]) {
        for (x, e) in steps {
            self.calls.entry(*x).or_insert_with(|| e.clone());
        }
        self.proven_casts.extend(casts.iter().copied());
    }

    /// The fold boundary (§6.1, §6.3, §6.4): records the fold of `v` to `w` when `w` is
    /// representable, fits every use, cannot be told apart by identity in the method, and is
    /// not a decoy name; otherwise counts the refusal.
    #[allow(clippy::too_many_arguments, reason = "one fold's facts")]
    pub(super) fn try_fold(
        &mut self,
        v: ValueId,
        w: WireValue,
        kind: FoldKind,
        root: FoldRoot,
        at: CodeUnit,
        anchor: Anchor,
        desc: &str,
    ) -> EvalResult<()> {
        if !materialisable(&w) || w.check().is_err() || !self.interned(&w) {
            return self.refuse(Refusal::new(Reason::Unrepresentable, "fold value"));
        }
        if matches!(w, WireValue::Array(_)) && array_fold_elements(&w) > MAX_FOLD_ARRAY_ELEMS {
            return self.refuse(Refusal::new(Reason::Size, "folded array size"));
        }
        if matches!(w, WireValue::Array(_)) && self.anchor_has_catches(anchor) {
            // An array literal can throw: it is not inserted where a throwing instruction
            // would share a block with the one the try range already splits off.
            return self.refuse(Refusal::new(
                Reason::Unrepresentable,
                "array in a try range",
            ));
        }
        if let Anchor::BlockStart(b) = anchor {
            if self.anchor_has_catches(anchor) {
                // A phi's value is part of its block's entry state, which the block's catch
                // edges carry to its handlers; a constant placed in the block is not
                // (`docs/IR.md` §2).
                return self.refuse(Refusal::new(Reason::Unrepresentable, "phi of a try block"));
            }
            if self.covers_no_code(b) {
                // A block that covers no code (a handler entry of phis and `Exception`) may
                // share its start with the block it falls through to; a constant would make it
                // cover code at that start (`ir::verify` invariant 7). The phi stays known, so
                // what is computed from it still folds.
                return self.refuse(Refusal::new(
                    Reason::Unrepresentable,
                    "phi of a block without code",
                ));
            }
        }
        let declared_object = is_declared_object(desc);
        if declared_object {
            if !self.cx.opts.fold_object_invokes || !self.uses_accept(v, &w) {
                return self.refuse(Refusal::new(Reason::Unrepresentable, "object result"));
            }
        } else if !fits(&w, desc) {
            return self.refuse(Refusal::new(Reason::Unrepresentable, "fold type"));
        }
        if matches!(w, WireValue::String(_)) && self.identity_observed(v) {
            return self.refuse(Refusal::new(Reason::Identity, "identity observed"));
        }
        if self.decoy(v, &w) {
            self.record.refuse("decoy");
            return Ok(());
        }
        // A value computed from a device range under its assumption (§11.1): an assumption
        // fold, its record naming the ranges.
        let (kind, assumption) = match self.pending_ranges {
            Some(s) if !s.is_empty() => (FoldKind::Assumption, Some(s.text().into_boxed_str())),
            _ => (kind, None),
        };
        self.folds.insert(
            v,
            Folded {
                value: w,
                kind,
                root,
                at,
                anchor,
                except: None,
                assumption,
            },
        );
        Ok(())
    }

    /// Whether every type a constant of `w` needs has a `TypeId`.
    pub(super) fn interned(&self, w: &WireValue) -> bool {
        let s = self.cx.program.symbols();
        match w {
            WireValue::Class(d) => s.lookup_type(d).is_some(),
            WireValue::Array(a) => {
                s.lookup_type(&a.descriptor()).is_some()
                    && match a {
                        WireArray::Ref { items, .. } => items.iter().all(|i| self.interned(i)),
                        _ => true,
                    }
            }
            _ => true,
        }
    }

    /// Whether the block an anchor puts a constant in has catch edges.
    pub(super) fn anchor_has_catches(&self, anchor: Anchor) -> bool {
        let b = match anchor {
            Anchor::After(i) => self.ir.inst(i).map(|x| x.block),
            Anchor::BlockStart(b) => Some(b),
        };
        b.and_then(|b| self.ir.block(b))
            .is_some_and(|blk| !blk.catches.is_empty())
    }

    /// Whether block `b` covers no code: it holds nothing but phis and `Exception`, and its
    /// terminator has no position (`docs/IR.md`, `verify` invariant 7).
    fn covers_no_code(&self, b: dexrs_ir::BlockId) -> bool {
        self.ir.block(b).is_some_and(|blk| {
            blk.term_at.is_none()
                && blk.insts.iter().all(|&i| {
                    self.ir
                        .inst(i)
                        .is_some_and(|x| x.op.is_phi() || x.op.is_exception())
                })
        })
    }

    /// Whether every use of `v` takes a value of `w`'s kind: a `check-cast` it passes, an
    /// argument or receiver position of a type it fits, or a return of a type it fits (a call
    /// declared to return `Object` or `CharSequence`, §6.2).
    fn uses_accept(&self, v: ValueId, w: &WireValue) -> bool {
        let program = self.cx.program;
        let s = program.symbols();
        let ret = method_types(s, self.ir.method).map_or("V", |(_, r)| r);
        self.tick(self.uses.get(v.index()).map_or(1, |l| l.len() + 1));
        self.uses.get(v.index()).is_some_and(|list| {
            list.iter().all(|u| match *u {
                UseSite::Term(b) => {
                    matches!(
                        self.ir.block(b).map(|x| x.term),
                        Some(Terminator::Return(Some(_)))
                    ) && fits(w, ret)
                }
                UseSite::Inst(x) => match self.ir.inst(x).map(|i| i.op) {
                    Some(Op::CheckCast { ty, .. }) => fits(w, s.type_desc(ty)),
                    Some(Op::Invoke {
                        kind, target, args, ..
                    }) => {
                        let Some(m) = target.method() else {
                            return false;
                        };
                        let Some((params, _)) = method_types(s, m) else {
                            return false;
                        };
                        let instance = kind != InvokeKind::Static;
                        let class = s.get_method(m).map_or("", |x| s.type_desc(x.class));
                        self.ir.operands_of(args).iter().enumerate().all(|(k, &a)| {
                            if a != v {
                                return true;
                            }
                            let pd = if instance && k == 0 {
                                class
                            } else {
                                params.get(k - usize::from(instance)).copied().unwrap_or("")
                            };
                            fits(w, pd)
                        })
                    }
                    _ => false,
                },
            })
        })
    }

    /// Whether the method can tell a folded string's identity from the original's (§6.4):
    /// the value, through phis and casts, reaches a reference comparison with something
    /// other than `null`, a `monitor-enter`, `System.identityHashCode`, or a member of
    /// `IdentityHashMap`, `WeakHashMap` or `java.lang.ref`.
    pub(super) fn identity_observed(&self, v: ValueId) -> bool {
        let s = self.cx.program.symbols();
        let mut seen = BTreeSet::new();
        let mut work = vec![v];
        while let Some(x) = work.pop() {
            if !seen.insert(x) || seen.len() > 4096 {
                if seen.len() > 4096 {
                    return true;
                }
                continue;
            }
            let list = self.uses.get(x.index()).map_or(&[][..], Vec::as_slice);
            self.tick(list.len() + 1);
            for u in list {
                match *u {
                    UseSite::Term(b) => {
                        if let Some(Terminator::If {
                            lhs, rhs: Some(r), ..
                        }) = self.ir.block(b).map(|blk| blk.term)
                        {
                            let other = if lhs == x { r } else { lhs };
                            if !self.is_null_const(other) {
                                return true;
                            }
                        }
                    }
                    UseSite::Inst(i) => match self.ir.inst(i).map(|inst| inst.op) {
                        Some(Op::Phi { dst, .. } | Op::CheckCast { dst, .. }) => work.push(dst),
                        Some(Op::MonitorEnter { .. }) => return true,
                        Some(Op::Invoke { target, .. }) => {
                            let Some(m) = target.method() else { continue };
                            let Some(sym) = s.get_method(m) else { continue };
                            let class = s.type_desc(sym.class);
                            let name = s.get_string(sym.name).unwrap_or("");
                            if (class == "Ljava/lang/System;" && name == "identityHashCode")
                                || class == "Ljava/util/IdentityHashMap;"
                                || class == "Ljava/util/WeakHashMap;"
                                || class.starts_with("Ljava/lang/ref/")
                            {
                                return true;
                            }
                        }
                        _ => {}
                    },
                }
            }
        }
        false
    }

    /// Whether `v` is the constant `null` (a `const 0`).
    fn is_null_const(&self, v: ValueId) -> bool {
        self.def_inst(v)
            .and_then(|i| self.ir.inst(i))
            .is_some_and(|i| {
                matches!(
                    i.op,
                    Op::Const {
                        value: ConstValue::I32(0),
                        ..
                    }
                )
            })
    }

    /// `suppress-decoy-lookups` (§6.1): a proven string with a non-printable code unit that
    /// flows only into reflective name lookups keeps its original expression.
    fn decoy(&self, v: ValueId, w: &WireValue) -> bool {
        if !self.cx.opts.suppress_decoy_lookups {
            return false;
        }
        let Some(units) = string_units(w) else {
            return false;
        };
        if units.iter().all(|&u| printable_unit(u)) {
            return false;
        }
        let s = self.cx.program.symbols();
        let list = self.uses.get(v.index()).map_or(&[][..], Vec::as_slice);
        !list.is_empty()
            && list.iter().all(|u| match *u {
                UseSite::Inst(i) => match self.ir.inst(i).map(|inst| inst.op) {
                    Some(Op::Invoke { target, .. }) => target
                        .method()
                        .and_then(|m| s.get_method(m))
                        .is_some_and(|sym| {
                            let class = s.type_desc(sym.class);
                            let name = s.get_string(sym.name).unwrap_or("");
                            LOOKUPS.contains(&(class, name))
                        }),
                    _ => false,
                },
                UseSite::Term(_) => false,
            })
    }

    /// Whether a value of `values` is used after instruction `at` (later in its block, or in
    /// a block reachable from it), not counting `at` itself or an instruction `removed` marks.
    ///
    /// The uses decide first: one later in `at`'s block is a use after it; the blocks of the
    /// others are then tested together by [`Flow::reaches_any`](crate::Flow::reaches_any),
    /// which answers without a search for blocks that precede `at`'s in topological order (the
    /// stores that built an argument array) and otherwise looks only at the blocks in between,
    /// so that a method with many array-taking calls pays per call for the call's own uses.
    pub(super) fn used_after(
        &self,
        values: &BTreeSet<ValueId>,
        at: InstId,
        removed: Option<&[bool]>,
    ) -> bool {
        let Some((ab, ai)) = self.flow.position(at) else {
            return true;
        };
        let gone = |x: InstId| removed.is_some_and(|r| r.get(x.index()).copied().unwrap_or(false));
        let mut blocks: Vec<dexrs_ir::BlockId> = Vec::new();
        for v in values {
            let list = self.uses.get(v.index()).map_or(&[][..], Vec::as_slice);
            self.tick(list.len() + 1);
            for u in list {
                match *u {
                    UseSite::Inst(x) => {
                        if x == at || gone(x) {
                            continue;
                        }
                        let Some((xb, xi)) = self.flow.position(x) else {
                            return true;
                        };
                        if xb == ab && xi > ai {
                            return true;
                        }
                        blocks.push(xb);
                    }
                    // The terminator of `at`'s own block runs after it.
                    UseSite::Term(b) if b == ab || self.ir.block(b).is_none() => return true,
                    UseSite::Term(b) => blocks.push(b),
                }
            }
        }
        if blocks.is_empty() {
            return false;
        }
        blocks.sort_unstable();
        blocks.dedup();
        let (found, work) = self.flow.reaches_any(ab, &blocks);
        self.tick(usize::try_from(work).unwrap_or(usize::MAX));
        found
    }

    /// Whether a value of `values` is read after instruction `at` by an instruction that
    /// `removed` does not remove, on a path that does not define that value again: the uses
    /// [`used_after`](Self::used_after) finds, less those that only a path re-executing the
    /// value's definition reaches (in a loop's body, a use in a later iteration reads the
    /// object the definition makes afresh, not the one `at` took).
    pub(super) fn used_after_once(
        &self,
        values: &BTreeSet<ValueId>,
        at: InstId,
        removed: Option<&[bool]>,
    ) -> bool {
        if !self.used_after(values, at, removed) {
            return false;
        }
        let Some((ab, ai)) = self.flow.position(at) else {
            return true;
        };
        let gone = |x: InstId| removed.is_some_and(|r| r.get(x.index()).copied().unwrap_or(false));
        let n = self.ir.blocks.len();
        for v in values {
            let Some((db, di)) = self.def_inst(*v).and_then(|d| self.flow.position(d)) else {
                // A parameter or a phi: every path counts.
                if self.used_after(&BTreeSet::from([*v]), at, removed) {
                    return true;
                }
                continue;
            };
            let list = self.uses.get(v.index()).map_or(&[][..], Vec::as_slice);
            let mut targets: BTreeSet<dexrs_ir::BlockId> = BTreeSet::new();
            for u in list {
                match *u {
                    UseSite::Inst(x) => {
                        if x == at || gone(x) {
                            continue;
                        }
                        let Some((xb, xi)) = self.flow.position(x) else {
                            return true;
                        };
                        // Later in `at`'s block, with no definition of the value between.
                        if xb == ab && xi > ai && !(db == ab && di > ai && di < xi) {
                            return true;
                        }
                        targets.insert(xb);
                    }
                    UseSite::Term(b) if b == ab => {
                        if !(db == ab && di > ai) {
                            return true;
                        }
                    }
                    UseSite::Term(b) => {
                        targets.insert(b);
                    }
                }
            }
            if targets.is_empty() {
                continue;
            }
            // A search from `at`'s successors that does not go through the definition's
            // block: entering it runs the definition again (it dominates `at`), unless the
            // use precedes the definition there.
            let mut seen = vec![false; n];
            let mut stack: Vec<dexrs_ir::BlockId> = self
                .ir
                .block(ab)
                .map(|b| b.succs.iter().map(|s| s.block).collect())
                .unwrap_or_default();
            if db == ab && di > ai {
                // The definition follows `at` in its block: every successor path runs it.
                stack.clear();
            }
            let mut work = 0usize;
            while let Some(b) = stack.pop() {
                let Some(f) = seen.get_mut(b.index()) else {
                    continue;
                };
                if *f {
                    continue;
                }
                *f = true;
                work += 1;
                if b == db {
                    // Only a use before the definition in its block is reached.
                    let before = list.iter().any(|u| match *u {
                        UseSite::Inst(x) => {
                            !gone(x)
                                && x != at
                                && self
                                    .flow
                                    .position(x)
                                    .is_some_and(|(xb, xi)| xb == db && xi < di)
                        }
                        UseSite::Term(_) => false,
                    });
                    if before {
                        self.tick(work);
                        return true;
                    }
                    continue;
                }
                if targets.contains(&b) {
                    self.tick(work);
                    return true;
                }
                if let Some(block) = self.ir.block(b) {
                    work += block.succs.len();
                    stack.extend(block.succs.iter().map(|s| s.block));
                }
            }
            self.tick(work);
        }
        false
    }

    /// The terminator of block `b`: a condition or key the knowledge pass proved constant
    /// takes one edge (§7.4).
    fn visit_term(&mut self, b: dexrs_ir::BlockId) {
        let Some(block) = self.ir.block(b) else {
            return;
        };
        let taken = match block.term {
            Terminator::If {
                cond,
                lhs,
                rhs,
                then_,
                else_,
            } => {
                // A condition the constants decide, resting on the ranges they rest on; or one
                // the device ranges decide for every value (§7.4's last sentence).
                let tainted = self
                    .taint_of(lhs)
                    .into_iter()
                    .chain(rhs.and_then(|r| self.taint_of(r)))
                    .reduce(crate::jdk::ranges::RangeSources::union);
                let (holds, assumption) = match self.condition(cond, lhs, rhs) {
                    Some(h) => (h, tainted),
                    None => match self.range_condition(cond, lhs, rhs) {
                        Some((h, s)) if self.cx.opts.device_ranges => (h, Some(s)),
                        Some(_) => {
                            let at = block.term_at.unwrap_or(block.start);
                            self.would_fold_range(at);
                            return;
                        }
                        None => return,
                    },
                };
                if holds {
                    Taken {
                        target: then_,
                        edge: EdgeKind::IfTrue,
                        decided: Decided::Condition(true),
                        assumption,
                    }
                } else {
                    Taken {
                        target: else_,
                        edge: EdgeKind::IfFalse,
                        decided: Decided::Condition(false),
                        assumption,
                    }
                }
            }
            Terminator::Switch {
                key,
                table,
                default,
            } => {
                let Some(t) = self.ir.switch_table(table) else {
                    return;
                };
                let Some(WireValue::Int(k)) = self.value_of(key).map(|w| retype(w, "I")) else {
                    // A key the device ranges decide for every value (§7.4's last sentence).
                    let Some(r) = self.ranges.get(&key).copied() else {
                        return;
                    };
                    let keys: Vec<i32> = t.cases.iter().map(|c| c.key).collect();
                    let Some(case) = r.switch_case(&keys) else {
                        return;
                    };
                    if r.sources.is_empty() {
                        return;
                    }
                    if !self.cx.opts.device_ranges {
                        self.would_fold_range(block.term_at.unwrap_or(block.start));
                        return;
                    }
                    let taken = match case.and_then(|k| t.cases.iter().find(|c| c.key == k)) {
                        Some(c) => Taken {
                            target: c.target,
                            edge: EdgeKind::Switch(c.key),
                            decided: Decided::Key(c.key),
                            assumption: Some(r.sources),
                        },
                        None => Taken {
                            target: default,
                            edge: EdgeKind::SwitchDefault,
                            decided: Decided::Key(i32::try_from(r.lo).unwrap_or(0)),
                            assumption: Some(r.sources),
                        },
                    };
                    if let Some(slot) = self.taken.get_mut(b.index()) {
                        *slot = Some(taken);
                    }
                    return;
                };
                let assumption = self.taint_of(key);
                match t.cases.iter().find(|c| c.key == k) {
                    Some(c) => Taken {
                        target: c.target,
                        edge: EdgeKind::Switch(k),
                        decided: Decided::Key(k),
                        assumption,
                    },
                    None => Taken {
                        target: default,
                        edge: EdgeKind::SwitchDefault,
                        decided: Decided::Key(k),
                        assumption,
                    },
                }
            }
            _ => return,
        };
        if let Some(slot) = self.taken.get_mut(b.index()) {
            *slot = Some(taken);
        }
    }

    /// Whether `if-<cond> lhs, rhs` holds, when the operands decide it.
    fn condition(&self, cond: dexrs_ir::Cond, lhs: ValueId, rhs: Option<ValueId>) -> Option<bool> {
        use dexrs_ir::Cond;
        let cmp = |a: i32, b: i32| match cond {
            Cond::Eq => a == b,
            Cond::Ne => a != b,
            Cond::Lt => a < b,
            Cond::Ge => a >= b,
            Cond::Gt => a > b,
            Cond::Le => a <= b,
        };
        // A value's comparison word: an int, `0` for null, `None` for a non-null reference.
        let word = |v: ValueId| -> Option<Option<i32>> {
            match self.value_of(v) {
                Some(w) => match types::prim_value(w) {
                    Some(crate::value::EvalValue::I32(x)) => Some(Some(x)),
                    Some(_) => None,
                    None => match w {
                        WireValue::Null(_) => Some(Some(0)),
                        WireValue::String(_) | WireValue::Class(_) | WireValue::Array(_) => {
                            Some(None)
                        }
                        _ => None,
                    },
                },
                None => self.non_null(v).then_some(None),
            }
        };
        let l = word(lhs)?;
        match rhs {
            None => match l {
                Some(a) => Some(cmp(a, 0)),
                None => match cond {
                    Cond::Eq => Some(false),
                    Cond::Ne => Some(true),
                    _ => None,
                },
            },
            Some(r) => {
                let r = word(r)?;
                match (l, r) {
                    (Some(a), Some(b)) => Some(cmp(a, b)),
                    // A null against a non-null reference.
                    (Some(0), None) | (None, Some(0)) => match cond {
                        Cond::Eq => Some(false),
                        Cond::Ne => Some(true),
                        _ => None,
                    },
                    // Two non-null references: identity, which folded values do not keep.
                    _ => None,
                }
            }
        }
    }

    /// Whether `v` is proven non-null: `this`, a new instance or array, a non-null constant,
    /// or a cast of one.
    pub(super) fn non_null(&self, v: ValueId) -> bool {
        let mut cur = v;
        for _ in 0..64 {
            if let Some(w) = self.value_of(cur) {
                return matches!(
                    w,
                    WireValue::String(_) | WireValue::Class(_) | WireValue::Array(_)
                );
            }
            if matches!(self.known.get(cur.index()), Some(Some(Known::Table(_)))) {
                return true;
            }
            let Some(value) = self.ir.value(cur) else {
                return false;
            };
            match value.def {
                Def::Param(0) => return !self.is_static,
                Def::Inst(i) => match self.ir.inst(i).map(|x| x.op) {
                    Some(
                        Op::NewInstance { .. } | Op::NewArray { .. } | Op::FilledNewArray { .. },
                    ) => {
                        return true;
                    }
                    Some(Op::CheckCast { obj, .. }) => cur = obj,
                    _ => return false,
                },
                _ => return false,
            }
        }
        false
    }
}

/// Whether a code unit prints as itself in a decoy test: not a control character, not a
/// surrogate, not a non-character.
fn printable_unit(u: u16) -> bool {
    !(u < 0x20 || (0x7f..=0x9f).contains(&u) || (0xd800..=0xdfff).contains(&u) || u >= 0xfffe)
}

/// Whether the constant is a primitive.
fn is_prim(w: &WireValue) -> bool {
    types::is_prim(w)
}

/// Whether a call of `class.name` is a reflective link (§8.1): a member of
/// `java.lang.reflect`, or `Class.forName` or `newInstance`. A fold whose outermost call is
/// one is a reflective chain (§12.3).
pub(super) fn reflective(class: &str, name: &str) -> bool {
    class.starts_with("Ljava/lang/reflect/")
        || (class == "Ljava/lang/Class;" && matches!(name, "forName" | "newInstance"))
}

/// Whether constant `w` is a value that cannot change: a primitive, a string, a class
/// literal, a `null` or a box.
pub(super) fn immutable_value(w: &WireValue) -> bool {
    match w {
        WireValue::String(_) | WireValue::Class(_) | WireValue::Null(_) => true,
        WireValue::Object { ty, .. } => is_immutable_type(ty),
        WireValue::Array(_) | WireValue::Unknown { .. } => false,
        _ => is_prim(w),
    }
}

/// Whether `desc` is `Object` or `CharSequence`, the declared types whose calls fold only
/// with `fold-object-invokes` (§6.2).
fn is_declared_object(desc: &str) -> bool {
    matches!(desc, "Ljava/lang/Object;" | "Ljava/lang/CharSequence;")
}

/// Element `k` of array constant `w` when it is itself an array, borrowed (a nested array of
/// a table is never copied).
pub(super) fn nested(w: &WireValue, k: i32) -> Option<&WireValue> {
    match w {
        WireValue::Array(WireArray::Ref { items, .. }) => {
            let item = items.get(usize::try_from(k).ok()?)?;
            matches!(item, WireValue::Array(_)).then_some(item)
        }
        _ => None,
    }
}

/// Element `k` of array constant `w`, typed by the array's kind.
pub(super) fn element(w: &WireValue, k: i32) -> Option<WireValue> {
    let WireValue::Array(a) = w else {
        return None;
    };
    let k = usize::try_from(k).ok()?;
    Some(match a {
        WireArray::Boolean(v) => WireValue::Boolean(*v.get(k)?),
        WireArray::Byte(v) => WireValue::Byte(*v.get(k)?),
        WireArray::Char(v) => WireValue::Char(*v.get(k)?),
        WireArray::Short(v) => WireValue::Short(*v.get(k)?),
        WireArray::Int(v) => WireValue::Int(*v.get(k)?),
        WireArray::Long(v) => WireValue::Long(*v.get(k)?),
        WireArray::Float(v) => WireValue::Float(*v.get(k)?),
        WireArray::Double(v) => WireValue::Double(*v.get(k)?),
        WireArray::Ref { items, .. } => items.get(k)?.clone(),
    })
}

/// The length of array constant `w`.
pub(super) fn array_len(w: &WireValue) -> Option<i32> {
    match w {
        WireValue::Array(a) => i32::try_from(a.len()).ok(),
        _ => None,
    }
}
