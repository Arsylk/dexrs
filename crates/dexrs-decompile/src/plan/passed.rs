//! The superclass constructors a program runs directly on a new instance of a class
//! (`docs/DECOMPILE.md` §9, "Constructors R8 removed").
//!
//! R8 drops a constructor that only passes its arguments on, `C(a) { super(a); }`, and
//! inlines one whose stores it moves to the caller; the code creating the class then reads
//! `new-instance C; invoke-direct Base.<init>(a)`, and a subclass's constructor calls
//! `Base.<init>` past `C`. Java creates `C` through a constructor of `C` only, so `C` prints
//! one with exactly those parameters, `C(a) { super(a); }`, which runs what the instruction
//! runs: `Base`'s constructor and nothing of `C`. When `Base` is not `C`'s direct superclass,
//! each class between them prints one too.
//!
//! The uses are read from the IR: a call of a constructor whose receiver is a new instance of
//! a class below the constructor's, and one on `this` in a constructor whose class's
//! superclass is below it. A method is lifted for this only when its code names such a pair,
//! which one walk of its instructions finds. Everything is decided once for the program
//! ([`Plan::with_passed_ctors`](dexrs_idioms::Plan::with_passed_ctors)), so the class, its
//! subclasses and every unit creating it agree.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::AliasTable;
use dexrs_format::{MethodIdx, TypeIdx};
use dexrs_idioms::{MethodThrows, PassedCtor};
use dexrs_ir::{Def, Fuel, InvokeTarget, MethodIr, Op};
use dexrs_model::{
    AccessFlags, ClassDef, ClassId, InvokeKind, MethodDef, MethodId, Opcode, Program, Subtype,
    TypeId,
};
use rayon::prelude::*;

use crate::stage::{StageIr, StageIrs};
use crate::stubs;

/// How many classes may lie between a class and the superclass whose constructor runs on it
/// (each prints a constructor of its own for it); a use across more is left alone.
const MAX_BETWEEN: usize = 64;

/// How many marker parameters a constructor may lead with; past it the class prints none for
/// that superclass constructor (it would need as many constructors of its own that differ in
/// leading `Void` parameters only).
const MAX_MARKERS: u8 = 4;

/// A class and a constructor of a class above it that runs on the class directly.
type Pair = (TypeId, MethodId);

/// The constructors the classes of `program` print for superclass constructors the program
/// runs on them, by class, each class's in constructor order; `throws` is the plan's throws
/// table and `lift_budget` each method's lift budget.
///
/// An interface, a record, an enum and an enum constant's body get none (Java declares no
/// such constructor there). A constructor whose parameters another constructor of the class
/// has leads with marker parameters. A class without constructors of its own that needs only
/// `C() { super(); }` prints none when javac's default constructor is that one.
pub(crate) fn table(
    program: &Program<'_>,
    throws: &BTreeMap<MethodId, MethodThrows>,
    lift_budget: u64,
    irs: &StageIrs<'_>,
) -> BTreeMap<ClassId, Box<[PassedCtor]>> {
    let mut needed: BTreeMap<ClassId, BTreeSet<MethodId>> = BTreeMap::new();
    for (class, ctor) in uses(program, lift_budget, irs) {
        for def in between(program, class, ctor) {
            needed.entry(def.id).or_default().insert(ctor);
        }
    }
    let mut lifts = Forwarders {
        lift_budget,
        irs,
        found: BTreeMap::new(),
    };
    let mut out: BTreeMap<ClassId, Box<[PassedCtor]>> = needed
        .into_iter()
        .filter_map(|(id, ctors)| {
            let def = program.get_class_by_id(id)?;
            if stubs::never_synthesised(program, def) {
                return None;
            }
            let list = declared(program, def, &ctors, &mut lifts);
            (!list.is_empty()).then(|| (id, list.into_boxed_slice()))
        })
        .collect();
    let implicit: Vec<ClassId> = out
        .iter()
        .filter(|(id, list)| {
            program
                .get_class_by_id(**id)
                .is_some_and(|def| default_ctor_suffices(program, throws, &out, def, list))
        })
        .map(|(id, _)| *id)
        .collect();
    for id in implicit {
        out.remove(&id);
    }
    out
}

/// Records the marker parameters of `table`'s constructors in `aliases`, which the printer
/// reads.
pub(crate) fn mark(
    program: &Program<'_>,
    table: &BTreeMap<ClassId, Box<[PassedCtor]>>,
    aliases: &mut AliasTable,
) {
    for (id, list) in table {
        let Some(def) = program.get_class_by_id(*id) else {
            continue;
        };
        for p in list {
            aliases.set_ctor_markers(def.ty, p.ctor, p.markers);
        }
    }
}

