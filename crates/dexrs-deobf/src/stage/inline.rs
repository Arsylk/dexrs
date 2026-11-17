//! Forwarding wrappers (`docs/DEOBF.md` §9): a call of an obfuscator's forwarding wrapper
//! (`wrap(a, b, sb, s)`, whose body is `sb.append(dec(a, b)).append(s)`) is inlined into the
//! caller's new IR, so that the constants at its call sites reach the calls the wrapper makes
//! and fold there. dexrs has no general inliner, so the stage inlines before it does anything
//! else: [`Cleaner::forwarders`] picks the calls, over the lifted IR, and
//! [`Cleaner::inline_ir`] builds an IR with each picked call replaced by the wrapper's body,
//! which the rest of the stage then cleans as if the lifter had given it.
//!
//! A call is inlined when every condition of §9 holds:
//!
//! - the wrapper is a static method of a primary program class, not `synchronized` (inlining
//!   would drop its class's monitor), is synthetic or declared by a synthetic class, and its
//!   body is one block with no handlers that ends in a return and holds at most
//!   [`MAX_BODY`] instructions (the return not counted), none of them a phi, an `Exception`,
//!   a `monitor-enter` or `monitor-exit` (a monitor spliced into the caller has no Java form
//!   there), a method handle or method type constant;
//! - every parameter of the wrapper is used exactly once, as an operand of a call (the
//!   receiver included: `sb.append(..)`);
//! - it is not recursive (its body does not call it) and is not the method being cleaned;
//! - every class, method and field its body names is accessible from the caller's class by
//!   §8.2 (2) (a protected instance member only from the same package, since the rule is not
//!   given a receiver type), and none of its calls is an `invoke-super`, which resolves
//!   against the superclass of the class that holds it and so names another method, or
//!   none, from the caller (`inline-access`);
//! - no method reachable from its body in the init graph (§4.2: call edges by
//!   `possible_targets`, and the edges from each instruction that initialises a program class
//!   to the `<clinit>`s that initialisation runs, which run with the wrapper's frame on the
//!   stack) calls a member that observes its caller (`getStackTrace`, `getAllStackTraces` of
//!   any class, `MethodHandles.lookup`, any member of `dalvik.system.VMStack`); an unresolved
//!   reflective or method-handle invocation, a `Class.forName` whose name is not a constant, a
//!   reflective field access (`Field.get*`, `Field.set*`, whose access check is made against
//!   the calling class and which initialise the class they reach), `Unsafe.allocateInstance`,
//!   `invoke-polymorphic`, `invoke-custom`, a program method without a liftable body, a
//!   framework call that may call back into program code (a receiver or reference argument of
//!   a type a program class could extend, §4.2's first bullet, other than the members §4.2
//!   lists as making no callback and the receiver of a constructor fresh from a `new-instance`
//!   of a framework class), and more than [`MAX_WALK`] methods all count as "may", since the
//!   condition must be proven;
//! - the call site's block has no catch edges (so no block needs splitting, §2.1);
//! - §7.1 (c) holds for the wrapper's class at the call site: the caller's own class or a
//!   superclass, an instruction that initialises it dominating the call, or an init-pure class
//!   (§4.2, which covers its superclasses and superinterfaces with default methods).
//!
//! Inlining is one level deep: a wrapper body inlined into the caller is not searched for
//! further wrappers. The inlined instructions take the call's `at`; the wrapper stays printed.
//! The wrapper's local bindings are not carried over (its parameters are the caller's values,
//! and its locals have no range in the caller). The references the inlined body names reach
//! the plan's `DeclRefs` through the cleaned IR (§1.4).

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use dexrs_ir::{Def, Fuel, InstId, InvokeKind, InvokeTarget, IrBuilder, MethodIr, Op, ValueId};
use dexrs_model::{CodeUnit, MethodId, TypeId};

use super::handlers::closed_type;
use super::rebuild::{map_term, remap_op, set_list};
use super::types::{method_types, value_desc};
use super::{Cleaner, program_method};
use crate::reflect;
use crate::refusal::{EvalResult, Refusal};

/// The most instructions a wrapper's body holds, its return not counted (§9).
pub(super) const MAX_BODY: usize = 32;

/// The most instructions the inlined bodies of one method add, as a multiple of the lifted
/// method's instructions (or [`MIN_GROWTH_BOUND`], when larger).
const MAX_GROWTH: usize = 8;

/// The fewest instructions the bound on inlined bodies allows a method.
const MIN_GROWTH_BOUND: usize = 4096;

