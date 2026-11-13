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
fn box_of(p: &str) -> Option<(&'static str, &'static str)> {
    BOXES.iter().find(|b| b.0 == p).map(|b| (b.1, b.2))
}

/// The primitive descriptor of box class `c`.
fn prim_of_box(c: &str) -> Option<&'static str> {
    BOXES.iter().find(|b| b.1 == c).map(|b| b.0)
}

/// How a value of one primitive type widens to another (JLS §5.1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Widen {
    /// The value needs no instruction (both are 32-bit integers).
    Same,
    /// The value needs this conversion.
    Convert(UnOp),
}

/// How a value of primitive `from` widens to `to` (`docs/DEOBF.md` §8.2 (4)), `None` when
/// it does not.
fn widening(from: &str, to: &str) -> Option<Widen> {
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
fn hint_of(s: &dexrs_model::Symbols, desc: &str) -> TypeHint {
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
    fn install(&mut self, x: InstId, rw: Rewrite) {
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
        self.build(x, dst, &resolved, fuel)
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
        let Val::Old(v) = v else {
            return Ok(None);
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

    /// Whether lifted value `v` is the constant `null`.
    fn is_null_value(&self, v: ValueId) -> bool {
        matches!(
            self.value_of(v),
            Some(WireValue::Null(_) | WireValue::Int(0))
        )
    }

    /// The constant the knowledge pass proved for what a read of `v` takes.
    fn known_val(&self, v: Val) -> Option<WireValue> {
        match v {
            Val::Old(u) => self.value_of(u).cloned(),
            Val::New(..) => None,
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
                }
            }
        }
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
    /// program member: a lookup the reflective-scaffolding sweep may remove (§7.3).
    pub(super) fn rewritten_lookup(&self, x: InstId) -> bool {
        if !self.cx.opts.reflection_cleanup() {
            return false;
        }
        let Some(r) = self.rewrites.get(&x) else {
            return false;
        };
        let Some(EmitOp::Invoke { callee, args, .. }) = r.emits.last().map(|e| &e.op) else {
            return false;
        };
        let s = self.cx.program.symbols();
        let (class, name, desc) = match callee {
            Callee::Method(m) => {
                let Some(sym) = s.get_method(*m) else {
                    return false;
                };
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
        if class != CLASS
            || desc != "(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;"
        {
            return false;
        }
        let scope = match name.as_str() {
            "getMethod" => LookupScope::Public,
            "getDeclaredMethod" => LookupScope::Declared,
            _ => return false,
        };
        let [recv @ Val::Old(c), n, p] = args[..] else {
            return false;
        };
        let literal = self
            .def_inst(c)
            .and_then(|i| self.ir.inst(i))
            .is_some_and(|i| {
                matches!(
                    i.op,
                    Op::Const {
                        value: dexrs_ir::ConstValue::Class(_),
                        ..
                    }
                )
            });
        if !literal {
            return false;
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
        let program = found.is_some_and(|m| m.origin == ReflectOrigin::Program);
        self.rewritten_memo.borrow_mut().insert(x, program);
        program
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
    /// (§8.2 (2) to (6)).
    #[allow(clippy::too_many_lines, reason = "the conditions of §8.2 in order")]
    fn build(
        &mut self,
        x: InstId,
        dst: Option<ValueId>,
        res: &Resolved,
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
            if !row_holds("P12", min_sdk) && !self.val_non_null(recv) {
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
        if self.cannot_throw(t, kind, res.recv, &constants, x, fuel)? {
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
            }
        } else {
            if !widen {
                return Ok(Err("deindirect-throws"));
            }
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
                        objects: Vec::new(),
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
    fn box_factory(&self, boxc: &str, p: &str) -> Option<Callee> {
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
        let s = self.cx.program.symbols();
        let mut b = h;
        let mut caught: Option<ValueId> = None;
        let mut cause: Option<ValueId> = None;
        let mut seen = BTreeSet::new();
        loop {
            if !seen.insert(b) || seen.len() > 16 {
                return None;
            }
            let block = self.ir.block(b)?;
            if b != h && block.preds.len() != 1 {
                return None;
            }
            for &i in &block.insts {
                match self.ir.inst(i)?.op {
                    Op::Phi { .. } if b == h => {}
                    Op::Exception { dst } if b == h && caught.is_none() => caught = Some(dst),
                    Op::Invoke {
                        dst: Some(d),
                        kind: InvokeKind::Virtual,
                        target: InvokeTarget::Method(m),
                        args,
                    } if cause.is_none() => {
                        let sym = s.get_method(m)?;
                        let class = s.type_desc(sym.class);
                        let name = s.get_string(sym.name)?;
                        let ok = matches!(
                            (class, name),
                            (ITE, "getCause" | "getTargetException")
                                | ("Ljava/lang/Throwable;", "getCause")
                        ) && s.proto_descriptor(sym.proto) == "()Ljava/lang/Throwable;";
                        if !ok || self.ir.operands_of(args) != [caught?] {
                            return None;
                        }
                        cause = Some(d);
                    }
                    _ => return None,
                }
            }
            match block.term {
                Terminator::Goto(next) => b = next,
                Terminator::Throw(t) if Some(t) == cause => return Some(b),
                _ => return None,
            }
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
