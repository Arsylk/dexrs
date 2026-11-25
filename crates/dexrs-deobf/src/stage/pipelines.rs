//! Replacement pipelines (`docs/PLUGINS.md` §4.4): the stage's last resolver, after
//! evaluation, folding and de-indirection, on already-resolved arguments (the plugin's
//! `ScriptPipelineResolver`, last in `StringDecryptPass:81-98`).
//!
//! One request per call whose target a pipeline's matcher selects and that the built-ins left
//! alone: an invoke of a method (not a constructor) whose result something reads, which no fold
//! replaced, no rewrite made direct and no collapse substituted, in a block the folded branches
//! still reach. The request carries what the knowledge pass proved of the call's operands:
//! constants (plain values included, which are known), static tables and the local arrays §5.5
//! knows; anything else is `unknown` with its declared type. Exact-id pipelines are asked
//! before predicate ones, each group in registration order; `keep`, `comment` and `fail` pass
//! to the next pipeline, and the first `replace` that passes the value boundary wins.
//!
//! A `replace` is the pipeline's assertion, not an evaluation (`docs/DEOBF.md` §11): its value
//! must be representable and assignable to the call's result type (and to its `targetType`
//! when it gives one), and pass §6.4's identity rule and §6.3's array rule as a built-in fold
//! does; otherwise it is refused (`unrepresentable`, `identity`) and the next pipeline gets a
//! turn. An accepted `replace` folds the call's result, records
//! `assumption: pipeline <name> <version>` with the [`Pipeline`](FoldKind::Pipeline)
//! category, and removes the call whatever its effects (the author asserts it has none the
//! program relies on). `cleanupArgs` names declared arguments whose array builds the
//! consumed-blob sweep may then remove once nothing else reads them. A `comment` (or a
//! `replace`'s comment) is a pipeline note; a `fail` counts `pipeline-fail`.
//!
//! A transport error, and a response that does not decode, is an infrastructure failure that
//! stops the run (`StageOutcome::Fatal`), as the helper's are (`docs/DEOBF.md` §3.4).
//!
//! Fuel: one unit per code unit of each request frame and of its response, charged on every
//! call. The host caches responses by (pipeline, request) for the run, so a cache hit returns
//! the same text the miss did and charges what the miss charged (§1.5); the stage cannot tell
//! the two apart, and needs not.

use dexrs_ir::{Fuel, InstId, InvokeKind, InvokeTarget, Op, ValueId};
use dexrs_plugin::{
    FoldKind, FoldRoot, JdkFailure, PipelineNote, PipelineRequest, PipelineResponse, WireValue,
};

use super::types::{
    MAX_FOLD_ARRAY_ELEMS, array_fold_elements, fits, is_reference, materialisable, method_types,
    retype,
};

/// `w` typed for a result of primitive type `desc` when it is an `int` in that type's range
/// (`boolean`, `byte`, `short`, `char`), or a `0` for a reference; `w` otherwise.
fn narrow(w: &WireValue, desc: &str) -> WireValue {
    match (w, desc) {
        (WireValue::Int(_), "Z" | "B" | "S" | "C") => retype(w, desc),
        (WireValue::Int(0), d) if is_reference(d) => retype(w, d),
        _ => w.clone(),
    }
}

/// Whether primitive constant `w` is of primitive type `desc`'s kind.
fn prim_of_kind(w: &WireValue, desc: &str) -> bool {
    matches!(
        (w, desc),
        (WireValue::Boolean(_), "Z")
            | (WireValue::Byte(_), "B")
            | (WireValue::Short(_), "S")
            | (WireValue::Char(_), "C")
            | (WireValue::Int(_), "I")
            | (WireValue::Long(_), "J")
            | (WireValue::Float(_), "F")
            | (WireValue::Double(_), "D")
    )
}
use super::{Anchor, Cleaner, Folded, Known};
use crate::refusal::{EvalResult, Reason, Refusal};

/// The most array elements and string code units one operand of a request may carry; a
/// larger one (a constant, a table or a local array) is sent as `unknown`, so that no frame
/// grows with a constant's or a table's size.
const MAX_OPERAND_UNITS: usize = 1 << 16;