/// The most methods the search for a member that observes its caller visits from one
/// wrapper; past it, the wrapper may observe its caller.
pub(super) const MAX_WALK: usize = 256;

/// One call the stage inlines: the call and the wrapper's lifted body.
pub(super) struct Splice {
    /// The call, in the lifted IR.
    pub call: InstId,
    /// The wrapper's body.
    pub body: Rc<MethodIr>,
}

/// What [`Cleaner::inline_ir`] built.
pub(super) struct Inlined {
    /// The IR with the wrappers' bodies in place of their calls.
    pub ir: MethodIr,
    /// Each inlined call's code unit and block.
    pub sites: Vec<(CodeUnit, dexrs_ir::BlockId)>,
    /// The instructions of the new IR that come from a wrapper's body.
    pub insts: BTreeSet<InstId>,
}

/// What the stage decided about one wrapper, once per `clean` call.
#[derive(Clone)]
enum Verdict {
    /// Not a forwarding wrapper, or one the stage does not inline: the reason to count, if any.
    No(Option<&'static str>),
    /// A wrapper whose calls are inlined where the site allows it: its body and its class.
    Yes(Rc<MethodIr>, TypeId),
}

/// The members §4.2 lists as making no callback: their calls add no edge whatever their
/// operands.
const NO_CALLBACK: [(&str, &str); 14] = [
    ("Ljava/lang/Object;", "<init>"),
    ("Ljava/lang/Object;", "getClass"),
    ("Ljava/lang/Class;", "getName"),
    ("Ljava/lang/Class;", "getSimpleName"),
    ("Ljava/lang/Class;", "getCanonicalName"),
    ("Ljava/lang/Class;", "getTypeName"),
    ("Ljava/lang/Class;", "isInstance"),
    ("Ljava/lang/Class;", "isAssignableFrom"),
    ("Ljava/lang/Class;", "getModifiers"),
    ("Ljava/lang/Class;", "isArray"),
    ("Ljava/lang/Class;", "isInterface"),
    ("Ljava/lang/Class;", "getComponentType"),
    ("Ljava/lang/Class;", "getSuperclass"),
    ("Ljava/lang/Class;", "getInterfaces"),
];

/// The framework members that run code the facts cannot resolve (§4.2, second bullet).
const INVOKERS: [(&str, &str); 6] = [
    ("Ljava/lang/reflect/Method;", "invoke"),
    ("Ljava/lang/reflect/Constructor;", "newInstance"),
    ("Ljava/lang/Class;", "newInstance"),
    ("Ljava/lang/invoke/MethodHandle;", "invoke"),
    ("Ljava/lang/invoke/MethodHandle;", "invokeExact"),
    ("Ljava/lang/invoke/MethodHandle;", "invokeWithArguments"),
];

/// The framework classes whose members (other than `getName` and `setAccessible`) access a
/// field reflectively: they check access against the calling class and initialise the class
/// they reach (§4.2's third bullet), which the walk cannot see.
const FIELD_ACCESSORS: [&str; 1] = ["Ljava/lang/reflect/Field;"];

/// Whether a call of `class.name` runs code, or checks access, the walk cannot follow (§4.2's
/// second and third bullets): an unresolved reflective field access or
/// `Unsafe.allocateInstance`.
fn unresolved_init(class: &str, name: &str) -> bool {
    (FIELD_ACCESSORS.contains(&class)
        && (name.starts_with("get") || name.starts_with("set"))
        && !matches!(
            name,
            "getName"
                | "getType"
                | "getGenericType"
                | "getDeclaringClass"
                | "getModifiers"
                | "setAccessible"
        ))
        || (matches!(class, "Lsun/misc/Unsafe;" | "Ljdk/internal/misc/Unsafe;")
            && name == "allocateInstance")
}

/// The `<clinit>` with code of program class `ty`, if any.
fn clinit_of(program: &dexrs_model::Program<'_>, ty: TypeId) -> Option<MethodId> {
    let s = program.symbols();
    program.class(ty)?.methods.iter().find_map(|d| {
        (d.code.is_some()
            && d.access.is_static()
            && s.get_method(d.id).and_then(|m| s.get_string(m.name)) == Some("<clinit>"))
        .then_some(d.id)
    })
}

/// The most supertypes the walk visits for one class's initialisation; past it, the
/// initialisation may run anything.
const MAX_INIT_TYPES: usize = 256;

/// The state of one caller-observing search (§9): the methods queued so far (each scanned
/// once) and the classes whose initialisation chain was pushed.
struct Walk {
    /// The methods queued, the wrapper first.
    queued: BTreeSet<MethodId>,
    /// The methods still to scan.
    work: Vec<MethodId>,
    /// The classes whose `<clinit>` and supertypes' were pushed already.
    inits: BTreeSet<TypeId>,
}

impl Walk {
    /// A search from wrapper `m`.
    fn new(m: MethodId) -> Self {
        Self {
            queued: BTreeSet::from([m]),
            work: Vec::new(),
            inits: BTreeSet::new(),
        }
    }

