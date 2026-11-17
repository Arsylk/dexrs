//! Reflective static field reads made direct (rewrite 2 of plugin run P5, an amendment of
//! `docs/DEOBF.md` §8.2's last paragraph): `C.class.getField("X")` (or `getDeclaredField`), an
//! optional `setAccessible(true)`, then `field.get(null)` or a typed getter becomes the field
//! read `C.X`.
//!
//! Both forms initialise the field's declaring class (ART's `Field::Get` runs
//! `EnsureInitialized` on it first, as `sget` does, JLS §12.4.1) and read its current value; a
//! static field ignores `Field.get`'s object argument on both runtimes, so neither throws
//! `NullPointerException` or `IllegalArgumentException` for it. What remains is what
//! `Field.get` throws and the read does not, and what the read prints that `Field.get` does
//! not compute; the conditions close both:
//!
//! - the handle is a `getField`/`getDeclaredField` call on a class the stage knows with a name
//!   it knows (§8.1 resolves it to exactly one field), and the field is static;
//! - the field is accessible from the referring class by §8.2 (2) (JLS §6.6), so the direct read
//!   compiles; `Field.get`'s own access check (`IllegalAccessException`) passes too, because a
//!   dominating `setAccessible(true)` on the handle ran, or because ART and Dalvik grant at
//!   least what §8.2 (2) grants (§3.6 P11);
//! - a framework field is listed by §3.1's API-level table, with its class, at or below `min-sdk`
//!   and §3.6 P19 holds (its lookup throws nothing), so the read resolves on every release in
//!   range; a framework field the program never references has no field id, and the read
//!   names it as an extern field (§2.1, [`ExternField`](dexrs_ir::ExternField)) of the class
//!   that declares it, which the read prints against: it must be the class the lookup's
//!   result prints against (a public class, so that `Declaring.name` names this very field:
//!   a class's own field hides every inherited one, JLS §8.3), and the field's type must have
//!   a type id (otherwise `unrepresentable`);
//! - the `Field` object is used for nothing else: `setAccessible` calls, casts to `Field`,
//!   `AccessibleObject` or `Object`, and the getters this rule reads;
//! - a field that is a compile-time constant in the printed source (`static final`, a primitive
//!   or `String`) is read only when the facts confirm its value at the site (§4.6, §10.5), since
//!   javac inlines the printed constant where `Field.get` reads the field; a framework constant
//!   (whose stub value javac would inline) is never read;
//! - `Field.get` of a primitive field keeps its boxing: the read is boxed by the box class's
//!   `valueOf`, as ART's `BoxPrimitive` boxes (the re-boxing of §8.2's results, §6.4's identity
//!   rule); a typed getter widens as `Field.getInt` and the others do and refuses where they
//!   throw `IllegalArgumentException` (a reference field, a narrowing);
//! - the read and its boxing replace the getter in place, so in a block that keeps catch edges
//!   the boxing (a second instruction that can throw) is refused (`deindirect-try`, as §8.2).
//!
//! The rewrite is a [`Rewrite`] like a de-indirection's; the lookup and its `setAccessible`
//! calls then go by the reflective-scaffolding sweep's own rule (§7.3) once nothing else reads
//! the handle. The read throws nothing checked, so the dead-handler rule (§7.1) may drop the
//! handlers of `IllegalAccessException` that only the getter could reach.

use dexrs_ir::{ElemKind, Fuel, InstId, InvokeKind, InvokeTarget, Op, ValueId};
use dexrs_plugin::WireValue;

use super::deindirect::{Widen, box_of, hint_of, row_holds, widening};
use super::types::is_reference;
use super::{Callee, Cleaner, Emit, EmitOp, ReadField, Rewrite, RewriteKind, UseSite, Val};
use crate::reflect::{self, LookupScope, ReflectField, ReflectOrigin, ReflectRefusal};
use crate::refusal::{EvalResult, Refusal};

