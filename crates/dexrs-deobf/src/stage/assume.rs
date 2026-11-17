//! The stage's side of the assumption modes (`docs/DEOBF.md` §11): device ranges (§11.1) and
//! the appended-key decryptor (§11.2).
//!
//! **Device ranges.** A root call of a device- or clock-dependent getter is refused by the
//! evaluator with its range ([`RangeValue`], `CallOutcome::range`). The knowledge pass keeps the
//! range of such a value ([`Cleaner::ranges`]) and carries it through the arithmetic,
//! conversions and comparisons of the caller's IR by the plugin's range algebra; a result that
//! is one point is a value only under the assumption that the getters stay in their ranges.
//! With `device-ranges` on it becomes a known value *tainted* by those getters
//! ([`Cleaner::taint`]): every fold computed from a tainted value is an assumption fold
//! ([`FoldKind::Assumption`](dexrs_plugin::FoldKind::Assumption), its record naming the
//! ranges, §12.2), and so is a branch it decides (§7.4's last sentence). With the mode off the
//! value stays unknown and the site is counted once, where the range first collapses to a
//! point (or decides a branch): `would_fold` with mode `device-ranges` (§12.3). A tainted value
//! is taken by the direct operand of an operation, a root call's argument, an out-param
//! writer's argument and a replay's leaf, each of which carries the taint to what it folds; a
//! builder replay, a pipeline request and a reflective lookup do not take one (they treat it
//! as unknown).
//!
//! **Appended-key decryptor.** With `appended-key-cipher` on, a call the built-ins left alone
//! of a candidate method (§11.2: a static method of descriptor `decryptor-desc` whose body
//! calls `Cipher.doFinal`, or, when `decryptor-class` names a class, any method of it with
//! that descriptor, `StringDecryptPass.isDecryptCall`) whose blob (its first declared argument,
//! a `byte[]`) the stage knows is read as "decrypt the blob with `cipher` and its last
//! `key-tail-len` bytes as the key" through the helper
//! ([`Evaluator::appended_key`](crate::Evaluator::appended_key)). A printable result folds as
//! an assumption fold and the call goes, as the plugin replaced it: under the assumption the
//! call is that decryption and nothing more. A discard (§11.2's printable test, a throw, a
//! short blob) is counted. With the mode off, each such call with a known blob is counted as a
//! site the mode would fold (no decryption is attempted).

use dexrs_ir::{Fuel, InstId, InvokeKind, InvokeTarget, Op, ValueId};
use dexrs_model::{CodeUnit, MethodId};
use dexrs_plugin::{AssumptionSite, FoldKind, FoldRoot, WireArray, WireValue};

use super::types::{STRING, method_types};
use super::{Anchor, Cleaner, Known};
use crate::jdk::appended::{AppendedKeyOutcome, Discard};
use crate::jdk::ranges::{RangeSources, RangeValue};
use crate::refusal::{EvalResult, Reason, Refusal};

/// The record key under which a method counts the appended-key results §11.2 discarded (not a
/// refusal: the report counts them apart, §12.3).
pub const APPENDED_DISCARD_KEY: &str = "assumes-appended-key-discard";

/// The mode name of §11.1.
const DEVICE_RANGES: &str = "device-ranges";

/// The mode name of §11.2.
const APPENDED_KEY: &str = "appended-key-cipher";

impl Cleaner<'_, '_> {
    /// The range proven for `v`: a range of the getters, or a constant (no sources).
    pub(super) fn range_or_constant(&self, v: ValueId) -> Option<RangeValue> {
        if let Some(r) = self.ranges.get(&v) {
            return Some(*r);
        }
        self.value_of(v).and_then(RangeValue::constant)
    }

    /// Whether `v` is known as a range that is not one point.
    fn spread(&self, v: ValueId) -> bool {
        self.ranges.get(&v).is_some_and(|r| r.singleton().is_none())
    }

    /// The device ranges value `v`'s known constant rests on (mode on only).
    pub(super) fn taint_of(&self, v: ValueId) -> Option<RangeSources> {
        self.taint.get(v.index()).copied().flatten()
    }