    /// Queues method `t` unless it was queued before: `false` when the search is past
    /// [`MAX_WALK`] methods.
    fn push(&mut self, t: MethodId) -> bool {
        if self.queued.insert(t) {
            self.work.push(t);
        }
        self.queued.len() <= MAX_WALK
    }

    /// Queues the `<clinit>` of program class `ty` and of every program superclass and
    /// superinterface of it (a superset of what its initialisation runs, JLS §12.4.2 step 7),
    /// each class once per search, one unit of `fuel` per class looked at: `Ok(false)` when
    /// the hierarchy is past [`MAX_INIT_TYPES`] or the search past [`MAX_WALK`].
    fn push_init_chain(
        &mut self,
        program: &dexrs_model::Program<'_>,
        ty: TypeId,
        fuel: &mut Fuel,
    ) -> EvalResult<bool> {
        let mut seen = 0usize;
        let mut stack = vec![ty];
        while let Some(t) = stack.pop() {
            // A class pushed before had its supertypes pushed with it.
            if !self.inits.insert(t) {
                continue;
            }
            fuel.consume(1).map_err(Refusal::from)?;
            seen += 1;
            if seen > MAX_INIT_TYPES {
                return Ok(false);
            }
            let Some(cd) = program.class(t) else {
                continue;
            };
            if let Some(c) = clinit_of(program, t) {
                if !self.push(c) {
                    return Ok(false);
                }
            }
            stack.extend(cd.superclass);
            stack.extend(cd.interfaces.iter().copied());
        }
        Ok(true)
    }
}

/// Whether `v` of `ir` is the result of a `new-instance` of a class no DEX entry defines.
fn fresh_framework_object(program: &dexrs_model::Program<'_>, ir: &MethodIr, v: ValueId) -> bool {
    ir.value(v)
        .and_then(|x| x.def.inst())
        .and_then(|i| ir.inst(i))
        .is_some_and(|i| matches!(i.op, Op::NewInstance { ty, .. } if program.class(ty).is_none()))
}

/// Whether a call of `class.name` may observe its caller (§9).
fn observes_caller(class: &str, name: &str) -> bool {
    matches!(name, "getStackTrace" | "getAllStackTraces")
        || (class == "Ljava/lang/invoke/MethodHandles;" && name == "lookup")
        || class == "Ldalvik/system/VMStack;"
}

impl Cleaner<'_, '_> {
    /// The calls of the lifted IR that §9 inlines (`inline-forwarders`), in instruction
    /// order. The refusals of wrappers that have the shape but fail a condition are counted
    /// (`inline-<condition>`).
    pub(super) fn forwarders(&mut self, fuel: &mut Fuel) -> EvalResult<Vec<Splice>> {
        let mut out = Vec::new();
        if !self.cx.opts.inline_forwarders {
            return Ok(out);
        }
        let Some(referring) = self.own_class else {
            return Ok(out);
        };
        let program = self.cx.program;
        let mut memo: BTreeMap<MethodId, Verdict> = BTreeMap::new();
        let mut inits = None;
        let rpo: Vec<_> = self.flow.dom().rpo().to_vec();
        for b in rpo {
            let Some(block) = self.ir.block(b) else {
                continue;
            };
            for &x in &block.insts {
                fuel.consume(1).map_err(Refusal::from)?;
                let Some(Op::Invoke {
                    dst,
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(m),
                    args,
                }) = self.ir.inst(x).map(|i| i.op)
                else {
                    continue;
                };
                let Some((def, class)) = program_method(program, m, InvokeKind::Static) else {
                    continue;
                };
                if def == self.ir.method || !Self::synthetic_static(program, def, class) {
                    continue;
                }
                let verdict = if let Some(v) = memo.get(&def) {
                    v.clone()
                } else {
                    let v = self.wrapper_verdict(def, class, referring, fuel)?;
                    memo.insert(def, v.clone());
                    v
                };
                let (body, class) = match verdict {
                    Verdict::Yes(body, class) => (body, class),
                    Verdict::No(why) => {
                        if let Some(why) = why {
                            self.record.refuse(why);
                        }
                        continue;
                    }
                };
                // The site: no catch edges, and the wrapper's class initialised (§7.1 (c)).
                if !block.catches.is_empty() {
                    self.record.refuse("inline-try");
                    continue;
                }
                if self.init_ok(class, x, &mut inits) != Some(false) {
                    self.record.refuse("inline-clinit");
                    continue;
                }
                let returns = matches!(
                    body.blocks.first().map(|b| b.term),
                    Some(dexrs_ir::Terminator::Return(Some(_)))
                );
                if self.ir.operands_of(args).len() != body.params.len()
                    || (dst.is_some() && !returns)
                {
                    continue;
                }
                out.push(Splice { call: x, body });
            }
        }
        self.charge_work(fuel)?;
        // Instruction order, so that the new IR's numbering does not depend on the walk.
        out.sort_by_key(|s| s.call);
        // The inlined IR stays proportional to the lifted one, whose size the method's budget
        // was sized by: the splices past the bound, in instruction order, stay calls.
        let bound = self
            .ir
            .insts
            .len()
            .saturating_mul(MAX_GROWTH)
            .max(MIN_GROWTH_BOUND);
        let mut added = 0usize;
        let mut kept = 0usize;
        for sp in &out {
            added = added.saturating_add(sp.body.insts.len());
            if added > bound {
                break;
            }
            kept += 1;
        }
        for _ in kept..out.len() {
            self.record.refuse("inline-size");
        }
        out.truncate(kept);
        Ok(out)
    }