impl Cleaner<'_, '_> {
    /// Asks the registered pipelines about every candidate call of the method
    /// (`script-pipelines`; nothing without a host or with no pipeline registered).
    pub(super) fn run_pipelines(&mut self, fuel: &mut Fuel) -> EvalResult<()> {
        let Some(host) = self.pipelines else {
            return Ok(());
        };
        if !self.cx.opts.script_pipelines || host.pipelines().is_empty() {
            return Ok(());
        }
        // Exact-id pipelines first, then predicate ones, each in registration order.
        let specs = host.pipelines();
        let mut order: Vec<usize> = (0..specs.len())
            .filter(|&k| specs.get(k).is_some_and(|p| p.matcher.exact_id().is_some()))
            .collect();
        order.extend(
            (0..specs.len())
                .filter(|&k| specs.get(k).is_some_and(|p| p.matcher.exact_id().is_none())),
        );
        let reachable = self.reach(&vec![false; self.ir.blocks.len()]);
        let rpo: Vec<_> = self.flow.dom().rpo().to_vec();
        for b in rpo {
            if !reachable.get(b.index()).copied().unwrap_or(false) {
                continue;
            }
            let Some(block) = self.ir.block(b) else {
                continue;
            };
            for &x in &block.insts {
                fuel.consume(1).map_err(Refusal::from)?;
                let Some(req) = self.pipeline_request(x, fuel)? else {
                    continue;
                };
                self.ask_pipelines(x, req, &order, fuel)?;
                self.charge_work(fuel)?;
            }
        }
        Ok(())
    }

    /// The request for call `x` when it is a candidate (`pipeline` left empty), `None`
    /// otherwise.
    fn pipeline_request(&self, x: InstId, fuel: &mut Fuel) -> EvalResult<Option<PipelineRequest>> {
        let s = self.cx.program.symbols();
        let Some(inst) = self.ir.inst(x) else {
            return Ok(None);
        };
        let Op::Invoke {
            dst: Some(d),
            kind,
            target: InvokeTarget::Method(m),
            args,
        } = inst.op
        else {
            return Ok(None);
        };
        if matches!(kind, InvokeKind::Polymorphic | InvokeKind::Custom)
            || !self.has_uses(d)
            || self.folds.contains_key(&d)
            || self.subst.contains_key(&d)
            || self.rewrites.contains_key(&x)
        {
            return Ok(None);
        }
        let Some(sym) = s.get_method(m) else {
            return Ok(None);
        };
        let name = s.get_string(sym.name).unwrap_or("");
        if name.starts_with('<') {
            return Ok(None);
        }
        let class = s.type_desc(sym.class);
        let descriptor = s.proto_descriptor(sym.proto);
        let Some((params, ret)) = method_types(s, m) else {
            return Ok(None);
        };
        let ops: Vec<ValueId> = self.ir.operands_of(args).to_vec();
        let instance = kind != InvokeKind::Static;
        if ops.len() != params.len() + usize::from(instance) {
            return Ok(None);
        }
        // The matchers read the call's names only: a call no pipeline selects costs no
        // operand.
        let Some(probe) =
            PipelineRequest::for_call(class, name, &descriptor, ret, None, Vec::new(), Vec::new())
        else {
            return Ok(None);
        };
        if !self
            .pipelines
            .is_some_and(|h| h.pipelines().iter().any(|p| p.matcher.matches(&probe)))
        {
            return Ok(None);
        }
        let mut raw = Vec::with_capacity(ops.len());
        for (k, &a) in ops.iter().enumerate() {
            let pdesc = if instance && k == 0 {
                class
            } else {
                params.get(k - usize::from(instance)).copied().unwrap_or("")
            };
            raw.push(self.operand_value(a, pdesc, x, fuel)?);
        }
        let known = |w: &WireValue| (!matches!(w, WireValue::Unknown { .. })).then(|| w.clone());
        let (receiver, declared) = if instance {
            let r = raw.first().and_then(known);
            (r, raw.get(1..).unwrap_or(&[]).iter().map(known).collect())
        } else {
            (None, raw.iter().map(known).collect())
        };
        Ok(PipelineRequest::for_call(
            class,
            name,
            &descriptor,
            ret,
            receiver,
            declared,
            raw,
        ))
    }