    /// Adds `s` to the assumption the next fold rests on.
    pub(super) fn add_pending(&mut self, s: RangeSources) {
        if s.is_empty() {
            return;
        }
        self.pending_ranges = Some(self.pending_ranges.unwrap_or_default().union(s));
    }

    /// The union of the taints of instruction `i`'s operands, `None` when none is tainted.
    pub(super) fn operand_taint(&self, i: InstId) -> Option<RangeSources> {
        let inst = self.ir.inst(i)?;
        let mut out: Option<RangeSources> = None;
        for u in self.ir.uses_of(inst) {
            if let Some(t) = self.taint_of(u) {
                out = Some(out.unwrap_or_default().union(t));
            }
        }
        out
    }

    /// The result `r` of operation `i` over ranges, defining `dst`: kept as a range, and when
    /// it is one point resting on getters, the value under the assumption (mode on: folded and
    /// tainted) or a site the mode would fold (mode off, counted where the range first becomes
    /// one point: `collapsed` tells whether an operand was a range of more than one value).
    pub(super) fn range_result(
        &mut self,
        i: InstId,
        dst: ValueId,
        r: RangeValue,
        collapsed: bool,
    ) -> EvalResult<()> {
        let Some(w) = r.singleton().filter(|_| !r.sources.is_empty()) else {
            self.ranges.insert(dst, r);
            return Ok(());
        };
        let at = self.ir.inst(i).map_or(CodeUnit(0), |x| x.at);
        if !self.cx.opts.device_ranges {
            self.ranges.insert(dst, r);
            if collapsed {
                self.record.would_fold.push(AssumptionSite {
                    at,
                    mode: DEVICE_RANGES,
                });
            }
            return Ok(());
        }
        self.add_pending(r.sources);
        if let Some(slot) = self.taint.get_mut(dst.index()) {
            *slot = Some(self.pending_ranges.unwrap_or(r.sources));
        }
        self.fold_arith(dst, w, at, i)
    }

    /// Unary operation `op` over a range operand `src` (`dst = op src`).
    pub(super) fn range_unary(
        &mut self,
        i: InstId,
        dst: ValueId,
        op: dexrs_ir::UnOp,
        src: ValueId,
    ) -> EvalResult<()> {
        if !self.ranges.contains_key(&src) {
            return Ok(());
        }
        let Some(a) = self.range_or_constant(src) else {
            return Ok(());
        };
        let Some(r) = RangeValue::unary(op, &a) else {
            return Ok(());
        };
        let collapsed = self.spread(src);
        self.range_result(i, dst, r, collapsed)
    }

    /// Binary operation `op` of kind `kind` with a range operand.
    pub(super) fn range_binary(
        &mut self,
        i: InstId,
        dst: ValueId,
        op: dexrs_ir::BinOp,
        kind: dexrs_ir::NumKind,
        lhs: ValueId,
        rhs: ValueId,
    ) -> EvalResult<()> {
        if !self.ranges.contains_key(&lhs) && !self.ranges.contains_key(&rhs) {
            return Ok(());
        }
        let (Some(a), Some(b)) = (self.range_or_constant(lhs), self.range_or_constant(rhs)) else {
            return Ok(());
        };
        let Some(r) = RangeValue::binary(op, kind, &a, &b) else {
            return Ok(());
        };
        let collapsed = self.spread(lhs) || self.spread(rhs);
        self.range_result(i, dst, r, collapsed)
    }

    /// Comparison `op` with a range operand.
    pub(super) fn range_compare(
        &mut self,
        i: InstId,
        dst: ValueId,
        op: dexrs_ir::CmpOp,
        lhs: ValueId,
        rhs: ValueId,
    ) -> EvalResult<()> {
        if !self.ranges.contains_key(&lhs) && !self.ranges.contains_key(&rhs) {
            return Ok(());
        }
        let (Some(a), Some(b)) = (self.range_or_constant(lhs), self.range_or_constant(rhs)) else {
            return Ok(());
        };
        let Some(r) = RangeValue::compare(op, &a, &b) else {
            return Ok(());
        };
        let collapsed = self.spread(lhs) || self.spread(rhs);
        self.range_result(i, dst, r, collapsed)
    }