    /// Whether program method `m` of class `class` is static and synthetic or declared by a
    /// synthetic class: the calls worth judging.
    fn synthetic_static(program: &dexrs_model::Program<'_>, m: MethodId, class: TypeId) -> bool {
        let Some(cd) = program.class(class) else {
            return false;
        };
        cd.methods.iter().find(|d| d.id == m).is_some_and(|d| {
            d.access.is_static()
                && d.code.is_some()
                && (d.access.is_synthetic() || cd.access.is_synthetic())
        })
    }

    /// The verdict on wrapper `m` of class `class` for calls from class `referring`.
    fn wrapper_verdict(
        &mut self,
        m: MethodId,
        class: TypeId,
        referring: TypeId,
        fuel: &mut Fuel,
    ) -> EvalResult<Verdict> {
        let program = self.cx.program;
        let Some(md) = program
            .class(class)
            .and_then(|cd| cd.methods.iter().find(|d| d.id == m))
        else {
            return Ok(Verdict::No(None));
        };
        let access = md.access;
        let body = (self.cx.lift)(m, fuel);
        if fuel.is_exhausted() {
            return Err(Refusal::budget());
        }
        let Some(body) = body else {
            return Ok(Verdict::No(None));
        };
        if !Self::wrapper_shape(&body) {
            return Ok(Verdict::No(None));
        }
        if access.is_synchronized() || access.is_declared_synchronized() || access.is_native() {
            return Ok(Verdict::No(Some("inline-synchronized")));
        }
        if self.calls_itself(&body, m) {
            return Ok(Verdict::No(Some("inline-recursive")));
        }
        if !self.body_accessible(&body, referring) {
            return Ok(Verdict::No(Some("inline-access")));
        }
        if self.may_observe_caller(&body, m, fuel)? {
            return Ok(Verdict::No(Some("inline-observer")));
        }
        Ok(Verdict::Yes(Rc::new(body), class))
    }