/// Class `class` and the classes above it up to, not including, the one declaring `ctor`,
/// all defined by the program; empty when one is not, `ctor` is of none of them, or there are
/// more than [`MAX_BETWEEN`].
fn between<'p>(program: &'p Program<'_>, class: TypeId, ctor: MethodId) -> Vec<&'p ClassDef> {
    let Some(target) = program.symbols().get_method(ctor).map(|m| m.class) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut cur = class;
    while cur != target {
        let Some(def) = program.class(cur).filter(|_| out.len() < MAX_BETWEEN) else {
            return Vec::new();
        };
        let Some(sup) = def.superclass else {
            return Vec::new();
        };
        out.push(def);
        cur = sup;
    }
    out
}

/// The constructors class `def` prints for the superclass constructors `ctors`: none for one
/// the class still declares itself ([`declares_it`]).
fn declared(
    program: &Program<'_>,
    def: &ClassDef,
    ctors: &BTreeSet<MethodId>,
    lifts: &mut Forwarders<'_, '_>,
) -> Vec<PassedCtor> {
    let s = program.symbols();
    let params_of = |m: MethodId| {
        s.get_method(m)
            .and_then(|x| s.get_proto(x.proto))
            .map(|p| p.params.to_vec())
    };
    // The parameter lists taken, each with the marker count it leads with.
    let mut taken: BTreeSet<(u8, Vec<TypeId>)> = BTreeSet::new();
    let void = s.lookup_type("Ljava/lang/Void;");
    for m in stubs::ctors_of(program, def) {
        let Some(mut params) = params_of(m.id) else {
            continue;
        };
        let lead = params.iter().take_while(|&&t| Some(t) == void).count();
        params.drain(..lead);
        taken.insert((u8::try_from(lead).unwrap_or(u8::MAX), params));
    }
    let mut out = Vec::new();
    for &ctor in ctors {
        let Some(params) = params_of(ctor) else {
            continue;
        };
        if declares_it(program, def, ctor, &params, lifts) {
            continue;
        }
        let lead = params.iter().take_while(|&&t| Some(t) == void).count();
        let rest: Vec<TypeId> = params.iter().skip(lead).copied().collect();
        let Some(markers) = (0..=MAX_MARKERS).find(|&n| {
            u8::try_from(lead)
                .ok()
                .and_then(|l| l.checked_add(n))
                .is_some_and(|l| taken.insert((l, rest.clone())))
        }) else {
            continue;
        };
        out.push(PassedCtor {
            ctor,
            params: params.into_boxed_slice(),
            access: access(program, def, ctor),
            markers,
        });
    }
    out
}

/// Whether class `def` declares the constructor it would print for `ctor`: one with the same
/// parameters, `params`, that code creating the class can name and that only passes them on
/// to `ctor`, itself or through such constructors of the classes between (R8 inlined it into
/// some of the code creating the class and kept it for the rest).
fn declares_it(
    program: &Program<'_>,
    def: &ClassDef,
    ctor: MethodId,
    params: &[TypeId],
    lifts: &mut Forwarders<'_, '_>,
) -> bool {
    let s = program.symbols();
    let own = |def: &ClassDef| {
        stubs::ctors_of(program, def)
            .find(|m| {
                s.get_method(m.id)
                    .and_then(|x| s.get_proto(x.proto))
                    .is_some_and(|p| *p.params == *params)
            })
            .map(|m| (m.id, m.access))
    };
    let Some((mut cur, access)) = own(def) else {
        return false;
    };
    let wanted = self::access(program, def, ctor);
    if !(access.is_public() || (!access.is_private() && !wanted.is_public())) {
        return false;
    }
    for _ in 0..=MAX_BETWEEN {
        let Some(next) = lifts.next(program, cur, params.len()) else {
            return false;
        };
        if next == ctor {
            return true;
        }
        cur = next;
    }
    false
}

/// What the constructors read for [`declares_it`] pass their parameters on to, each lifted
/// once however many classes extend its class.
struct Forwarders<'i, 'h> {
    lift_budget: u64,
    irs: &'i StageIrs<'h>,
    found: BTreeMap<MethodId, Option<MethodId>>,
}

impl Forwarders<'_, '_> {
    /// The constructor that constructor `m` with `params` parameters only passes them on to.
    fn next(&mut self, program: &Program<'_>, m: MethodId, params: usize) -> Option<MethodId> {
        if let Some(known) = self.found.get(&m) {
            return *known;
        }
        let next = self
            .irs
            .ir(program, m, &mut Fuel::new(self.lift_budget))
            .and_then(|ir| passes_on(program, &ir, params));
        self.found.insert(m, next);
        next
    }
}