    /// The edge a terminator takes for every value of its range operands (§7.4's last
    /// sentence): `Some((holds or key, sources))`, `None` when the ranges do not decide it or no
    /// operand is a range.
    pub(super) fn range_condition(
        &self,
        cond: dexrs_ir::Cond,
        lhs: ValueId,
        rhs: Option<ValueId>,
    ) -> Option<(bool, RangeSources)> {
        if !self.ranges.contains_key(&lhs) && !rhs.is_some_and(|r| self.ranges.contains_key(&r)) {
            return None;
        }
        let a = self.range_or_constant(lhs)?;
        let b = match rhs {
            Some(r) => Some(self.range_or_constant(r)?),
            None => None,
        };
        let holds = RangeValue::condition(cond, &a, b.as_ref())?;
        let sources = b.map_or(a.sources, |b| a.sources.union(b.sources));
        (!sources.is_empty()).then_some((holds, sources))
    }

    /// Records a would-fold site of `device-ranges` at code unit `at`.
    pub(super) fn would_fold_range(&mut self, at: CodeUnit) {
        self.record.would_fold.push(AssumptionSite {
            at,
            mode: DEVICE_RANGES,
        });
    }

    /// §11.2's resolver over every call of the method the built-ins left alone.
    pub(super) fn appended_keys(&mut self, fuel: &mut Fuel) -> EvalResult<()> {
        let opts = self.cx.opts;
        let reachable = self.reach(&vec![false; self.ir.blocks.len()]);
        let rpo: Vec<_> = self.flow.dom().rpo().to_vec();
        let mut memo: std::collections::BTreeMap<MethodId, bool> =
            std::collections::BTreeMap::new();
        for b in rpo {
            if !reachable.get(b.index()).copied().unwrap_or(false) {
                continue;
            }
            let Some(block) = self.ir.block(b) else {
                continue;
            };
            for &x in &block.insts {
                let Some((m, d, blob)) = self.appended_call(x) else {
                    continue;
                };
                fuel.consume(1).map_err(Refusal::from)?;
                let candidate = if let Some(&c) = memo.get(&m) {
                    c
                } else {
                    let c = self.appended_candidate(m, fuel)?;
                    memo.insert(m, c);
                    c
                };
                if !candidate {
                    continue;
                }
                let Some(bytes) = self.known_bytes(blob, x, fuel)? else {
                    continue;
                };
                let Some(at) = self.ir.inst(x).map(|i| i.at) else {
                    continue;
                };
                if !opts.appended_key_cipher {
                    self.record.would_fold.push(AssumptionSite {
                        at,
                        mode: APPENDED_KEY,
                    });
                    continue;
                }
                match self.ev.appended_key(&bytes, fuel) {
                    AppendedKeyOutcome::Decrypted { value, assumption } => {
                        if !matches!(value, WireValue::String(_)) || self.identity_observed(d) {
                            self.record.refuse(Reason::Identity.name());
                            continue;
                        }
                        let root = self.appended_root(x, &bytes);
                        self.folds.insert(
                            d,
                            super::Folded {
                                value,
                                kind: FoldKind::Assumption,
                                root,
                                at,
                                anchor: Anchor::After(x),
                                except: None,
                                assumption: Some(assumption),
                            },
                        );
                        self.pipeline_replaced.insert(x);
                    }
                    AppendedKeyOutcome::Discarded(why) => {
                        let _: Discard = why;
                        self.record.refuse(APPENDED_DISCARD_KEY);
                    }
                    AppendedKeyOutcome::Refused(r) => {
                        if matches!(r.reason, Reason::Budget | Reason::HelperFailure) {
                            return Err(r);
                        }
                        self.refuse(r)?;
                    }
                }
                self.charge_work(fuel)?;
            }
        }
        Ok(())
    }