    /// What the request says of operand `a` of call `x`, declared `pdesc`: the constant the
    /// knowledge pass proved, a static table's contents, a local array's contents §5.5 knows
    /// at `x`, or `unknown`.
    fn operand_value(
        &self,
        a: ValueId,
        pdesc: &str,
        x: InstId,
        fuel: &mut Fuel,
    ) -> EvalResult<WireValue> {
        let unknown = || WireValue::Unknown {
            ty: pdesc.into(),
            receiver: false,
        };
        let small = |w: &WireValue| crate::value::wire_units(w) <= MAX_OPERAND_UNITS;
        // A value resting on a device range is no constant to a pipeline (§11.1).
        if self.taint_of(a).is_some() {
            return Ok(unknown());
        }
        match self.known.get(a.index()).cloned().flatten() {
            Some(Known::Value(w)) => Ok(if small(&w) {
                retype(&w, pdesc)
            } else {
                unknown()
            }),
            Some(Known::Table(t)) => Ok(if small(t.value) {
                t.value.clone()
            } else {
                unknown()
            }),
            None if pdesc.starts_with('[') => {
                let ka = self.local_array(a, x, self.cx.opts.max_elements(), fuel);
                if fuel.is_exhausted() {
                    return Err(Refusal::budget());
                }
                Ok(match ka {
                    Some(ka) if small(&ka.value) => ka.value,
                    _ => unknown(),
                })
            }
            None => Ok(unknown()),
        }
    }