/// `java.lang.reflect.Field`.
const FIELD: &str = "Ljava/lang/reflect/Field;";

/// `java.lang.Class`.
const CLASS: &str = "Ljava/lang/Class;";

/// The getters of `Field` this rule reads, with their result descriptors.
const GETTERS: [(&str, &str); 9] = [
    ("get", "Ljava/lang/Object;"),
    ("getBoolean", "Z"),
    ("getByte", "B"),
    ("getChar", "C"),
    ("getShort", "S"),
    ("getInt", "I"),
    ("getLong", "J"),
    ("getFloat", "F"),
    ("getDouble", "D"),
];

/// The classes a cast of the handle may name and leave it a handle.
const HANDLE_CASTS: [&str; 3] = [
    FIELD,
    "Ljava/lang/reflect/AccessibleObject;",
    "Ljava/lang/Object;",
];

/// The most uses of a handle (through casts) the rule looks at.
const MAX_HANDLE_USES: usize = 256;

/// Whether `class.name desc` is `setAccessible(boolean)` of a reflective member.
fn is_set_accessible(class: &str, name: &str, desc: &str) -> bool {
    matches!(
        class,
        FIELD
            | "Ljava/lang/reflect/AccessibleObject;"
            | "Ljava/lang/reflect/Method;"
            | "Ljava/lang/reflect/Constructor;"
    ) && name == "setAccessible"
        && desc == "(Z)V"
}

/// What a getter resolved to: the field read and how its result is typed.
struct FieldPlan {
    /// The field the read names.
    id: ReadField,
    /// The field's type descriptor.
    ty: Box<str>,
}

impl Cleaner<'_, '_> {
    /// Rewrites every reflective static field read of the method that the rule lets go direct
    /// (with `deindirect-reflection`, as §8.2): a `Field` getter of the lifted IR, and one a
    /// de-indirection made direct (`Method.invoke` of `Field.get`, an obfuscator's shape).
    pub(super) fn field_reads(&mut self, fuel: &mut Fuel) -> EvalResult<()> {
        if !self.cx.opts.deindirect_reflection {
            return Ok(());
        }
        let rpo: Vec<_> = self.flow.dom().rpo().to_vec();
        for b in rpo {
            let Some(block) = self.ir.block(b) else {
                continue;
            };
            for &x in &block.insts {
                if let Some((ret, handle)) = self.field_getter(x) {
                    fuel.consume(1).map_err(Refusal::from)?;
                    match self.field_read(x, ret, handle, fuel)? {
                        Ok(rw) => self.install(x, rw),
                        Err(why) => self.record.refuse(why),
                    }
                } else if let Some((k, ret, handle)) = self.rewritten_getter(x) {
                    fuel.consume(1).map_err(Refusal::from)?;
                    match self.rewritten_field_read(x, k, ret, handle, fuel)? {
                        Ok(()) => {}
                        Err(why) => self.record.refuse(why),
                    }
                } else {
                    continue;
                }
                self.charge_work(fuel)?;
            }
        }
        Ok(())
    }

    /// The getter's result descriptor and the handle when instruction `x` is a `Field` getter
    /// (`get`, `getInt`, ...) whose result something reads and that nothing folded or rewrote.
    fn field_getter(&self, x: InstId) -> Option<(&'static str, ValueId)> {
        let inst = self.ir.inst(x)?;
        let Op::Invoke {
            dst: Some(d),
            kind: InvokeKind::Virtual,
            target: InvokeTarget::Method(m),
            args,
        } = inst.op
        else {
            return None;
        };
        if !self.has_uses(d) || self.folds.contains_key(&d) || self.rewrites.contains_key(&x) {
            return None;
        }
        let s = self.cx.program.symbols();
        let sym = s.get_method(m)?;
        if s.type_desc(sym.class) != FIELD {
            return None;
        }
        let name = s.get_string(sym.name)?;
        let ret = getter_ret(name, &s.proto_descriptor(sym.proto))?;
        match *self.ir.operands_of(args) {
            [h, _] => Some((ret, h)),
            _ => None,
        }
    }

