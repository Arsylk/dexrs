//! Dead checked handlers (`docs/DEOBF.md` §7.1, the amendment of plugin run P4c): the catch
//! edges into a handler go when every edge into it catches a checked exception type that no
//! remaining instruction of the block it leaves can throw, under the evaluator's models of the
//! framework members the blocks call. A handler is judged whole, so that the try statements
//! of code whose ranges still throw keep their extent.
//!
//! The rule rests on what can throw a checked exception at all. The virtual machine raises
//! only unchecked ones (`RuntimeException` and `Error` subclasses: null, bounds, cast,
//! arithmetic, array-store and negative-size failures, linkage errors, out of memory), and a
//! class initialisation an instruction starts throws `ExceptionInInitializerError` for
//! anything its initialiser throws that is not an `Error` (JLS §12.4.2 step 11; ART's class
//! linker wraps alike), so no instruction other than an invoke or a `throw` throws a checked
//! exception. A program method may throw any exception (the JVM does not enforce `throws`
//! clauses, Kotlin declares none), and so may a framework member the evaluator does not
//! model, a member that invokes code it is given (`Method.invoke`,
//! `Constructor.newInstance`, `Class.newInstance`, which propagates its constructor's
//! exceptions undeclared), `invoke-polymorphic` and `invoke-custom`. A framework member the
//! evaluator models (a row of the JDK table, `docs/DEOBF.md` §3.2) throws the unchecked
//! exceptions its specification allows and the checked ones it declares, which are trusted
//! as §8.2 (6) trusts them, unless it can reach program code: an instance call whose
//! receiver's static type a program class could extend, or an argument of such a type, may
//! run that class's override (`String.valueOf(obj)` calls `obj.toString()`), so only calls
//! whose receiver and reference arguments are of the modelled types no program class can
//! extend (`String`, the builders, the boxes, `Class` and the reflective members, arrays of
//! primitives or of those types; §4.2's first bullet) are judged by their declarations. A
//! block ending in `throw` keeps its edges.
//!
//! The rule judges the instructions that remain in the cleaned IR; a call that a
//! de-indirection rewrote (§8.2) is judged by §8.2 (6) and keeps its edges here.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ir::{BlockId, InstId, InvokeKind, Op, Terminator, ValueId};
use dexrs_model::{Subtype, TypeId};

use super::sweep::Plan;
use super::types::{method_types, value_desc};
use super::{Cleaner, program_method};

/// The framework members that run code they are given, which may throw any exception.
const INVOKERS: [(&str, &str); 3] = [
    ("Ljava/lang/reflect/Method;", "invoke"),
    ("Ljava/lang/reflect/Constructor;", "newInstance"),
    ("Ljava/lang/Class;", "newInstance"),
];

impl Cleaner<'_, '_> {
    /// The catch edges (block, handler) of reachable blocks that the dead-handler rule drops
    /// now and that are not dropped yet: every edge into a handler that no block entering it
    /// can reach by an exception of the type the edge catches.
    pub(super) fn dead_handlers(&self, plan: &Plan) -> Vec<(BlockId, BlockId)> {
        let mut out = Vec::new();
        let program = self.cx.program;
        let s = program.symbols();
        let (Some(exception), Some(runtime)) = (
            s.lookup_type("Ljava/lang/Exception;"),
            s.lookup_type("Ljava/lang/RuntimeException;"),
        ) else {
            return out;
        };
        // Whether handler type `t` is a checked exception type: a proper subclass of
        // `Exception` that is no `RuntimeException`.
        let mut checked: BTreeMap<TypeId, bool> = BTreeMap::new();
        let mut is_checked = |t: TypeId| {
            *checked.entry(t).or_insert_with(|| {
                t != exception
                    && program.is_subtype(t, exception) == Subtype::Yes
                    && program.is_subtype(t, runtime) == Subtype::No
            })
        };
        // A handler is dropped whole: every edge into it goes when no block that enters it
        // can throw what the entry catches, so that the try statements of code whose every
        // range still catches something keep their extent (javac-compiled code: each range
        // holds a call that may throw its checked type), and those of obfuscated code whose
        // every throwing instruction went lose their handler.
        let mut live: BTreeSet<BlockId> = BTreeSet::new();
        let mut edges: Vec<(BlockId, BlockId)> = Vec::new();
        for (b, block) in self.ir.blocks.iter().enumerate() {
            let bid = BlockId(b as u32);
            if block.catches.is_empty()
                || plan.pruned.get(b).copied().unwrap_or(true)
                || !plan.reachable.get(b).copied().unwrap_or(false)
            {
                continue;
            }
            self.tick(block.insts.len() + block.catches.len());
            let throws = matches!(block.term, Terminator::Throw(_));
            let throwers: Vec<InstId> = block
                .insts
                .iter()
                .copied()
                .filter(|x| {
                    !plan.removed.get(x.index()).copied().unwrap_or(true)
                        && self
                            .ir
                            .inst(*x)
                            .is_some_and(|i| matches!(i.op, Op::Invoke { .. }))
                })
                .collect();
            for c in &block.catches {
                if self.catch_dropped(bid, c.handler) {
                    continue;
                }
                edges.push((bid, c.handler));
                if live.contains(&c.handler) {
                    continue;
                }
                // Each call judged is a resolution and a table lookup: charged as work.
                self.tick(throwers.len());
                let dead = !throws
                    && c.ty.is_some_and(|t| {
                        is_checked(t) && throwers.iter().all(|&x| !self.may_throw(x, t))
                    });
                if !dead {
                    live.insert(c.handler);
                }
            }
        }
        edges.retain(|(_, h)| !live.contains(h));
        edges.sort_unstable();
        edges.dedup();
        out.extend(edges);
        out
    }