/// The constructor that constructor `ir` with `params` parameters passes all of them to, in
/// order, on `this`, when it does nothing else.
fn passes_on(program: &Program<'_>, ir: &MethodIr, params: usize) -> Option<MethodId> {
    let [inst] = ir.insts.as_slice() else {
        return None;
    };
    let Op::Invoke {
        kind: InvokeKind::Direct,
        target: InvokeTarget::Method(ctor),
        args,
        ..
    } = inst.op
    else {
        return None;
    };
    ctor_class(program, ctor)?;
    let args = ir.operands_of(args);
    let in_order = args.len() == params + 1
        && args.iter().enumerate().all(|(i, v)| {
            ir.value(*v)
                .is_some_and(|x| matches!(x.def, Def::Param(k) if usize::from(k) == i))
        });
    in_order.then_some(ctor)
}

/// The access of the constructor class `def` prints for `ctor`: that constructor's when it is
/// `public` or both classes share a package (where the code naming it then reaches this one
/// alike), a private one becoming package-private since classes beside this one call it, else
/// `public`; with `ACC_VARARGS` when `ctor` has it.
fn access(program: &Program<'_>, def: &ClassDef, ctor: MethodId) -> AccessFlags {
    let s = program.symbols();
    let class = s.get_method(ctor).map(|m| m.class);
    let own = ctor_access(program, ctor);
    let same = class.is_some_and(|c| {
        stubs::package_of(s.type_desc(c)) == stubs::package_of(s.type_desc(def.ty))
    });
    let mut out = match own {
        Some(a) if same && !a.is_public() => {
            if a.is_protected() {
                AccessFlags::PROTECTED
            } else {
                AccessFlags::NONE
            }
        }
        _ => AccessFlags::PUBLIC,
    };
    if own.is_some_and(AccessFlags::is_varargs) {
        out = out.with(AccessFlags::VARARGS);
    }
    out
}

/// The access flags of constructor `ctor`, of the program or of the framework class set.
fn ctor_access(program: &Program<'_>, ctor: MethodId) -> Option<AccessFlags> {
    if let Some((def, i)) = program.method_def(ctor) {
        return def.methods.get(i).map(|m| m.access);
    }
    let class = program.symbols().get_method(ctor)?.class;
    program
        .framework_methods(class, "<init>")
        .into_iter()
        .find(|f| f.id == Some(ctor))
        .map(|f| f.decl.access)
}

/// Whether javac's default constructor of class `def` is the only constructor `list` holds:
/// the class declares none, `list` is one unmarked constructor without parameters, and
/// `super()` in the class is a call of the same constructor (the superclass declares it, or
/// prints an unmarked one for it), accessible and declaring no checked exception.
fn default_ctor_suffices(
    program: &Program<'_>,
    throws: &BTreeMap<MethodId, MethodThrows>,
    table: &BTreeMap<ClassId, Box<[PassedCtor]>>,
    def: &ClassDef,
    list: &[PassedCtor],
) -> bool {
    let [p] = list else {
        return false;
    };
    if p.markers != 0 || !p.params.is_empty() || stubs::has_ctor(program, def) {
        return false;
    }
    let s = program.symbols();
    let Some(declaring) = s.get_method(p.ctor).map(|m| m.class) else {
        return false;
    };
    let Some(sup) = def.superclass else {
        return false;
    };
    let raised: Vec<TypeId> = match throws.get(&p.ctor) {
        Some(t) => t.printed.to_vec(),
        None if program.class(declaring).is_some() => Vec::new(),
        None => program
            .framework_methods(declaring, "<init>")
            .into_iter()
            .find(|f| f.id == Some(p.ctor))
            .map(|f| f.decl.throws.to_vec())
            .unwrap_or_default(),
    };
    if raised.iter().any(|&t| is_checked(program, t)) {
        return false;
    }
    if sup != declaring {
        // The superclass prints one for it as well.
        return program
            .class_id(sup)
            .and_then(|id| table.get(&id))
            .is_some_and(|l| l.iter().any(|q| q.ctor == p.ctor && q.markers == 0));
    }
    ctor_access(program, p.ctor).is_some_and(|a| {
        a.is_public()
            || a.is_protected()
            || (!a.is_private()
                && stubs::package_of(s.type_desc(sup)) == stubs::package_of(s.type_desc(def.ty)))
    })
}

