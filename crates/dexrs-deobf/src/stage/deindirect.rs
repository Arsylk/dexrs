//! Reflection de-indirection (`docs/DEOBF.md` §8.2): `handle.invoke(receiver, args)` becomes
//! the direct call it stands for, under the six conditions of §8.2; and the collapse of the
//! `Boxed.valueOf(x).xxxValue()` pairs this leaves (and any others) to `x`.
//!
//! A reflective call is resolved after the knowledge pass, so that a handle's class, name and
//! parameter classes may be values the stage proved (a decrypted name). Its handle, receiver
//! and argument values are resolved recursively first: a handle obtained by a reflective
//! `getMethod` call, an argument that is itself the result of a reflective call, a receiver
//! that one returned. The result does not depend on the order the sites are visited
//! (`CHAIN_DEINDIRECTION_PLAN.md` §3.3).
//!
//! A rewrite replaces the reflective call in place: the unboxing of its primitive arguments
//! (`Integer.intValue()`, widened when the row P17 holds), the direct call, and a re-boxing
//! `valueOf` of a primitive result, emitted only when something reads it. Every read of the
//! reflective call's result reads the rewrite's result instead (`Cleaner::subst`). The
//! direct call names a program method by its `MethodId`, a framework method by its id when
//! the program's symbols have one for the class it prints against, and by an
//! [`ExternMethod`](dexrs_ir::ExternMethod) otherwise (§2.1).
//!
//! The argument array's contents are its slots' values at the call under the structural
//! conditions of §5.5 (one definition dominating the call, every store before it dominating
//! it with a constant in-bounds index, nothing else reached on the way); unlike §5.5's
//! evaluation the stored values need not be constants: de-indirection executes nothing.

use std::collections::BTreeSet;

use dexrs_ir::{
    ExternMethod, Fuel, InstId, InvokeKind, InvokeTarget, Op, Terminator, TypeHint, UnOp, ValueId,
};
use dexrs_model::{Prim, Subtype, TypeId};
use dexrs_plugin::WireValue;

use super::types::{OBJECT, is_reference, method_types, value_desc};
use super::{Callee, Cleaner, Emit, EmitOp, Rewrite, Val};
use crate::eval::{CallArg, RootCall};
use crate::reflect::{self, LookupScope, ReflectMethod, ReflectOrigin};
use crate::refusal::{EvalResult, Reason, Refusal};

/// The most reflective layers a `Method.invoke` of `Method.invoke` peels (`MAX_PEEL`,
/// `docs/DEOBF.md` §8.2).
pub const MAX_PEEL: usize = 4;

/// The most nested resolutions one site starts (handles, receivers and arguments that are
/// themselves results of reflective calls).
const MAX_DEPTH: usize = 64;

/// `java.lang.reflect.Method`.
const METHOD: &str = "Ljava/lang/reflect/Method;";
/// `Method.invoke`'s descriptor.
const INVOKE_DESC: &str = "(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;";
/// `java.lang.reflect.InvocationTargetException`.
const ITE: &str = "Ljava/lang/reflect/InvocationTargetException;";
/// `java.lang.Class`.
const CLASS: &str = "Ljava/lang/Class;";

/// The primitive types with their box classes and unboxing members.
pub(crate) const BOXES: [(&str, &str, &str); 8] = [
    ("Z", "Ljava/lang/Boolean;", "booleanValue"),
    ("B", "Ljava/lang/Byte;", "byteValue"),
    ("C", "Ljava/lang/Character;", "charValue"),
    ("S", "Ljava/lang/Short;", "shortValue"),
    ("I", "Ljava/lang/Integer;", "intValue"),
    ("J", "Ljava/lang/Long;", "longValue"),
    ("F", "Ljava/lang/Float;", "floatValue"),
    ("D", "Ljava/lang/Double;", "doubleValue"),
];

/// The framework members a direct call to which provably cannot throw, given a receiver of
/// the class and the argument precondition (§8.2 (6), first case): by class, name and
/// descriptor, with whether the call has no effect either (`setLength` changes its builder).
/// A `null` receiver throws `NullPointerException` in both forms (§8.2 (3)).
const NO_THROW: [(&str, &str, &str, Pre, bool); 14] = [
    (
        "Ljava/lang/StringBuilder;",
        "setLength",
        "(I)V",
        Pre::NonNegative,
        false,
    ),
    (
        "Ljava/lang/StringBuffer;",
        "setLength",
        "(I)V",
        Pre::NonNegative,
        false,
    ),
    (
        "Ljava/lang/String;",
        "trim",
        "()Ljava/lang/String;",
        Pre::None,
        true,
    ),
    ("Ljava/lang/String;", "length", "()I", Pre::None, true),
    ("Ljava/lang/String;", "isEmpty", "()Z", Pre::None, true),
    (
        "Ljava/lang/String;",
        "toString",
        "()Ljava/lang/String;",
        Pre::None,
        true,
    ),
    ("Ljava/lang/String;", "hashCode", "()I", Pre::None, true),
    (
        "Ljava/lang/String;",
        "intern",
        "()Ljava/lang/String;",
        Pre::None,
        true,
    ),
    ("Ljava/lang/Integer;", "intValue", "()I", Pre::None, true),
    ("Ljava/lang/Long;", "longValue", "()J", Pre::None, true),
    (
        "Ljava/lang/Boolean;",
        "booleanValue",
        "()Z",
        Pre::None,
        true,
    ),
    (
        "Ljava/lang/Integer;",
        "valueOf",
        "(I)Ljava/lang/Integer;",
        Pre::None,
        true,
    ),
    (
        "Ljava/lang/Long;",
        "valueOf",
        "(J)Ljava/lang/Long;",
        Pre::None,
        true,
    ),
    (
        "Ljava/lang/Boolean;",
        "valueOf",
        "(Z)Ljava/lang/Boolean;",
        Pre::None,
        true,
    ),
];

/// A precondition of a [`NO_THROW`] member on its argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pre {
    /// None.
    None,
    /// The (only) argument is a constant `int` at least 0.
    NonNegative,
}

/// Whether row `id` of `docs/DEOBF.md` §3.6 is confirmed at `min_sdk` ([`crate::platform::ROWS`]);
/// otherwise its rule takes the row's fallback.
pub(crate) fn row_holds(id: &str, min_sdk: u32) -> bool {
    crate::platform::ROWS
        .iter()
        .any(|r| r.id == id && r.confirmed && u32::from(r.from_api) <= min_sdk)
}

/// The box class and unboxing member of primitive descriptor `p`.
pub(super) fn box_of(p: &str) -> Option<(&'static str, &'static str)> {
    BOXES.iter().find(|b| b.0 == p).map(|b| (b.1, b.2))
}

/// The primitive descriptor of box class `c`.
fn prim_of_box(c: &str) -> Option<&'static str> {
    BOXES.iter().find(|b| b.1 == c).map(|b| b.0)
}

/// How a value of one primitive type widens to another (JLS §5.1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Widen {
    /// The value needs no instruction (both are 32-bit integers).
    Same,
    /// The value needs this conversion.
    Convert(UnOp),
}

/// How a value of primitive `from` widens to `to` (`docs/DEOBF.md` §8.2 (4)), `None` when
/// it does not.
pub(super) fn widening(from: &str, to: &str) -> Option<Widen> {
    let int_like = |p: &str| matches!(p, "B" | "S" | "C" | "I");
    if from == to {
        return Some(Widen::Same);
    }
    Some(match (from, to) {
        ("B", "S") | ("B" | "S" | "C", "I") => Widen::Same,
        (f, "J") if int_like(f) => Widen::Convert(UnOp::IntToLong),
        (f, "F") if int_like(f) => Widen::Convert(UnOp::IntToFloat),
        (f, "D") if int_like(f) => Widen::Convert(UnOp::IntToDouble),
        ("J", "F") => Widen::Convert(UnOp::LongToFloat),
        ("J", "D") => Widen::Convert(UnOp::LongToDouble),
        ("F", "D") => Widen::Convert(UnOp::FloatToDouble),
        _ => return None,
    })
}

/// The hint of a value of descriptor `desc`.
pub(super) fn hint_of(s: &dexrs_model::Symbols, desc: &str) -> TypeHint {
    match desc {
        "Z" => TypeHint::Prim(Prim::Boolean),
        "B" => TypeHint::Prim(Prim::Byte),
        "C" => TypeHint::Prim(Prim::Char),
        "S" => TypeHint::Prim(Prim::Short),
        "I" => TypeHint::Prim(Prim::Int),
        "J" => TypeHint::Prim(Prim::Long),
        "F" => TypeHint::Prim(Prim::Float),
        "D" => TypeHint::Prim(Prim::Double),
        _ => s.lookup_type(desc).map_or(TypeHint::Ref, TypeHint::Exact),
    }
}

/// A call that produces a value: an instruction of the lifted IR or a call a rewrite emits.
#[derive(Clone, Debug)]
pub(super) struct CallView {
    /// The class the call names.
    pub class: String,
    /// The method's name.
    pub name: String,
    /// The method's descriptor.
    pub desc: String,
    /// The invoke kind.
    pub kind: InvokeKind,
    /// The operands, the receiver first for an instance call.
    pub args: Vec<Val>,
    /// The instruction of the lifted IR it is (or replaces).
    pub at: InstId,
}

/// What a reflective call resolved to, before its rewrite is built.
struct Resolved {
    /// The target.
    target: ReflectMethod,
    /// The receiver (ignored for a static target), `None` for the constant `null`.
    recv: Option<Val>,
    /// The argument array's slots: the value stored in each, `None` for a `null` slot.
    slots: Vec<Option<ValueId>>,
    /// The reflective layers: 1, plus one per `Method.invoke` peeled.
    layers: usize,
    /// The argument array of each layer, outermost first.
    arrays: Vec<ValueId>,
}

impl Cleaner<'_, '_> {
    /// Rewrites every reflective call of the method that §8.2 lets go direct
    /// (`deindirect-reflection`); [`collapse_unboxes`](Self::collapse_unboxes) follows.
    pub(super) fn deindirect(&mut self, fuel: &mut Fuel) -> EvalResult<()> {
        if !self.cx.opts.deindirect_reflection {
            return Ok(());
        }
        let rpo: Vec<_> = self.flow.dom().rpo().to_vec();
        for b in rpo {
            let Some(block) = self.ir.block(b) else {
                continue;
            };
            for &x in &block.insts {
                if self.reflective_invoke(x).is_some() {
                    self.site(x, 0, fuel)?;
                    self.charge_work(fuel)?;
                }
            }
        }
        Ok(())
    }