    /// The direct call's emit index, the getter's result descriptor and the handle when
    /// instruction `x` is a reflective call a de-indirection made a direct `Field` getter
    /// whose result something reads.
    fn rewritten_getter(&self, x: InstId) -> Option<(usize, &'static str, Val)> {
        let r = self.rewrites.get(&x)?;
        if r.kind != RewriteKind::Reflective {
            return None;
        }
        let d = self.ir.inst(x)?.op.dst()?;
        if !self.has_uses(d) || self.folds.contains_key(&d) {
            return None;
        }
        let s = self.cx.program.symbols();
        let (k, ret, handle) = r.emits.iter().enumerate().find_map(|(k, e)| {
            let EmitOp::Invoke {
                kind: InvokeKind::Virtual,
                callee,
                args,
            } = &e.op
            else {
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
            if class != FIELD {
                return None;
            }
            let ret = getter_ret(&name, &desc)?;
            match args[..] {
                [h, _] => Some((k, ret, h)),
                _ => None,
            }
        })?;
        Some((k, ret, handle))
    }

    /// The field read of a getter on `handle` at `x`, or the reason it stays reflective (the
    /// conditions of the module documentation that do not depend on how the getter is
    /// called). The outer error is a fuel exhaustion.
    fn field_plan(
        &mut self,
        x: InstId,
        handle: Val,
        fuel: &mut Fuel,
    ) -> EvalResult<Result<FieldPlan, &'static str>> {
        let program = self.cx.program;
        let s = program.symbols();
        let min_sdk = self.cx.opts.min_sdk;
        let Some(referring) = self.own_class else {
            return Ok(Err("deindirect-shape"));
        };
        // The handle: a field lookup on a known class with a known name.
        let Some(call) = self.call_view(handle) else {
            return Ok(Err("deindirect-handle"));
        };
        if call.class != CLASS || call.desc != "(Ljava/lang/String;)Ljava/lang/reflect/Field;" {
            return Ok(Err("deindirect-handle"));
        }
        let scope = match call.name.as_str() {
            "getField" => LookupScope::Public,
            "getDeclaredField" => LookupScope::Declared,
            _ => return Ok(Err("deindirect-handle")),
        };
        let [Val::Old(c), Val::Old(n)] = call.args[..] else {
            return Ok(Err("deindirect-handle"));
        };
        let (Some(WireValue::Class(class)), Some(WireValue::String(name))) =
            (self.value_of(c).cloned(), self.value_of(n).cloned())
        else {
            return Ok(Err("deindirect-handle"));
        };
        // A class or name resting on a device range is no constant to a rewrite (§11.1).
        if self.taint_of(c).is_some() || self.taint_of(n).is_some() {
            return Ok(Err("deindirect-handle"));
        }
        let f = match reflect::find_field(program, &class, &name, scope, fuel) {
            Ok(f) => f,
            Err(ReflectRefusal::Budget) => return Err(Refusal::budget()),
            Err(_) => return Ok(Err("deindirect-unresolved")),
        };
        if !f.is_static() {
            return Ok(Err("deindirect-field-instance"));
        }
        // The handle is used for nothing but `setAccessible`, casts and getters: the lifted
        // value it is (a lookup of the lifted IR), or the one a de-indirected lookup's result
        // stands for.
        let lifted = match handle {
            Val::Old(h) => Some(h),
            Val::New(y, _) => self.ir.inst(y).and_then(|i| i.op.dst()),
        };
        let Some(accessible_set) = lifted.and_then(|h| self.handle_uses(h, x)) else {
            return Ok(Err("deindirect-field-escapes"));
        };
        // §8.2 (2): the read compiles; `Field.get`'s access check passes.
        if !f.accessible_from(program, referring, None) {
            return Ok(Err("deindirect-access"));
        }
        let framework = f.origin == ReflectOrigin::Framework;
        let access_row = if framework { "P19" } else { "P11" };
        if !accessible_set && !row_holds(access_row, min_sdk) {
            return Ok(Err("deindirect-access"));
        }
        // A compile-time constant of the printed source: only with its value confirmed.
        if f.access.is_final() && (f.ty.len() == 1 || &*f.ty == "Ljava/lang/String;") {
            let confirmed = !framework
                && f.id
                    .is_some_and(|d| self.cx.facts.static_value(d, self.ir.method).is_some());
            if !confirmed {
                return Ok(Err("deindirect-constant"));
            }
        }
        if framework && !self.framework_field_listed(&class, &f) {
            return Ok(Err("api-level"));
        }
        // The field id the read names (§2.1): the home class's when field resolution from it
        // (JVMS §5.4.3.2, which unlike `getField` ignores access) lands on the field the
        // lookup found; otherwise the declaring class's own, when the read may name that
        // class from here. A non-public field of the same name and type in the home class, or
        // in a class between it and the declaring class, shadows the field for a read through
        // the home class. A framework field the program never references has no id.
        let lands = |id: dexrs_model::FieldId| {
            program
                .resolve_field_decl(id)
                .is_some_and(|(t, _)| t == f.declaring)
        };
        let via_home = s
            .lookup_type(&f.ty)
            .and_then(|t| s.lookup_field(f.home, &f.name, t));
        let id = match via_home {
            Some(id) if lands(id) => ReadField::Field(id),
            shadowed => {
                let named = f.id.filter(|&d| lands(d)).filter(|_| {
                    f.home == f.declaring
                        || reflect::accessible(
                            program,
                            f.declaring,
                            f.declaring,
                            f.access,
                            referring,
                            None,
                        )
                });
                match (named, shadowed) {
                    (Some(d), _) => ReadField::Field(d),
                    // The home class names another field, and the declaring class cannot be
                    // named from here.
                    (None, Some(_)) => return Ok(Err("deindirect-access")),
                    // A framework field the program never references: an extern field of
                    // its declaring class, when the read prints against that class and its
                    // type has an id.
                    (None, None) => {
                        let typed = f.ty.len() == 1 || s.lookup_type(&f.ty).is_some();
                        if !framework || f.home != f.declaring || !typed {
                            return Ok(Err("unrepresentable"));
                        }
                        ReadField::Extern(dexrs_ir::ExternField {
                            class: f.declaring,
                            name: f.name.clone(),
                            descriptor: f.ty.clone(),
                        })
                    }
                }
            }
        };
        Ok(Ok(FieldPlan { id, ty: f.ty }))
    }