    /// The handlers of `block` all of whose entries catch a checked exception type that no
    /// instruction of the block other than `except` (a call made direct that throws nothing
    /// checked, §8.2 (6)) can throw, by the dead-handler rule.
    pub(super) fn dead_checked_catches(
        &self,
        block: &dexrs_ir::Block,
        except: InstId,
    ) -> Vec<BlockId> {
        let program = self.cx.program;
        let s = program.symbols();
        let (Some(exception), Some(runtime)) = (
            s.lookup_type("Ljava/lang/Exception;"),
            s.lookup_type("Ljava/lang/RuntimeException;"),
        ) else {
            return Vec::new();
        };
        if matches!(block.term, Terminator::Throw(_)) {
            return Vec::new();
        }
        let checked = |t: TypeId| {
            t != exception
                && program.is_subtype(t, exception) == Subtype::Yes
                && program.is_subtype(t, runtime) == Subtype::No
        };
        let mut verdict: BTreeMap<BlockId, bool> = BTreeMap::new();
        for c in &block.catches {
            let dead = c.ty.is_some_and(|t| {
                checked(t)
                    && block
                        .insts
                        .iter()
                        .all(|&x| x == except || !self.may_throw(x, t))
            });
            let e = verdict.entry(c.handler).or_insert(true);
            *e = *e && dead;
        }
        verdict
            .into_iter()
            .filter(|&(_, dead)| dead)
            .map(|(h, _)| h)
            .collect()
    }

    /// Whether call `x` may throw an exception a handler of checked type `t` catches: a
    /// subtype of `t`, or a supertype of it (an exception of the supertype may be a `t`).
    fn may_throw(&self, x: InstId, t: TypeId) -> bool {
        if let Some(r) = self.rewrites.get(&x) {
            // A static field read made direct (and its boxing) throws nothing checked.
            return r.kind != super::RewriteKind::FieldRead;
        }
        let program = self.cx.program;
        let s = program.symbols();
        let Some(inst) = self.ir.inst(x) else {
            return true;
        };
        let Op::Invoke {
            kind, target, args, ..
        } = inst.op
        else {
            // No other instruction throws a checked exception.
            return false;
        };
        if matches!(kind, InvokeKind::Polymorphic | InvokeKind::Custom) {
            return true;
        }
        let Some(m) = target.method() else {
            return true;
        };
        if program_method(program, m, kind).is_some() {
            return true;
        }
        let Some((decl, md)) = program.resolve_method_decl(m, kind) else {
            return true;
        };
        let Some(sym) = s.get_method(m) else {
            return true;
        };
        let name = s.get_string(sym.name).unwrap_or("");
        let desc = s.proto_descriptor(sym.proto);
        let named = s.type_desc(sym.class);
        let declaring = s.type_desc(decl);
        if INVOKERS
            .iter()
            .any(|&(c, n)| n == name && (c == named || c == declaring))
        {
            return true;
        }
        if crate::jdk::lookup(declaring, name, &desc)
            .or_else(|| crate::jdk::lookup(named, name, &desc))
            .is_none()
        {
            return true;
        }
        // The receiver and the reference arguments: of types no program class can extend.
        let Some((params, _)) = method_types(s, m) else {
            return true;
        };
        let ops = self.ir.operands_of(args);
        let instance = kind != InvokeKind::Static;
        for (k, &v) in ops.iter().enumerate() {
            let declared = if instance && k == 0 {
                named
            } else {
                params
                    .get(k - usize::from(instance))
                    .copied()
                    .unwrap_or("L")
            };
            if !declared.starts_with('L') && !declared.starts_with('[') {
                continue;
            }
            if !self.closed_value(v, declared) {
                return true;
            }
        }
        let related = |d: TypeId| {
            program.is_subtype(d, t) != Subtype::No || program.is_subtype(t, d) != Subtype::No
        };
        md.throws.iter().any(|&d| related(d))
    }

    /// Whether reference operand `v` (declared `declared`) is `null` or of a type no program
    /// class can extend, by its static type in the IR.
    fn closed_value(&self, v: ValueId, declared: &str) -> bool {
        if matches!(
            self.value_of(v),
            Some(dexrs_plugin::WireValue::Null(_) | dexrs_plugin::WireValue::Int(0))
        ) {
            return true;
        }
        let ty = value_desc(self.cx.program, self.ir, v);
        closed_type(ty.as_deref().unwrap_or(declared))
    }
}

/// Whether reference type `desc` is one no program class can extend: a modelled final type
/// (§4.2), or an array of primitives or of such types.
pub(super) fn closed_type(desc: &str) -> bool {
    let elem = desc.trim_start_matches('[');
    if elem.len() != desc.len() && !elem.starts_with('L') {
        return true;
    }
    crate::scan::MODELLED_FINAL.contains(&elem)
}

#[cfg(test)]
mod tests {
    use super::closed_type;

    #[test]
    fn closed_types_are_the_final_modelled_ones_and_their_arrays() {
        for d in [
            "Ljava/lang/String;",
            "Ljava/lang/Class;",
            "Ljava/lang/reflect/Method;",
            "[B",
            "[[I",
            "[Ljava/lang/Class;",
            "[Ljava/lang/String;",
        ] {
            assert!(closed_type(d), "{d}");
        }
        for d in [
            "Ljava/lang/Object;",
            "Ljava/lang/CharSequence;",
            "Ljava/math/BigInteger;",
            "[Ljava/lang/Object;",
            "Lp/Prog;",
        ] {
            assert!(!closed_type(d), "{d}");
        }
    }
}