    /// The handle, receiver and argument array of instruction `x` when it is
    /// `Method.invoke(Object, Object[])`.
    pub(super) fn reflective_invoke(&self, x: InstId) -> Option<(ValueId, ValueId, ValueId)> {
        let inst = self.ir.inst(x)?;
        let Op::Invoke {
            kind: InvokeKind::Virtual,
            target: InvokeTarget::Method(m),
            args,
            ..
        } = inst.op
        else {
            return None;
        };
        let s = self.cx.program.symbols();
        let sym = s.get_method(m)?;
        if s.type_desc(sym.class) != METHOD
            || s.get_string(sym.name)? != "invoke"
            || s.proto_descriptor(sym.proto) != INVOKE_DESC
        {
            return None;
        }
        match *self.ir.operands_of(args) {
            [h, r, a] => Some((h, r, a)),
            _ => None,
        }
    }

    /// Resolves and rewrites reflective call `x` (memoised): whether it was rewritten.
    fn site(&mut self, x: InstId, depth: usize, fuel: &mut Fuel) -> EvalResult<bool> {
        if let Some(&done) = self.deind_done.get(&x) {
            return Ok(done);
        }
        if depth > MAX_DEPTH || !self.deind_active.insert(x) {
            return Ok(false);
        }
        fuel.consume(1).map_err(Refusal::from)?;
        let out = self.try_site(x, depth, fuel);
        self.deind_active.remove(&x);
        let done = match out {
            Ok(Ok(rw)) => {
                self.install(x, rw);
                true
            }
            Ok(Err(why)) => {
                self.record.refuse(why);
                false
            }
            Err(r) => return Err(r),
        };
        self.deind_done.insert(x, done);
        Ok(done)
    }

    /// Resolves the reflective call that defines `v` (through casts), if one does, before
    /// `v` is read as a handle, receiver or argument.
    fn resolve_producer(&mut self, v: ValueId, depth: usize, fuel: &mut Fuel) -> EvalResult<()> {
        let mut cur = v;
        for _ in 0..64 {
            let Some(i) = self.def_inst(cur) else {
                return Ok(());
            };
            match self.ir.inst(i).map(|x| x.op) {
                Some(Op::CheckCast { obj, .. }) => cur = obj,
                Some(Op::Invoke { .. }) => {
                    if self.reflective_invoke(i).is_some() {
                        self.site(i, depth + 1, fuel)?;
                    }
                    return Ok(());
                }
                _ => return Ok(()),
            }
        }
        Ok(())
    }

    /// Records rewrite `rw` of instruction `x`: the rewrite, and the reads of `x`'s result
    /// that now read the rewrite's.
    pub(super) fn install(&mut self, x: InstId, rw: Rewrite) {
        for k in 0..rw.emits.len() {
            let k = u16::try_from(k).unwrap_or(u16::MAX);
            let next = self.ir.values.len() + self.new_index.len();
            self.new_index.insert((x, k), next);
        }
        if let (Some(r), Some(Op::Invoke { dst: Some(d), .. })) =
            (rw.result, self.ir.inst(x).map(|i| i.op))
        {
            self.subst.insert(d, r);
        }
        if let Some(inst) = self.ir.inst(x) {
            for &h in &rw.drop_catches {
                self.dropped.insert((inst.block, h));
            }
        }
        self.rewrites.insert(x, rw);
    }