/// Whether exception class `t` is checked: neither a `RuntimeException` nor an `Error`.
fn is_checked(program: &Program<'_>, t: TypeId) -> bool {
    let s = program.symbols();
    !["Ljava/lang/RuntimeException;", "Ljava/lang/Error;"]
        .iter()
        .filter_map(|d| s.lookup_type(d))
        .any(|u| t == u || program.is_subtype(t, u) == Subtype::Yes)
}

/// The pairs the code of `program` uses, sorted: each a class the program defines and a
/// constructor of a class above it.
fn uses(program: &Program<'_>, lift_budget: u64, irs: &StageIrs<'_>) -> BTreeSet<Pair> {
    let classes: Vec<&ClassDef> = program.classes().collect();
    let found: Vec<Vec<Pair>> = classes
        .par_iter()
        .map(|c| {
            let mut out: Vec<Pair> = Vec::new();
            for m in &c.methods {
                out.extend(method_uses(program, c, m, lift_budget, irs));
            }
            out.sort_unstable();
            out.dedup();
            out
        })
        .collect();
    found.into_iter().flatten().collect()
}

/// The pairs the code of method `m` of class `def` uses.
fn method_uses(
    program: &Program<'_>,
    def: &ClassDef,
    m: &MethodDef,
    lift_budget: u64,
    irs: &StageIrs<'_>,
) -> Vec<Pair> {
    if m.code.is_none() {
        return Vec::new();
    }
    match irs.cleaned(program, m.id) {
        StageIr::Cleaned(ir) => return ir_uses(program, def, m, &ir),
        StageIr::Failed => return Vec::new(),
        StageIr::Left => {}
    }
    if !may_use(program, def, m) {
        return Vec::new();
    }
    irs.ir(program, m.id, &mut Fuel::new(lift_budget))
        .map(|ir| ir_uses(program, def, m, &ir))
        .unwrap_or_default()
}

/// Whether the instructions of method `m` name a pair at all: a class they create below the
/// class of a constructor they call, or, in a constructor, a constructor of a class above
/// the superclass of `def`. The walk over-approximates (it matches no registers).
fn may_use(program: &Program<'_>, def: &ClassDef, m: &MethodDef) -> bool {
    let Some(code) = m
        .code
        .and_then(|off| program.get_dex(def.dex)?.code(off).ok())
    else {
        return false;
    };
    let Some(map) = program.dex_map(def.dex) else {
        return false;
    };
    let mut created: BTreeSet<TypeId> = BTreeSet::new();
    let mut called: BTreeSet<TypeId> = BTreeSet::new();
    for insn in dexrs_insn::real_insns(code.insns) {
        let Ok(insn) = insn else {
            break;
        };
        match insn.opcode() {
            Opcode::NewInstance => created.extend(map.ty(TypeIdx(insn.raw_index()))),
            Opcode::InvokeDirect | Opcode::InvokeDirectRange => {
                let ctor = map.method(MethodIdx(insn.raw_index()));
                called.extend(ctor.and_then(|x| ctor_class(program, x)));
            }
            _ => {}
        }
    }
    if called.is_empty() {
        return false;
    }
    if ctor_class(program, m.id).is_some() {
        created.extend(def.superclass);
    }
    created.into_iter().any(|t| {
        let mut cur = t;
        for _ in 0..=MAX_BETWEEN {
            let Some(sup) = program.class(cur).and_then(|d| d.superclass) else {
                return false;
            };
            if called.contains(&sup) {
                return true;
            }
            cur = sup;
        }
        false
    })
}

/// The class of method `m` when it is a constructor.
fn ctor_class(program: &Program<'_>, m: MethodId) -> Option<TypeId> {
    let s = program.symbols();
    let sym = s.get_method(m)?;
    (s.get_string(sym.name) == Some("<init>")).then_some(sym.class)
}

/// The pairs `ir`, the code of method `m` of class `def`, uses.
fn ir_uses(program: &Program<'_>, def: &ClassDef, m: &MethodDef, ir: &MethodIr) -> Vec<Pair> {
    let in_ctor = ctor_class(program, m.id).is_some();
    ir.insts
        .iter()
        .filter_map(|inst| {
            let Op::Invoke {
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(ctor),
                args,
                ..
            } = inst.op
            else {
                return None;
            };
            let declaring = ctor_class(program, ctor)?;
            let recv = ir.operands_of(args).first()?;
            let class = match ir.value(*recv)?.def {
                Def::Inst(i) => match ir.inst(i)?.op {
                    Op::NewInstance { ty, .. } => ty,
                    _ => return None,
                },
                Def::Param(0) if in_ctor && declaring != def.ty => def.superclass?,
                _ => return None,
            };
            (class != declaring).then_some((class, ctor))
        })
        .collect()
}
