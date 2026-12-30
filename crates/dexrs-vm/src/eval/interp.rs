//! The operations (`docs/DEOBF.md` §5.2): each IR operation evaluates as its JVM
//! counterpart under §3.2. An operation that would throw on the original refuses; `throw`
//! refuses; the evaluator never takes a catch edge.

use std::collections::BTreeMap;
use std::rc::Rc;

use dexrs_ir::{
    ArrayData, BlockId, Cond, ConstValue, EdgeKind, ElemKind, Inst, InvokeTarget, LineEntry,
    MethodIr, Op, Terminator,
};
use dexrs_model::{ExternalKind, FieldId, Resolution, TypeId};

use super::{Evaluator, Missing};
use crate::facts::StaticKind;
use crate::jdk;
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{ArrData, BoxKind, EvalValue, Obj, ObjId, Origin, ScratchObj, is_reference};

/// Source line number at code unit `at`, or `-1` when no debug line entry covers `at`.
pub(crate) fn line_at(lines: &[LineEntry], at: u32) -> i32 {
    if lines.is_empty() {
        return -1;
    }
    let idx = lines.partition_point(|e| e.at.0 <= at);
    if idx > 0 {
        lines.get(idx - 1).map_or(-1, |e| e.line as i32)
    } else {
        -1
    }
}

/// The value of `v` in a frame.
fn read(frame: &[Option<EvalValue>], v: dexrs_ir::ValueId) -> EvalResult<EvalValue> {
    frame
        .get(v.index())
        .and_then(Option::clone)
        .ok_or(Refusal::new(Reason::Unmodelled, "unknown operand"))
}

/// Sets `v` in a frame.
fn write(frame: &mut [Option<EvalValue>], v: dexrs_ir::ValueId, value: EvalValue) {
    if let Some(slot) = frame.get_mut(v.index()) {
        *slot = Some(value);
    }
}

/// The default value of a field or element of type `desc`.
pub(crate) fn default_of(desc: &str) -> EvalValue {
    match desc.as_bytes().first() {
        Some(b'J' | b'D') => EvalValue::I64(0),
        Some(b'L' | b'[') => EvalValue::Null,
        _ => EvalValue::I32(0),
    }
}