    /// The rewrite of reflective call `x`, or the reason it stays reflective. The outer error
    /// is a fuel exhaustion.
    fn try_site(
        &mut self,
        x: InstId,
        depth: usize,
        fuel: &mut Fuel,
    ) -> EvalResult<Result<Rewrite, &'static str>> {
        let Some((h, r, a)) = self.reflective_invoke(x) else {
            return Ok(Err("deindirect-shape"));
        };
        let Some(inst) = self.ir.inst(x).copied() else {
            return Ok(Err("deindirect-shape"));
        };
        let dst = match inst.op {
            Op::Invoke { dst, .. } => dst.filter(|&d| self.has_uses(d)),
            _ => None,
        };
        self.resolve_producer(h, depth, fuel)?;
        self.resolve_producer(r, depth, fuel)?;
        let resolved = match self.resolve(x, h, r, a, depth, fuel)? {
            Ok(res) => res,
            Err(why) => return Ok(Err(why)),
        };
        self.build(x, dst, &resolved, depth, fuel)
    }

    /// Resolves the target of reflective call `x` (handle `h`, receiver `r`, argument array
    /// `a`), peeling `Method.invoke` layers (§8.2: at most [`MAX_PEEL`]).
    fn resolve(
        &mut self,
        x: InstId,
        h: ValueId,
        r: ValueId,
        a: ValueId,
        depth: usize,
        fuel: &mut Fuel,
    ) -> EvalResult<Result<Resolved, &'static str>> {
        let mut handle = Val::Old(h);
        let mut recv = (!self.is_null_value(r)).then_some(Val::Old(r));
        let mut array = a;
        let mut arrays: Vec<ValueId> = Vec::new();
        let mut layers = 1usize;
        loop {
            let Some(slots) = self.slots(array, x, &arrays, fuel)? else {
                return Ok(Err("deindirect-args"));
            };
            for &v in slots.iter().flatten() {
                self.resolve_producer(v, depth, fuel)?;
            }
            let target = match self.handle(handle, fuel)? {
                Ok(t) => t,
                Err(why) => return Ok(Err(why)),
            };
            let is_invoke = target.origin == ReflectOrigin::Framework
                && self.cx.program.symbols().type_desc(target.declaring) == METHOD
                && &*target.name == "invoke"
                && &*target.descriptor == INVOKE_DESC;
            if !is_invoke {
                arrays.push(array);
                return Ok(Ok(Resolved {
                    target,
                    recv,
                    slots,
                    layers,
                    arrays,
                }));
            }
            // `Method.invoke` of `Method.invoke`: the outer receiver is the real handle, the
            // array holds the real receiver and the real argument array.
            if layers > MAX_PEEL {
                return Ok(Err("deindirect-peel"));
            }
            let (&[real_recv, Some(real_args)], Some(outer)) = (&slots[..], recv) else {
                return Ok(Err("deindirect-peel"));
            };
            handle = outer;
            recv = real_recv.map(Val::Old);
            arrays.push(array);
            array = real_args;
            layers += 1;
        }
    }

    /// The method handle `v` denotes: a `getMethod` or `getDeclaredMethod` call (of the
    /// lifted IR, or one a rewrite made direct) on a known class with a known name and
    /// known parameter classes, resolved by §8.1's rules (§8.2 (1)).
    fn handle(&self, v: Val, fuel: &mut Fuel) -> EvalResult<Result<ReflectMethod, &'static str>> {
        let Some(call) = self.call_view(v) else {
            return Ok(Err("deindirect-handle"));
        };
        if call.class != CLASS
            || call.desc != "(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;"
        {
            return Ok(Err("deindirect-handle"));
        }
        let scope = match call.name.as_str() {
            "getMethod" => LookupScope::Public,
            "getDeclaredMethod" => LookupScope::Declared,
            _ => return Ok(Err("deindirect-handle")),
        };
        let [class, name, params] = call.args[..] else {
            return Ok(Err("deindirect-handle"));
        };
        // A lookup a reflective call made: its parameter array went through that call's
        // argument arrays.
        let containers = match v {
            Val::Old(_) if !self.rewrites.contains_key(&call.at) => Vec::new(),
            _ => self
                .rewrites
                .get(&call.at)
                .map(|r| r.arrays.clone())
                .unwrap_or_default(),
        };
        Ok(self
            .lookup(class, name, params, call.at, scope, &containers, fuel)?
            .ok_or("deindirect-unresolved"))
    }

    /// `class.get[Declared]Method(name, params)` resolved over the program, when the class,
    /// the name and the parameter classes are known at `at`.
    #[allow(
        clippy::too_many_arguments,
        reason = "one lookup's operands and context"
    )]
    pub(super) fn lookup(
        &self,
        class: Val,
        name: Val,
        params: Val,
        at: InstId,
        scope: LookupScope,
        containers: &[ValueId],
        fuel: &mut Fuel,
    ) -> EvalResult<Option<ReflectMethod>> {
        let Some(WireValue::Class(class)) = self.known_val(class) else {
            return Ok(None);
        };
        let Some(WireValue::String(name)) = self.known_val(name) else {
            return Ok(None);
        };
        let Some(params) = self.class_list(params, at, containers, fuel)? else {
            return Ok(None);
        };
        let refs: Vec<&str> = params.iter().map(String::as_str).collect();
        let program = self.cx.program;
        match reflect::find_method(program, &class, &name, &refs, scope, fuel) {
            Ok(m) => Ok(Some(m)),
            Err(reflect::ReflectRefusal::Budget) => Err(Refusal::budget()),
            Err(_) => Ok(None),
        }
    }

    /// The parameter classes an argument of a lookup holds at `at`: `(Class[]) null`, or an
    /// array whose elements §5.5 knows to be classes, or, for a lookup a reflective call made
    /// (whose argument arrays are `containers`), an array whose slots hold known classes.
    pub(super) fn class_list(
        &self,
        v: Val,
        at: InstId,
        containers: &[ValueId],
        fuel: &mut Fuel,
    ) -> EvalResult<Option<Vec<String>>> {
        let v = match v {
            Val::Old(v) => v,
            // The `null` a rewrite emits for a slot nothing stored (§8.2 (4)): no parameters.
            Val::New(..) if self.emitted_null(v) => return Ok(Some(Vec::new())),
            Val::New(..) => return Ok(None),
        };
        if let Some(w) = self.value_of(v) {
            return Ok(match w {
                WireValue::Null(_) | WireValue::Int(0) => Some(Vec::new()),
                _ => None,
            });
        }
        // §5.5 through the stage's straight-chain shortcut, so that a lookup costs its own
        // array's distance rather than the method's size.
        let ka = self.local_array(v, at, 255, fuel);
        if fuel.is_exhausted() {
            return Err(Refusal::budget());
        }
        if let Some(ka) = ka {
            let WireValue::Array(dexrs_plugin::WireArray::Ref { items, .. }) = ka.value else {
                return Ok(None);
            };
            return Ok(items
                .into_iter()
                .map(|i| match i {
                    WireValue::Class(d) => Some(d.into_string()),
                    _ => None,
                })
                .collect());
        }
        if containers.is_empty() {
            return Ok(None);
        }
        let slots = super::slots::array_slots(self, v, at, containers, fuel);
        if fuel.is_exhausted() {
            return Err(Refusal::budget());
        }
        Ok(slots.and_then(|slots| {
            slots
                .into_iter()
                .map(|slot| match slot.and_then(|u| self.value_of(u)) {
                    Some(WireValue::Class(d)) => Some(d.to_string()),
                    _ => None,
                })
                .collect()
        }))
    }

    /// Whether emitted value `v` is a `null` constant a rewrite emits.
    fn emitted_null(&self, v: Val) -> bool {
        let Val::New(i, k) = v else {
            return false;
        };
        self.rewrites
            .get(&i)
            .and_then(|r| r.emits.get(usize::from(k)))
            .is_some_and(|e| e.op == EmitOp::Null)
    }

    /// Whether lifted value `v` is the constant `null`.
    fn is_null_value(&self, v: ValueId) -> bool {
        matches!(
            self.value_of(v),
            Some(WireValue::Null(_) | WireValue::Int(0))
        )
    }

    /// The constant the knowledge pass proved for what a read of `v` takes; a value resting
    /// on a device range (§11.1) is none to a de-indirection.
    fn known_val(&self, v: Val) -> Option<WireValue> {
        match v {
            Val::Old(u) if self.taint_of(u).is_none() => self.value_of(u).cloned(),
            _ => None,
        }
    }

    /// The call that produces `v`, through casts and substitutions.
    pub(super) fn call_view(&self, v: Val) -> Option<CallView> {
        let s = self.cx.program.symbols();
        let mut cur = v;
        for _ in 0..64 {
            match cur {
                Val::Old(u) => {
                    if let Some(&w) = self.subst.get(&u) {
                        cur = w;
                        continue;
                    }
                    let i = self.def_inst(u)?;
                    match self.ir.inst(i)?.op {
                        Op::CheckCast { obj, .. } => cur = Val::Old(obj),
                        Op::Invoke {
                            kind,
                            target: InvokeTarget::Method(m),
                            args,
                            ..
                        } => {
                            let sym = s.get_method(m)?;
                            return Some(CallView {
                                class: s.type_desc(sym.class).to_owned(),
                                name: s.get_string(sym.name)?.to_owned(),
                                desc: s.proto_descriptor(sym.proto),
                                kind,
                                args: self
                                    .ir
                                    .operands_of(args)
                                    .iter()
                                    .map(|&a| Val::Old(a))
                                    .collect(),
                                at: i,
                            });
                        }
                        _ => return None,
                    }
                }
                Val::New(x, k) => {
                    let e = self.rewrites.get(&x)?.emits.get(usize::from(k))?;
                    let EmitOp::Invoke { kind, callee, args } = &e.op else {
                        return None;
                    };
                    let (class, name, desc) = match callee {
                        Callee::Method(m) => {
                            let sym = s.get_method(*m)?;
                            (
                                s.type_desc(sym.class).to_owned(),
                                s.get_string(sym.name)?.to_owned(),
                                s.proto_descriptor(sym.proto),
                            )
                        }
                        Callee::Extern(e) => (
                            s.type_desc(e.class).to_owned(),
                            e.name.to_string(),
                            e.descriptor.to_string(),
                        ),
                    };
                    return Some(CallView {
                        class,
                        name,
                        desc,
                        kind: *kind,
                        args: args.clone(),
                        at: x,
                    });
                }
            }
        }
        None
    }

    /// The static type of what a read of `v` takes, as a descriptor: what its definition
    /// declares (a cast's type, a call's declared result, a field's type), a rewritten call's
    /// target's result.
    fn static_type(&self, v: Val) -> Option<String> {
        let s = self.cx.program.symbols();
        match v {
            Val::Old(u) => {
                if let Some(&w) = self.subst.get(&u) {
                    return self.static_type(w);
                }
                if let Some(t) = self.phi_type(u) {
                    return Some(t);
                }
                value_desc(self.cx.program, self.ir, u).map(std::borrow::Cow::into_owned)
            }
            Val::New(x, k) => {
                let e = self.rewrites.get(&x)?.emits.get(usize::from(k))?;
                match &e.op {
                    EmitOp::Invoke { callee, .. } => match callee {
                        Callee::Method(m) => method_types(s, *m).map(|(_, r)| r.to_owned()),
                        Callee::Extern(e) => e.descriptor_parts().map(|(_, r)| r.to_owned()),
                    },
                    EmitOp::Unary { op, .. } => {
                        Some(super::types::prim_desc(op.result()).to_owned())
                    }
                    EmitOp::Null => Some(OBJECT.to_owned()),
                    EmitOp::StaticGet { field, .. } => match field {
                        super::ReadField::Field(f) => {
                            s.get_field(*f).map(|f| s.type_desc(f.ty).to_owned())
                        }
                        super::ReadField::Extern(e) => Some(e.descriptor.to_string()),
                    },
                }
            }
        }
    }

    /// The static type of phi `u` when every value it can take has one type: the operands'
    /// types, through further phis (at most 64 visited), `null` constants and the phis
    /// already visited aside, all the same reference type. `None` otherwise, or when `u` is
    /// no phi.
    fn phi_type(&self, u: ValueId) -> Option<String> {
        let phi_args = |v: ValueId| match self.ir.value(v)?.def {
            dexrs_ir::Def::Phi(i) => match self.ir.inst(i)?.op {
                Op::Phi { args, .. } => Some(self.ir.operands_of(args).to_vec()),
                _ => None,
            },
            _ => None,
        };
        phi_args(u)?;
        let mut seen: BTreeSet<ValueId> = BTreeSet::new();
        let mut work = vec![u];
        let mut ty: Option<String> = None;
        while let Some(v) = work.pop() {
            if !seen.insert(v) {
                continue;
            }
            if seen.len() > 64 {
                return None;
            }
            if self.is_null_value(v) {
                continue;
            }
            if let Some(args) = phi_args(v) {
                work.extend(args);
                continue;
            }
            let t = if let Some(&w) = self.subst.get(&v) {
                self.static_type(w)?
            } else {
                value_desc(self.cx.program, self.ir, v)?.into_owned()
            };
            if !is_reference(&t) || ty.as_ref().is_some_and(|x| *x != t) {
                return None;
            }
            ty = Some(t);
        }
        ty
    }

    /// Whether a value of type `sub` is assignable to type `sup` (both reference
    /// descriptors), by the program's hierarchy.
    fn assignable(&self, sub: &str, sup: &str) -> bool {
        if sub == sup || sup == OBJECT {
            return is_reference(sub);
        }
        let s = self.cx.program.symbols();
        let (Some(a), Some(b)) = (s.lookup_type(sub), s.lookup_type(sup)) else {
            return false;
        };
        self.cx.program.is_subtype(a, b) == Subtype::Yes
    }

    /// Whether what a read of `v` takes is proven non-null: a value
    /// [`non_null`](Self::non_null) proves, or a box a `valueOf` factory returned.
    fn val_non_null(&self, v: Val) -> bool {
        if let Val::Old(u) = v {
            if !self.subst.contains_key(&u) && self.non_null(u) {
                return true;
            }
        }
        self.call_view(v).is_some_and(|c| {
            c.kind == InvokeKind::Static
                && c.name == "valueOf"
                && prim_of_box(&c.class).is_some_and(|p| c.desc == format!("({p}){}", c.class))
        })
    }

    /// The primitive inside the box `v` holds when a `Box.valueOf(prim)` call produced it
    /// (through casts and substitutions): the primitive's descriptor and value.
    pub(super) fn boxed_prim(&self, v: Val) -> Option<(&'static str, Val)> {
        let c = self.call_view(v)?;
        if c.kind != InvokeKind::Static || c.name != "valueOf" {
            return None;
        }
        let p = prim_of_box(&c.class)?;
        if c.desc != format!("({p}){}", c.class) {
            return None;
        }
        let [arg] = c.args[..] else { return None };
        Some((p, arg))
    }

    /// The box class of what a read of `v` at `site` takes, when it is a `valueOf` box.
    pub(super) fn box_class(&self, v: ValueId, site: Option<InstId>) -> Option<&'static str> {
        let read = match self.read_of(v, site) {
            super::Read::Val(r) => r,
            super::Read::Fold(_) => return None,
        };
        let (p, _) = self.boxed_prim(read)?;
        box_of(p).map(|(b, _)| b)
    }

    /// Whether a read of `v` at `x` takes the result of a call a rewrite emits whose declared
    /// result is a class (not an interface, which ART's verifier does not check) assignable to
    /// `ty`: a cast of it to `ty` succeeds.
    pub(super) fn emitted_fits(&self, v: ValueId, x: InstId, ty: &str) -> bool {
        let super::Read::Val(read @ Val::New(..)) = self.read_of(v, Some(x)) else {
            return false;
        };
        let Some(st) = self.static_type(read) else {
            return false;
        };
        let program = self.cx.program;
        let interface = program
            .symbols()
            .lookup_type(&st)
            .and_then(|t| program.class_decl(t))
            .is_none_or(|d| d.class_access.is_interface());
        is_reference(&st) && !interface && self.assignable(&st, ty)
    }

    /// Whether rewritten instruction `x` emits a lookup (`get[Declared]Method`, `getField`,
    /// `getConstructor` and their `Declared` forms) on a class literal that resolves to a
    /// program member, or to a framework member whose lookup throws nothing (§3.6 P19): a
    /// lookup the reflective-scaffolding sweep may remove (§7.3).
    pub(super) fn rewritten_lookup(&self, x: InstId) -> bool {
        self.rewritten_lookup_kind(x).is_some()
    }

    /// [`rewritten_lookup`](Self::rewritten_lookup), with whether the member is a framework
    /// one (`Some(true)`) or a program one (`Some(false)`).
    pub(super) fn rewritten_lookup_kind(&self, x: InstId) -> Option<bool> {
        if !self.cx.opts.reflection_cleanup() {
            return None;
        }
        let r = self.rewrites.get(&x)?;
        let Some(EmitOp::Invoke { callee, args, .. }) = r.emits.last().map(|e| &e.op) else {
            return None;
        };
        let s = self.cx.program.symbols();
        let (class, name, desc) = match callee {
            Callee::Method(m) => {
                let sym = s.get_method(*m)?;
                (
                    s.type_desc(sym.class).to_owned(),
                    s.get_string(sym.name).unwrap_or("").to_owned(),
                    s.proto_descriptor(sym.proto),
                )
            }
            Callee::Extern(e) => (
                s.type_desc(e.class).to_owned(),
                e.name.to_string(),
                e.descriptor.to_string(),
            ),
        };
        if class != CLASS {
            return None;
        }
        // A field lookup made direct (rewrite 2 of plugin run P5 reads its field directly):
        // the lookup's own rule of §7.1's last paragraph.
        if desc == "(Ljava/lang/String;)Ljava/lang/reflect/Field;" {
            let scope = match name.as_str() {
                "getField" => LookupScope::Public,
                "getDeclaredField" => LookupScope::Declared,
                _ => return None,
            };
            return self.rewritten_field_lookup(x, scope, args);
        }
        if desc != "(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;" {
            return None;
        }
        let scope = match name.as_str() {
            "getMethod" => LookupScope::Public,
            "getDeclaredMethod" => LookupScope::Declared,
            _ => return None,
        };
        let [recv @ Val::Old(c), n, p] = args[..] else {
            return None;
        };
        // A class the stage knows: a class literal, or a value folded to one.
        if !matches!(self.value_of(c), Some(WireValue::Class(_))) {
            return None;
        }
        // Its inputs (known values, rewrites, the IR) do not change while the sweep asks, round
        // after round: resolved once.
        if let Some(&memo) = self.rewritten_memo.borrow().get(&x) {
            return memo;
        }
        let mut fuel = Fuel::new(1_000_000);
        let found = self
            .lookup(recv, n, p, x, scope, &r.arrays, &mut fuel)
            .ok()
            .flatten();
        self.tick(usize::try_from(1_000_000 - fuel.remaining()).unwrap_or(usize::MAX));
        // A program member, or a framework member whose lookup throws nothing on any
        // release in range (§3.6 P19, §3.1's API-level table).
        let class = self.known_val(recv);
        let goes = found.and_then(|m| match m.origin {
            ReflectOrigin::Program => Some(false),
            ReflectOrigin::Framework => matches!(&class, Some(WireValue::Class(c))
                if self.framework_lookup_goes(c, &m))
            .then_some(true),
        });
        self.rewritten_memo.borrow_mut().insert(x, goes);
        goes
    }

    /// [`rewritten_lookup_kind`](Self::rewritten_lookup_kind) for a `getField` or
    /// `getDeclaredField` (scope `scope`, operands `args`) that rewrite `x` made direct: on a
    /// class literal or a value folded to a class, with a known name, resolving to a program
    /// field (`Some(false)`) or to a framework field the API-level table lists, with its class,
    /// at or below `min-sdk` while §3.6 P19 holds (`Some(true)`).
    fn rewritten_field_lookup(&self, x: InstId, scope: LookupScope, args: &[Val]) -> Option<bool> {
        let [Val::Old(c), Val::Old(n)] = args[..] else {
            return None;
        };
        let (Some(WireValue::Class(class)), Some(WireValue::String(name))) =
            (self.known_val(Val::Old(c)), self.known_val(Val::Old(n)))
        else {
            return None;
        };
        if let Some(&memo) = self.rewritten_memo.borrow().get(&x) {
            return memo;
        }
        let mut fuel = Fuel::new(1_000_000);
        let found = reflect::find_field(self.cx.program, &class, &name, scope, &mut fuel).ok();
        self.tick(usize::try_from(1_000_000 - fuel.remaining()).unwrap_or(usize::MAX));
        let min_sdk = self.cx.opts.min_sdk;
        let s = self.cx.program.symbols();
        let in_table = |c: &str, member: Option<(&str, &str)>| {
            crate::jdk::class_api(c).is_some_and(|a| u32::from(a) <= min_sdk)
                && member.is_none_or(|(n, d)| {
                    crate::jdk::lookup(c, n, d).is_some_and(|r| u32::from(r.api) <= min_sdk)
                })
        };
        let goes = found.and_then(|f| match f.origin {
            ReflectOrigin::Program => Some(false),
            ReflectOrigin::Framework => (row_holds("P19", min_sdk)
                && in_table(&class, None)
                && (in_table(s.type_desc(f.home), Some((&f.name, &f.ty)))
                    || in_table(s.type_desc(f.declaring), Some((&f.name, &f.ty)))))
            .then_some(true),
        });
        self.rewritten_memo.borrow_mut().insert(x, goes);
        goes
    }

    /// The values stored in the slots of the argument array `a` at reflective call `x`
    /// (§8.2 (4), under §5.5's structural conditions): `Some(vec![])` for a `null` array.
    fn slots(
        &self,
        a: ValueId,
        x: InstId,
        containers: &[ValueId],
        fuel: &mut Fuel,
    ) -> EvalResult<Option<Vec<Option<ValueId>>>> {
        if let Some(w) = self.value_of(a) {
            return Ok(match w {
                WireValue::Null(_) | WireValue::Int(0) => Some(Vec::new()),
                _ => None,
            });
        }
        let out = super::slots::array_slots(self, a, x, containers, fuel);
        if fuel.is_exhausted() {
            return Err(Refusal::budget());
        }
        Ok(out)
    }

    /// The rewrite of reflective call `x` to `res`'s target, or why it stays reflective
    /// (§8.2 (2) to (6)). `depth` is `x`'s depth in the resolution ([`MAX_DEPTH`] bounds the
    /// reflective calls of its handlers that it resolves first).
    #[allow(clippy::too_many_lines, reason = "the conditions of §8.2 in order")]
    fn build(
        &mut self,
        x: InstId,
        dst: Option<ValueId>,
        res: &Resolved,
        depth: usize,
        fuel: &mut Fuel,
    ) -> EvalResult<Result<Rewrite, &'static str>> {
        let program = self.cx.program;
        let s = program.symbols();
        let min_sdk = self.cx.opts.min_sdk;
        let t = &res.target;
        if t.is_constructor() {
            return Ok(Err("deindirect-shape"));
        }
        let Some(own) = self.own_class else {
            return Ok(Err("deindirect-shape"));
        };
        let home = s.type_desc(t.home).to_owned();
        let params: Vec<String> = t.params().into_iter().map(str::to_owned).collect();
        let ret = t.ret().to_owned();
        // (4) The arguments: one per parameter.
        if res.slots.len() != params.len() {
            return Ok(Err("deindirect-args"));
        }
        // (3) The receiver of an instance target: its static type is the class the call
        // prints against or below it, so no cast is inserted; non-null unless P12 holds.
        // And the target's declaring class is initialised where `Method.invoke` would
        // initialise it (decision D2 of plugin run P4c): ART's `InvokeMethod` runs
        // `EnsureInitialized` on the declaring class before it checks the receiver, while a
        // direct call on a `null` receiver initialises nothing, and a direct
        // `invoke-interface` or `invoke-virtual` never initialises an interface that declares
        // the target. So either the receiver is proven non-null and the declaring class is a
        // class (an instance of a subclass exists, whose initialisation initialised it), or
        // the declaring class's initialisation is guaranteed at the call under §7.1 (c).
        let recv_ty = if t.is_static() {
            None
        } else {
            let Some(recv) = res.recv else {
                return Ok(Err("deindirect-receiver"));
            };
            let Some(rt) = self.static_type(recv) else {
                return Ok(Err("deindirect-receiver"));
            };
            if !self.assignable(&rt, &home) {
                return Ok(Err("deindirect-receiver"));
            }
            let non_null = self.val_non_null(recv);
            if !row_holds("P12", min_sdk) && !non_null {
                return Ok(Err("deindirect-receiver"));
            }
            let interface = program
                .class_decl(t.declaring)
                .is_none_or(|d| d.class_access.is_interface());
            let instance_of_class = non_null && !interface;
            if !instance_of_class && !self.init_guaranteed(t.declaring, x) {
                return Ok(Err("deindirect-receiver"));
            }
            s.lookup_type(&rt)
        };
        // (2) Accessibility by JLS §6.6 from the referring class.
        if !t.accessible_from(program, own, recv_ty) {
            return Ok(Err("deindirect-access"));
        }
        // P16: a framework target exists on every device from min-sdk on.
        if t.origin == ReflectOrigin::Framework && !row_holds("P16", min_sdk) {
            let api = crate::jdk::lookup(&home, &t.name, &t.descriptor)
                .or_else(|| crate::jdk::lookup(s.type_desc(t.declaring), &t.name, &t.descriptor))
                .map(|r| u32::from(r.api));
            let class_api = crate::jdk::class_api(&home).map(u32::from);
            if api.is_none_or(|a| a > min_sdk) || class_api.is_none_or(|a| a > min_sdk) {
                return Ok(Err("api-level"));
            }
        }
        let widen = row_holds("P17", min_sdk);
        let mut emits: Vec<Emit> = Vec::new();
        let mut args: Vec<Val> = Vec::new();
        if let (false, Some(recv)) = (t.is_static(), res.recv) {
            args.push(recv);
        }
        // The values the evaluator may run the target over (§8.2 (6), first case).
        let mut constants: Vec<Option<WireValue>> = Vec::new();
        for (slot, p) in res.slots.iter().zip(&params) {
            let Some(v) = self.map_arg(x, *slot, p, widen, &mut emits) else {
                return Ok(Err("deindirect-args"));
            };
            constants.push(self.known_val(v));
            args.push(v);
        }
        // (5) The invoke kind from the target's declaration.
        let kind = if t.is_static() {
            InvokeKind::Static
        } else if t.origin == ReflectOrigin::Program && t.access.is_private() {
            InvokeKind::Direct
        } else if program
            .class_decl(t.home)
            .is_some_and(|d| d.class_access.is_interface())
        {
            InvokeKind::Interface
        } else {
            InvokeKind::Virtual
        };
        if ret == "V" && dst.is_some() {
            // `Method.invoke` of a void target returns `null`, which something reads.
            return Ok(Err("deindirect-result"));
        }
        // (6) Exceptions.
        self.proven = None;
        let block = self.ir.inst(x).and_then(|i| self.ir.block(i.block));
        let mut drop_catches: Vec<dexrs_ir::BlockId> = Vec::new();
        if self.reflective_no_throw(t, &args, x, &res.arrays, fuel)?
            || self.cannot_throw(t, kind, res.recv, &constants, x, fuel)?
        {
            // First case: nothing the direct call does can throw when its receiver cannot be
            // null either and, for a static target, its class's initialisation cannot fail
            // (`Method.invoke` and the direct call both start it and throw its failure
            // unwrapped, into the handlers the block would lose; §7.1 (c)); when no other
            // instruction of its block can throw, the block loses every catch edge, as a block
            // that lost its throwing instruction does (§7.1).
            let entry_safe = if t.is_static() {
                self.init_guaranteed(t.declaring, x)
            } else {
                res.recv.is_some_and(|r| self.val_non_null(r))
            };
            let rest_safe = block.is_some_and(|b| {
                !matches!(b.term, Terminator::Throw(_))
                    && b.insts.iter().all(|&i| {
                        i == x
                            || self
                                .ir
                                .inst(i)
                                .is_none_or(|y| !crate::prefix::can_throw(&y.op))
                    })
            });
            if entry_safe && rest_safe {
                drop_catches =
                    block.map_or_else(Vec::new, |b| b.catches.iter().map(|c| c.handler).collect());
            } else if let Some(b) = block {
                // Otherwise the direct call throws at most an unchecked exception (its
                // receiver's `NullPointerException`, its class's initialisation error), so the
                // edges to handlers of checked exceptions that nothing else of the block can
                // throw go (the dead-handler rule of §7.1, applied to the call made direct).
                drop_catches = self.dead_checked_catches(b, x);
            }
        } else {
            if !widen {
                return Ok(Err("deindirect-throws"));
            }
            // The reflective calls of the handlers are decided first: a handler that unwraps
            // through one (`getTargetException()` called reflectively) has its shape once that
            // call is made direct.
            self.resolve_handlers(x, depth, fuel)?;
            match self.ite_handler(x, res.layers, t) {
                Some(h) => drop_catches.push(h),
                None => return Ok(Err("deindirect-throws")),
            }
        }
        // Extra instructions only where no catch edge can see them: a block that keeps
        // catch edges holds its one throwing instruction, the direct call.
        let block_keeps_catches =
            block.is_some_and(|b| b.catches.iter().any(|c| !drop_catches.contains(&c.handler)));
        let rebox = ret.len() == 1 && ret != "V" && dst.is_some();
        let unboxes = emits.iter().any(|e| matches!(e.op, EmitOp::Invoke { .. }));
        if block_keeps_catches && (unboxes || rebox) {
            return Ok(Err("deindirect-try"));
        }
        let callee = self.callee(t);
        let k_direct =
            u16::try_from(emits.len()).map_err(|_| Refusal::new(Reason::Size, "emits"))?;
        emits.push(Emit {
            op: EmitOp::Invoke { kind, callee, args },
            dst: (ret != "V").then(|| hint_of(s, &ret)),
            on_demand: false,
        });
        let result = if ret == "V" {
            None
        } else if ret.len() == 1 {
            // A primitive result, boxed back for the reads of the reflective call's
            // `Object` result (emitted only when one remains).
            let Some((boxc, _)) = box_of(&ret) else {
                return Ok(Err("deindirect-result"));
            };
            let k_box = k_direct + 1;
            let Some(callee) = self.box_factory(boxc, &ret) else {
                return Ok(Err("deindirect-result"));
            };
            emits.push(Emit {
                op: EmitOp::Invoke {
                    kind: InvokeKind::Static,
                    callee,
                    args: vec![Val::New(x, k_direct)],
                },
                dst: Some(hint_of(s, boxc)),
                on_demand: true,
            });
            Some(Val::New(x, k_box))
        } else {
            Some(Val::New(x, k_direct))
        };
        // The evaluator ran the target to normal completion: what the removal rule needs to
        // judge the direct call like a folded one (§7.1 (b)), its target's class among the
        // classes it initialises.
        if let Some(mut effects) = self.proven.take() {
            if t.is_static() {
                effects.inits.insert(t.declaring);
            }
            let receivers: Vec<ValueId> = match res.recv {
                Some(Val::Old(r)) if !t.is_static() => vec![r],
                Some(_) if !t.is_static() => Vec::new(),
                _ => Vec::new(),
            };
            let representable = t.is_static() || matches!(res.recv, Some(Val::Old(_)));
            if representable && !self.calls.contains_key(&x) {
                self.calls.insert(
                    x,
                    super::CallEval {
                        effects,
                        writes_ok: true,
                        receivers,
                        objects: super::SliceObjects::default(),
                        constructs: None,
                    },
                );
            }
        }
        Ok(Ok(Rewrite {
            emits,
            result,
            drop_catches,
            arrays: res.arrays.clone(),
            kind: super::RewriteKind::Reflective,
        }))
    }

    /// The value the direct call of reflective call `x` passes for parameter `p` from slot
    /// value `slot` (§8.2 (4)): the slot's own value for a reference parameter it is
    /// assignable to (a `null` for a `null` slot); for a primitive, the primitive of a
    /// `valueOf` box, or the unboxing of a non-null box of its wrapper, widened when `widen`
    /// (P17) allows. Unboxing and widening instructions are pushed to `emits`.
    fn map_arg(
        &self,
        x: InstId,
        slot: Option<ValueId>,
        p: &str,
        widen: bool,
        emits: &mut Vec<Emit>,
    ) -> Option<Val> {
        let s = self.cx.program.symbols();
        if is_reference(p) {
            let Some(v) = slot else {
                emits.push(Emit {
                    op: EmitOp::Null,
                    dst: Some(TypeHint::Null),
                    on_demand: false,
                });
                return Some(Val::New(x, u16::try_from(emits.len() - 1).ok()?));
            };
            let ty = self.static_type(Val::Old(v))?;
            return self.assignable(&ty, p).then_some(Val::Old(v));
        }
        let v = slot?;
        let (from, value) = if let Some((q, inner)) = self.boxed_prim(Val::Old(v)) {
            (q, inner)
        } else {
            let ty = self.static_type(Val::Old(v))?;
            let q = prim_of_box(&ty)?;
            if !self.val_non_null(Val::Old(v)) {
                return None;
            }
            let (boxc, unbox) = box_of(q)?;
            let callee = self.member(boxc, unbox, &format!("(){q}"));
            emits.push(Emit {
                op: EmitOp::Invoke {
                    kind: InvokeKind::Virtual,
                    callee,
                    args: vec![Val::Old(v)],
                },
                dst: Some(hint_of(s, q)),
                on_demand: false,
            });
            (q, Val::New(x, u16::try_from(emits.len() - 1).ok()?))
        };
        if from == p {
            return Some(value);
        }
        if !widen {
            return None;
        }
        match widening(from, p)? {
            Widen::Same => Some(value),
            Widen::Convert(op) => {
                emits.push(Emit {
                    op: EmitOp::Unary { op, src: value },
                    dst: Some(hint_of(s, p)),
                    on_demand: false,
                });
                Some(Val::New(x, u16::try_from(emits.len() - 1).ok()?))
            }
        }
    }

    /// The callee of a direct call to `t`, printed against its home class (§2.1).
    fn callee(&self, t: &ReflectMethod) -> Callee {
        let s = self.cx.program.symbols();
        if t.home == t.declaring {
            if let Some(id) = t.id {
                return Callee::Method(id);
            }
        }
        self.member(s.type_desc(t.home), &t.name, &t.descriptor)
    }

    /// The callee `class.name descriptor`: the program's method id when the symbols have
    /// one, an extern method otherwise.
    fn member(&self, class: &str, name: &str, descriptor: &str) -> Callee {
        let s = self.cx.program.symbols();
        let ty = s.lookup_type(class);
        let id = ty.and_then(|t| {
            let proto = s.lookup_proto_desc(descriptor)?;
            s.lookup_method(t, name, proto)
        });
        match (id, ty) {
            (Some(m), _) => Callee::Method(m),
            (None, Some(t)) => Callee::Extern(ExternMethod {
                class: t,
                name: name.into(),
                descriptor: descriptor.into(),
            }),
            // Every framework class has a type id after `finish()` (§2.1); a box class
            // always does.
            (None, None) => Callee::Extern(ExternMethod {
                class: self.cx.program.object_type(),
                name: name.into(),
                descriptor: descriptor.into(),
            }),
        }
    }

    /// The `valueOf` factory of box class `boxc` for primitive `p`, when the box class has
    /// a type id.
    pub(super) fn box_factory(&self, boxc: &str, p: &str) -> Option<Callee> {
        self.cx.program.symbols().lookup_type(boxc)?;
        Some(self.member(boxc, "valueOf", &format!("({p}){boxc}")))
    }

    /// Whether the direct call of `t` with receiver `recv` and arguments of the constants
    /// `args` (where known), in place of reflective call `x`, provably throws nothing that
    /// `Method.invoke` would wrap (§8.2 (6), first case): a framework member of the no-throw
    /// list with its precondition proven, or a method the evaluator runs to normal completion
    /// for these constant arguments, on a path that names no framework member or class missing
    /// from §3.1's API-level table at or below `min-sdk` (an older device throws a linkage
    /// error there, P16) and starts no class initialisation that §7.1 (c) does not guarantee
    /// at `x` (one that fails throws `ExceptionInInitializerError` inside the target, which
    /// `Method.invoke` wraps and the direct call does not). A static target's own class is the
    /// exception: `Method.invoke` initialises it before the call and throws its failure
    /// unwrapped, as the direct call does; its catch edges decide on it ([`Self::build`]).
    #[allow(
        clippy::too_many_arguments,
        reason = "the target, the call's operands and its site"
    )]
    fn cannot_throw(
        &mut self,
        t: &ReflectMethod,
        kind: InvokeKind,
        recv: Option<Val>,
        args: &[Option<WireValue>],
        x: InstId,
        fuel: &mut Fuel,
    ) -> EvalResult<bool> {
        let s = self.cx.program.symbols();
        let home = s.type_desc(t.home);
        let listed = NO_THROW.iter().find(|(c, n, d, ..)| {
            (*c == home || *c == s.type_desc(t.declaring)) && *n == &*t.name && *d == &*t.descriptor
        });
        if let Some((.., pre, pure)) = listed {
            let ok = match pre {
                Pre::None => true,
                Pre::NonNegative => matches!(args, [Some(WireValue::Int(n))] if *n >= 0),
            };
            if ok {
                if *pure {
                    // No effect either: a direct call nothing reads may go (§7.1 (b)), on
                    // every release from min-sdk on that has the member.
                    let api = crate::jdk::lookup(home, &t.name, &t.descriptor).map(|r| r.api);
                    let effects = crate::Effects {
                        max_api: api.unwrap_or(0),
                        api_unknown: api.is_none(),
                        ..crate::Effects::default()
                    };
                    self.proven = Some(effects);
                }
                return Ok(true);
            }
        }
        // The reflective call itself ran to normal completion with the values it has on every
        // execution: as a root call, or as a call of a replayed slice (§5.4, the knowledge
        // pass's `calls`). `Method.invoke` completes normally only when its target does, so
        // the direct call of the same target with the same values does too.
        if let Some(ce) = self.calls.get(&x) {
            let e = ce.effects.clone();
            let receivers_ok = ce.receivers.iter().all(|&r| self.non_null(r));
            if receivers_ok
                && e.is_pure()
                && !e.api_unknown
                && u32::from(e.max_api) <= self.cx.opts.min_sdk
            {
                let own = t.is_static().then_some(t.declaring);
                let mut guaranteed = true;
                for &c in &e.inits {
                    if Some(c) != own && Some(c) != Some(t.declaring) && !self.init_guaranteed(c, x)
                    {
                        guaranteed = false;
                        break;
                    }
                }
                if guaranteed {
                    self.proven = Some(e);
                    return Ok(true);
                }
            }
        }
        // The evaluator: every argument a constant, the receiver a constant or opaque.
        let Some(id) = t.id else { return Ok(false) };
        if args.iter().any(Option::is_none) {
            return Ok(false);
        }
        let mut call_args: Vec<CallArg> = Vec::new();
        if !t.is_static() {
            match recv.and_then(|r| self.known_val(r)) {
                Some(w) => call_args.push(CallArg::new(w)),
                None => call_args.push(CallArg::opaque(home)),
            }
        }
        let params = t.params();
        for (w, p) in args.iter().flatten().zip(params) {
            call_args.push(CallArg::new(super::types::retype(w, p)));
        }
        let call = RootCall {
            site: self.ir.method,
            kind,
            method: id,
            args: call_args,
        };
        let out = self.ev.call(&call, fuel);
        match out.result {
            Ok(_) => {
                let e = out.effects;
                if e.api_unknown || u32::from(e.max_api) > self.cx.opts.min_sdk {
                    return Ok(false);
                }
                let own = t.is_static().then_some(t.declaring);
                for &c in &e.inits {
                    if Some(c) != own && !self.init_guaranteed(c, x) {
                        return Ok(false);
                    }
                }
                self.proven = Some(e);
                Ok(true)
            }
            Err(r) if r.reason == Reason::Budget => Err(r),
            Err(_) => Ok(false),
        }
    }

    /// Whether the direct call of reflective member `t` with operands `args` (the receiver
    /// first) provably throws nothing (§8.2 (6), first case) by §3.6 P19: a lookup
    /// (`get[Declared]Method`, `get[Declared]Field`, `get[Declared]Constructor`) on a known
    /// class with a known name and known parameter classes that resolves (§8.1) to a program
    /// member, or to a framework member whose lookup throws nothing on any release in range
    /// (the reflective-scaffolding sweep's rule); or `setAccessible` on a `Method` or `Field`,
    /// which only a constructor of `Class`, `Method` or `Field` refuses. Neither has an effect
    /// a removal must keep besides the handle it makes or marks.
    fn reflective_no_throw(
        &mut self,
        t: &ReflectMethod,
        args: &[Val],
        x: InstId,
        containers: &[ValueId],
        fuel: &mut Fuel,
    ) -> EvalResult<bool> {
        let min_sdk = self.cx.opts.min_sdk;
        if t.origin != ReflectOrigin::Framework || !row_holds("P19", min_sdk) {
            return Ok(false);
        }
        let s = self.cx.program.symbols();
        let class = s.type_desc(t.declaring);
        let ok = match (class, &*t.name, &*t.descriptor) {
            ("Ljava/lang/reflect/AccessibleObject;", "setAccessible", "(Z)V") => args
                .first()
                .and_then(|&r| self.static_type(r))
                .is_some_and(|ty| {
                    matches!(
                        ty.as_str(),
                        "Ljava/lang/reflect/Method;" | "Ljava/lang/reflect/Field;"
                    )
                }),
            (
                CLASS,
                "getMethod" | "getDeclaredMethod",
                "(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;",
            ) => {
                let scope = if &*t.name == "getMethod" {
                    LookupScope::Public
                } else {
                    LookupScope::Declared
                };
                let [c, n, p] = args[..] else {
                    return Ok(false);
                };
                match self.lookup(c, n, p, x, scope, containers, fuel)? {
                    Some(m) => self.lookup_target_goes(c, &m),
                    None => false,
                }
            }
            (
                CLASS,
                "getField" | "getDeclaredField",
                "(Ljava/lang/String;)Ljava/lang/reflect/Field;",
            ) => {
                let scope = if &*t.name == "getField" {
                    LookupScope::Public
                } else {
                    LookupScope::Declared
                };
                let [c, n] = args[..] else {
                    return Ok(false);
                };
                let (Some(WireValue::Class(cd)), Some(WireValue::String(name))) =
                    (self.known_val(c), self.known_val(n))
                else {
                    return Ok(false);
                };
                match reflect::find_field(self.cx.program, &cd, &name, scope, fuel) {
                    Ok(f) => match f.origin {
                        ReflectOrigin::Program => true,
                        ReflectOrigin::Framework => {
                            let listed = |d: &str| {
                                crate::jdk::class_api(d).is_some_and(|a| u32::from(a) <= min_sdk)
                                    && crate::jdk::lookup(d, &f.name, &f.ty)
                                        .is_some_and(|r| u32::from(r.api) <= min_sdk)
                            };
                            crate::jdk::class_api(&cd).is_some_and(|a| u32::from(a) <= min_sdk)
                                && (listed(s.type_desc(f.home)) || listed(s.type_desc(f.declaring)))
                        }
                    },
                    Err(reflect::ReflectRefusal::Budget) => return Err(Refusal::budget()),
                    Err(_) => false,
                }
            }
            _ => false,
        };
        if ok {
            let api = crate::jdk::lookup(class, &t.name, &t.descriptor).map(|r| r.api);
            self.proven = Some(crate::Effects {
                max_api: api.unwrap_or(0),
                api_unknown: api.is_none(),
                ..crate::Effects::default()
            });
        }
        Ok(ok)
    }

    /// Whether a lookup on class value `c` that found `m` throws nothing: `m` is a program
    /// member, or a framework member whose lookup the reflective-scaffolding sweep may remove.
    fn lookup_target_goes(&self, c: Val, m: &ReflectMethod) -> bool {
        match m.origin {
            ReflectOrigin::Program => true,
            ReflectOrigin::Framework => matches!(self.known_val(c),
                Some(WireValue::Class(cd)) if self.framework_lookup_goes(&cd, m)),
        }
    }

    /// §7.1 (c) for class `c` at reflective call `x`, whose direct call takes its place: `c`
    /// is the method's own class or a superclass of it, an instruction that initialises it
    /// dominates `x`, its initialisation is init-pure, or it is a framework class (§4.1 counts
    /// its initialisation init-pure).
    fn init_guaranteed(&mut self, c: TypeId, x: InstId) -> bool {
        let mut index = self.deind_inits.take();
        let ok = self.init_ok(c, x, &mut index).is_some();
        self.deind_inits = index;
        ok
    }

    /// The handler the direct call's block loses (§8.2 (6), second case): the call's
    /// handlers have the shape `catch (InvocationTargetException e) { throw e.getCause(); }`
    /// (or `getTargetException()`), unwrapping each of the call's `layers` reflective layers
    /// (each inner rethrow caught by another such handler), no other handler of the call
    /// catches `InvocationTargetException` or a supertype, no handler of the call or of the
    /// last rethrow catches a type the target can throw, and the target does not declare
    /// `InvocationTargetException` or a supertype of it. A type the target can throw is read
    /// at the JVM's level: any type for a program target, and for a framework member an
    /// unchecked one or one related to a type it declares.
    fn ite_handler(
        &self,
        x: InstId,
        layers: usize,
        t: &ReflectMethod,
    ) -> Option<dexrs_ir::BlockId> {
        let program = self.cx.program;
        let s = program.symbols();
        let ite = s.lookup_type(ITE)?;
        let throws = self.declared_throws(t);
        // The JVM does not check `throws` clauses: a program method may throw any checked
        // exception (a Kotlin function declares none; Java code can throw one it does not
        // declare through a generic cast or a callee that does). Only a framework member's
        // declaration is trusted, so for a program target any other handler may catch what
        // the target throws, which the original's unwrapping handler rethrew past it.
        let any = t.origin == ReflectOrigin::Program;
        let catches_target = |c: Option<TypeId>| any || self.catches_target(c, &throws);
        if throws
            .iter()
            .any(|&d| program.is_subtype(ite, d) != Subtype::No)
        {
            return None;
        }
        let catches_ite = |c: Option<TypeId>| match c {
            None => true,
            Some(c) => program.is_subtype(ite, c) != Subtype::No,
        };
        let block = self.ir.block(self.ir.inst(x)?.block)?;
        let mut first = None;
        for c in &block.catches {
            if c.ty == Some(ite) && first.is_none() {
                first = Some(c.handler);
                continue;
            }
            if catches_ite(c.ty) || catches_target(c.ty) {
                return None;
            }
        }
        let first = first?;
        let mut h = first;
        for layer in 1..=layers {
            let tb = self.unwrap_handler(h)?;
            let catches = &self.ir.block(tb)?.catches;
            if layer < layers {
                // The rethrown value is an `InvocationTargetException`: the first handler
                // that can catch it must be another unwrapping one.
                let c = catches.iter().find(|c| catches_ite(c.ty))?;
                if c.ty != Some(ite) {
                    return None;
                }
                h = c.handler;
            } else if catches.iter().any(|c| catches_target(c.ty)) {
                return None;
            }
        }
        Some(first)
    }

    /// The exceptions `t` declares.
    fn declared_throws(&self, t: &ReflectMethod) -> Vec<TypeId> {
        let program = self.cx.program;
        match t.origin {
            ReflectOrigin::Program => {
                t.id.and_then(|m| program.method_decl(m))
                    .map(|d| d.throws.into_vec())
                    .unwrap_or_default()
            }
            ReflectOrigin::Framework => program
                .framework_methods(t.declaring, &t.name)
                .into_iter()
                .find(|m| *m.descriptor == *t.descriptor)
                .map(|m| m.decl.throws.into_vec())
                .unwrap_or_default(),
        }
    }

    /// Whether a handler of type `c` (`None`: catch-all) may catch something the target can
    /// throw: an unchecked exception (a subtype of `RuntimeException` or `Error`, or a
    /// supertype of one) or a type related to one it declares.
    fn catches_target(&self, c: Option<TypeId>, throws: &[TypeId]) -> bool {
        let program = self.cx.program;
        let s = program.symbols();
        let Some(c) = c else { return true };
        let related = |a: TypeId, b: TypeId| {
            program.is_subtype(a, b) != Subtype::No || program.is_subtype(b, a) != Subtype::No
        };
        ["Ljava/lang/RuntimeException;", "Ljava/lang/Error;"]
            .iter()
            .filter_map(|d| s.lookup_type(d))
            .any(|u| related(c, u))
            || throws.iter().any(|&d| related(c, d))
            || s.lookup_type("Ljava/lang/RuntimeException;").is_none()
            || s.lookup_type("Ljava/lang/Error;").is_none()
    }

    /// The block whose terminator rethrows the unwrapped exception, when handler `h` only
    /// does `throw e.getCause()` or `throw e.getTargetException()` on the exception it
    /// caught: its blocks hold nothing else and follow one another by `goto`.
    fn unwrap_handler(&self, h: dexrs_ir::BlockId) -> Option<dexrs_ir::BlockId> {
        let mut b = h;
        let mut caught: Option<ValueId> = None;
        let mut cause: Option<ValueId> = None;
        let mut seen = BTreeSet::new();
        // The arrays the handler allocated itself so far: the only ones it may store into.
        let mut locals: BTreeSet<ValueId> = BTreeSet::new();
        loop {
            if !seen.insert(b) || seen.len() > 64 {
                return None;
            }
            let block = self.ir.block(b)?;
            if b != h && block.preds.len() != 1 {
                return None;
            }
            for &i in &block.insts {
                let op = self.ir.inst(i)?.op;
                match op {
                    Op::Phi { .. } if b == h => {}
                    Op::Exception { dst } if b == h && caught.is_none() => caught = Some(dst),
                    _ if cause.is_none() && caught.is_some_and(|c| self.unwraps(i, c)) => {
                        cause = op.dst();
                    }
                    // `(Throwable) cause`, which a reflective `getTargetException()` needs.
                    Op::CheckCast { dst, obj, ty }
                        if Some(obj) == cause
                            && matches!(
                                self.cx.program.symbols().type_desc(ty),
                                "Ljava/lang/Throwable;" | "Ljava/lang/Object;"
                            ) =>
                    {
                        cause = Some(dst);
                    }
                    _ if self.inert(i, &mut locals) => {}
                    _ => {
                        return None;
                    }
                }
            }
            match block.term {
                Terminator::Goto(next) => b = next,
                Terminator::Throw(t) if Some(t) == cause => return Some(b),
                _ => {
                    return None;
                }
            }
        }
    }

    /// Decides the reflective calls in the handlers reflective call `x` may reach (the blocks
    /// they run through, and the handlers of those, at most 64 blocks), before §8.2 (6)'s
    /// second case reads their shape. `x` is at `depth` in the resolution: each handler's call
    /// is one level deeper, so that [`MAX_DEPTH`] bounds a chain of handlers that each hold the
    /// next reflective call (a call past the bound stays reflective there, undecided, and the
    /// handler that holds it keeps its shape for now; `deindirect`'s own walk decides it later).
    fn resolve_handlers(&mut self, x: InstId, depth: usize, fuel: &mut Fuel) -> EvalResult<()> {
        let Some(start) = self.ir.inst(x).and_then(|i| self.ir.block(i.block)) else {
            return Ok(());
        };
        let mut work: Vec<dexrs_ir::BlockId> = start.catches.iter().map(|c| c.handler).collect();
        let mut seen: BTreeSet<dexrs_ir::BlockId> = BTreeSet::new();
        let mut sites: Vec<InstId> = Vec::new();
        while let Some(b) = work.pop() {
            if seen.len() >= 64 || !seen.insert(b) {
                continue;
            }
            let Some(block) = self.ir.block(b) else {
                continue;
            };
            self.tick(block.insts.len() + 1);
            sites.extend(
                block
                    .insts
                    .iter()
                    .copied()
                    .filter(|&i| i != x && self.reflective_invoke(i).is_some()),
            );
            if let Terminator::Goto(next) = block.term {
                work.push(next);
            }
            work.extend(block.catches.iter().map(|c| c.handler));
        }
        for i in sites {
            self.site(i, depth + 1, fuel)?;
        }
        Ok(())
    }

    /// Whether instruction `i` of a handler is `caught.getTargetException()`,
    /// `caught.getCause()` (of `InvocationTargetException` or `Throwable`), called directly
    /// or through a reflective call that a rewrite made direct (§8.2): the unwrapping a
    /// handler of the second case of §8.2 (6) rethrows.
    fn unwraps(&self, i: InstId, caught: ValueId) -> bool {
        let s = self.cx.program.symbols();
        let unwrapping = |class: &str, name: &str, desc: &str| {
            matches!(
                (class, name),
                (ITE, "getCause" | "getTargetException") | ("Ljava/lang/Throwable;", "getCause")
            ) && desc == "()Ljava/lang/Throwable;"
        };
        if let Some(r) = self.rewrites.get(&i) {
            let Some(EmitOp::Invoke { callee, args, .. }) = r.emits.last().map(|e| &e.op) else {
                return false;
            };
            if args[..] != [Val::Old(caught)] {
                return false;
            }
            return match callee {
                Callee::Method(m) => s.get_method(*m).is_some_and(|sym| {
                    unwrapping(
                        s.type_desc(sym.class),
                        s.get_string(sym.name).unwrap_or(""),
                        &s.proto_descriptor(sym.proto),
                    )
                }),
                Callee::Extern(e) => unwrapping(s.type_desc(e.class), &e.name, &e.descriptor),
            };
        }
        let Some(Op::Invoke {
            dst: Some(_),
            kind: InvokeKind::Virtual,
            target: InvokeTarget::Method(m),
            args,
        }) = self.ir.inst(i).map(|x| x.op)
        else {
            return false;
        };
        let Some(sym) = s.get_method(m) else {
            return false;
        };
        unwrapping(
            s.type_desc(sym.class),
            s.get_string(sym.name).unwrap_or(""),
            &s.proto_descriptor(sym.proto),
        ) && self.ir.operands_of(args) == [caught]
    }

    /// Whether instruction `i` of a handler can neither throw nor have an effect anything
    /// observes, so that a handler holding it besides its unwrapping still only rethrows the
    /// target's exception (§8.2 (6), second case, as amended in plugin run P4c): the
    /// reflective scaffolding obfuscators put in front of `getTargetException()`. A constant;
    /// an array of a constant length (at most §3.3's `MAX_SIZE_ARG`, the evaluator's own bound
    /// on an allocation it runs) or with constant elements, which joins `locals` (the arrays
    /// the handler allocated so far), and a store of a constant in-bounds index or a
    /// `fill-array-data` into one of `locals`; a read of a constant in-bounds index of any array
    /// of known length; a cast proven to succeed (of one of `locals`, it joins them); a
    /// `new-instance` of a public, concrete framework class §3.1's API-level table lists at or
    /// below `min-sdk`, without a `finalize()` other than `Object`'s; `Class.forName` of a
    /// constant name of a framework class (or an array of one) that the table lists (its
    /// initialisation rests on §4.1's assumption); a lookup the reflective-scaffolding sweep may
    /// remove (§7.3, §3.6 P19), direct or made direct; and `setAccessible` on a `Method` or
    /// `Field` (P19).
    ///
    /// A store goes with the handler only into an array the handler allocated: the handler's
    /// blocks follow one another by `goto` from its head to the rethrow, so such an array can
    /// leave the handler only through an instruction this rule rejects (a store into another
    /// array, a field or a static, a return) or through a call it accepts, none of which can
    /// make it observable after the rethrow: a lookup and `setAccessible` keep nothing they are
    /// given, and a call the evaluator ran to normal completion with no effect wrote at most
    /// into copies of its arguments (a root call) or into objects of its replay, none of which
    /// the method let escape (§5.4). The handler and the array go together. An array allocated
    /// before the handler may be one the method stored or passed elsewhere, so a store into it
    /// is never inert.
    #[allow(clippy::too_many_lines, reason = "one arm per inert operation")]
    fn inert(&self, i: InstId, locals: &mut BTreeSet<ValueId>) -> bool {
        let Some(inst) = self.ir.inst(i).copied() else {
            return false;
        };
        let program = self.cx.program;
        let s = program.symbols();
        let min_sdk = self.cx.opts.min_sdk;
        let p19 = row_holds("P19", min_sdk);
        let listed = |d: &str| crate::jdk::class_api(d).is_some_and(|a| u32::from(a) <= min_sdk);
        if let Some(r) = self.rewrites.get(&i) {
            if self.rewritten_lookup(i) {
                return true;
            }
            let Some(EmitOp::Invoke { callee, args, .. }) = r.emits.last().map(|e| &e.op) else {
                return false;
            };
            let named = match callee {
                Callee::Method(m) => s.get_method(*m).map(|sym| {
                    (
                        s.type_desc(sym.class).to_owned(),
                        s.get_string(sym.name).unwrap_or("").to_owned(),
                    )
                }),
                Callee::Extern(e) => Some((s.type_desc(e.class).to_owned(), e.name.to_string())),
            };
            return p19
                && r.emits.len() == 1
                && matches!(named, Some((c, n)) if c == "Ljava/lang/reflect/AccessibleObject;"
                    && n == "setAccessible")
                && args
                    .first()
                    .and_then(|&a| self.static_type(a))
                    .is_some_and(|t| {
                        matches!(
                            t.as_str(),
                            "Ljava/lang/reflect/Method;" | "Ljava/lang/reflect/Field;"
                        )
                    });
        }
        // A call the evaluator ran to normal completion on the values it has on every
        // execution (a root call, or a call of a replayed slice, §5.4), with no effect and only
        // framework classes' initialisations (§4.1).
        if let Some(ce) = self.calls.get(&i) {
            let e = &ce.effects;
            if e.is_pure()
                && !e.api_unknown
                && u32::from(e.max_api) <= min_sdk
                && ce.receivers.iter().all(|&r| self.non_null(r))
                && e.inits.iter().all(|&c| {
                    program.class(c).is_none()
                        || self.cx.facts.init_pure(c)
                        || self.own_class.is_some_and(|own| {
                            own == c || program.superclass_chain(own).take(4096).any(|x| x == c)
                        })
                })
            {
                return true;
            }
        }
        if !crate::prefix::can_throw(&inst.op) {
            // Arithmetic, conversions, comparisons and constants: no effect either.
            return !matches!(
                inst.op,
                Op::Phi { .. } | Op::Exception { .. } | Op::MonitorEnter { .. }
            );
        }
        match inst.op {
            Op::Const { .. } => true,
            // A read of a framework static that §3.1's table lists (`System.out`): it exists on
            // every release in range, and its class's initialisation rests on §4.1.
            // (An extern read is the stage's own; the lifted IR holds none, and it falls to the
            // last arm.)
            Op::StaticGet {
                field: dexrs_ir::FieldTarget::Field(field),
                ..
            } => {
                matches!(
                    program.resolve_field(field),
                    dexrs_model::Resolution::External {
                        kind: dexrs_model::ExternalKind::Framework
                    }
                ) && program.resolve_field_decl(field).is_some_and(|(decl, fd)| {
                    fd.access.is_static()
                        && s.get_field(field).is_some_and(|sym| {
                            crate::jdk::lookup(
                                s.type_desc(decl),
                                s.get_string(sym.name).unwrap_or(""),
                                s.type_desc(sym.ty),
                            )
                            .is_some_and(|r| u32::from(r.api) <= min_sdk)
                        })
                })
            }
            // An instance of a public, concrete framework class the table lists, which its
            // constructor (judged as a call above) initialises: `new-instance` of an abstract
            // class or an interface throws `InstantiationError`, of an inaccessible class
            // `IllegalAccessError`, and an object with a finaliser is observed by the collector.
            Op::NewInstance { ty, .. } => {
                self.dead_framework_object(ty)
                    && program.class_decl(ty).is_some_and(|d| {
                        let a = d.class_access;
                        a.is_public() && !a.is_interface() && !a.is_abstract()
                    })
            }
            Op::ArrayGet { array, index, .. } => {
                let Some(&len) = self.lengths.get(&array) else {
                    return false;
                };
                matches!(self.value_of(index), Some(WireValue::Int(k)) if (0..len).contains(k))
            }
            Op::FillArrayData { array, data } => {
                if !locals.contains(&array) {
                    return false;
                }
                let Some(&len) = self.lengths.get(&array) else {
                    return false;
                };
                self.ir
                    .array_data_at(data)
                    .is_some_and(|d| i32::try_from(d.len()).is_ok_and(|n| n <= len))
            }
            Op::NewArray { dst, len, ty } => {
                let max = crate::jdk::MAX_SIZE_ARG.min(self.cx.opts.max_table_size as usize);
                let ok = matches!(self.value_of(len),
                    Some(WireValue::Int(n)) if usize::try_from(*n).is_ok_and(|n| n <= max))
                    && self.type_listed(ty);
                if ok {
                    locals.insert(dst);
                }
                ok
            }
            Op::FilledNewArray { dst, ty, .. } => {
                let ok = self.type_listed(ty);
                if let (true, Some(d)) = (ok, dst) {
                    locals.insert(d);
                }
                ok
            }
            Op::ArrayPut {
                array,
                index,
                value,
                ..
            } => {
                if !locals.contains(&array) {
                    return false;
                }
                let Some(&len) = self.lengths.get(&array) else {
                    return false;
                };
                let in_bounds =
                    matches!(self.value_of(index), Some(WireValue::Int(k)) if (0..len).contains(k));
                let component = value_desc(program, self.ir, array)
                    .map(|d| d.get(1..).unwrap_or("").to_owned())
                    .unwrap_or_default();
                let stores = component == OBJECT
                    || !is_reference(&component)
                    || match self.value_of(value) {
                        Some(w) => super::types::fits(w, &component),
                        None => false,
                    };
                in_bounds && stores
            }
            Op::CheckCast { dst, obj, ty } => {
                let ok = self.proven_casts.contains(&i)
                    || self
                        .value_of(obj)
                        .is_some_and(|w| super::types::fits(w, s.type_desc(ty)));
                if ok && locals.contains(&obj) {
                    locals.insert(dst);
                }
                ok
            }
            Op::Invoke {
                kind,
                target: InvokeTarget::Method(m),
                args,
                ..
            } => {
                let Some(sym) = s.get_method(m) else {
                    return false;
                };
                let class = s.type_desc(sym.class);
                let name = s.get_string(sym.name).unwrap_or("");
                let ops = self.ir.operands_of(args);
                match (class, name) {
                    (CLASS, "forName") if kind == InvokeKind::Static => {
                        let [n] = ops[..] else { return false };
                        let Some(WireValue::String(units)) = self.value_of(n) else {
                            return false;
                        };
                        match reflect::class_for_name(program, units) {
                            Ok(c) if c.kind == reflect::ReflectClassKind::Framework => {
                                listed(&c.desc)
                            }
                            Ok(c) if c.kind == reflect::ReflectClassKind::Array => {
                                let elem = c.desc.trim_start_matches('[');
                                !elem.starts_with('L') || listed(elem)
                            }
                            _ => false,
                        }
                    }
                    (
                        CLASS,
                        "getMethod"
                        | "getDeclaredMethod"
                        | "getField"
                        | "getDeclaredField"
                        | "getConstructor"
                        | "getDeclaredConstructor",
                    ) => {
                        let scope = if name.starts_with("getDeclared") {
                            LookupScope::Declared
                        } else {
                            LookupScope::Public
                        };
                        let Some(&recv) = ops.first() else {
                            return false;
                        };
                        let Some(WireValue::Class(c)) = self.value_of(recv) else {
                            return false;
                        };
                        let mut fuel = Fuel::new(1_000_000);
                        let goes = self.lookup_goes(i, name, scope, c, ops, recv, &mut fuel);
                        self.tick(usize::try_from(1_000_000 - fuel.remaining()).unwrap_or(0));
                        goes.is_some()
                    }
                    (
                        "Ljava/lang/reflect/AccessibleObject;"
                        | "Ljava/lang/reflect/Method;"
                        | "Ljava/lang/reflect/Field;",
                        "setAccessible",
                    ) => {
                        p19 && ops.first().is_some_and(|&h| {
                            value_desc(program, self.ir, h).is_some_and(|t| {
                                matches!(
                                    &*t,
                                    "Ljava/lang/reflect/Method;" | "Ljava/lang/reflect/Field;"
                                )
                            })
                        })
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Whether an array type's element class exists on every release from `min-sdk` on.
    fn type_listed(&self, ty: TypeId) -> bool {
        let s = self.cx.program.symbols();
        let elem = s.type_desc(ty).trim_start_matches('[');
        if !elem.starts_with('L') {
            return true;
        }
        match s.lookup_type(elem) {
            Some(e) if self.cx.program.class(e).is_some() => true,
            _ => crate::jdk::class_api(elem).is_some_and(|a| u32::from(a) <= self.cx.opts.min_sdk),
        }
    }

    /// Collapses `Box.valueOf(x).xxxValue()` to `x` (§8.2): every read of the unboxed value
    /// reads `x`, the box of the matching wrapper and primitive, found through casts and
    /// through the reflective calls made direct. Exact: `valueOf` never returns `null`, and
    /// the matching `xxxValue()` returns the primitive it boxed.
    pub(super) fn collapse_unboxes(&mut self, fuel: &mut Fuel) -> EvalResult<()> {
        if !self.cx.opts.deindirect_reflection {
            return Ok(());
        }
        let s = self.cx.program.symbols();
        let rpo: Vec<_> = self.flow.dom().rpo().to_vec();
        for b in rpo {
            let Some(block) = self.ir.block(b) else {
                continue;
            };
            for &x in &block.insts {
                fuel.consume(1).map_err(Refusal::from)?;
                let Some(Op::Invoke {
                    dst: Some(d),
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(m),
                    args,
                }) = self.ir.inst(x).map(|i| i.op)
                else {
                    continue;
                };
                if self.folds.contains_key(&d) || self.subst.contains_key(&d) {
                    continue;
                }
                let Some(sym) = s.get_method(m) else { continue };
                let class = s.type_desc(sym.class);
                let Some(p) = prim_of_box(class) else {
                    continue;
                };
                let Some((_, unbox)) = box_of(p) else {
                    continue;
                };
                if s.get_string(sym.name) != Some(unbox)
                    || s.proto_descriptor(sym.proto) != format!("(){p}")
                {
                    continue;
                }
                let [r] = *self.ir.operands_of(args) else {
                    continue;
                };
                let Some((q, inner)) = self.boxed_prim(Val::Old(r)) else {
                    continue;
                };
                if q != p {
                    continue;
                }
                if let Val::Old(w) = inner {
                    if w == d {
                        continue;
                    }
                }
                self.subst.insert(d, inner);
                self.unboxes.insert(x);
            }
        }
        Ok(())
    }
}