    /// Whether `body` has a forwarding wrapper's shape: one block with no handlers ending in
    /// a return, at most [`MAX_BODY`] instructions, no phi, `Exception`, monitor, method
    /// handle or method type constant, no table the stage adds, and every parameter used exactly once,
    /// as an operand of a call.
    fn wrapper_shape(body: &MethodIr) -> bool {
        let [block] = &body.blocks[..] else {
            return false;
        };
        if !block.catches.is_empty()
            || !matches!(block.term, dexrs_ir::Terminator::Return(_))
            || block.insts.len() > MAX_BODY
            || !body.texts.is_empty()
            || !body.externs.is_empty()
            || !body.extern_fields.is_empty()
        {
            return false;
        }
        let mut uses: BTreeMap<ValueId, (usize, bool)> = BTreeMap::new();
        for &p in &body.params {
            uses.insert(p, (0, true));
        }
        for &i in &block.insts {
            let Some(inst) = body.inst(i) else {
                return false;
            };
            if matches!(
                inst.op,
                Op::Phi { .. }
                    | Op::Exception { .. }
                    | Op::MonitorEnter { .. }
                    | Op::MonitorExit { .. }
                    | Op::Const {
                        value: dexrs_ir::ConstValue::MethodHandle(_)
                            | dexrs_ir::ConstValue::MethodType(_),
                        ..
                    }
            ) {
                return false;
            }
            let call = matches!(inst.op, Op::Invoke { .. });
            for u in body.uses_of(inst) {
                if let Some(e) = uses.get_mut(&u) {
                    e.0 += 1;
                    e.1 &= call;
                }
            }
        }
        for u in block.term.uses().into_iter().flatten() {
            if let Some(e) = uses.get_mut(&u) {
                e.0 += 1;
                e.1 = false;
            }
        }
        uses.values().all(|&(n, call)| n == 1 && call)
    }

    /// Whether `body` calls program method `m` itself.
    fn calls_itself(&self, body: &MethodIr, m: MethodId) -> bool {
        let program = self.cx.program;
        body.insts.iter().any(|i| match i.op {
            Op::Invoke {
                kind,
                target: InvokeTarget::Method(t),
                ..
            } => t == m || program_method(program, t, kind).is_some_and(|(d, _)| d == m),
            _ => false,
        })
    }

    /// Whether every class, method and field `body` names is accessible from class
    /// `referring` by §8.2 (2), and the body has no `invoke-super` (whose target depends on
    /// the class that holds it).
    fn body_accessible(&self, body: &MethodIr, referring: TypeId) -> bool {
        let program = self.cx.program;
        let s = program.symbols();
        let class_ok = |t: TypeId| -> bool {
            let desc = s.type_desc(t);
            let elem = desc.trim_start_matches('[');
            if elem.len() == 1 {
                return true;
            }
            let Some(e) = s.lookup_type(elem) else {
                return false;
            };
            e == referring
                || reflect::same_package(program, e, referring)
                || reflect::class_public(program, e)
        };
        let field_ok = |f: dexrs_model::FieldId| -> bool {
            let Some(sym) = s.get_field(f) else {
                return false;
            };
            let Some((declaring, decl)) = program.resolve_field_decl(f) else {
                return false;
            };
            class_ok(sym.class)
                && reflect::accessible(program, declaring, sym.class, decl.access, referring, None)
        };
        let method_ok = |m: MethodId, kind: InvokeKind| -> bool {
            let Some(sym) = s.get_method(m) else {
                return false;
            };
            let Some((declaring, decl)) = program.resolve_method_decl(m, kind) else {
                return false;
            };
            class_ok(sym.class)
                && reflect::accessible(program, declaring, sym.class, decl.access, referring, None)
        };
        self.tick(body.insts.len());
        body.insts.iter().all(|inst| match inst.op {
            Op::Const {
                value: dexrs_ir::ConstValue::Class(t),
                ..
            }
            | Op::NewInstance { ty: t, .. }
            | Op::CheckCast { ty: t, .. }
            | Op::InstanceOf { ty: t, .. }
            | Op::NewArray { ty: t, .. }
            | Op::FilledNewArray { ty: t, .. } => class_ok(t),
            Op::StaticGet {
                field: dexrs_ir::FieldTarget::Field(field),
                ..
            }
            | Op::StaticPut { field, .. }
            | Op::InstanceGet { field, .. }
            | Op::InstancePut { field, .. } => field_ok(field),
            // `invoke-super` resolves against the superclass of the class that holds it: in
            // another class it names another method, or none. A body with a table the stage
            // adds (an extern field) is no wrapper (`wrapper_shape`).
            Op::StaticGet {
                field: dexrs_ir::FieldTarget::Extern(_),
                ..
            }
            | Op::Invoke {
                kind: InvokeKind::Super,
                ..
            } => false,
            Op::Invoke {
                kind,
                target: InvokeTarget::Method(m),
                ..
            } => method_ok(m, kind),
            Op::Invoke { .. } => false,
            _ => true,
        })
    }