    /// Asks the pipelines of `order` whose matchers select request `req` (of call `x`), in
    /// that order, until one replaces the call.
    fn ask_pipelines(
        &mut self,
        x: InstId,
        mut req: PipelineRequest,
        order: &[usize],
        fuel: &mut Fuel,
    ) -> EvalResult<()> {
        let Some(host) = self.pipelines else {
            return Ok(());
        };
        let Some(inst) = self.ir.inst(x).copied() else {
            return Ok(());
        };
        let Op::Invoke { dst: Some(d), .. } = inst.op else {
            return Ok(());
        };
        for &k in order {
            let Some(spec) = host.pipelines().get(k) else {
                continue;
            };
            if !spec.matcher.matches(&req) {
                continue;
            }
            req.pipeline = spec.name.clone();
            let frame = req.frame();
            fuel.consume(frame.len() as u64).map_err(Refusal::from)?;
            let text = match host.call(k, &frame) {
                Ok(t) => t,
                Err(f) => return Err(self.pipeline_failed(f)),
            };
            fuel.consume(text.len() as u64).map_err(Refusal::from)?;
            let response = match PipelineResponse::parse(&text) {
                Ok(r) => r,
                Err(e) => {
                    return Err(self.pipeline_failed(JdkFailure::new(format!(
                        "pipeline {}: malformed response: {e}",
                        spec.name
                    ))));
                }
            };
            match response {
                PipelineResponse::Keep => {}
                PipelineResponse::Comment { comment } => {
                    self.pipeline_note(inst.at, &spec.name, comment);
                }
                PipelineResponse::Fail { .. } => self.record.refuse("pipeline-fail"),
                PipelineResponse::Replace {
                    value,
                    target_type,
                    cleanup_args,
                    comment,
                } => {
                    let value =
                        match self.pipeline_value(x, d, &value, target_type.as_deref(), &req) {
                            Ok(v) => v,
                            Err(why) => {
                                self.record.refuse(why.name());
                                continue;
                            }
                        };
                    let root = self.pipeline_root(x, &req);
                    self.folds.insert(
                        d,
                        Folded {
                            value,
                            kind: FoldKind::Pipeline,
                            root,
                            at: inst.at,
                            anchor: Anchor::After(x),
                            except: None,
                            assumption: Some(
                                format!("pipeline {} {}", spec.name, spec.version).into(),
                            ),
                        },
                    );
                    self.pipeline_replaced.insert(x);
                    if let Some(c) = comment {
                        self.pipeline_note(inst.at, &spec.name, c);
                    }
                    self.cleanup_args(x, &cleanup_args);
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// The fold root of a replacement of call `x` asked with `req` (§12.2): the call with the
    /// operands the request carried, `Other` when it does not pass [`FoldRoot::check`].
    fn pipeline_root(&self, x: InstId, req: &PipelineRequest) -> FoldRoot {
        let s = self.cx.program.symbols();
        let Some(Op::Invoke {
            kind,
            target: InvokeTarget::Method(m),
            ..
        }) = self.ir.inst(x).map(|i| i.op)
        else {
            return FoldRoot::Other;
        };
        let Some(sym) = s.get_method(m) else {
            return FoldRoot::Other;
        };
        let instance = kind != InvokeKind::Static;
        let root = FoldRoot::Call {
            class: s.type_desc(sym.class).into(),
            name: s.get_string(sym.name).unwrap_or("").into(),
            descriptor: s.proto_descriptor(sym.proto).into(),
            receiver: if instance {
                req.raw_args.first().cloned()
            } else {
                None
            },
            args: req
                .raw_args
                .get(usize::from(instance)..)
                .unwrap_or(&[])
                .to_vec(),
        };
        if root.check().is_ok() {
            root
        } else {
            FoldRoot::Other
        }
    }

    /// Records infrastructure failure `f` of the pipeline host; the refusal that stops the
    /// stage (`clean` returns `Fatal` with the failure).
    fn pipeline_failed(&mut self, f: JdkFailure) -> Refusal {
        if self.pipeline_failure.is_none() {
            self.pipeline_failure = Some(f);
        }
        Refusal::new(Reason::HelperFailure, "pipeline host failure")
    }

    /// Adds a pipeline note for the call at `at`.
    fn pipeline_note(&mut self, at: dexrs_model::CodeUnit, pipeline: &str, text: Box<str>) {
        self.record.notes.push(PipelineNote {
            at,
            pipeline: pipeline.into(),
            text,
        });
    }

    /// The value boundary of a replacement `w` of the result `d` of call `x`
    /// (`docs/DEOBF.md` §6.3, §6.4): the value typed by the call's result type, or the
    /// refusal's reason. A primitive must be of the result's kind (an `int` stands for a
    /// `boolean`, `byte`, `short` or `char` in its range); a reference must be assignable to
    /// the result's type as far as the descriptors decide, and so must the value be to the
    /// response's `targetType`.
    fn pipeline_value(
        &self,
        x: InstId,
        d: ValueId,
        w: &WireValue,
        target_type: Option<&str>,
        req: &PipelineRequest,
    ) -> Result<WireValue, Reason> {
        if !materialisable(w) || w.check().is_err() || !self.interned(w) {
            return Err(Reason::Unrepresentable);
        }
        if matches!(w, WireValue::Array(_)) && array_fold_elements(w) > MAX_FOLD_ARRAY_ELEMS {
            return Err(Reason::Size);
        }
        let ret = &*req.return_type;
        let typed = narrow(w, ret);
        let fits_type = |t: &str| {
            if is_reference(t) {
                fits(&typed, t)
            } else {
                prim_of_kind(&typed, t)
            }
        };
        if !fits_type(ret) || target_type.is_some_and(|t| !fits_type(t)) {
            return Err(Reason::Unrepresentable);
        }
        if matches!(typed, WireValue::Array(_)) && self.anchor_has_catches(Anchor::After(x)) {
            return Err(Reason::Unrepresentable);
        }
        if matches!(typed, WireValue::String(_)) && self.identity_observed(d) {
            return Err(Reason::Identity);
        }
        Ok(typed)
    }

    /// Marks the array builds of call `x`'s declared arguments `indices` for the consumed-blob
    /// sweep.
    fn cleanup_args(&mut self, x: InstId, indices: &[u32]) {
        let Some(inst) = self.ir.inst(x) else {
            return;
        };
        let Op::Invoke { kind, args, .. } = inst.op else {
            return;
        };
        let ops = self.ir.operands_of(args);
        let skip = usize::from(kind != InvokeKind::Static);
        for &k in indices {
            let Some(&v) = usize::try_from(k)
                .ok()
                .and_then(|k| k.checked_add(skip))
                .and_then(|k| ops.get(k))
            else {
                continue;
            };
            let built = self
                .def_inst(v)
                .and_then(|i| self.ir.inst(i))
                .is_some_and(|i| matches!(i.op, Op::NewArray { .. } | Op::FilledNewArray { .. }));
            if built {
                self.blob_args.insert(v);
            }
        }
    }
}