impl<'a> Evaluator<'a, '_> {
    /// Interprets `ir` with `args` bound to its parameters, from its entry to a return, as a
    /// frame above the root site whose current block's handlers guard the framework members
    /// it names (§3.1, [`Evaluator::note_api`]).
    pub(crate) fn run_body(
        &mut self,
        ir: &Rc<MethodIr>,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        let start_cu = ir.block(ir.entry).map_or(0, |b| b.start.0);
        self.call_stack.push(super::LiveFrame {
            method: ir.method,
            ir: Rc::clone(ir),
            at: start_cu,
        });
        let track_guards = !self.policy.is_sandbox();
        if track_guards {
            self.guards.push(super::GuardFrame::Body {
                ir: Rc::clone(ir),
                block: ir.entry,
            });
        }
        let mut out = self.run_frame(ir, args);
        if track_guards {
            self.guards.pop();
        }
        // Sandbox runs (`eval` / `unpack`): record where a refusal happened so the report
        // names the exact VM frames instead of only a static detail. Java exceptions
        // (`Throws`) already carry their own stack trace.
        if let Err(r) = &out {
            if !track_guards && r.reason != Reason::Throws {
                let at = self.call_stack.last().map_or(0, |f| f.at);
                let label = self.names(ir.method).map_or_else(
                    |_| format!("method#{:?}", ir.method),
                    |n| format!("{}->{}{}", n.class, n.name, n.desc),
                );
                out = Err(r.with_frame(|| format!("{label} @pc 0x{at:x}")));
            }
        }
        self.call_stack.pop();
        out
    }

    /// Updates the innermost call stack frame's code-unit offset (line number is resolved lazily
    /// only in [`Self::capture_stack`]).
    #[inline]
    pub(crate) fn update_line(&mut self, at: u32) {
        if let Some(top) = self.call_stack.last_mut() {
            top.at = at;
        }
    }

    /// Maximum superclass hops walked when matching an exception against a `catch` type.
    const MAX_EXCEPTION_SUPER_HOPS: usize = 64;

    /// Whether heap object `id` is a throwable (`Obj::Exception` or a program subclass of
    /// `java.lang.Throwable`).
    pub(crate) fn is_throwable_obj(&mut self, id: ObjId) -> EvalResult<bool> {
        let scratch_class = match self.heap.get(id) {
            Some(Obj::Exception { .. }) => return Ok(true),
            Some(Obj::Scratch(s)) => {
                if self.is_sandbox() {
                    return Ok(true);
                }
                Rc::clone(&s.class)
            }
            _ => return Ok(false),
        };
        self.exception_matches_desc(&scratch_class, "Ljava/lang/Throwable;")
    }

    /// Whether thrown heap object `exc_id` is caught by handler type `catch_ty`.
    ///
    /// Fails closed (`Reason::Unmodelled`) if the subtype relation cannot be decisively
    /// resolved or exceeds [`Self::MAX_EXCEPTION_SUPER_HOPS`].
    pub(crate) fn exception_matches_id(
        &mut self,
        exc_id: ObjId,
        catch_ty: TypeId,
    ) -> EvalResult<bool> {
        let Some(obj) = self.heap.get(exc_id) else {
            return Ok(false);
        };
        let exc_class = obj.class();
        let catch_desc = self.desc(catch_ty);
        if &*exc_class == catch_desc
            || catch_desc == "Ljava/lang/Throwable;"
            || catch_desc == "Ljava/lang/Object;"
        {
            return Ok(true);
        }
        self.exception_subtype(&exc_class, catch_desc, Some(catch_ty))
    }

    /// Whether class descriptor `exc_class` is a subtype of `target_desc`.
    ///
    /// Fails closed (`Reason::Unmodelled`) if the subtype relation cannot be decisively
    /// resolved or exceeds [`Self::MAX_EXCEPTION_SUPER_HOPS`].
    pub(crate) fn exception_matches_desc(
        &mut self,
        exc_class: &str,
        target_desc: &str,
    ) -> EvalResult<bool> {
        if exc_class == target_desc {
            return Ok(true);
        }
        let target_ty = self.cx.program.symbols().lookup_type(target_desc);
        self.exception_subtype(exc_class, target_desc, target_ty)
    }

    /// Shared fail-closed, fuel-charged, hop-bounded exception subtype check.
    fn exception_subtype(
        &mut self,
        exc_class: &str,
        catch_desc: &str,
        catch_ty: Option<TypeId>,
    ) -> EvalResult<bool> {
        if jdk::is_jdk_exception_subtype(exc_class, catch_desc) {
            return Ok(true);
        }
        let p = self.cx.program;
        let s = p.symbols();
        if let Some(exc_ty) = s.lookup_type(exc_class) {
            if let Some(cty) = catch_ty {
                match p.is_subtype(exc_ty, cty) {
                    dexrs_model::Subtype::Yes => return Ok(true),
                    dexrs_model::Subtype::No => return Ok(false),
                    dexrs_model::Subtype::Unknown => {}
                }
            }
            // Walk program superclass chain up to the first framework ancestor, capped at
            // `MAX_EXCEPTION_SUPER_HOPS` and charging 1 fuel per hop.
            let mut chain = p.superclass_chain(exc_ty);
            for (hops, anc) in chain.by_ref().enumerate() {
                if hops >= Self::MAX_EXCEPTION_SUPER_HOPS {
                    return refuse(Reason::Unmodelled, "exception superclass depth");
                }
                self.charge(1)?;
                let anc_desc = s.type_desc(anc);
                if anc_desc == catch_desc || jdk::is_jdk_exception_subtype(anc_desc, catch_desc) {
                    return Ok(true);
                }
                let is_prog = p
                    .class(anc)
                    .is_some_and(|c| p.role(c.dex) == dexrs_model::Role::Primary);
                if !is_prog {
                    // Reached the first non-program ancestor. If it is `Object` or a known
                    // standard JDK exception whose full superclass chain is in `jdk/stack.rs`,
                    // we decisively know `exc_class` is not a subtype of `catch_desc`;
                    // otherwise fail closed.
                    if anc_desc == "Ljava/lang/Object;" || jdk::is_exception_class(anc_desc) {
                        return Ok(false);
                    }
                    return refuse(Reason::Unmodelled, "unknown exception subtype");
                }
            }
            match chain.end() {
                Some(dexrs_model::ChainEnd::Root) => return Ok(false),
                Some(dexrs_model::ChainEnd::External | dexrs_model::ChainEnd::Cycle) | None => {
                    if jdk::is_exception_class(exc_class) {
                        return Ok(false);
                    }
                    return refuse(Reason::Unmodelled, "unknown exception subtype");
                }
            }
        }
        if jdk::is_exception_class(exc_class) {
            return Ok(false);
        }
        refuse(Reason::Unmodelled, "unknown exception subtype")
    }

    /// The body of [`run_body`](Self::run_body) within its guard frame.
    fn run_frame(&mut self, ir: &MethodIr, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        if ir.params.len() != args.len() {
            return refuse(Reason::Unmodelled, "parameter count");
        }
        let mut frame = self.frame_pool.pop().unwrap_or_default();
        frame.clear();
        frame.resize(ir.values.len(), None);
        for (p, a) in ir.params.iter().zip(args) {
            write(&mut frame, *p, a.clone());
        }
        let out = self.run_frame_inner(ir, &mut frame);
        frame.clear();
        if self.frame_pool.len() < 64 {
            self.frame_pool.push(frame);
        }
        out
    }

    fn frame_label(&mut self, m: dexrs_model::MethodId) -> String {
        let at = self.call_stack.last().map_or(0, |f| f.at);
        self.names(m).map_or_else(
            |_| format!("method#{m:?} @pc 0x{at:x}"),
            |n| format!("{}->{}{} @pc 0x{at:x}", n.class, n.name, n.desc),
        )
    }

    /// Records exception `exc_id` the first time it reaches a frame's unwind step (sandbox
    /// runs only): class, message and the frame it was raised in.
    pub(crate) fn log_thrown(
        &mut self,
        exc_id: ObjId,
        m: dexrs_model::MethodId,
        _no_handlers: bool,
    ) {
        if !self.policy.is_sandbox() {
            return;
        }
        if self
            .sandbox
            .as_ref()
            .is_none_or(|sb| sb.thrown_log.iter().any(|(id, _)| *id == exc_id))
        {
            return;
        }
        let Some(info) = self.heap.exception_info(exc_id) else {
            return;
        };
        let msg = info.message.as_deref().unwrap_or("");
        let target = if msg.is_empty() {
            info.class.to_string()
        } else {
            format!("{}: {}", info.class, msg)
        };
        let mut detail = format!("thrown in {}", self.frame_label(m));
        if let Some(cause) = info.cause.and_then(|c| self.heap.exception_info(c)) {
            use std::fmt::Write as _;
            let _ = write!(detail, "; caused by {}", cause.class);
            if let Some(cm) = cause.message.as_deref() {
                let _ = write!(detail, ": {cm}");
            }
        }
        if let Some(sb) = self.sandbox.as_mut() {
            if sb.thrown_log.len() >= crate::sandbox::MAX_THROWN_LOG {
                sb.thrown_log.pop_front();
            }
            sb.thrown_log.push_back((
                exc_id,
                dexrs_plugin::EvalCapturedEvent {
                    kind: dexrs_plugin::EvalEventKind::Exception,
                    target: target.into_boxed_str(),
                    detail: detail.into_boxed_str(),
                    body: None,
                },
            ));
        }
    }

    /// Notes which frame caught a logged exception.
    pub(crate) fn log_caught(&mut self, exc_id: ObjId, m: dexrs_model::MethodId) {
        if !self.policy.is_sandbox() {
            return;
        }
        let label = self.frame_label(m);
        if let Some(sb) = self.sandbox.as_mut() {
            if let Some((_, ev)) = sb.thrown_log.iter_mut().rev().find(|(id, _)| *id == exc_id) {
                if !ev.detail.contains("; caught in ") {
                    ev.detail = format!("{}; caught in {label}", ev.detail).into_boxed_str();
                }
            }
        }
    }

    fn run_frame_inner(
        &mut self,
        ir: &MethodIr,
        frame: &mut [Option<EvalValue>],
    ) -> EvalResult<Option<EvalValue>> {
        let ret_is_ref = is_reference(&self.names(ir.method)?.ret);
        let track_guards = !self.policy.is_sandbox();
        let mut block = ir.entry;
        let mut from: Option<(BlockId, EdgeKind)> = None;
        let mut active_exception: Option<EvalValue> = None;
        loop {
            let b = ir
                .block(block)
                .ok_or(Refusal::new(Reason::Unmodelled, "block"))?;
            if track_guards {
                if let Some(super::GuardFrame::Body { block: at, .. }) = self.guards.last_mut() {
                    *at = block;
                }
            }
            self.update_line(b.start.0);
            if let Some((pred, edge)) = from {
                self.enter_phis(ir, block, pred, edge, frame)?;
            }
            let mut thrown: Option<(ObjId, Refusal)> = None;
            for &i in &b.insts {
                let inst = ir
                    .inst(i)
                    .copied()
                    .ok_or(Refusal::new(Reason::Unmodelled, "instruction"))?;
                if inst.op.is_phi() {
                    continue;
                }
                self.update_line(inst.at.0);
                if let Op::Exception { dst } = inst.op {
                    self.charge(1)?;
                    let Some(exc) = active_exception.take() else {
                        return refuse(Reason::Unmodelled, "handler entry");
                    };
                    write(frame, dst, exc);
                    continue;
                }
                if let Err(r) = self.exec(ir.method, ir, &inst, frame) {
                    if r.reason == Reason::Throws {
                        if let Some(exc_id) = self.pending_exception.take() {
                            thrown = Some((exc_id, r));
                            break;
                        }
                    }
                    return Err(r);
                }
            }
            active_exception = None;

            if thrown.is_none() {
                self.charge(1)?;
                if let Some(at) = b.term_at {
                    self.update_line(at.0);
                }
                let (next, edge) = match b.term {
                    Terminator::Goto(t) => (
                        t,
                        if b.term_at.is_some() {
                            EdgeKind::Jump
                        } else {
                            EdgeKind::Fallthrough
                        },
                    ),
                    Terminator::If {
                        cond,
                        lhs,
                        rhs,
                        then_,
                        else_,
                    } => {
                        let taken = self.condition(
                            cond,
                            &read(frame, lhs)?,
                            rhs.map(|r| read(frame, r)).transpose()?.as_ref(),
                        )?;
                        if taken {
                            (then_, EdgeKind::IfTrue)
                        } else {
                            (else_, EdgeKind::IfFalse)
                        }
                    }
                    Terminator::Switch {
                        key,
                        table,
                        default,
                    } => {
                        let k = match read(frame, key)? {
                            EvalValue::I32(k) => k,
                            EvalValue::Opaque(_) => {
                                return refuse(Reason::Opaque, "switch on opaque");
                            }
                            _ => return refuse(Reason::Unmodelled, "switch key"),
                        };
                        let t = ir
                            .switch_table(table)
                            .ok_or(Refusal::new(Reason::Unmodelled, "switch table"))?;
                        match t.cases.iter().find(|c| c.key == k) {
                            Some(c) => (c.target, EdgeKind::Switch(k)),
                            None => (default, EdgeKind::SwitchDefault),
                        }
                    }
                    Terminator::Return(v) => {
                        let Some(v) = v else { return Ok(None) };
                        let mut value = read(frame, v)?;
                        if matches!(value, EvalValue::Par(_)) {
                            return refuse(Reason::Opaque, "parity value returned");
                        }
                        if ret_is_ref && value.is_null() {
                            value = EvalValue::Null;
                        }
                        return Ok(Some(value));
                    }
                    Terminator::Throw(v) => {
                        let val = read(frame, v)?;
                        if val.is_null() {
                            let stack = self.capture_stack();
                            let npe = self.heap.alloc(Obj::Exception {
                                class: Box::from("Ljava/lang/NullPointerException;"),
                                message: None,
                                message_known: false,
                                cause: None,
                                stack,
                            })?;
                            thrown = Some((npe, Refusal::new(Reason::Throws, "throw null")));
                        } else if let EvalValue::Ref(id) = val {
                            if self.is_throwable_obj(id)? {
                                thrown = Some((id, Refusal::new(Reason::Throws, "throw")));
                            } else {
                                return refuse(Reason::Unmodelled, "throw non-throwable");
                            }
                        } else if matches!(val, EvalValue::Opaque(_)) {
                            return refuse(Reason::Opaque, "throw opaque");
                        } else {
                            return refuse(Reason::Unmodelled, "throw");
                        }
                        // Unwind handled immediately below.
                        (block, EdgeKind::Fallthrough)
                    }
                    Terminator::Unreachable => return refuse(Reason::Unmodelled, "unreachable"),
                };
                if thrown.is_none() {
                    from = Some((block, edge));
                    block = next;
                    continue;
                }
            }

            if let Some((exc_id, refusal)) = thrown {
                self.log_thrown(exc_id, ir.method, b.catches.is_empty());
                if self.policy.allow_catch_unwinding {
                    let mut matched = None;
                    for c in &b.catches {
                        self.charge(1)?;
                        let hits = match c.ty {
                            None => true,
                            Some(catch_ty) => self.exception_matches_id(exc_id, catch_ty)?,
                        };
                        if hits {
                            matched = Some(*c);
                            break;
                        }
                    }
                    if let Some(c) = matched {
                        self.log_caught(exc_id, ir.method);
                        active_exception = Some(EvalValue::Ref(exc_id));
                        from = Some((block, EdgeKind::Catch(c.ty)));
                        block = c.handler;
                        continue;
                    }
                }
                self.pending_exception = Some(exc_id);
                return Err(refusal);
            }
        }
    }

    /// Assigns the phis of `block` entered from `pred` through `edge`, all at once.
    pub(crate) fn enter_phis(
        &mut self,
        ir: &MethodIr,
        block: BlockId,
        pred: BlockId,
        edge: EdgeKind,
        frame: &mut [Option<EvalValue>],
    ) -> EvalResult<()> {
        let b = ir
            .block(block)
            .ok_or(Refusal::new(Reason::Unmodelled, "block"))?;
        let Some(j) = b
            .preds
            .iter()
            .position(|p| p.block == pred && p.edge == edge)
        else {
            return refuse(Reason::Unmodelled, "edge");
        };
        let mut assigned = std::mem::take(&mut self.phi_scratch);
        assigned.clear();
        for &i in &b.insts {
            let Some(inst) = ir.inst(i) else { continue };
            let Op::Phi { dst, args } = inst.op else {
                break;
            };
            if let Err(e) = self.charge(1) {
                assigned.clear();
                self.phi_scratch = assigned;
                return Err(e);
            }
            let Some(&src) = ir.operands_of(args).get(j) else {
                assigned.clear();
                self.phi_scratch = assigned;
                return refuse(Reason::Unmodelled, "phi operand");
            };
            assigned.push((dst, read(frame, src)));
        }
        for (dst, v) in assigned.drain(..) {
            match v {
                Ok(v) => write(frame, dst, v),
                Err(_) => {
                    if let Some(slot) = frame.get_mut(dst.index()) {
                        *slot = None;
                    }
                }
            }
        }
        self.phi_scratch = assigned;
        Ok(())
    }

    /// Whether `if-<cond>` holds for `lhs` and `rhs` (`None`: compare with zero or `null`).
    pub(crate) fn condition(
        &mut self,
        cond: Cond,
        lhs: &EvalValue,
        rhs: Option<&EvalValue>,
    ) -> EvalResult<bool> {
        // §4.8: an odd parity value is never zero, so `if-eqz`/`if-nez` (or `==`/`!=` with the
        // constant 0) on it is decided; an even one may be zero or not and refuses below (the
        // plugin's `PureFold` IF of a `Par`).
        if let (EvalValue::Par(Some(true)), Cond::Eq | Cond::Ne) = (lhs, cond) {
            if matches!(rhs, None | Some(EvalValue::I32(0))) {
                return Ok(matches!(cond, Cond::Ne));
            }
        }
        let as_int = |v: &EvalValue| -> EvalResult<Option<i32>> {
            match v {
                EvalValue::I32(x) => Ok(Some(*x)),
                EvalValue::Null => Ok(Some(0)),
                EvalValue::Ref(_) | EvalValue::Class(_) => Ok(None),
                EvalValue::Opaque(_) => refuse(Reason::Opaque, "branch on opaque"),
                EvalValue::Par(_) => refuse(Reason::Opaque, "branch on parity value"),
                EvalValue::I64(_) => refuse(Reason::Unmodelled, "branch on a wide value"),
            }
        };
        let cmp = |a: i32, b: i32| match cond {
            Cond::Eq => a == b,
            Cond::Ne => a != b,
            Cond::Lt => a < b,
            Cond::Ge => a >= b,
            Cond::Gt => a > b,
            Cond::Le => a <= b,
        };
        let l = as_int(lhs)?;
        match rhs {
            None => match l {
                Some(a) => Ok(cmp(a, 0)),
                // A non-null reference against zero: only `eq` and `ne` are emitted.
                None => match cond {
                    Cond::Eq => Ok(false),
                    Cond::Ne => Ok(true),
                    _ => refuse(Reason::Unmodelled, "ordered compare of a reference"),
                },
            },
            Some(r) => {
                let rr = as_int(r)?;
                if let (Some(a), Some(b)) = (l, rr) {
                    return Ok(cmp(a, b));
                }
                let same = self.same_object(lhs, r)?;
                match cond {
                    Cond::Eq => Ok(same),
                    Cond::Ne => Ok(!same),
                    _ => refuse(Reason::Unmodelled, "ordered compare of references"),
                }
            }
        }
    }

    /// Whether two such objects may be one in the original: strings and boxes are interned and
    /// cached.
    pub(crate) fn may_be_shared(&self, id: ObjId) -> bool {
        matches!(
            self.heap.get(id),
            Some(
                Obj::Str(_)
                    | Obj::Boxed(..)
                    | Obj::Charset(_)
                    | Obj::Locale(_)
                    | Obj::B64Encoder { .. }
                    | Obj::B64Decoder(_)
                    | Obj::Recipe { .. }
            )
        )
    }

    /// Reference identity of two values, at least one of which is a non-null reference.
    pub(crate) fn same_object(&self, a: &EvalValue, b: &EvalValue) -> EvalResult<bool> {
        if a.is_null() || b.is_null() {
            return Ok(a.is_null() && b.is_null());
        }
        match (a, b) {
            (EvalValue::Ref(x), EvalValue::Ref(y)) if x == y => Ok(true),
            (EvalValue::Ref(x), EvalValue::Ref(y)) => {
                let may_be_one = match (self.heap.get(*x), self.heap.get(*y)) {
                    // The sandbox shares boxes as Android does. Only one that came in as a value
                    // may stand for an equal other.
                    (Some(Obj::Boxed(kind, bits)), Some(Obj::Boxed(kind2, bits2)))
                        if self.heap.shares_boxes() =>
                    {
                        (kind, bits) == (kind2, bits2)
                            && (self.heap.is_imported_box(*x) || self.heap.is_imported_box(*y))
                    }
                    _ => self.may_be_shared(*x) && self.may_be_shared(*y),
                };
                if may_be_one {
                    return refuse(Reason::Identity, "reference comparison");
                }
                Ok(false)
            }
            (EvalValue::Class(x), EvalValue::Class(y)) => Ok(x == y),
            (EvalValue::Class(_), EvalValue::Ref(_)) | (EvalValue::Ref(_), EvalValue::Class(_)) => {
                Ok(false)
            }
            _ => refuse(Reason::Unmodelled, "reference comparison"),
        }
    }

    /// Runs one non-phi instruction of `ir` (a body of method `site`) over `frame`.
    pub(crate) fn exec(
        &mut self,
        site: dexrs_model::MethodId,
        ir: &MethodIr,
        inst: &Inst,
        frame: &mut [Option<EvalValue>],
    ) -> EvalResult<()> {
        self.charge(1)?;
        match inst.op {
            Op::Phi { .. } => Ok(()),
            Op::Exception { .. } => refuse(Reason::Unmodelled, "handler entry"),
            Op::Const { dst, value } => {
                let v = self.constant(ir, dst, value)?;
                write(frame, dst, v);
                Ok(())
            }
            Op::Unary { dst, op, src } => {
                let v = super::arith::unary(op, &read(frame, src)?)?;
                write(frame, dst, v);
                Ok(())
            }
            Op::Binary {
                dst,
                op,
                kind,
                lhs,
                rhs,
            } => {
                let v = match super::arith::binary(op, kind, &read(frame, lhs)?, &read(frame, rhs)?)
                {
                    Ok(v) => v,
                    Err(r) if r.reason == Reason::Throws => {
                        return self.throw_runtime(
                            "Ljava/lang/ArithmeticException;",
                            Some("/ by zero"),
                            r.detail,
                        );
                    }
                    Err(r) => return Err(r),
                };
                write(frame, dst, v);
                Ok(())
            }
            Op::Compare { dst, op, lhs, rhs } => {
                let v = super::arith::compare(op, &read(frame, lhs)?, &read(frame, rhs)?)?;
                write(frame, dst, EvalValue::I32(v));
                Ok(())
            }
            Op::InstanceOf { dst, obj, ty } => {
                let v = read(frame, obj)?;
                self.note_type_api(self.desc(ty))?;
                let r = if v.is_null() {
                    false
                } else {
                    let t = self.desc(ty);
                    self.instance_of(&v, t)?
                };
                write(frame, dst, EvalValue::boolean(r));
                Ok(())
            }
            Op::CheckCast { dst, obj, ty } => {
                let v = read(frame, obj)?;
                self.note_type_api(self.desc(ty))?;
                // A cast of an opaque value to `Object`, or to a supertype of a static type the
                // verifier enforces, succeeds whatever the value (`null` or an instance of that
                // type passes it), and gives the same value (§5.1 as amended in plugin run
                // P4c, `opaque_fits`); any other cast of it refuses.
                let opaque_up = match self.opaque_type(&v) {
                    Some(have) => {
                        let have = have.to_owned();
                        self.opaque_fits(&have, self.desc(ty))
                    }
                    None => false,
                };
                if opaque_up {
                    write(frame, dst, v);
                    return Ok(());
                }
                if !v.is_null() {
                    let t = self.desc(ty);
                    if !self.instance_of(&v, t)? {
                        let msg = format!(
                            "cannot be cast to {}",
                            crate::jdk::stack::binary_class_name(t)
                        );
                        return self.throw_runtime(
                            "Ljava/lang/ClassCastException;",
                            Some(&msg),
                            "ClassCastException",
                        );
                    }
                }
                write(frame, dst, if v.is_null() { EvalValue::Null } else { v });
                Ok(())
            }
            Op::ArrayLength { dst, array } => {
                let a = read(frame, array)?;
                let n = match self.heap.array_of(&a)? {
                    Some(arr) => arr.data.len(),
                    None => {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "array-length of null",
                        );
                    }
                };
                write(frame, dst, EvalValue::I32(n as i32));
                Ok(())
            }
            Op::NewInstance { dst, ty } => {
                let v = self.new_instance(ty)?;
                write(frame, dst, v);
                Ok(())
            }
            Op::NewArray { dst, ty, len } => {
                let n = match read(frame, len)? {
                    EvalValue::I32(n) => n,
                    EvalValue::Opaque(_) => return refuse(Reason::Opaque, "opaque length"),
                    _ => return refuse(Reason::Unmodelled, "length"),
                };
                if n < 0 {
                    let msg = n.to_string();
                    return self.throw_runtime(
                        "Ljava/lang/NegativeArraySizeException;",
                        Some(&msg),
                        "negative array size",
                    );
                }
                let n = n as usize;
                // Fold runs bound one allocation by the decryptor-sized limits; sandbox runs
                // (whole-app packers) are bounded by the sandbox heap itself.
                if !self.is_sandbox()
                    && (n > jdk::MAX_SIZE_ARG || n > self.effective_opts().max_table_size as usize)
                {
                    let desc = self.desc(ty);
                    return Err(Refusal::new(Reason::Size, "new-array").with_message(format!(
                        "new {}[{n}] exceeds the fold bound (max-size-arg {}, max-table-size {})",
                        desc.get(1..).unwrap_or(desc),
                        jdk::MAX_SIZE_ARG,
                        self.effective_opts().max_table_size
                    )));
                }
                self.charge(n as u64)?;
                let desc = self.desc(ty);
                self.note_type_api(desc)?;
                let data = ArrData::zeroed(desc, n)
                    .ok_or(Refusal::new(Reason::Unmodelled, "array type"))?;
                let v = self.heap.array(desc, data)?;
                write(frame, dst, v);
                Ok(())
            }
            Op::FilledNewArray { dst, ty, elems } => {
                let desc = self.desc(ty);
                let elems: Vec<EvalValue> = ir
                    .operands_of(elems)
                    .iter()
                    .map(|&e| read(frame, e))
                    .collect::<EvalResult<_>>()?;
                self.charge(elems.len() as u64)?;
                let mut data = ArrData::zeroed(desc, elems.len())
                    .ok_or(Refusal::new(Reason::Unmodelled, "array type"))?;
                let component = desc.get(1..).unwrap_or("");
                for (i, e) in elems.into_iter().enumerate() {
                    if matches!(e, EvalValue::Par(_)) {
                        return refuse(Reason::Opaque, "parity value stored");
                    }
                    if is_reference(component) && !e.is_null() && !self.fits(&e, component)? {
                        return self.throw_runtime(
                            "Ljava/lang/ArrayStoreException;",
                            None,
                            "ArrayStoreException",
                        );
                    }
                    if !data.set(i, e) {
                        return refuse(Reason::Unmodelled, "filled-new-array element");
                    }
                }
                self.note_type_api(desc)?;
                let v = self.heap.array(desc, data)?;
                if let Some(dst) = dst {
                    write(frame, dst, v);
                }
                Ok(())
            }
            Op::FillArrayData { array, data } => {
                let target = read(frame, array)?;
                let payload = ir
                    .array_data_at(data)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "array data"))?;
                self.fill_array_data(&target, &payload)
            }
            Op::ArrayGet {
                dst,
                kind,
                array,
                index,
            } => {
                let a = read(frame, array)?;
                if a.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        None,
                        "aget on null",
                    );
                }
                let i = self.index_checked(&read(frame, index)?)?;
                let arr = self
                    .heap
                    .array_of(&a)?
                    .ok_or(Refusal::new(Reason::Throws, "aget on null"))?;
                if !kind_matches(kind, &arr.data) {
                    return refuse(Reason::Unmodelled, "aget kind");
                }
                let len = arr.data.len();
                let Some(v) = arr.data.get(i) else {
                    let msg = format!("length={len}; index={i}");
                    return self.throw_runtime(
                        "Ljava/lang/ArrayIndexOutOfBoundsException;",
                        Some(&msg),
                        "ArrayIndexOutOfBoundsException",
                    );
                };
                write(frame, dst, v);
                Ok(())
            }
            Op::ArrayPut {
                kind,
                array,
                index,
                value,
            } => {
                let a = read(frame, array)?;
                if a.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        None,
                        "aput on null",
                    );
                }
                let i = self.index_checked(&read(frame, index)?)?;
                let v = read(frame, value)?;
                if matches!(v, EvalValue::Par(_)) {
                    return refuse(Reason::Opaque, "parity value stored");
                }
                self.array_put(&a, kind, i, v)
            }
            Op::InstanceGet {
                dst, obj, field, ..
            } => {
                let o = read(frame, obj)?;
                if let Some(res) = self.env_instance_get(&o, field) {
                    write(frame, dst, res?);
                    return Ok(());
                }
                let (key, ty) = match self.instance_field(field) {
                    Ok(pair) => pair,
                    Err(r) => {
                        if self.is_sandbox() && r.reason == Reason::Unmodelled {
                            let s = self.cx.program.symbols();
                            if let Some(fs) = s.get_field(field) {
                                let cls = s.type_desc(fs.class).to_owned();
                                let fname = s.get_string(fs.name).unwrap_or("").to_owned();
                                let fty = s.type_desc(fs.ty).to_owned();
                                self.record_missing_env(
                                    crate::sandbox::MissingEnvKind::InstanceField,
                                    &cls,
                                    &fname,
                                    &fty,
                                    r.to_string(),
                                );
                            }
                        }
                        return Err(r);
                    }
                };
                let v = self.instance_get(&o, key, ty)?;
                write(frame, dst, v);
                Ok(())
            }
            Op::InstancePut {
                obj, field, value, ..
            } => {
                let o = read(frame, obj)?;
                let v = read(frame, value)?;
                if matches!(v, EvalValue::Par(_)) {
                    return refuse(Reason::Opaque, "parity value stored");
                }
                if let Some(res) = self.env_instance_put(&o, field, v.clone()) {
                    return res;
                }
                let (key, ty) = self.instance_field(field)?;
                self.instance_put(&o, key, ty, v)
            }
            Op::StaticGet {
                dst,
                field: dexrs_ir::FieldTarget::Field(field),
                ..
            } => {
                let v = self.static_get(site, field)?;
                write(frame, dst, v);
                Ok(())
            }
            // Only the stage's rewrites read a field without an id; the lifted IR the
            // evaluator runs never holds one.
            Op::StaticGet {
                field: dexrs_ir::FieldTarget::Extern(_),
                ..
            } => refuse(Reason::Unmodelled, "extern field read"),
            Op::StaticPut { field, value, .. } => {
                let v = read(frame, value)?;
                self.static_put(field, v)
            }
            Op::Invoke {
                dst,
                kind,
                target,
                args,
            } => {
                let InvokeTarget::Method(m) = target else {
                    return refuse(Reason::Unmodelled, "call target");
                };
                let argv: Vec<EvalValue> = ir
                    .operands_of(args)
                    .iter()
                    .map(|&a| read(frame, a))
                    .collect::<EvalResult<_>>()?;
                let out = self.invoke_inner(kind, m, &argv)?;
                if let (Some(dst), Some(v)) = (dst, out) {
                    write(frame, dst, v);
                }
                Ok(())
            }
            Op::MonitorEnter { obj } | Op::MonitorExit { obj } => {
                let o = read(frame, obj)?;
                match &o {
                    EvalValue::Ref(id) if matches!(self.heap.get(*id), Some(Obj::Scratch(_))) => {
                        Ok(())
                    }
                    o if o.is_null() => self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        None,
                        "monitor on null",
                    ),
                    _ if self.is_sandbox() => Ok(()),
                    _ => refuse(
                        Reason::Unmodelled,
                        "monitor on an object the evaluation does not own",
                    ),
                }
            }
        }
    }

    /// The value of a constant.
    fn constant(
        &mut self,
        ir: &MethodIr,
        dst: dexrs_ir::ValueId,
        value: ConstValue,
    ) -> EvalResult<EvalValue> {
        Ok(match value {
            ConstValue::I32(v) => EvalValue::I32(v),
            ConstValue::I64(v) => EvalValue::I64(v),
            ConstValue::String(_) | ConstValue::Text(_) => {
                let units = ir
                    .const_string(self.cx.program.symbols(), dst)
                    .ok_or(Refusal::new(Reason::Unmodelled, "string constant"))?
                    .into_owned();
                self.heap.string(units)?
            }
            ConstValue::Class(ty) => {
                let d = self.desc(ty);
                self.note_type_api(d)?;
                EvalValue::Class(Rc::from(d))
            }
            ConstValue::MethodHandle(_) | ConstValue::MethodType(_) => {
                return refuse(Reason::Unmodelled, "method handle or type constant");
            }
        })
    }

    /// An array index; negative indices throw `ArrayIndexOutOfBoundsException`.
    fn index_checked(&mut self, v: &EvalValue) -> EvalResult<usize> {
        match v {
            EvalValue::I32(i) if *i >= 0 => Ok(*i as usize),
            EvalValue::I32(i) => {
                let msg = format!("index={i}");
                self.throw_runtime(
                    "Ljava/lang/ArrayIndexOutOfBoundsException;",
                    Some(&msg),
                    "negative index",
                )
            }
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque index"),
            _ => refuse(Reason::Unmodelled, "index"),
        }
    }

    /// `aput` of `v` at `i` into array `a`.
    pub(crate) fn array_put(
        &mut self,
        a: &EvalValue,
        kind: ElemKind,
        i: usize,
        v: EvalValue,
    ) -> EvalResult<()> {
        let (len, ty, origin, data_ok) = match self.heap.array_of(a)? {
            Some(arr) => (
                arr.data.len(),
                Rc::clone(&arr.ty),
                arr.origin,
                kind_matches(kind, &arr.data),
            ),
            None => {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    None,
                    "aput on null",
                );
            }
        };
        if !data_ok {
            return refuse(Reason::Unmodelled, "aput kind");
        }
        if i >= len {
            let msg = format!("length={len}; index={i}");
            return self.throw_runtime(
                "Ljava/lang/ArrayIndexOutOfBoundsException;",
                Some(&msg),
                "ArrayIndexOutOfBoundsException",
            );
        }
        if kind == ElemKind::Object && !v.is_null() {
            let component = ty.get(1..).unwrap_or("");
            if !self.fits(&v, component)? {
                return self.throw_runtime(
                    "Ljava/lang/ArrayStoreException;",
                    None,
                    "ArrayStoreException",
                );
            }
        }
        if let Origin::Arg {
            slot,
            writable: true,
        } = origin
        {
            self.effects.written_args.insert(slot);
        }
        let arr = self.heap.array_mut(a)?;
        if !arr.data.set(i, v) {
            return refuse(Reason::Unmodelled, "aput value");
        }
        Ok(())
    }

    /// `fill-array-data` of `payload` into array `a`.
    fn fill_array_data(&mut self, a: &EvalValue, payload: &ArrayData) -> EvalResult<()> {
        let (len, origin, width) = match self.heap.array_of(a)? {
            Some(arr) => {
                let width = match &arr.data {
                    ArrData::Z(_) | ArrData::B(_) => 1,
                    ArrData::C(_) | ArrData::S(_) => 2,
                    ArrData::I(_) | ArrData::F(_) => 4,
                    ArrData::J(_) | ArrData::D(_) => 8,
                    ArrData::L(_) => {
                        return refuse(Reason::Unmodelled, "fill-array-data of references");
                    }
                };
                (arr.data.len(), arr.origin, width)
            }
            None => {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    None,
                    "fill-array-data on null",
                );
            }
        };
        if usize::from(payload.element_width) != width {
            return refuse(Reason::Unmodelled, "fill-array-data width");
        }
        let n = payload.len();
        if n > len {
            return self.throw_runtime(
                "Ljava/lang/ArrayIndexOutOfBoundsException;",
                None,
                "ArrayIndexOutOfBoundsException",
            );
        }
        self.charge(n as u64)?;
        if let Origin::Arg {
            slot,
            writable: true,
        } = origin
        {
            self.effects.written_args.insert(slot);
        }
        let arr = self.heap.array_mut(a)?;
        for i in 0..n {
            let raw = payload
                .value(i)
                .ok_or(Refusal::new(Reason::Unmodelled, "payload"))?;
            let v = if width == 8 {
                EvalValue::I64(raw as i64)
            } else {
                EvalValue::I32(raw as u32 as i32)
            };
            let v = match (&arr.data, width) {
                (ArrData::B(_) | ArrData::Z(_), _) => EvalValue::I32(i32::from(raw as u8 as i8)),
                (ArrData::S(_), _) => EvalValue::I32(i32::from(raw as u16 as i16)),
                (ArrData::C(_), _) => EvalValue::I32(i32::from(raw as u16)),
                _ => v,
            };
            arr.data.set(i, v);
        }
        Ok(())
    }

    /// The canonical field of an instance field reference (its resolved definition) and
    /// its type's descriptor.
    fn instance_field(&self, f: FieldId) -> EvalResult<(FieldId, &'a str)> {
        let p: &'a dexrs_model::Program<'_> = self.cx.program;
        let s = p.symbols();
        let ty = s
            .get_field(f)
            .map(|fs| s.type_desc(fs.ty))
            .ok_or(Refusal::new(Reason::Unmodelled, "field id"))?;
        match p.resolve_field_def(f) {
            Some((class, idx)) => {
                let cd = p
                    .get_class_by_id(class)
                    .ok_or(Refusal::new(Reason::Unmodelled, "class"))?;
                let fd = cd
                    .fields
                    .get(idx)
                    .ok_or(Refusal::new(Reason::Unmodelled, "field"))?;
                if fd.is_static {
                    return refuse(Reason::Throws, "IncompatibleClassChangeError");
                }
                Ok((fd.id, ty))
            }
            None => refuse(Reason::Unmodelled, "instance field outside the program"),
        }
    }

    pub(crate) fn instance_get(
        &mut self,
        o: &EvalValue,
        key: FieldId,
        ty: &str,
    ) -> EvalResult<EvalValue> {
        if self.is_sandbox() && !o.is_null() {
            if let Some(val) = self.try_android_instance_get(o, key)? {
                return Ok(val);
            }
        }
        match o {
            o if o.is_null() => {
                self.throw_runtime("Ljava/lang/NullPointerException;", None, "iget on null")
            }
            EvalValue::Ref(id) => match self.heap.get(*id) {
                Some(Obj::Scratch(s)) => Ok(s
                    .fields
                    .get(&key)
                    .cloned()
                    .unwrap_or_else(|| default_of(ty))),
                _ => refuse(
                    Reason::Unmodelled,
                    "iget on an object the evaluation does not own",
                ),
            },
            // A read through a frozen singleton (§10.6; facts5's arm, eval/frozen.rs).
            EvalValue::Opaque(_) => match self.frozen_get(o, key)? {
                Some(v) => Ok(v),
                None => refuse(Reason::Opaque, "iget on opaque"),
            },
            _ => refuse(Reason::Unmodelled, "iget"),
        }
    }

    pub(crate) fn instance_put(
        &mut self,
        o: &EvalValue,
        key: FieldId,
        ty: &str,
        v: EvalValue,
    ) -> EvalResult<()> {
        let v = if is_reference(ty) && v.is_null() {
            EvalValue::Null
        } else {
            v
        };
        match o {
            o if o.is_null() => {
                self.throw_runtime("Ljava/lang/NullPointerException;", None, "iput on null")
            }
            EvalValue::Ref(id) => match self.heap.get_mut(*id) {
                Some(Obj::Scratch(s)) => {
                    s.fields.insert(key, v);
                    Ok(())
                }
                _ => refuse(
                    Reason::Store,
                    "iput into an object the evaluation does not own",
                ),
            },
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "iput on opaque"),
            _ => refuse(Reason::Unmodelled, "iput"),
        }
    }

    /// `sget` of `field` at a site in method `site` (§5.2).
    pub(crate) fn static_get(
        &mut self,
        site: dexrs_model::MethodId,
        field: FieldId,
    ) -> EvalResult<EvalValue> {
        let p: &'a dexrs_model::Program<'_> = self.cx.program;
        let s = p.symbols();
        let fs = *s
            .get_field(field)
            .ok_or(Refusal::new(Reason::Unmodelled, "field id"))?;
        let ty = s.type_desc(fs.ty);
        if self.is_sandbox() {
            let class_desc = s.type_desc(fs.class);
            let field_name = s.get_string(fs.name).unwrap_or("");
            if let Some(mocked) = self.try_mock_field(class_desc, field_name, ty) {
                return mocked;
            }
        }
        match p.resolve_field(field) {
            Resolution::Defined { class, def }
            | Resolution::DefinedInSuper {
                found: class, def, ..
            } => {
                let cd = p
                    .get_class_by_id(class)
                    .ok_or(Refusal::new(Reason::Unmodelled, "class"))?;
                let fd = *cd
                    .fields
                    .get(def)
                    .ok_or(Refusal::new(Reason::Unmodelled, "field"))?;
                if !fd.is_static {
                    return self.throw_runtime(
                        "Ljava/lang/IncompatibleClassChangeError;",
                        None,
                        "IncompatibleClassChangeError",
                    );
                }
                let decl = cd.ty;
                self.note_init(decl);
                if let Some(res) = self.env_program_static_get(decl, fd.id, ty) {
                    return res;
                }
                if let Some(sim) = &self.sim {
                    if sim.classes.contains(&decl) {
                        return sim
                            .statics
                            .get(&fd.id)
                            .cloned()
                            .ok_or(Refusal::new(Reason::Unmodelled, "static not stored yet"));
                    }
                }
                match self.cx.facts.static_kind(fd.id) {
                    // An integral junk static is an integer of unknown parity (§4.8): its value
                    // reaches only arithmetic and skipped stores, so it may flow through them.
                    Some(StaticKind::Junk) if matches!(ty, "I" | "J" | "S" | "B" | "C") => {
                        return Ok(EvalValue::Par(None));
                    }
                    Some(StaticKind::Junk) => return Ok(self.opaque(ty, None)),
                    Some(StaticKind::Parity(odd)) => return Ok(EvalValue::Par(Some(odd))),
                    None => {}
                }
                // A frozen singleton (§10.6; facts5's arm, eval/frozen.rs).
                if let Some(v) = self.frozen_static(fd.id, site) {
                    return Ok(v);
                }
                if let Some(v) = self.statics.get(&fd.id) {
                    return Ok(v.clone());
                }
                let facts: &'a crate::facts::EvalFacts = self.cx.facts;
                let Some(w) = facts.static_value(fd.id, site) else {
                    return if self.cx.facts.static_fact(fd.id).is_some() {
                        refuse(
                            Reason::ClinitOrder,
                            "static read during its class's initialisation",
                        )
                    } else {
                        refuse(Reason::Mutable, "static without a recorded value")
                    };
                };
                // Importing a table builds its elements: one unit per element and code unit
                // (§1.5), once per evaluation (the import is cached below).
                self.charge(crate::value::wire_units(w) as u64)?;
                let v = self.heap.import_with(w, Origin::Static(fd.id))?;
                self.statics.insert(fd.id, v.clone());
                Ok(v)
            }
            Resolution::External {
                kind: ExternalKind::Framework,
            } => {
                let (decl, _) = p
                    .resolve_field_decl(field)
                    .ok_or(Refusal::new(Reason::Unmodelled, "framework field"))?;
                let class = s.type_desc(decl);
                let name = s.get_string(fs.name).unwrap_or("");
                self.note_init(decl);
                let Some(row) = jdk::lookup(class, name, ty) else {
                    self.note_api(None, Missing::Linkage)?;
                    return Ok(self.opaque(ty, None));
                };
                self.note_api(Some(row.api), Missing::Linkage)?;
                match row.imp {
                    Some(imp) => {
                        imp(self, row, &[])?.ok_or(Refusal::new(Reason::Unmodelled, "static field"))
                    }
                    None if row.home == jdk::Home::Helper => self.helper_field(row),
                    None => Ok(self.opaque(ty, None)),
                }
            }
            Resolution::External { .. } => refuse(Reason::Unmodelled, "external field"),
            Resolution::Unresolved => refuse(Reason::Throws, "unresolved field"),
        }
    }

    /// `sput` of `v` into `field` (§5.2): only a simulation's own statics, and the skipped
    /// stores of junk and parity statics (or any program static in `EvalMode::Sandbox`).
    fn static_put(&mut self, field: FieldId, v: EvalValue) -> EvalResult<()> {
        let p = self.cx.program;
        if let Some(res) = self.env_static_put_framework(field, v.clone()) {
            return res;
        }
        let Some((class, def)) = p.resolve_field_def(field) else {
            return refuse(Reason::Store, "store into a framework static");
        };
        let cd = p
            .get_class_by_id(class)
            .ok_or(Refusal::new(Reason::Unmodelled, "class"))?;
        let fd = *cd
            .fields
            .get(def)
            .ok_or(Refusal::new(Reason::Unmodelled, "field"))?;
        let decl = cd.ty;
        self.note_init(decl);
        let ty_desc = p
            .symbols()
            .get_field(fd.id)
            .map_or("", |fs| p.symbols().type_desc(fs.ty));
        if let Some(res) = self.env_program_static_put(decl, fd.id, ty_desc, v.clone()) {
            return res;
        }
        if let Some(sim) = &mut self.sim {
            if sim.classes.contains(&decl) {
                if matches!(v, EvalValue::Par(_)) {
                    return refuse(Reason::Opaque, "parity value stored");
                }
                sim.statics.insert(fd.id, v.clone());
                sim.stores.push((fd.id, v));
                return Ok(());
            }
        }
        if self.cx.facts.static_kind(fd.id).is_some() {
            self.effects.stores = true;
            return Ok(());
        }
        refuse(Reason::Store, "static store")
    }

    /// `new-instance` of `ty` (§5.2): a scratch object of a program class whose
    /// initialisation is guaranteed or init-pure and whose superclasses up to `Object` are
    /// program classes; an uninitialised modelled framework object.
    pub(crate) fn new_instance(&mut self, ty: TypeId) -> EvalResult<EvalValue> {
        let desc = self.desc(ty);
        self.note_init(ty);
        if self.is_program_class(ty) {
            let p = self.cx.program;
            if p.class(ty)
                .is_some_and(|c| c.is_abstract() || c.is_interface())
            {
                return self.throw_runtime(
                    "Ljava/lang/InstantiationError;",
                    None,
                    "InstantiationError",
                );
            }
            if self.is_sandbox() {
                self.ensure_clinit(ty)?;
                let class = self.class_name(ty);
                let id = self.heap.alloc(Obj::Scratch(ScratchObj {
                    class,
                    fields: BTreeMap::new(),
                }))?;
                return Ok(EvalValue::Ref(id));
            }
            let mut chain = p.superclass_chain(ty);
            let mut walked: u64 = 0;
            let mut hit_throwable = false;
            for c in chain.by_ref().take(4096) {
                walked += 1;
                if self.is_program_class(c) {
                    continue;
                }
                let super_desc = self.desc(c);
                if super_desc == "Ljava/lang/Object;" {
                    continue;
                }
                if jdk::is_modelled_throwable(super_desc) {
                    hit_throwable = true;
                    continue;
                }
                return Err(Refusal::new(
                    Reason::Unmodelled,
                    "scratch object with a framework superclass",
                )
                .with_message(format!("superclass {super_desc} is not modelled")));
            }
            // The walk is work: one unit per class (§1.5).
            self.charge(walked)?;
            let end_ok = match chain.end() {
                Some(dexrs_model::ChainEnd::Root) => true,
                Some(dexrs_model::ChainEnd::External) => hit_throwable,
                _ => false,
            };
            if !end_ok {
                return refuse(Reason::Unmodelled, "superclass chain");
            }
            if !self.init_guaranteed(ty)? && !self.cx.facts.init_pure(ty) {
                return refuse(
                    Reason::ClinitOrder,
                    "class initialisation not guaranteed or init-pure",
                );
            }
            let class = self.class_name(ty);
            let id = self.heap.alloc(Obj::Scratch(ScratchObj {
                class,
                fields: BTreeMap::new(),
            }))?;
            return Ok(EvalValue::Ref(id));
        }
        match desc {
            "Ljava/lang/String;"
            | "Ljava/lang/StringBuilder;"
            | "Ljava/lang/StringBuffer;"
            | "Ljava/util/Random;"
            | "Ljava/lang/Object;"
            | "Ljava/io/ByteArrayInputStream;"
            | "Ljava/io/ByteArrayOutputStream;"
            | "Ljava/io/DataInputStream;"
            | "Ljava/io/BufferedInputStream;"
            | "Ljava/util/zip/CRC32;"
            | "Ljava/util/zip/Adler32;" => {
                self.note_type_api(desc)?;
                let class = self.class_name(ty);
                let id = self.heap.alloc(Obj::Uninit(class))?;
                Ok(EvalValue::Ref(id))
            }
            d if jdk::is_modelled_throwable(d) => {
                self.note_type_api(desc)?;
                let class = self.class_name(ty);
                let id = self.heap.alloc(Obj::Uninit(class))?;
                Ok(EvalValue::Ref(id))
            }
            d if self.is_sandbox()
                && crate::android_sandbox::is_constructible_android_class(d)
                && !self.is_abstract_or_interface_framework_class(d) =>
            {
                let class = self.class_name(ty);
                self.heap.alloc(Obj::Uninit(class)).map(EvalValue::Ref)
            }
            d if super::HELPER_CONSTRUCTED.contains(&d) => {
                // A JDK object of the helper (§3.4) or sandbox Protocol v2 session.
                if self.helper.jdk.is_none() && !self.has_sandbox_session() {
                    return Err(Refusal::new(
                        Reason::HelperAbsent,
                        "new-instance of a helper class",
                    )
                    .with_message(format!(
                        "new {desc} needs the JDK helper (drop --no-jdk-helper)"
                    )));
                }
                self.note_type_api(desc)?;
                let class = self.class_name(ty);
                let id = self.heap.alloc(Obj::Uninit(class))?;
                Ok(EvalValue::Ref(id))
            }
            _ => {
                if let Some(res) = self.env_new_instance(ty, desc) {
                    return res;
                }
                Err(
                    Refusal::new(Reason::Unmodelled, "new-instance of a framework class")
                        .with_message(format!("new {desc}: class not modelled by the sandbox")),
                )
            }
        }
    }

    /// Records the API level of the framework class named by `desc` (arrays by their
    /// element class; program classes and primitives name none), [`Evaluator::note_api`].
    fn note_type_api(&mut self, desc: &str) -> EvalResult<()> {
        let elem = desc.trim_start_matches('[');
        if !elem.starts_with('L') {
            return Ok(());
        }
        let s = self.cx.program.symbols();
        if let Some(t) = s.lookup_type(elem) {
            if self.is_program_class(t) {
                return Ok(());
            }
        }
        let api = jdk::class_api(elem);
        self.note_api(api, Missing::Linkage)
    }

    /// Whether non-null `v` may be stored where type `t` (a descriptor) is expected. An opaque
    /// value fits where [`opaque_fits`](Self::opaque_fits) holds for the static type it stands
    /// for (§5.1).
    pub(crate) fn fits(&self, v: &EvalValue, t: &str) -> EvalResult<bool> {
        if let Some(have) = self.opaque_type(v) {
            if self.opaque_fits(have, t) {
                return Ok(true);
            }
        }
        self.instance_of(v, t)
    }

    /// Whether every value an opaque value of static type `have` can hold at run time passes a
    /// cast to `target` (§5.1 as amended in plugin run P4c): `target` is `Object`, or `have`
    /// is a type the verifier enforces and a subtype of `target`. ART's verifier
    /// (`RegType::AssignableFrom`) and the JVM's (JVMS §4.10.1.2) let any reference be passed
    /// or stored where an interface is declared, so a value of static type `I` (or `I[]`, an
    /// interface's array) may be any object, and a cast of it to `I` may throw. A class type,
    /// a primitive array, and an array of a class are enforced; an interface, an array of one,
    /// and a class the program and the class set do not declare (an unknown declaration counts
    /// as an interface) are not.
    pub(crate) fn opaque_fits(&self, have: &str, target: &str) -> bool {
        if target == "Ljava/lang/Object;" {
            return true;
        }
        let elem = have.trim_start_matches('[');
        let enforced = if elem.starts_with('L') {
            let program = self.cx.program;
            program
                .symbols()
                .lookup_type(elem)
                .and_then(|t| program.class_decl(t))
                .is_some_and(|d| !d.class_access.is_interface())
        } else {
            have.starts_with('[') && elem.len() == 1
        };
        enforced && self.subtype(have, target).unwrap_or(false)
    }

    /// Whether non-null `v` is an instance of type `t` (a descriptor).
    pub(crate) fn instance_of(&self, v: &EvalValue, t: &str) -> EvalResult<bool> {
        if t == "Ljava/lang/Object;" {
            return match v {
                EvalValue::Opaque(_) => refuse(Reason::Opaque, "cast of opaque"),
                EvalValue::Par(_) | EvalValue::I32(_) | EvalValue::I64(_) => {
                    refuse(Reason::Unmodelled, "cast of a primitive")
                }
                _ => Ok(true),
            };
        }
        match v {
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "cast of opaque"),
            EvalValue::Class(_) => self.jdk_instance_of("Ljava/lang/Class;", t),
            EvalValue::Ref(id) => {
                let obj = self
                    .heap
                    .get(*id)
                    .ok_or(Refusal::new(Reason::Unmodelled, "dangling"))?;
                match obj {
                    Obj::Scratch(s) => self.subtype(&s.class, t),
                    Obj::Array(a) => self.array_subtype(&a.ty, t),
                    Obj::Uninit(_) => refuse(Reason::Unmodelled, "cast of an uninitialised object"),
                    other => {
                        let class = other.class();
                        self.jdk_instance_of(&class, t)
                    }
                }
            }
            _ => refuse(Reason::Unmodelled, "cast of a primitive"),
        }
    }

    /// Whether an instance of the modelled JDK class `class` is an instance of `t`: its own
    /// class and its JDK supertypes are; a program type, a box, an array type and the final
    /// classes the evaluator models are not (a modelled JDK class extends no program class
    /// and implements no program interface); any other framework type refuses.
    pub(super) fn jdk_instance_of(&self, class: &str, t: &str) -> EvalResult<bool> {
        if class == t || jdk::is_jdk_supertype(class, t) {
            return Ok(true);
        }
        if let Some(res) = self.proxy_subtype(class, t) {
            return res;
        }
        let s = self.cx.program.symbols();
        if self.is_sandbox() {
            if let (Some(a), Some(b)) = (s.lookup_type(class), s.lookup_type(t)) {
                match self.cx.program.is_subtype(a, b) {
                    dexrs_model::Subtype::Yes => return Ok(true),
                    dexrs_model::Subtype::No => return Ok(false),
                    dexrs_model::Subtype::Unknown => {}
                }
            }
        }
        let program_type = s.lookup_type(t).is_some_and(|ty| self.is_program_class(ty));
        if program_type || BoxKind::of_class(t).is_some() || t.starts_with('[') {
            return Ok(false);
        }
        let known = [
            "Ljava/lang/String;",
            "Ljava/lang/StringBuilder;",
            "Ljava/lang/StringBuffer;",
            "Ljava/lang/Class;",
            "Ljava/lang/StackTraceElement;",
            "Ljava/lang/Thread;",
        ];
        if known.contains(&t) {
            return Ok(false);
        }
        if jdk::is_exception_class(class) && jdk::is_exception_class(t) {
            return Ok(false);
        }
        refuse(Reason::Unmodelled, "cast to a framework type")
    }

    /// The descriptor of class `ty` as a shared name, one allocation per class and evaluator.
    fn class_name(&mut self, ty: TypeId) -> Rc<str> {
        let desc = self.desc(ty);
        Rc::clone(self.class_names.entry(ty).or_insert_with(|| Rc::from(desc)))
    }

    pub(crate) fn class_name_for_env(&mut self, ty: TypeId) -> Rc<str> {
        self.class_name(ty)
    }

    /// Whether program class `sub` is a subtype of `sup` (descriptors), by the program's
    /// hierarchy.
    pub(super) fn subtype(&self, sub: &str, sup: &str) -> EvalResult<bool> {
        if sub == sup {
            return Ok(true);
        }
        if sup.starts_with('[') {
            return Ok(false);
        }
        if self.env_is_subtype(sub, sup) {
            return Ok(true);
        }
        if let Some(res) = self.proxy_subtype(sub, sup) {
            return res;
        }
        // Between two classes the registry models, its hierarchy is complete.
        let registry = crate::registry::registry();
        let modelled =
            self.is_sandbox() && registry.get(sub).is_some() && registry.get(sup).is_some();
        let s = self.cx.program.symbols();
        let known = match (s.lookup_type(sub), s.lookup_type(sup)) {
            (Some(a), Some(b)) => self.cx.program.is_subtype(a, b),
            // A type the program never names cannot be a supertype it declares.
            (Some(_), None) if !sup.starts_with('L') => dexrs_model::Subtype::No,
            // A framework class no app can name, such as `libcore.reflect.TypeVariableImpl`, is
            // no app's class.
            (None, Some(b)) if self.is_program_class(b) && registry.get(sub).is_some() => {
                dexrs_model::Subtype::No
            }
            _ if !modelled => return refuse(Reason::Unmodelled, "subtype query"),
            _ => dexrs_model::Subtype::Unknown,
        };
        match known {
            dexrs_model::Subtype::Yes => Ok(true),
            dexrs_model::Subtype::No => Ok(false),
            dexrs_model::Subtype::Unknown if modelled => Ok(false),
            dexrs_model::Subtype::Unknown => refuse(Reason::Unmodelled, "subtype unknown"),
        }
    }

    /// Whether array type `have` is a subtype of `want`.
    pub(super) fn array_subtype(&self, have: &str, want: &str) -> EvalResult<bool> {
        if have == want || matches!(want, "Ljava/lang/Cloneable;" | "Ljava/io/Serializable;") {
            return Ok(true);
        }
        let (Some(h), Some(w)) = (have.strip_prefix('['), want.strip_prefix('[')) else {
            return Ok(false);
        };
        if !is_reference(h) || !is_reference(w) {
            return Ok(h == w);
        }
        if w == "Ljava/lang/Object;" {
            return Ok(true);
        }
        if h.starts_with('[') {
            return self.array_subtype(h, w);
        }
        if w.starts_with('[') {
            return Ok(false);
        }
        if h == "Ljava/lang/String;" {
            return Ok(jdk::is_jdk_supertype(h, w));
        }
        self.subtype(h, w)
    }
}

/// Whether an `aget`/`aput` of `kind` reads an array holding `data`.
fn kind_matches(kind: ElemKind, data: &ArrData) -> bool {
    matches!(
        (kind, data),
        (ElemKind::Int, ArrData::I(_) | ArrData::F(_))
            | (ElemKind::Wide, ArrData::J(_) | ArrData::D(_))
            | (ElemKind::Object, ArrData::L(_))
            | (ElemKind::Boolean, ArrData::Z(_))
            | (ElemKind::Byte, ArrData::B(_))
            | (ElemKind::Char, ArrData::C(_))
            | (ElemKind::Short, ArrData::S(_))
    )
}