    /// The callee, result and blob of call `x` when it has a candidate's shape: a call of a
    /// method of descriptor `decryptor-desc` whose first declared argument is a `byte[]` and
    /// whose result something reads, which no fold replaced and no rewrite made direct.
    fn appended_call(&self, x: InstId) -> Option<(MethodId, ValueId, ValueId)> {
        let inst = self.ir.inst(x)?;
        let Op::Invoke {
            dst: Some(d),
            kind,
            target: InvokeTarget::Method(m),
            args,
        } = inst.op
        else {
            return None;
        };
        if matches!(kind, InvokeKind::Polymorphic | InvokeKind::Custom)
            || !self.has_uses(d)
            || self.folds.contains_key(&d)
            || self.subst.contains_key(&d)
            || self.rewrites.contains_key(&x)
        {
            return None;
        }
        let s = self.cx.program.symbols();
        let sym = s.get_method(m)?;
        if s.proto_descriptor(sym.proto) != *self.cx.opts.decryptor_desc {
            return None;
        }
        let (params, ret) = method_types(s, m)?;
        if params.first() != Some(&"[B") || ret != STRING {
            return None;
        }
        let ops = self.ir.operands_of(args);
        let blob = *ops.get(usize::from(kind != InvokeKind::Static))?;
        Some((m, d, blob))
    }

    /// Whether method `m` is a §11.2 candidate: a static program method whose body calls
    /// `Cipher.doFinal`, or any method of the class `decryptor-class` names (its dotted
    /// binary name, or its descriptor).
    fn appended_candidate(&self, m: MethodId, fuel: &mut Fuel) -> EvalResult<bool> {
        let program = self.cx.program;
        let s = program.symbols();
        let Some(sym) = s.get_method(m) else {
            return Ok(false);
        };
        let class = s.type_desc(sym.class);
        let named = &*self.cx.opts.decryptor_class;
        if !named.is_empty() {
            let dotted = class
                .strip_prefix('L')
                .and_then(|c| c.strip_suffix(';'))
                .map(|c| c.replace('/', "."));
            if class == named || dotted.as_deref() == Some(named) {
                return Ok(true);
            }
        }
        let Some((def, decl)) = super::program_method(program, m, InvokeKind::Static) else {
            return Ok(false);
        };
        // Only a static method is detected (`Eval.isDecryptorMethod`).
        let is_static = program
            .class(decl)
            .and_then(|cd| cd.methods.iter().find(|d| d.id == def))
            .is_some_and(|d| d.access.is_static());
        if !is_static {
            return Ok(false);
        }
        let body = (self.cx.lift)(def, fuel);
        if fuel.is_exhausted() {
            return Err(Refusal::budget());
        }
        let Some(body) = body else {
            return Ok(false);
        };
        self.tick(body.insts.len());
        Ok(body.insts.iter().any(|i| match i.op {
            Op::Invoke {
                target: InvokeTarget::Method(t),
                ..
            } => s.get_method(t).is_some_and(|ts| {
                s.type_desc(ts.class) == "Ljavax/crypto/Cipher;"
                    && s.get_string(ts.name) == Some("doFinal")
            }),
            _ => false,
        }))
    }

    /// The bytes of blob `v` at call `x`: a constant `byte[]` or a local array §5.5 knows.
    fn known_bytes(&self, v: ValueId, x: InstId, fuel: &mut Fuel) -> EvalResult<Option<Vec<i8>>> {
        let w = match self.known.get(v.index()).cloned().flatten() {
            Some(Known::Value(w)) => Some(w),
            Some(Known::Table(t)) => Some(t.value.clone()),
            None => {
                let ka = self.local_array(v, x, self.cx.opts.max_elements(), fuel);
                if fuel.is_exhausted() {
                    return Err(Refusal::budget());
                }
                ka.map(|k| k.value)
            }
        };
        if self.taint_of(v).is_some() {
            return Ok(None);
        }
        Ok(match w {
            Some(WireValue::Array(WireArray::Byte(b))) => Some(b),
            _ => None,
        })
    }

    /// The fold root of an appended-key fold of call `x` (§12.2): the call with its blob.
    fn appended_root(&self, x: InstId, bytes: &[i8]) -> FoldRoot {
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
        let one_arg = method_types(s, m).is_some_and(|(p, _)| p.len() == 1);
        if kind != InvokeKind::Static || !one_arg {
            return FoldRoot::Other;
        }
        let root = FoldRoot::Call {
            class: s.type_desc(sym.class).into(),
            name: s.get_string(sym.name).unwrap_or("").into(),
            descriptor: s.proto_descriptor(sym.proto).into(),
            receiver: None,
            args: vec![WireValue::Array(WireArray::Byte(bytes.to_vec()))],
        };
        if root.check().is_ok() {
            root
        } else {
            FoldRoot::Other
        }
    }
}