    /// The rewrite of getter `x` of the lifted IR (result `ret`) on `handle`, or the reason it
    /// stays reflective. The outer error is a fuel exhaustion.
    fn field_read(
        &mut self,
        x: InstId,
        ret: &'static str,
        handle: ValueId,
        fuel: &mut Fuel,
    ) -> EvalResult<Result<Rewrite, &'static str>> {
        let s = self.cx.program.symbols();
        let plan = match self.field_plan(x, Val::Old(handle), fuel)? {
            Ok(p) => p,
            Err(why) => return Ok(Err(why)),
        };
        let ty = &*plan.ty;
        let mut emits = vec![Emit {
            op: EmitOp::StaticGet {
                kind: elem_kind(ty),
                field: plan.id.clone(),
            },
            dst: Some(hint_of(s, ty)),
            on_demand: false,
        }];
        let read = Val::New(x, 0);
        let mut boxes = false;
        let result = if ret == "Ljava/lang/Object;" {
            if is_reference(ty) {
                read
            } else {
                // `Field.get` boxes a primitive as the box class's `valueOf` does.
                let Some(e) = self.box_emit(ty, read) else {
                    return Ok(Err("deindirect-result"));
                };
                emits.push(e);
                boxes = true;
                Val::New(x, 1)
            }
        } else {
            // A typed getter widens a primitive field's value and throws for anything else.
            if is_reference(ty) {
                return Ok(Err("deindirect-field-type"));
            }
            match widening(ty, ret) {
                Some(Widen::Same) => read,
                Some(Widen::Convert(op)) => {
                    emits.push(Emit {
                        op: EmitOp::Unary { op, src: read },
                        dst: Some(hint_of(s, ret)),
                        on_demand: false,
                    });
                    Val::New(x, 1)
                }
                None => return Ok(Err("deindirect-field-type")),
            }
        };
        // One throwing instruction per block that keeps catch edges (`docs/IR.md` §2).
        let catches = self
            .ir
            .inst(x)
            .and_then(|i| self.ir.block(i.block))
            .is_some_and(|b| !b.catches.is_empty());
        if catches && boxes {
            return Ok(Err("deindirect-try"));
        }
        Ok(Ok(Rewrite {
            emits,
            result: Some(result),
            drop_catches: Vec::new(),
            arrays: Vec::new(),
            kind: RewriteKind::FieldRead,
        }))
    }

    /// Makes the direct getter at emit `k` of reflective call `x`'s rewrite (result `ret`, on
    /// `handle`) the field read: the read takes the getter's place and index; the
    /// instructions that only fed the getter are emitted only when something else reads
    /// them; a `get` of a primitive field is boxed. A typed getter keeps the rewrite's
    /// re-boxing, and only of a field of its own type. The outer error is a fuel exhaustion.
    fn rewritten_field_read(
        &mut self,
        x: InstId,
        k: usize,
        ret: &'static str,
        handle: Val,
        fuel: &mut Fuel,
    ) -> EvalResult<Result<(), &'static str>> {
        let s = self.cx.program.symbols();
        let plan = match self.field_plan(x, handle, fuel)? {
            Ok(p) => p,
            Err(why) => return Ok(Err(why)),
        };
        let ty = &*plan.ty;
        let Some(mut rw) = self.rewrites.get(&x).cloned() else {
            return Ok(Err("deindirect-shape"));
        };
        let Ok(kk) = u16::try_from(k) else {
            return Ok(Err("deindirect-shape"));
        };
        let read = Val::New(x, kk);
        let old_len = rw.emits.len();
        for e in &mut rw.emits {
            e.on_demand = true;
        }
        let Some(slot) = rw.emits.get_mut(k) else {
            return Ok(Err("deindirect-shape"));
        };
        *slot = Emit {
            op: EmitOp::StaticGet {
                kind: elem_kind(ty),
                field: plan.id.clone(),
            },
            dst: Some(hint_of(s, ty)),
            on_demand: false,
        };
        let mut boxes = false;
        let result = if ret == "Ljava/lang/Object;" {
            if is_reference(ty) {
                read
            } else {
                let Some(e) = self.box_emit(ty, read) else {
                    return Ok(Err("deindirect-result"));
                };
                rw.emits.push(e);
                boxes = true;
                let Ok(last) = u16::try_from(rw.emits.len() - 1) else {
                    return Ok(Err("deindirect-shape"));
                };
                Val::New(x, last)
            }
        } else {
            // The rewrite re-boxes the getter's own type: only a field of that type.
            if ty != ret {
                return Ok(Err("deindirect-field-type"));
            }
            match rw.result {
                Some(r) => r,
                None => return Ok(Err("deindirect-shape")),
            }
        };
        let block = self.ir.inst(x).and_then(|i| self.ir.block(i.block));
        let keeps = block.is_some_and(|b| {
            b.catches
                .iter()
                .any(|c| !rw.drop_catches.contains(&c.handler))
        });
        if keeps && boxes {
            return Ok(Err("deindirect-try"));
        }
        rw.result = Some(result);
        rw.kind = RewriteKind::FieldRead;
        for j in old_len..rw.emits.len() {
            let Ok(j) = u16::try_from(j) else {
                return Ok(Err("deindirect-shape"));
            };
            let next = self.ir.values.len() + self.new_index.len();
            self.new_index.insert((x, j), next);
        }
        if let Some(d) = self.ir.inst(x).and_then(|i| i.op.dst()) {
            self.subst.insert(d, result);
        }
        self.rewrites.insert(x, rw);
        Ok(Ok(()))
    }

    /// The box of primitive read `read` of type `ty`, as `Field.get` boxes (the box class's
    /// `valueOf`), emitted only when read.
    fn box_emit(&self, ty: &str, read: Val) -> Option<Emit> {
        let s = self.cx.program.symbols();
        let (boxc, _) = box_of(ty)?;
        let callee = self.box_factory(boxc, ty)?;
        Some(Emit {
            op: EmitOp::Invoke {
                kind: InvokeKind::Static,
                callee,
                args: vec![read],
            },
            dst: Some(hint_of(s, boxc)),
            on_demand: true,
        })
    }

    /// Whether framework field `f`, looked up on class `class`, is listed by §3.1's API-level
    /// table with its class at or below `min-sdk` and §3.6 P19 holds: its lookup throws
    /// nothing, and a direct read resolves, on every release in range.
    fn framework_field_listed(&self, class: &str, f: &ReflectField) -> bool {
        let min_sdk = self.cx.opts.min_sdk;
        let s = self.cx.program.symbols();
        let in_table = |c: &str, member: Option<(&str, &str)>| {
            crate::jdk::class_api(c).is_some_and(|a| u32::from(a) <= min_sdk)
                && member.is_none_or(|(n, d)| {
                    crate::jdk::lookup(c, n, d).is_some_and(|r| u32::from(r.api) <= min_sdk)
                })
        };
        row_holds("P19", min_sdk)
            && in_table(class, None)
            && (in_table(s.type_desc(f.home), Some((&f.name, &f.ty)))
                || in_table(s.type_desc(f.declaring), Some((&f.name, &f.ty))))
    }

    /// Whether every use of field handle `h` (through casts to `Field`, `AccessibleObject` or
    /// `Object`) is a `setAccessible(<constant>)` call on it or a `Field` getter with it as
    /// the receiver: `Some(ran)`, `ran` telling whether a `setAccessible(true)` on it
    /// dominates getter `x` and no `setAccessible` call on it may pass `false` (which could
    /// revoke it before the getter); `None` when the handle is used for anything else.
    fn handle_uses(&self, h: ValueId, x: InstId) -> Option<bool> {
        let s = self.cx.program.symbols();
        let mut set_true = false;
        let mut revoked = false;
        let mut work = vec![h];
        let mut seen = 0usize;
        while let Some(v) = work.pop() {
            let list = self.uses.get(v.index()).map_or(&[][..], Vec::as_slice);
            seen += list.len();
            self.tick(list.len() + 1);
            if seen > MAX_HANDLE_USES {
                return None;
            }
            for u in list {
                let UseSite::Inst(y) = *u else {
                    return None;
                };
                let yi = self.ir.inst(y)?;
                // A reflective call made direct reads the handle through what it emits.
                if let Some(r) = self.rewrites.get(&y) {
                    let (ran, maybe_false) = self.emitted_handle_uses(r, v, y, x)?;
                    set_true |= ran;
                    revoked |= maybe_false;
                    continue;
                }
                match yi.op {
                    Op::CheckCast { dst, obj, ty } if obj == v => {
                        if !HANDLE_CASTS.contains(&s.type_desc(ty)) {
                            return None;
                        }
                        work.push(dst);
                    }
                    Op::Invoke {
                        kind: InvokeKind::Virtual,
                        target: InvokeTarget::Method(m),
                        args,
                        ..
                    } => {
                        let ops = self.ir.operands_of(args);
                        // Only as the receiver.
                        if ops.first() != Some(&v) || ops.iter().skip(1).any(|&o| o == v) {
                            return None;
                        }
                        let sym = s.get_method(m)?;
                        let class = s.type_desc(sym.class);
                        let name = s.get_string(sym.name).unwrap_or("");
                        let desc = s.proto_descriptor(sym.proto);
                        let setter =
                            matches!(class, FIELD | "Ljava/lang/reflect/AccessibleObject;")
                                && name == "setAccessible"
                                && desc == "(Z)V";
                        let getter = class == FIELD
                            && GETTERS.iter().any(|(n, r)| {
                                *n == name && desc == format!("(Ljava/lang/Object;){r}")
                            });
                        if setter {
                            let &b = ops.get(1)?;
                            let flag = match self.value_of(b) {
                                Some(WireValue::Int(k)) => *k != 0,
                                Some(WireValue::Boolean(t)) => *t,
                                _ => return None,
                            };
                            set_true |= flag && self.flow.dominates(y, x);
                            revoked |= !flag;
                        } else if !getter {
                            return None;
                        }
                    }
                    _ => return None,
                }
            }
        }
        Some(set_true && !revoked)
    }
}