    /// Whether a method reachable from wrapper `m`'s `body` through call edges may call a
    /// member that observes its caller (§9), or the search cannot tell.
    fn may_observe_caller(
        &self,
        body: &MethodIr,
        m: MethodId,
        fuel: &mut Fuel,
    ) -> EvalResult<bool> {
        let mut walk = Walk::new(m);
        if self.scan_calls(body, &mut walk, fuel)? {
            return Ok(true);
        }
        while let Some(t) = walk.work.pop() {
            let callee = (self.cx.lift)(t, fuel);
            if fuel.is_exhausted() {
                return Err(Refusal::budget());
            }
            // A program method without a liftable body (native, or one that does not lift).
            let Some(callee) = callee else {
                return Ok(true);
            };
            if self.scan_calls(&callee, &mut walk, fuel)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The calls of `ir`: `true` when one may observe its caller or reach code the search
    /// cannot see, or the search is past its bounds; otherwise the program methods they may
    /// call, and the `<clinit>`s of the program classes its instructions may initialise
    /// (§4.2's init edges), are queued on `walk`.
    fn scan_calls(&self, ir: &MethodIr, walk: &mut Walk, fuel: &mut Fuel) -> EvalResult<bool> {
        let program = self.cx.program;
        let s = program.symbols();
        for inst in &ir.insts {
            fuel.consume(1).map_err(Refusal::from)?;
            // The class this instruction may initialise (JLS §12.4.1): its `<clinit>`s run
            // with the wrapper's frame on the stack.
            let init = match inst.op {
                Op::NewInstance { ty, .. } => Some(ty),
                Op::StaticGet {
                    field: dexrs_ir::FieldTarget::Field(field),
                    ..
                }
                | Op::StaticPut { field, .. } => program.resolve_field_decl(field).map(|(t, _)| t),
                Op::StaticGet {
                    field: dexrs_ir::FieldTarget::Extern(x),
                    ..
                } => ir.extern_field(x).map(|e| e.class),
                Op::Invoke {
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(m),
                    ..
                } => program_method(program, m, InvokeKind::Static)
                    .map(|(_, t)| t)
                    .or_else(|| {
                        program
                            .resolve_method_decl(m, InvokeKind::Static)
                            .map(|(t, _)| t)
                    }),
                _ => None,
            };
            if let Some(t) = init {
                if program.class(t).is_some() && !walk.push_init_chain(program, t, fuel)? {
                    return Ok(true);
                }
            }
            let Op::Invoke {
                kind, target, args, ..
            } = inst.op
            else {
                continue;
            };
            if matches!(kind, InvokeKind::Polymorphic | InvokeKind::Custom) {
                return Ok(true);
            }
            let InvokeTarget::Method(m) = target else {
                return Ok(true);
            };
            let Some(sym) = s.get_method(m) else {
                return Ok(true);
            };
            let class = s.type_desc(sym.class);
            let name = s.get_string(sym.name).unwrap_or("");
            if observes_caller(class, name)
                || INVOKERS.iter().any(|&(c, n)| c == class && n == name)
                || unresolved_init(class, name)
            {
                return Ok(true);
            }
            // `Class.forName` initialises the class it names: a constant name's program
            // class is an init edge, a framework class's initialisation runs no program
            // code (§4.1), and any other name may denote every class.
            if class == "Ljava/lang/Class;" && name == "forName" {
                let Some(named) = ir
                    .operands_of(args)
                    .first()
                    .and_then(|&v| ir.const_string(s, v))
                    .and_then(|u| String::from_utf16(&u).ok())
                else {
                    return Ok(true);
                };
                // A name no type id has is no program class (each has one).
                let t = s.lookup_type(&format!("L{};", named.replace('.', "/")));
                if let Some(t) = t.filter(|&t| program.class(t).is_some()) {
                    if !walk.push_init_chain(program, t, fuel)? {
                        return Ok(true);
                    }
                }
            }
            let targets = program.possible_targets(m, kind);
            fuel.consume(1 + targets.len() as u64)
                .map_err(Refusal::from)?;
            for t in targets {
                let program_target = s
                    .get_method(t)
                    .is_some_and(|ts| program.class(ts.class).is_some());
                if program_target {
                    if !walk.push(t) {
                        return Ok(true);
                    }
                    continue;
                }
                // A framework member: it may call back into program code through a receiver
                // or argument of a type a program class could extend (§4.2's first bullet).
                if NO_CALLBACK.contains(&(class, name)) {
                    continue;
                }
                let Some((params, _)) = method_types(s, m) else {
                    return Ok(true);
                };
                let instance = kind != InvokeKind::Static;
                for (k, &v) in ir.operands_of(args).iter().enumerate() {
                    let declared = if instance && k == 0 {
                        class
                    } else {
                        params
                            .get(k - usize::from(instance))
                            .copied()
                            .unwrap_or("L")
                    };
                    if !declared.starts_with('L') && !declared.starts_with('[') {
                        continue;
                    }
                    // A constructor's receiver fresh from a `new-instance` of a framework class
                    // holds nothing yet and is of that exact class: only the arguments may
                    // bring program code in (`new IllegalArgumentException("range")`).
                    if instance
                        && k == 0
                        && name == "<init>"
                        && fresh_framework_object(program, ir, v)
                    {
                        continue;
                    }
                    let ty = value_desc(program, ir, v);
                    if !closed_type(ty.as_deref().unwrap_or(declared)) {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    /// The lifted IR with every call of `splices` replaced by its wrapper's body: the body's
    /// instructions at the call's `at`, its parameters read as the call's operands, its
    /// return value read where the call's result was. `Ok(None)` when the IR cannot be built
    /// consistently (no splice is then made). The rebuild charges `fuel` one unit per
    /// instruction, value and block it copies; the error is the budget.
    pub(super) fn inline_ir(
        &self,
        splices: &[Splice],
        fuel: &mut Fuel,
    ) -> EvalResult<Option<Inlined>> {
        let ir = self.ir;
        let copied = splices.iter().fold(
            ir.insts.len() + ir.values.len() + ir.blocks.len(),
            |n, sp| n.saturating_add(sp.body.insts.len() + sp.body.values.len()),
        );
        fuel.consume(copied as u64).map_err(Refusal::from)?;
        Ok(self.inline_build(splices))
    }

    /// The IR [`inline_ir`](Self::inline_ir) builds.
    fn inline_build(&self, splices: &[Splice]) -> Option<Inlined> {
        let ir = self.ir;
        let by_call: BTreeMap<InstId, &Splice> = splices.iter().map(|s| (s.call, s)).collect();
        let mut b = IrBuilder::new(ir.method, ir.meta.clone());
        for d in &ir.array_data {
            b.add_array_data(d.clone());
        }
        for t in &ir.texts {
            b.add_text(t.clone());
        }
        for e in &ir.externs {
            b.add_extern(e.clone());
        }
        for e in &ir.extern_fields {
            b.add_extern_field(e.clone());
        }
        let bmap: Vec<dexrs_ir::BlockId> =
            ir.blocks.iter().map(|blk| b.new_block(blk.start)).collect();
        let block = |ob: dexrs_ir::BlockId| bmap.get(ob.index()).copied();
        b.set_entry(block(ir.entry)?);
        let mut tables: BTreeMap<dexrs_ir::SwitchId, dexrs_ir::SwitchId> = BTreeMap::new();
        for (k, t) in ir.switch_tables.iter().enumerate() {
            let mut t = t.clone();
            for c in &mut t.cases {
                c.target = block(c.target)?;
            }
            let id = b.add_switch_table(t);
            tables.insert(dexrs_ir::SwitchId(u32::try_from(k).ok()?), id);
        }
        // Values: the caller's parameters, the bodies' values, then the caller's other
        // values, an inlined call's result standing for its body's return value.
        let mut vmap: Vec<Option<ValueId>> = vec![None; ir.values.len()];
        for &p in &ir.params {
            let hint = ir.value(p)?.hint;
            *vmap.get_mut(p.index())? = Some(b.new_param(hint));
        }
        let mut bodies: BTreeMap<InstId, Vec<Option<ValueId>>> = BTreeMap::new();
        let mut body_data: BTreeMap<InstId, Vec<dexrs_ir::ArrayDataId>> = BTreeMap::new();
        for sp in splices {
            let body = &sp.body;
            let mut m = vec![None; body.values.len()];
            for (v, value) in body.values.iter().enumerate() {
                if !matches!(value.def, Def::Param(_)) {
                    *m.get_mut(v)? = Some(b.new_value(value.hint));
                }
            }
            bodies.insert(sp.call, m);
            body_data.insert(
                sp.call,
                body.array_data
                    .iter()
                    .map(|d| b.add_array_data(d.clone()))
                    .collect(),
            );
        }
        for (v, value) in ir.values.iter().enumerate() {
            let def = match value.def {
                Def::Param(_) => continue,
                Def::Inst(i) | Def::Phi(i) | Def::Exception(i) => i,
            };
            if let Some(sp) = by_call.get(&def) {
                let dexrs_ir::Terminator::Return(Some(r)) = sp.body.blocks.first()?.term else {
                    return None;
                };
                *vmap.get_mut(v)? = *bodies.get(&def)?.get(r.index())?;
                continue;
            }
            *vmap.get_mut(v)? = Some(b.new_value(value.hint));
        }
        let map = |u: ValueId| vmap.get(u.index()).copied().flatten();
        // Instructions, block by block.
        let mut phis: Vec<(dexrs_ir::BlockId, InstId, InstId)> = Vec::new();
        let mut inlined: Vec<InstId> = Vec::new();
        let mut sites = Vec::new();
        for (bi, blk) in ir.blocks.iter().enumerate() {
            let nb = *bmap.get(bi)?;
            for &i in &blk.insts {
                let inst = ir.inst(i)?;
                if let Some(sp) = by_call.get(&i) {
                    let body = &sp.body;
                    let bm = bodies.get(&i)?;
                    let data = body_data.get(&i)?;
                    let Op::Invoke { args, .. } = inst.op else {
                        return None;
                    };
                    let call_ops = ir.operands_of(args);
                    let map_body = |u: ValueId| -> Option<ValueId> {
                        match body.value(u)?.def {
                            Def::Param(_) => {
                                let k = body.params.iter().position(|&p| p == u)?;
                                map(*call_ops.get(k)?)
                            }
                            _ => bm.get(u.index()).copied().flatten(),
                        }
                    };
                    for &j in &body.blocks.first()?.insts {
                        let mut op = body.inst(j)?.op;
                        let list: Vec<ValueId> = op
                            .list()
                            .map(|o| body.operands_of(o).to_vec())
                            .unwrap_or_default();
                        remap_op(&mut op, |u, is_dst| {
                            if is_dst {
                                bm.get(u.index()).copied().flatten()
                            } else {
                                map_body(u)
                            }
                        })?;
                        if let Op::FillArrayData { data: d, .. } = &mut op {
                            *d = *data.get(d.index())?;
                        }
                        if op.list().is_some() {
                            let mapped: Vec<ValueId> =
                                list.iter().map(|&u| map_body(u)).collect::<Option<_>>()?;
                            let ops = b.operands(&mapped);
                            set_list(&mut op, ops);
                        }
                        inlined.push(b.push_inst(nb, op, inst.at));
                    }
                    sites.push((inst.at, nb));
                    continue;
                }
                let mut op = inst.op;
                let list: Vec<ValueId> = op
                    .list()
                    .map(|o| ir.operands_of(o).to_vec())
                    .unwrap_or_default();
                remap_op(&mut op, |u, _| map(u))?;
                if let Op::Phi { dst, .. } = op {
                    let id = b.push_inst(
                        nb,
                        Op::Phi {
                            dst,
                            args: dexrs_ir::Operands::EMPTY,
                        },
                        inst.at,
                    );
                    phis.push((nb, id, i));
                    continue;
                }
                if op.list().is_some() {
                    let mapped: Vec<ValueId> =
                        list.iter().map(|&u| map(u)).collect::<Option<_>>()?;
                    let ops = b.operands(&mapped);
                    set_list(&mut op, ops);
                }
                b.push_inst(nb, op, inst.at);
            }
            let mut t = blk.term;
            map_term(&mut t, map, &block, &tables)?;
            b.set_term(nb, t, blk.term_at);
            for c in &blk.catches {
                b.add_catch(nb, c.ty, block(c.handler)?);
            }
        }
        // Phi arguments, matched to the lifted IR's edges.
        for &(nb, id, old) in &phis {
            let Op::Phi { args, .. } = ir.inst(old)?.op else {
                return None;
            };
            let old_args = ir.operands_of(args);
            let ob = ir.inst(old)?.block;
            let old_preds = ir.block(ob)?.preds.clone();
            let new_preds: Vec<dexrs_ir::Pred> = b.preds(nb).to_vec();
            let mut mapped = Vec::with_capacity(new_preds.len());
            for p in &new_preds {
                let j = old_preds
                    .iter()
                    .position(|q| block(q.block) == Some(p.block) && q.edge == p.edge)?;
                mapped.push(map(*old_args.get(j)?)?);
            }
            b.set_phi_args(id, &mapped);
        }
        for lb in &ir.local_bindings {
            if let Some(v) = map(lb.value) {
                b.bind_local(lb.local, v, lb.at);
            }
        }
        b.set_locals_ended(ir.locals_ended);
        let (new, remap) = b.finish_with_remap().ok()?;
        let insts = inlined.into_iter().filter_map(|i| remap.inst(i)).collect();
        Some(Inlined {
            ir: new,
            sites,
            insts,
        })
    }
}