impl Cleaner<'_, '_> {
    /// Whether rewrite `r` of instruction `y` reads lifted handle value `v` only as the
    /// receiver of `setAccessible` or `Field` getter calls it emits: `Some((ran,
    /// maybe_false))`, `ran` telling whether one is a `setAccessible(true)` that dominates
    /// getter `x`, `maybe_false` whether one passes a flag not proven `true`; `None` when it
    /// reads `v` otherwise.
    fn emitted_handle_uses(
        &self,
        r: &Rewrite,
        v: ValueId,
        y: InstId,
        x: InstId,
    ) -> Option<(bool, bool)> {
        let s = self.cx.program.symbols();
        let mut ran = false;
        let mut maybe_false = false;
        for e in &r.emits {
            let ops = e.op.operands();
            if !ops.contains(&Val::Old(v)) {
                continue;
            }
            let EmitOp::Invoke {
                kind: InvokeKind::Virtual,
                callee,
                args,
            } = &e.op
            else {
                return None;
            };
            if args.first() != Some(&Val::Old(v)) || args.iter().skip(1).any(|a| *a == Val::Old(v))
            {
                return None;
            }
            let (class, name, desc) = match callee {
                Callee::Method(m) => {
                    let sym = s.get_method(*m)?;
                    (
                        s.type_desc(sym.class).to_owned(),
                        s.get_string(sym.name)?.to_owned(),
                        s.proto_descriptor(sym.proto),
                    )
                }
                Callee::Extern(c) => (
                    s.type_desc(c.class).to_owned(),
                    c.name.to_string(),
                    c.descriptor.to_string(),
                ),
            };
            if is_set_accessible(&class, &name, &desc) {
                // A flag the stage knows to be true, on every path to the getter.
                let set = match args.get(1) {
                    Some(Val::Old(b)) => matches!(
                        self.value_of(*b),
                        Some(WireValue::Int(1) | WireValue::Boolean(true))
                    ),
                    _ => false,
                };
                ran |= set && self.flow.dominates(y, x);
                maybe_false |= !set;
            } else if class != FIELD || getter_ret(&name, &desc).is_none() {
                return None;
            }
        }
        Some((ran, maybe_false))
    }
}

/// The result descriptor of `Field` getter `name` of descriptor `desc`, `None` for another
/// member.
fn getter_ret(name: &str, desc: &str) -> Option<&'static str> {
    GETTERS
        .iter()
        .find(|(n, r)| *n == name && desc == format!("(Ljava/lang/Object;){r}"))
        .map(|&(_, r)| r)
}

/// The access width of a field of type descriptor `ty`.
fn elem_kind(ty: &str) -> ElemKind {
    match ty {
        "Z" => ElemKind::Boolean,
        "B" => ElemKind::Byte,
        "C" => ElemKind::Char,
        "S" => ElemKind::Short,
        "I" | "F" => ElemKind::Int,
        "J" | "D" => ElemKind::Wide,
        _ => ElemKind::Object,
    }
}
