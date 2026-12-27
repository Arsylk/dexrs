//! Constructor prologue (`docs/DECOMPILE.md` §8): the statements left before a constructor's
//! `super(..)`/`this(..)` after the inner-classes and anonymous-classes passes, which Java 17
//! does not allow.
//!
//! **Pattern.** (a) stores of the constructor's parameters or of constants into instance
//! fields the class declares (R8's merged classes and lambda groups, Kotlin captures the
//! other passes could not fold); (b) statements that do not use `this` (null checks R8
//! moved before the call, argument computations).
//!
//! **Conditions.** Three facts about the code the call runs:
//! - *(i) a pure superclass chain*: every constructor the call runs, up to
//!   `java.lang.Object`, is program code (or `java.lang.Enum(String, int)`, which only stores
//!   its parameters into its own fields and calls `Object()`) that only stores its parameters or constants into
//!   fields its own class declares and calls the next constructor (its superclass's, or one
//!   of its own class through `this(..)`) with its parameters or constants, without
//!   branching: no other call, no read, no computation, `this` passed nowhere. A created
//!   object counts as a constant when creating it has no effect either: its constructor is
//!   pure in the same sense or listed ([`crate::QUIET_CREATIONS`]), and its class and
//!   supertypes run no static initialiser of the program and no `finalize()` (a view model
//!   filling its own fields with new collections). They are read
//!   through the lifted IR the facts give (the unit's own, or `lift_other`), charged to the
//!   fuel; a framework constructor other than `java.lang.Object`'s counts as unknown, even a
//!   listed one (below).
//! - *(ii) no override, and a chain that keeps `this` to itself*: neither the class nor any
//!   program subclass declares a method that overrides a method of the superclass chain or
//!   of an interface it implements (the model's `overridden_by`); every supertype of those
//!   classes, interfaces included, is known (defined or a framework class: past an unknown
//!   one `overridden_by` cannot see what is overridden); and the program constructors of the
//!   chain the `super(..)` call runs use `this` only as the object of reads and stores of
//!   their own class's fields, as the receiver of the next constructor's call, and as the
//!   receiver of calls of program methods whose body does the same with no further call on
//!   `this` (a private method of the caller's class, or a virtual method no class between
//!   the class and its declaration redeclares, so that with the first half of (ii) the call
//!   runs that body). A framework constructor may end the chain: framework code reaches
//!   program code only through overrides, which the first half excludes. Code that only
//!   no-override allowed before let a superclass constructor hand `this` to code that reads
//!   the moved field (a registry, a downcast). Since no class set may be loaded, where
//!   `java.lang.Object`'s methods are unknown, (ii) also asks that no class the object can
//!   be an instance of declares `finalize()` (see (iii)).
//! - *(iii) a chain that keeps `this` to itself entirely* (for stores only): the program
//!   constructors of the chain the `super(..)` call runs, up to `java.lang.Object`, use
//!   `this` only as the object of reads and stores of their own class's fields and as the
//!   receiver of the next constructor's call, whatever else they compute, call or branch
//!   on, with no call on `this` and no framework constructor other than one the plan's
//!   table of framework constructors that keep `this` to themselves lists
//!   ([`crate::ThisKeepingCtors`], read along their whole chain from their source, with no
//!   `finalize()` on it: such a constructor counts as a program constructor that uses `this`
//!   only to store its own fields and call the next constructor, and ends the chain as
//!   `java.lang.Object`'s does), an AIDL stub's `attachInterface(this, "..")` aside, which
//!   only stores its arguments into the binder ([`crate::ATTACH_INTERFACE`]; no class the
//!   object can be an instance of may redeclare it); and no class the object can be an instance of (the class,
//!   its superclasses and its program subclasses) declares
//!   `finalize()`. Nothing but the chain's own code can then reach the object until the call
//!   returns, and if the chain throws the object is never reachable (a finalizer aside), so
//!   stores into the class's own fields are unobservable until then, whatever the class
//!   overrides. This is the Kotlin coroutine family: continuation and suspend-lambda classes
//!   that store a capture before a `ContinuationImpl`-style constructor that branches on its
//!   parameter and calls it.
//!
//! (a) moves after the call when the call's arguments do not use `this` (so they cannot
//! read the moved fields; Java rejects `this` there anyway) and (i), (ii) or (iii) holds. A
//! `this(..)` call runs code of the class itself, which may read and write its fields
//! directly, so it needs (i) and a chain that stores none of the moved fields, and no moved
//! field may be `final` (after `this(..)` Java takes every blank final as assigned). (b) moves
//! after the call only under (i), and only when the call's arguments (and its qualifier) are
//! free of effects and read no variable the statements write; a qualified `o.super(..)`
//! evaluates `o` and throws on `null` before the statements that would follow it, so they
//! follow it only when the first of them is that same null check (`Objects
//! .requireNonNull(o)` or `o.getClass()`, what javac compiles the qualifier to). Otherwise a
//! single check of one parameter `x` (a call whose receiver and arguments are `x` and
//! constants only: `Objects.requireNonNull(x)`, `x.getClass()`, Kotlin's
//! `Intrinsics.checkNotNullParameter(x, "x")`, renamed or not) prints in exact order as the
//! unqualified call with its argument `x` wrapped, `super(.., dexrs$pre(x), ..)`, through a
//! synthesised `private static <T> T dexrs$pre(T x)` that runs the same check and returns
//! `x`, when every argument before `x` is free of effects; when (i) holds the check moves
//! after the call like any (b) statement instead, which reads closer to the source. The
//! helper's `T` is unbounded when the check takes `x` where an `Object` goes (the receiver
//! of a method `java.lang.Object` declares, an `Object` parameter, or behind a cast);
//! otherwise it is bounded by the erasure of `x`'s declared class type, `<T extends D>`, so
//! that the check compiles in the helper as it does in the constructor (a check needing the
//! type of an array or type-variable parameter is left alone). Otherwise a this-free
//! prologue (no store) of an unqualified call whose statements, in order, only compute the
//! value of one argument moves into a synthesised `private static` helper that takes the
//! constructor parameters the statements use, runs them and returns that value, called in
//! the argument's place, `super(.., dexrs$arg(p, ..), ..)`: the argument is the first one
//! with an effect or reading what the statements write (the first argument when none
//! does), every argument before it is free of effects, no other argument and nothing after
//! the call reads what the statements write (their variables, the parameters they assign),
//! and the statements hold no `return` and no local class. The statements then run at the
//! same point of the evaluation as before. The helper's parameters take the declared types
//! of the constructor's (erased where they name a type variable, which a static method
//! cannot), its result the argument's type (else the called constructor's parameter type,
//! else its descriptor's), and it declares the `throws` the plan prints for the
//! constructor; a constructor raising an exception it may not declare, or whose statements
//! name a type variable, is left alone. A prologue whose statements compute several
//! arguments splits into consecutive groups, one per argument, in argument order
//! (statements join a group when one reads what another writes; statements no argument
//! reads join the group before them), when every argument without a group and the argument
//! of every group but the last are free of effects: each group gets its own helper, called
//! in its argument's place, so the groups still run in their order (Kotlin's `$default`
//! constructors, which default one parameter after another). A declaration of a value that
//! reads the same anywhere (a literal, or a static final field: d8 keeps a Kotlin
//! `INSTANCE` in one register for several computations) joins no group: it is copied into
//! every group that reads it, or its value goes into the arguments that read it, when its
//! first read stays where it was (every statement before it runs before, every one after
//! it after, the arguments before it free of effects); a later read gives the same value
//! (the field's class initialised by the first). A constructor is rewritten only when its
//! whole prologue goes; otherwise it is left alone and keeps its tier drop.
//!
//! Two shapes come before the conditions above. A prologue that is one declaration `T x =
//! e;` of a value reading an enclosing instance (`Outer.this`, which the inner-classes pass
//! reads the dropped outer parameter as) and otherwise not `this`, with `x` read once as a
//! whole argument of the call after arguments free of effects, puts `e` in that argument
//! (JLS §8.8.7.1 allows `Outer.this` there): the ping runnable's `super("..", new Object[]{g.this.f,
//! ..})`. And a store into a field the plan's inner-class table drops, for a class other
//! units create or extend, stays where it is: those units drop the outer argument, and only
//! before the call does the inner-classes pass see the outer parameter it drops.
//!
//! A constructor with no constructor call on any path (it holds none and no `return`, and
//! cannot complete normally: R8's `throw null` body of a constructor it proved is never
//! called) gets an implicit `super()` first when its body does not use `this`, the
//! superclass has an accessible constructor without parameters, the chain that constructor
//! runs satisfies (i) (or is `java.lang.Object`'s own), and no class the object can have
//! declares `finalize()`: running that chain first is unobservable, the object staying
//! unreachable, so `private l() { throw null; }` behaves as the original. A constructor
//! whose whole body is `throw null;` (R8's body of a constructor it proved is never called,
//! its `super(..)` dropped), when the superclass has no accessible constructor without
//! parameters, instead calls the accessible superclass constructor the stub rule of
//! `docs/DECOMPILE.md` §11 chooses (the fewest parameters among the public and protected
//! ones, then those of its package or, private, of its unit; a framework superclass's public
//! and protected ones), among those declaring no checked exception (the constructor
//! declares none, JLS §11.2.3), with cast default arguments, `super((String) null, 0);
//! throw null;` (a `null` is cast when another constructor takes as many arguments, to the
//! parameter's type as the class sees it through its generic superclass, `(Integer) null`
//! for `Base(T)` of `Base<Integer>`, else to its erasure): the superclass constructor now
//! runs before the exception, which the
//! original program never observes since it never calls the constructor. The pass checks
//! that premise: the reverse index must be complete and show no invoke of the constructor
//! and no method handle naming it. The choice is made once per class (its constructors
//! share it), charged to the fuel per superclass constructor read. Otherwise the
//! constructor keeps its tier drop.
//!
//! **Rewrite.** The moved statements follow the call in their order. A wrapped check
//! leaves the body; its class gains the helper once per distinct check (named `dexrs$pre`,
//! then `dexrs$pre$2`, ..., names the alias table never assigns, chosen when the
//! constructor is proved), caused by the first constructor that needs it; the statements a
//! `dexrs$arg` helper computes leave the body likewise (`dexrs$arg`, `dexrs$arg$2`, ..,
//! identical helpers shared). A class gets at most [`MAX_HELPERS`] helpers of both kinds
//! together, and a constructor needing one more is left alone. The rewrite runs under the
//! type-check guard.

#![allow(
    clippy::many_single_char_names,
    reason = "short names for the class, method, field and expression of a pattern"
)]

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ClassAst, CtorKind, Expr, ExprKind, JParam, JType, JTypeParam, JTypeVarOwner, LocalDecl,
    LocalId, LocalRole, MemberAst, MemberKey, MethodAst, MethodKind, Stmt, SynthMethodAst, UnitAst,
};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget, Op, Terminator, ValueId};
use dexrs_model::{AccessFlags, FieldId, MethodId, Overridden, TypeId};

use super::enum_args::Decls;
use super::util::{self, Where, strip_repairs};
use super::{ClassPass, Log};
use crate::facts::UnitFacts;
use crate::walk;

/// The constructor-prologue pass.
pub(crate) struct Prologue;

/// The registered value.
pub(crate) static PROLOGUE: Prologue = Prologue;

/// The name of the helper that runs a parameter check in exact order (the first one of a
/// class; more get a `$N` suffix).
pub(crate) const PRE: &str = "dexrs$pre";

/// The name of the helper that computes one argument of the call from a this-free prologue
/// (the first one of a class; more get a `$N` suffix).
pub(crate) const ARG: &str = "dexrs$arg";

/// The most constructors a chain may hold, and the most classes a class's subclasses (or
/// supertypes) may number, before the pass gives up on the class.
const BOUND: usize = 4096;

/// The most helpers (`dexrs$pre` and `dexrs$arg` together) one class gets.
const MAX_HELPERS: usize = 64;

/// What the verdict of a constructor whose equal branched calls went first says.
const HOISTED: &str = "branched calls of a pure superclass chain hoisted first";

/// What the verdict of a constructor whose branched calls became one says.
const MERGED: &str = "branched calls became one with conditional arguments";

/// Why condition (ii) fails when a method overrides a supertype's.
const OVERRIDES: &str = "the class or a subclass overrides a supertype's method";

/// Why condition (ii) fails when a supertype is neither defined nor a framework class.
const UNKNOWN_SUPERTYPE: &str = "a supertype is not known";

/// Why a chain that keeps `this` to itself still does not let stores move: a finalizer
/// could see the object of a chain that throws.
const FINALIZER: &str = "the object's class or a superclass or subclass declares finalize()";

/// What happens to one constructor, proved before anything changes.
#[derive(Debug)]
struct Plan {
    /// The constructor.
    method: MethodId,
    /// The class holding it.
    class: TypeId,
    /// The top-level statements before the call (comments aside) that move after it, by
    /// index.
    moved: BTreeSet<usize>,
    /// A check that wraps an argument instead.
    pre: Option<Pre>,
    /// Helpers that compute arguments from the prologue instead, one per group of its
    /// statements, in argument order.
    args: Vec<ArgHelper>,
    /// A declaration whose value, which reads an enclosing instance, goes in its one use,
    /// an argument of the call: (statement index, argument index).
    inline: Option<(usize, usize)>,
    /// The call's arguments with the value of every declaration before it in its place
    /// ([`inline_all`]): the whole prologue goes.
    whole: Option<Vec<Expr>>,
    /// Declarations of a value that reads the same anywhere (a literal, a static final
    /// field) that only arguments read: their value goes into those arguments, by statement
    /// index.
    shared: BTreeMap<usize, (LocalId, Expr)>,
    /// What the verdict reports.
    what: &'static str,
}

/// The whole prologue moved into a helper that computes one argument of the call.
#[derive(Debug)]
struct ArgHelper {
    /// The prologue's statements, by index: they leave the body.
    stmts: BTreeSet<usize>,
    /// The index of the argument the helper's result replaces.
    arg: usize,
    /// The constructor's parameters the helper takes, in order, with their declared types.
    params: Vec<(LocalId, JType)>,
    /// The helper, named: added to the class unless the class has it. `None` in Kotlin's form
    /// ([`Chains::blocks`]), where the statements go into a block in the argument's place.
    helper: Option<SynthMethodAst>,
}

/// A check that wraps an argument of the call.
#[derive(Debug)]
struct Pre {
    /// The check's statement index.
    stmt: usize,
    /// The index of the argument it wraps.
    arg: usize,
    /// The helper, named: added to the class unless the class has it.
    helper: SynthMethodAst,
}

/// The facts the conditions read, computed once per class or constructor per run.
#[derive(Default)]
struct Chains {
    /// Per constructor, read strictly or not: what it stores and calls, or why it is not
    /// pure.
    links: BTreeMap<(MethodId, bool, bool), Result<Link, &'static str>>,
    /// Per class: whether no method of it or of a program subclass overrides a supertype's.
    no_override: BTreeMap<TypeId, Result<(), &'static str>>,
    /// Per method a chain constructor calls on `this`: whether its body keeps `this` to
    /// itself.
    callees: BTreeMap<MethodId, Result<(), &'static str>>,
    /// Per class: whether no class its instances can have (it, its superclasses and its
    /// program subclasses) declares `finalize()`.
    finalizers: BTreeMap<TypeId, Result<(), &'static str>>,
    /// Per constructor of a created object: whether creating it has no effect
    /// ([`quiet_creation`]).
    creations: BTreeMap<MethodId, Result<(), &'static str>>,
    /// How many creations [`quiet_creation`] is inside.
    creating: usize,
    /// Per class: the helpers it has or the plans gave it, by name.
    helpers: BTreeMap<TypeId, Vec<SynthMethodAst>>,
    /// Per class: the `super(<cast defaults>)` its `throw null` constructors get
    /// ([`stub_super`]), or why they get none.
    stubs: BTreeMap<TypeId, Result<SuperFirst, &'static str>>,
    /// Kotlin's form ([`kotlin_prologue`]): an argument's statements go into `run { .. }` in its
    /// place, never into a helper.
    blocks: bool,
}

impl ClassPass for Prologue {
    const NAME: &'static str = "constructor prologue";

    fn apply(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        log: &mut Log,
    ) -> bool {
        Self::run(unit, facts, fuel, log, false)
    }
}

/// The pass's form for a Kotlin unit (`docs/KOTLIN.md` §3.3), run by Kotlin legalise once the
/// fixpoint has ended: the same conditions, with the statements that compute an argument in
/// `run { .. }` in the argument's place, which kotlinc inlines (Kotlin allows no statement
/// before the call, and needs no helper: an inline lambda may stand in its arguments).
pub fn kotlin_prologue(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    Prologue::run(unit, facts, fuel, &mut Log::default(), true)
}

impl Prologue {
    /// The pass; `blocks` selects Kotlin's form ([`kotlin_prologue`]).
    #[allow(
        clippy::too_many_lines,
        reason = "the pass's three kinds of constructors, found, planned, rewritten and logged"
    )]
    fn run(
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        log: &mut Log,
        blocks: bool,
    ) -> bool {
        let mut candidates: Vec<(usize, MethodId)> = Vec::new();
        for (ci, c) in unit.classes.iter().enumerate() {
            for m in c.methods() {
                if m.kind == MethodKind::Constructor
                    && m.hidden.is_none()
                    && util::has_code(m)
                    && prologue_len(&m.body.stmts).is_some_and(|n| n > 0)
                    && !(blocks && past_primary(c, &m.body.stmts))
                {
                    candidates.push((ci, m.id));
                }
            }
        }
        // Constructors whose calls sit in branches, with no top-level call (Redex's merged
        // classes: `switch (k) { case 0: super(); ..; return; default: ..; super(); }`).
        let mut branched: Vec<(usize, MethodId)> = Vec::new();
        for (ci, c) in unit.classes.iter().enumerate() {
            if c.kind != dexrs_ast::JClassKind::Class || c.hidden.is_some() {
                continue;
            }
            for m in c.methods() {
                if m.kind == MethodKind::Constructor
                    && m.hidden.is_none()
                    && util::has_code(m)
                    && util::ctor_call_at(&m.body.stmts).is_none()
                    && !walk::find_stmts(&m.body.stmts, |s| matches!(s, Stmt::CtorCall { .. }))
                        .items
                        .is_empty()
                {
                    branched.push((ci, m.id));
                }
            }
        }
        // Constructors with no constructor call on any path (R8's `throw null` body).
        let mut bare: Vec<(usize, MethodId)> = Vec::new();
        for (ci, c) in unit.classes.iter().enumerate() {
            if c.kind != dexrs_ast::JClassKind::Class || c.hidden.is_some() {
                continue;
            }
            for m in c.methods() {
                if m.kind == MethodKind::Constructor
                    && m.hidden.is_none()
                    && util::has_code(m)
                    && never_calls(&m.body.stmts)
                {
                    bare.push((ci, m.id));
                }
            }
        }
        if candidates.is_empty() && bare.is_empty() && branched.is_empty() {
            return false;
        }
        let w = Where::new(unit);
        let mut chains = Chains {
            blocks,
            ..Chains::default()
        };
        let mut implicit: Vec<(MethodId, SuperFirst)> = Vec::new();
        for (ci, id) in bare {
            let Some(c) = unit.classes.get(ci) else {
                continue;
            };
            let Some(m) = w.method(id).and_then(|pos| util::method_at(unit, pos)) else {
                continue;
            };
            if fuel
                .consume(walk::node_count(&m.body.stmts) as u64 + 1)
                .is_err()
            {
                return false;
            }
            match implicit_super(facts, c.ty, m, &mut chains, fuel) {
                Ok(sup) => implicit.push((id, sup)),
                Err(why) => log.skipped(Self::NAME, MemberKey::Method(id), why),
            }
            if fuel.is_exhausted() {
                return false;
            }
        }
        let mut plans: Vec<Plan> = Vec::new();
        let mut hoists: Vec<(MethodId, Stmt, Vec<FieldId>, &'static str)> = Vec::new();
        for (ci, id) in branched {
            let Some(m) = w.method(id).and_then(|pos| util::method_at(unit, pos)) else {
                continue;
            };
            if fuel
                .consume(walk::node_count(&m.body.stmts) as u64 + 1)
                .is_err()
            {
                return false;
            }
            let hoisted = hoist(facts, m, &mut chains, fuel)
                .map(|c| (c, Vec::new(), HOISTED))
                .or_else(|why| {
                    let c = unit.classes.get(ci).ok_or("no class")?;
                    merged_call(facts, unit, c, m, &mut chains, fuel)
                        .map(|(c, stored)| (c, stored, MERGED))
                        .map_err(|_| why)
                });
            match hoisted {
                Ok((call, stored, what)) => hoists.push((id, call, stored, what)),
                Err(why) => log.skipped(Self::NAME, MemberKey::Method(id), why),
            }
            if fuel.is_exhausted() {
                return false;
            }
        }
        for (ci, id) in candidates {
            let Some(c) = unit.classes.get(ci) else {
                continue;
            };
            let Some(m) = w.method(id).and_then(|pos| util::method_at(unit, pos)) else {
                continue;
            };
            if fuel
                .consume(walk::node_count(&m.body.stmts) as u64 + 1)
                .is_err()
            {
                return false;
            }
            let planned = plan(facts, unit, c, m, &mut chains, fuel);
            let planned = match planned {
                Err(_)
                    if c.kind == dexrs_ast::JClassKind::Class && branched_calls(&m.body.stmts) =>
                {
                    let hoisted = hoist(facts, m, &mut chains, fuel)
                        .map(|c| (c, Vec::new(), HOISTED))
                        .or_else(|why| {
                            merged_call(facts, unit, c, m, &mut chains, fuel)
                                .map(|(c, stored)| (c, stored, MERGED))
                                .map_err(|_| why)
                        });
                    match hoisted {
                        Ok((call, stored, what)) => {
                            hoists.push((id, call, stored, what));
                            continue;
                        }
                        Err(why) => Err(why),
                    }
                }
                p => p,
            };
            match planned {
                Ok(p) => plans.push(p),
                Err(why) => log.skipped(Self::NAME, MemberKey::Method(id), why),
            }
            if fuel.is_exhausted() {
                return false;
            }
        }
        if plans.is_empty() && implicit.is_empty() && hoists.is_empty() {
            return false;
        }
        let mut done: BTreeSet<usize> = BTreeSet::new();
        let mut supered: BTreeSet<MethodId> = BTreeSet::new();
        let mut hoisted: BTreeSet<MethodId> = BTreeSet::new();
        let mut apply = |unit: &mut UnitAst, exclude: &BTreeSet<MemberKey>, _: &mut Fuel| {
            done.clear();
            supered.clear();
            hoisted.clear();
            for (id, call, stored, _) in &hoists {
                if exclude.contains(&MemberKey::Method(*id)) {
                    continue;
                }
                let Some(m) = w.method(*id).and_then(|pos| util::method_at_mut(unit, pos)) else {
                    continue;
                };
                if util::ctor_call_at(&m.body.stmts).is_some_and(|at| {
                    m.body
                        .stmts
                        .iter()
                        .take(at)
                        .all(|s| matches!(s, Stmt::Comment(_)))
                }) {
                    continue;
                }
                remove_ctor_calls(&mut m.body.stmts);
                m.body.stmts.insert(0, call.clone());
                hoisted.insert(*id);
                if let Some(c) = w.method(*id).and_then(|(ci, _)| unit.classes.get_mut(ci)) {
                    let fold = dexrs_ast::JavaFold::BranchedCall {
                        ctor: *id,
                        stored: stored.clone(),
                    };
                    if !c.folds.contains(&fold) {
                        c.folds.push(fold);
                    }
                }
            }
            for (i, p) in plans.iter().enumerate() {
                if exclude.contains(&MemberKey::Method(p.method)) {
                    continue;
                }
                if rewrite(unit, p, &w) {
                    done.insert(i);
                }
            }
            for (id, sup) in &implicit {
                if exclude.contains(&MemberKey::Method(*id)) {
                    continue;
                }
                let Some(m) = w.method(*id).and_then(|pos| util::method_at_mut(unit, pos)) else {
                    continue;
                };
                if never_calls(&m.body.stmts) {
                    let (ctor, args, implicit) = match sup {
                        SuperFirst::Implicit(c) => (*c, Vec::new(), true),
                        SuperFirst::Defaults(c, args) => (*c, args.clone(), false),
                    };
                    m.body.stmts.insert(
                        0,
                        Stmt::CtorCall {
                            kind: CtorKind::Super,
                            outer: None,
                            ctor,
                            args,
                            implicit,
                        },
                    );
                    supered.insert(*id);
                }
            }
            !done.is_empty() || !supered.is_empty() || !hoisted.is_empty()
        };
        // Kotlin's checker reads the result in every round, whole methods at a time.
        let guard = if blocks {
            util::Guarded {
                changed: apply(unit, &BTreeSet::new(), fuel),
                gave_up: false,
                left: BTreeSet::new(),
            }
        } else {
            util::guarded(unit, facts, fuel, apply)
        };
        if guard.gave_up {
            done.clear();
            supered.clear();
            hoisted.clear();
        }
        for (id, _, _, what) in &hoists {
            let key = MemberKey::Method(*id);
            if hoisted.contains(id) {
                log.fired(Self::NAME, key, what);
            } else {
                log.skipped(
                    Self::NAME,
                    key,
                    "rewritten constructor fails the type check",
                );
            }
        }
        for (id, sup) in &implicit {
            let key = MemberKey::Method(*id);
            if supered.contains(id) {
                log.fired(
                    Self::NAME,
                    key,
                    match sup {
                        SuperFirst::Implicit(_) => {
                            "implicit super() before a body that only throws"
                        }
                        SuperFirst::Defaults(..) => {
                            "super(<cast defaults>) before the throw null of a constructor never called"
                        }
                    },
                );
            } else {
                log.skipped(
                    Self::NAME,
                    key,
                    "rewritten constructor fails the type check",
                );
            }
        }
        for (i, p) in plans.iter().enumerate() {
            let key = MemberKey::Method(p.method);
            if done.contains(&i) {
                log.fired(Self::NAME, key, p.what);
            } else if guard.gave_up || guard.left.contains(&key) {
                log.skipped(
                    Self::NAME,
                    key,
                    "rewritten constructor fails the type check",
                );
            } else {
                log.skipped(Self::NAME, key, "constructor call not found");
            }
        }
        guard.changed
    }
}

/// Whether `stmts`, the body of a constructor of Kotlin class `c`, calls the superclass while
/// the class prints a primary constructor, which every other one must delegate to: moving the
/// statements would leave code kotlinc rejects all the same.
fn past_primary(c: &ClassAst, stmts: &[Stmt]) -> bool {
    let sup = util::ctor_call_at(stmts).and_then(|at| stmts.get(at));
    c.kotlin.as_deref().is_some_and(|k| k.primary.is_some())
        && matches!(sup, Some(Stmt::CtorCall { kind, .. }) if *kind == CtorKind::Super)
}

/// Whether constructor body `stmts` holds a constructor call that is not its first
/// top-level statement, or more than one.
fn branched_calls(stmts: &[Stmt]) -> bool {
    let calls = walk::find_stmts(stmts, |s| matches!(s, Stmt::CtorCall { .. }));
    calls.items.len() > 1 || util::ctor_call_at(stmts).is_none() && !calls.items.is_empty()
}

/// The single `super(..)` call that constructor `m`, whose calls sit in branches (or
/// follow statements in a way the plan above cannot move), gets first instead of them
/// (`docs/DECOMPILE.md` §8, constructor-prologue row, branched calls): every call is the
/// same unqualified `super(..)` whose arguments are literals or parameters the body never
/// assigns; its chain satisfies condition (i) (so it has no effect the rest of the body
/// could observe, cannot throw, and writes only fields of its own classes); the body
/// assigns none of the fields the chain writes; and every path through the body makes
/// exactly one call before it returns or ends (a path that throws may make none), the
/// calls sitting only in blocks, `if`s and `switch`es, never in a loop, `try`, label or
/// lambda. Running the chain first then changes nothing observable.
fn hoist(
    facts: &UnitFacts<'_>,
    m: &MethodAst,
    chains: &mut Chains,
    fuel: &mut Fuel,
) -> Result<Stmt, &'static str> {
    let stmts = &m.body.stmts;
    let calls = walk::find_stmts(stmts, |s| matches!(s, Stmt::CtorCall { .. }));
    if calls.walked.truncated {
        return Err("code too deep to search");
    }
    let Some(&first) = calls.items.first() else {
        return Err("no constructor call");
    };
    let Stmt::CtorCall {
        kind: CtorKind::Super,
        outer: None,
        ctor: Some(target),
        args,
        ..
    } = first
    else {
        return Err("branched calls that are not an unqualified super(..) of a known constructor");
    };
    let written = written_locals(stmts).ok_or("code too deep to search")?;
    let plain = |a: &Expr| match &a.kind {
        ExprKind::Lit(_) => true,
        ExprKind::Local(l) => {
            !written.contains(l)
                && m.body
                    .local(*l)
                    .is_some_and(|d| matches!(d.role, LocalRole::Param))
        }
        _ => false,
    };
    if !args.iter().all(plain) {
        return Err("branched calls with computed arguments");
    }
    if !calls.items.iter().all(|c| same_call(c, first)) {
        return Err("branched calls of different constructors");
    }
    let chain = chain_pure_listed(facts, *target, chains, fuel)?;
    let stored = walk::find_exprs(stmts, |e| {
        matches!(&e.kind, ExprKind::Assign { target, .. }
            if util::this_field(target).is_some_and(|f| chain.fields.contains(&f)))
    });
    if !stored.surely_none() {
        return Err("the body assigns a field the superclass chain writes");
    }
    match paths(stmts, 0, None)? {
        Some(1) | None => Ok(first.clone()),
        Some(_) => Err("a path completes without a constructor call"),
    }
}

/// The most `case` labels and branches [`merged_call`] turns into conditional expressions.
const MAX_BRANCHES: usize = 64;

/// The one call that constructor `m` of class `c`, whose calls of one constructor sit in
/// the branches of tests of its parameters, gets first instead of them (R8's merged
/// classes): `switch (k) { case 1: super("a", 6); ..; default: super("b", 6); .. }` is
/// `super(k == 1 ? "a" : "b", 6); switch (k) { case 1: ..; default: .. }`
/// (`docs/DECOMPILE.md` §8, constructor-prologue row, branched calls).
///
/// Every path that ends normally or throws makes exactly one of the calls; what a path does
/// before its call is tests of parameters nothing writes, which have no effect, and stores
/// the plan above may move after the call. The conditional arguments then evaluate, on each
/// path, exactly the arguments its call had, in their order; an argument may name no
/// variable of the body and may not use `this`.
fn merged_call(
    facts: &UnitFacts<'_>,
    unit: &UnitAst,
    c: &ClassAst,
    m: &MethodAst,
    chains: &mut Chains,
    fuel: &mut Fuel,
) -> Result<(Stmt, Vec<FieldId>), &'static str> {
    let written = written_locals(&m.body.stmts).ok_or("code too deep to search")?;
    let mut merge = MergeCalls {
        facts,
        class: c.ty,
        m,
        written,
        before: Vec::new(),
        ctor: None,
        branches: 0,
    };
    let args = merge.list(&m.body.stmts, 0)?;
    let (kind, ctor) = merge.ctor.ok_or("no constructor call")?;
    let before = std::mem::take(&mut merge.before);
    let stored: Vec<FieldId> = before
        .iter()
        .filter_map(|s| own_store(facts, c.ty, m, s))
        .collect();
    let call = Stmt::CtorCall {
        kind,
        outer: None,
        ctor: Some(ctor),
        args,
        implicit: false,
    };
    // The stores move as they would before a single call.
    let mut probe = m.clone();
    probe.body.stmts = before;
    let moves = !probe.body.stmts.is_empty();
    probe.body.stmts.push(call.clone());
    if moves {
        let p = plan(facts, unit, c, &probe, chains, fuel)?;
        if p.pre.is_some()
            || !p.args.is_empty()
            || p.inline.is_some()
            || p.whole.is_some()
            || !p.shared.is_empty()
        {
            return Err("branched calls after a statement that is no store");
        }
    }
    Ok((call, stored))
}

/// The walk of [`merged_call`].
struct MergeCalls<'a> {
    facts: &'a UnitFacts<'a>,
    class: TypeId,
    m: &'a MethodAst,
    /// The variables the body declares or assigns.
    written: BTreeSet<LocalId>,
    /// The stores the paths make before their calls.
    before: Vec<Stmt>,
    /// The constructor every call calls.
    ctor: Option<(CtorKind, MethodId)>,
    branches: usize,
}

impl MergeCalls<'_> {
    /// The arguments of the call every path through `stmts` makes, conditional on the
    /// tests that choose the path.
    fn list(&mut self, stmts: &[Stmt], depth: usize) -> Result<Vec<Expr>, &'static str> {
        const NONE: &str = "a path completes without a constructor call";
        if depth > MAX_BRANCHES {
            return Err("code too deep to search");
        }
        let calls = |b: &[Stmt]| {
            !walk::find_stmts(b, |s| matches!(s, Stmt::CtorCall { .. }))
                .items
                .is_empty()
        };
        for (i, s) in stmts.iter().enumerate() {
            if matches!(s, Stmt::Comment(_)) {
                continue;
            }
            let rest = stmts.get(i + 1..).unwrap_or_default();
            match s {
                Stmt::CtorCall {
                    kind,
                    outer: None,
                    ctor: Some(ctor),
                    args,
                    ..
                } => {
                    if calls(rest) {
                        return Err("a path makes two constructor calls");
                    }
                    if *self.ctor.get_or_insert((*kind, *ctor)) != (*kind, *ctor) {
                        return Err("branched calls of different constructors");
                    }
                    if !args.iter().all(|a| self.movable(a)) {
                        return Err("a branched call reads a variable or this");
                    }
                    return Ok(args.clone());
                }
                Stmt::Nested(b) if calls(b) => {
                    if calls(rest) {
                        return Err("a path makes two constructor calls");
                    }
                    return self.list(b, depth + 1);
                }
                Stmt::If { cond, then, else_ } if calls(then) || calls(else_) => {
                    self.test(cond)?;
                    let a = self.list(then, depth + 1)?;
                    let b = if calls(else_) {
                        if calls(rest) {
                            return Err("a path makes two constructor calls");
                        }
                        self.list(else_, depth + 1)?
                    } else if else_.is_empty() && !dexrs_ast::can_complete_normally(then) {
                        self.list(rest, depth + 1)?
                    } else {
                        return Err(NONE);
                    };
                    return self.choose(cond, a, b);
                }
                Stmt::Switch { subject, cases } if calls(std::slice::from_ref(s)) => {
                    self.test(subject)?;
                    let mut groups: Vec<(Vec<Expr>, Vec<Expr>)> = Vec::new();
                    let mut other: Option<Vec<Expr>> = None;
                    let mut labels: Vec<Expr> = Vec::new();
                    let mut default = false;
                    for case in cases {
                        for l in &case.labels {
                            let dexrs_ast::CaseLabel::Lit(l) = l else {
                                return Err("branched calls in a switch on an enum");
                            };
                            if matches!(l, dexrs_ast::Literal::Str(_)) {
                                return Err("branched calls in a switch on a string");
                            }
                            labels.push(Expr::lit(l.clone(), subject.ty.clone()));
                        }
                        default |= case.is_default;
                        if case.body.is_empty() {
                            continue;
                        }
                        let args = self.list(&case.body, depth + 1)?;
                        // A body that falls through would call twice.
                        if falls_through(&case.body) {
                            return Err("a path makes two constructor calls");
                        }
                        if std::mem::take(&mut default) {
                            labels.clear();
                            other = Some(args);
                        } else {
                            groups.push((std::mem::take(&mut labels), args));
                        }
                    }
                    let mut out = match other {
                        Some(o) => {
                            if calls(rest) {
                                return Err("a path makes two constructor calls");
                            }
                            o
                        }
                        // Without a default the other values go on after the switch.
                        None if !dexrs_ast::can_complete_normally(std::slice::from_ref(s))
                            || cases.iter().all(|c| {
                                !dexrs_ast::can_complete_normally(&c.body) && !breaks_out(&c.body)
                            }) =>
                        {
                            self.list(rest, depth + 1)?
                        }
                        None => return Err(NONE),
                    };
                    for (labels, args) in groups.into_iter().rev() {
                        let test = labels
                            .into_iter()
                            .map(|l| {
                                Expr::synth(
                                    ExprKind::Binary {
                                        op: dexrs_ast::JBinOp::Eq,
                                        l: Box::new(subject.clone()),
                                        r: Box::new(l),
                                    },
                                    JType::BOOLEAN,
                                )
                            })
                            .reduce(|a, b| {
                                Expr::synth(
                                    ExprKind::Binary {
                                        op: dexrs_ast::JBinOp::CondOr,
                                        l: Box::new(a),
                                        r: Box::new(b),
                                    },
                                    JType::BOOLEAN,
                                )
                            })
                            .ok_or(NONE)?;
                        out = self.choose(&test, args, out)?;
                    }
                    return Ok(out);
                }
                _ if own_store(self.facts, self.class, self.m, s).is_some() => {
                    self.before.push(s.clone());
                }
                _ => return Err("branched calls after a statement that is no store"),
            }
        }
        Err(NONE)
    }

    /// Whether `a`, an argument of a call, reads the same in a call that comes first.
    fn movable(&self, a: &Expr) -> bool {
        let mut ok = !util::expr_uses_this(a);
        let w = walk::for_each_expr_in(a, &mut |x| {
            ok &= match &x.kind {
                ExprKind::Local(l) => !self.written.contains(l),
                ExprKind::Assign { .. } | ExprKind::Lambda { .. } => false,
                ExprKind::Unary { op, .. } => !op.is_increment(),
                _ => true,
            };
        });
        ok && !w.truncated
    }

    /// Accepts `e` as a test that may run again: no effect, on parameters nothing writes.
    fn test(&mut self, e: &Expr) -> Result<(), &'static str> {
        self.branches += 1;
        let pure = util::is_pure_value(self.facts.plan.known(), e) && self.movable(e);
        if self.branches > MAX_BRANCHES || !pure {
            return Err("branched calls behind a test with an effect");
        }
        Ok(())
    }

    /// The arguments `a` where `test` holds and `b` elsewhere.
    fn choose(
        &mut self,
        test: &Expr,
        a: Vec<Expr>,
        b: Vec<Expr>,
    ) -> Result<Vec<Expr>, &'static str> {
        self.branches += 1;
        if a.len() != b.len() || self.branches > MAX_BRANCHES {
            return Err("branched calls of different constructors");
        }
        let ctor = self.ctor.ok_or("no constructor call")?.1;
        let params = util::param_types(self.facts, ctor);
        let known = self.facts.plan.known();
        let boxes = |t: &JType| matches!(t, JType::Class { ty, .. } if known.unbox(*ty).is_some());
        a.into_iter()
            .zip(b)
            .enumerate()
            .map(|(i, (x, y))| {
                if util::same_stmt(&Stmt::Expr(x.clone()), &Stmt::Expr(y.clone())) {
                    return Ok(x);
                }
                let ty = params
                    .get(i)
                    .and_then(|t| util::erased_type(self.facts, *t))
                    .ok_or("a branched call of a constructor of unknown types")?;
                // Both arms convert to the parameter as they did alone: two values of its
                // primitive type, or two references nothing unboxes.
                let fits = if ty.is_primitive() {
                    x.ty == ty && y.ty == ty
                } else {
                    [&x, &y]
                        .iter()
                        .all(|e| !e.ty.is_primitive() && !boxes(&e.ty))
                };
                if !fits {
                    return Err("branched calls with arguments of different types");
                }
                Ok(Expr::synth(
                    ExprKind::Cond {
                        c: Box::new(test.clone()),
                        t: Box::new(x),
                        e: Box::new(y),
                    },
                    ty,
                ))
            })
            .collect()
    }
}

/// Whether `stmts`, the body of a `case`, goes on into the next one: it completes normally
/// other than by its `break`.
fn falls_through(stmts: &[Stmt]) -> bool {
    dexrs_ast::can_complete_normally(stmts)
}

/// Whether `stmts` holds an unlabeled `break`.
fn breaks_out(stmts: &[Stmt]) -> bool {
    !walk::find_stmts(stmts, |s| matches!(s, Stmt::Break(None))).surely_none()
}

/// Whether constructor calls `a` and `b` call the same constructor the same way, with the
/// same literal or variable arguments.
fn same_call(a: &Stmt, b: &Stmt) -> bool {
    let (
        Stmt::CtorCall {
            kind: ka,
            outer: oa,
            ctor: ca,
            args: aa,
            ..
        },
        Stmt::CtorCall {
            kind: kb,
            outer: ob,
            ctor: cb,
            args: ab,
            ..
        },
    ) = (a, b)
    else {
        return false;
    };
    ka == kb
        && oa.is_none()
        && ob.is_none()
        && ca == cb
        && aa.len() == ab.len()
        && aa.iter().zip(ab).all(|(x, y)| match (&x.kind, &y.kind) {
            (ExprKind::Lit(p), ExprKind::Lit(q)) => p == q && x.ty == y.ty,
            (ExprKind::Local(p), ExprKind::Local(q)) => p == q,
            _ => false,
        })
}

/// Whether statement `s` holds a constructor call, a `return`, or (inside a `switch` being
/// followed, `in_switch`) an unlabeled `break`, which [`paths`] must follow.
fn steers(s: &Stmt, in_switch: bool) -> bool {
    let found = walk::find_stmts(std::slice::from_ref(s), |x| {
        matches!(x, Stmt::CtorCall { .. } | Stmt::Return(_))
            || in_switch && matches!(x, Stmt::Break(None))
    });
    !found.items.is_empty() || found.walked.truncated
}

/// How many constructor calls (0 or 1) every path through `stmts` that completes normally
/// has made, starting with `made`: `Ok(None)` when no path completes normally. A `return`
/// must follow exactly one call; a second call on a path, a call or `return` in a loop,
/// `try`, `synchronized` or labeled statement, or paths that join with different counts
/// fail. `breaks` collects the counts of the unlabeled `break`s of the innermost `switch`
/// being followed.
fn paths(
    stmts: &[Stmt],
    mut made: u8,
    mut breaks: Option<&mut Vec<u8>>,
) -> Result<Option<u8>, &'static str> {
    const PATHS: &str = "the paths make different numbers of constructor calls";
    let join = |a: Option<u8>, b: Option<u8>| match (a, b) {
        (Some(x), Some(y)) if x != y => Err(PATHS),
        (Some(x), _) | (None, Some(x)) => Ok(Some(x)),
        (None, None) => Ok(None),
    };
    for s in stmts {
        if !steers(s, breaks.is_some()) {
            if !dexrs_ast::can_complete_normally(std::slice::from_ref(s)) {
                return Ok(None);
            }
            continue;
        }
        match s {
            Stmt::CtorCall { .. } => {
                if made != 0 {
                    return Err("a path makes two constructor calls");
                }
                made = 1;
            }
            Stmt::Return(None) => {
                return if made == 1 { Ok(None) } else { Err(PATHS) };
            }
            Stmt::Break(None) => {
                if let Some(b) = breaks.as_deref_mut() {
                    b.push(made);
                }
                return Ok(None);
            }
            Stmt::Nested(b) => match paths(b, made, breaks.as_deref_mut())? {
                Some(x) => made = x,
                None => return Ok(None),
            },
            Stmt::If { then, else_, .. } => {
                let a = paths(then, made, breaks.as_deref_mut())?;
                let b = paths(else_, made, breaks.as_deref_mut())?;
                match join(a, b)? {
                    Some(x) => made = x,
                    None => return Ok(None),
                }
            }
            Stmt::Switch { cases, .. } => {
                let mut inner: Vec<u8> = Vec::new();
                let mut fall: Option<u8> = None;
                let mut default = false;
                for case in cases {
                    default |= case.is_default;
                    let start = join(fall, Some(made))?.unwrap_or(made);
                    fall = paths(&case.body, start, Some(&mut inner))?;
                }
                let mut out = fall;
                if !default {
                    out = join(out, Some(made))?;
                }
                for b in inner {
                    out = join(out, Some(b))?;
                }
                match out {
                    Some(x) => made = x,
                    None => return Ok(None),
                }
            }
            _ => return Err("a constructor call or return in a loop, try or labeled statement"),
        }
    }
    Ok(Some(made))
}

/// Removes every constructor call from `stmts`, in blocks, `if`s and `switch`es (where
/// [`paths`] allows them).
fn remove_ctor_calls(stmts: &mut Vec<Stmt>) {
    stmts.retain(|s| !matches!(s, Stmt::CtorCall { .. }));
    for s in stmts.iter_mut() {
        match s {
            Stmt::Nested(b) => remove_ctor_calls(b),
            Stmt::If { then, else_, .. } => {
                remove_ctor_calls(then);
                remove_ctor_calls(else_);
            }
            Stmt::Switch { cases, .. } => {
                for c in cases {
                    remove_ctor_calls(&mut c.body);
                }
            }
            _ => {}
        }
    }
}

/// Whether constructor body `stmts` reaches no constructor call on any path: it holds
/// none, no `return`, and cannot complete normally (every path ends in a `throw`, as in
/// R8's `throw null` body of a constructor it proved is never called).
fn never_calls(stmts: &[Stmt]) -> bool {
    let found = walk::find_stmts(stmts, |s| {
        matches!(s, Stmt::CtorCall { .. } | Stmt::Return(_))
    });
    found.surely_none() && !dexrs_ast::can_complete_normally(stmts)
}

/// The constructor call a constructor whose body reaches none gets first.
#[derive(Clone, Debug)]
enum SuperFirst {
    /// An implicit `super()` running this superclass constructor (`None` for
    /// `java.lang.Object`'s when the program names none).
    Implicit(Option<MethodId>),
    /// `super(<cast defaults>)` through this superclass constructor (`None` for a framework
    /// constructor the program does not reference), before a `throw null;` body.
    Defaults(Option<MethodId>, Vec<Expr>),
}

/// Why a constructor reaching no constructor call gets none: no superclass constructor
/// without parameters is accessible.
const NO_PLAIN_SUPER: &str =
    "a constructor without a constructor call, and no superclass constructor without parameters";

/// Why a `throw null` constructor gets no `super(<cast defaults>)`: the program may call it.
const CALLED: &str = "a constructor without a constructor call that the program may call";

/// Why a `throw null` constructor gets no `super(<cast defaults>)`: every superclass
/// constructor it could call declares a checked exception, which it may not.
const ALL_THROW: &str = "a constructor without a constructor call, and every accessible \
     superclass constructor declares a checked exception";

/// Why a pass stops when its fuel ran out.
const BUDGET: &str = "budget";

/// The constructor call a constructor `m` of class `class` (whose body reaches no
/// constructor call) gets first. An implicit `super()`: the body does not use `this`, the
/// superclass has an accessible constructor without parameters, and the chain it runs
/// satisfies condition (i) (program code that only stores parameters or constants, up to
/// `java.lang.Object`, or `java.lang.Object` itself), with no finalizer on any class the
/// object can have; running that chain first is then unobservable (the object stays
/// unreachable, and the body throws as before). Otherwise, for a body that is exactly
/// `throw null;` whose superclass has no accessible constructor without parameters,
/// `super(<cast defaults>)` through the constructor [`stub_super`] chooses.
fn implicit_super(
    facts: &UnitFacts<'_>,
    class: TypeId,
    m: &MethodAst,
    chains: &mut Chains,
    fuel: &mut Fuel,
) -> Result<SuperFirst, &'static str> {
    match plain_super(facts, class, m, chains, fuel) {
        Err(NO_PLAIN_SUPER) if only_throws_null(&m.body.stmts) => {
            if !never_called(facts, m.id) {
                return Err(CALLED);
            }
            stub_super(facts, class, chains, fuel)
        }
        r => r.map(SuperFirst::Implicit),
    }
}

/// Whether the program surely never calls constructor `ctor` (the premise of the `throw
/// null` rule): the reverse index is built and complete, and holds no invoke of it and no
/// method handle naming it.
fn never_called(facts: &UnitFacts<'_>, ctor: MethodId) -> bool {
    let p = facts.program;
    p.has_xrefs()
        && p.xref_stats().is_some_and(|s| s.skipped_definitions == 0)
        && p.xrefs_to_method(ctor).is_empty()
        && p.handle_refs_to_method(ctor).is_empty()
}

/// Whether a `throws` clause listing `throws` names a checked exception class: one that is
/// not surely a `RuntimeException` or an `Error` (an unknown hierarchy counts as checked).
fn declares_checked(facts: &UnitFacts<'_>, throws: &[TypeId]) -> bool {
    let known = facts.plan.known();
    let unchecked = [known.runtime_exception, known.error];
    throws.iter().any(|&t| {
        !unchecked
            .iter()
            .flatten()
            .any(|&u| t == u || facts.program.is_subtype(t, u) == dexrs_model::Subtype::Yes)
    })
}

/// The superclass constructor an implicit `super()` runs, as [`implicit_super`] states its
/// conditions; [`NO_PLAIN_SUPER`] when the superclass has no accessible constructor without
/// parameters.
fn plain_super(
    facts: &UnitFacts<'_>,
    class: TypeId,
    m: &MethodAst,
    chains: &mut Chains,
    fuel: &mut Fuel,
) -> Result<Option<MethodId>, &'static str> {
    const NO_CALL: &str = "constructor without a constructor call";
    if util::stmts_use_this(&m.body.stmts) {
        return Err("a constructor without a constructor call uses this");
    }
    let p = facts.program;
    let symbols = facts.symbols();
    let sup = p.class(class).and_then(|d| d.superclass).ok_or(NO_CALL)?;
    if sup == p.object_type() {
        no_finalizer(facts, class, chains, fuel)?;
        return Ok(symbols.lookup_method_desc("Ljava/lang/Object;-><init>()V"));
    }
    let Some(def) = p.class(sup) else {
        // A framework superclass: only the `throw null` rule can apply, when it has no
        // accessible constructor without parameters.
        let plain = p.framework_methods(sup, "<init>").iter().any(|f| {
            &*f.descriptor == "()V" && (f.decl.access.is_public() || f.decl.access.is_protected())
        });
        return Err(if plain {
            "a constructor without a constructor call of a framework subclass"
        } else {
            NO_PLAIN_SUPER
        });
    };
    let proto = symbols.lookup_proto_desc("()V").ok_or(NO_PLAIN_SUPER)?;
    let ctor = symbols
        .lookup_method(sup, "<init>", proto)
        .filter(|x| p.method_def(*x).is_some())
        .ok_or(NO_PLAIN_SUPER)?;
    let access = util::method_access(facts, ctor).ok_or(NO_CALL)?;
    if accessible_rank(facts, class, sup, def.id, access) > 1 {
        return Err(NO_PLAIN_SUPER);
    }
    chain_pure(facts, ctor, true, chains, fuel)?;
    no_finalizer(facts, class, chains, fuel)?;
    Ok(Some(ctor))
}

/// How accessible a constructor with flags `access` of program class `sup` (id `sup_id`) is
/// from its subclass `class`, as the stub rule of `docs/DECOMPILE.md` §11 ranks it: 0 for a
/// public or protected one, 1 for a package-private one of the same package or a private
/// one of the same unit, 3 for one the subclass cannot call.
fn accessible_rank(
    facts: &UnitFacts<'_>,
    class: TypeId,
    sup: TypeId,
    sup_id: dexrs_model::ClassId,
    access: AccessFlags,
) -> u8 {
    let package = |t: TypeId| util::desc(facts, t).rsplit_once('/').map_or("", |(a, _)| a);
    if access.is_public() || access.is_protected() {
        0
    } else if access.is_private() {
        if facts.in_unit(sup_id) && facts.type_in_unit(class) {
            1
        } else {
            3
        }
    } else if package(sup) == package(class) {
        1
    } else {
        3
    }
}

/// Whether constructor body `stmts` is exactly `throw null;` (comments aside): R8's body of
/// a constructor it proved is never called.
fn only_throws_null(stmts: &[Stmt]) -> bool {
    let mut rest = stmts.iter().filter(|s| !matches!(s, Stmt::Comment(_)));
    matches!(
        (rest.next(), rest.next()),
        (Some(Stmt::Throw(e)), None) if matches!(walk::strip_casts(e).kind, ExprKind::Lit(dexrs_ast::Literal::Null))
    )
}

/// `super(<cast defaults>)` for a `throw null` constructor of class `class`: the
/// accessible superclass constructor the stub rule of `docs/DECOMPILE.md` §11 chooses (rank
/// by [`accessible_rank`], then the fewest parameters, then declaration order; a framework
/// superclass's public and protected constructors in the class set's order) among those
/// declaring no checked exception (a program constructor by the `throws` clause it prints,
/// a framework one by its declaration), with every primitive argument its type's zero
/// (`(byte) 0`, `0L`, `false`, ..) and every reference argument `null`, cast to its
/// parameter's type when another constructor of the superclass has the same number of
/// parameters: the type as the class sees it through its generic superclass
/// ([`seen_ctor_params`]: `Base(T)` of `Sub extends Base<Integer>` takes `(Integer) null`),
/// else the descriptor's erasure. Computed once per class ([`Chains::stubs`]), the
/// superclass constructors and the signatures it reads charged to `fuel`. `Err` when the superclass is an enum or has no accessible
/// constructor the program can name, when every one declares a checked exception, or with
/// [`BUDGET`] when the fuel ran out.
fn stub_super(
    facts: &UnitFacts<'_>,
    class: TypeId,
    chains: &mut Chains,
    fuel: &mut Fuel,
) -> Result<SuperFirst, &'static str> {
    if let Some(r) = chains.stubs.get(&class) {
        return r.clone();
    }
    let p = facts.program;
    let sup = p
        .class(class)
        .and_then(|d| d.superclass)
        .ok_or(NO_PLAIN_SUPER)?;
    let methods = p.class(sup).map_or_else(
        || p.framework_methods(sup, "<init>").len(),
        |d| d.methods.len(),
    );
    if fuel.consume(methods as u64 + 1).is_err() {
        return Err(BUDGET);
    }
    let r = choose_stub_super(facts, class, sup, fuel);
    chains.stubs.insert(class, r.clone());
    r
}

/// A candidate of [`choose_stub_super`]: whether it declares a checked exception, its rank,
/// its parameter count, the constructor and its parameter types (erased).
type StubCandidate = (bool, u8, usize, Option<MethodId>, Vec<JType>);

/// The work one reading of the signatures [`seen_ctor_params`] needs may take at most.
const SEEN_WORK: u64 = 1 << 12;

/// The parameter types of superclass constructor `ctor` as class `class`, a direct
/// subclass of its declaring class, sees them through its generic superclass (JLS §4.5.2:
/// `Base(T)` seen from `Sub extends Base<Integer>` is `Base(Integer)`), from the classes'
/// and the constructor's signatures, read once (their work charged to `fuel`). A type that
/// names a type variable the constructor of `class` cannot name (the superclass
/// constructor's own), or that cannot be written in a cast, is `None`; so is every
/// parameter when the signatures do not say or `fuel` ran out. The caller then uses the
/// descriptor's erasure.
fn seen_ctor_params(
    facts: &UnitFacts<'_>,
    class: TypeId,
    ctor: MethodId,
    fuel: &mut Fuel,
) -> Vec<Option<JType>> {
    let printed = facts.plan.hierarchy().map(|h| &h.decls);
    seen_super_ctor_params(facts.program, printed, class, ctor, fuel)
}

/// The parameter types of superclass constructor `ctor` as class `class`, a direct subclass
/// of the constructor's class, sees them through its generic superclass (JLS §4.5.2:
/// `Base(T extends Number)` seen from `Sub extends Base<Integer>` is `Base(Integer)`), the
/// types the cast default arguments of a `super(..)` call take (`docs/DECOMPILE.md` §8,
/// constructor prologue row, and §11): `super((Integer) null)`, where the erasure
/// `(Number) null` converts to no type argument the class binds and is ambiguous beside a
/// `Base(String)`. Read from the classes' and the constructor's signatures, once, with at
/// most 4,096 units of work charged to `fuel`. A parameter whose type names a type variable
/// the constructor of `class` cannot name (the superclass constructor's own), or that
/// cannot be written in a cast (a wildcard, an intersection), is `None`; every parameter is
/// when the signatures do not say (no signature, a raw superclass) or the work ran out. The
/// caller then casts to the descriptor's erasure. The result is empty or has one entry per
/// parameter.
///
/// `printed` is the plan's table of declarations that print otherwise than their `Signature`
/// says.
///
/// The types are those of `class`'s `Signature`, so they fit only a class that prints its
/// generic header: the caller must cast to the erasure instead when `class` prints raw (an
/// `erase_class` class, or one whose header falls back to its erasure), where a seen type
/// can name a type variable the class no longer declares (`(U) null`) or make the call
/// ambiguous among the raw superclass's constructors (`(Integer) null` beside `Base(Number)`
/// and `Base(Constable)`).
#[must_use]
pub fn seen_super_ctor_params(
    program: &dexrs_model::Program<'_>,
    printed: Option<&dexrs_types::PrintedDecls>,
    class: TypeId,
    ctor: MethodId,
    fuel: &mut Fuel,
) -> Vec<Option<JType>> {
    let mut b = dexrs_types::UnitSignatures::builder(program)
        .with_printed(printed)
        .with_limit(SEEN_WORK.min(fuel.remaining()));
    b.add_class(class);
    b.add_callee(ctor, InvokeKind::Direct);
    let sigs = b.finish_charged(fuel);
    if sigs.budget_exhausted() {
        return Vec::new();
    }
    let Some(g) = sigs.method(ctor) else {
        return Vec::new();
    };
    let Some(args) = sigs.as_super(&sigs.this_type(class), g.declaring) else {
        return Vec::new();
    };
    g.params
        .iter()
        .map(|p| {
            let t = sigs.substitute_class_args(
                p,
                dexrs_types::TypeVarOwner::Class(g.declaring),
                &args,
            )?;
            let j = crate::typing::convert::type_to_jtype(&t, &sigs)?;
            util::writable(&j, true, 0).then_some(j)
        })
        .collect()
}

/// The choice [`stub_super`] makes for class `class` with superclass `sup`.
fn choose_stub_super(
    facts: &UnitFacts<'_>,
    class: TypeId,
    sup: TypeId,
    fuel: &mut Fuel,
) -> Result<SuperFirst, &'static str> {
    let p = facts.program;
    if p.class_decl(sup).is_some_and(|d| d.class_access.is_enum()) {
        return Err(NO_PLAIN_SUPER);
    }
    // The best accessible candidate: (declares a checked exception, rank, parameter count,
    // constructor, parameter types); and every constructor's arity, which decides the casts
    // (javac's overload resolution reads no `throws` clause).
    let mut best: Option<StubCandidate> = None;
    let mut arities: Vec<usize> = Vec::new();
    let mut consider = |throws: bool, rank: u8, id: Option<MethodId>, params: Vec<JType>| {
        if rank > 1 {
            return;
        }
        let key = (throws, rank, params.len());
        if best.as_ref().is_none_or(|b| key < (b.0, b.1, b.2)) {
            best = Some((throws, rank, params.len(), id, params));
        }
    };
    if let Some(def) = p.class(sup) {
        for md in &def.methods {
            if !util::is_ctor(facts, md.id) {
                continue;
            }
            let rank = accessible_rank(facts, class, sup, def.id, md.access);
            let params = util::param_types(facts, md.id)
                .iter()
                .map(|&t| util::erased_type(facts, t))
                .collect::<Option<Vec<_>>>()
                .ok_or(NO_PLAIN_SUPER)?;
            arities.push(params.len());
            let throws = facts
                .plan
                .throws(md.id)
                .is_some_and(|t| declares_checked(facts, &t.printed));
            consider(throws, rank, Some(md.id), params);
        }
        // Those it prints for superclass constructors the program runs on it
        // (`docs/DECOMPILE.md` §9, "Constructors R8 removed").
        for q in facts.plan.passed_ctors(def.id) {
            let params = q
                .params
                .iter()
                .map(|&t| util::erased_type(facts, t))
                .collect::<Option<Vec<_>>>()
                .ok_or(NO_PLAIN_SUPER)?;
            arities.push(params.len());
            let throws = match facts.plan.throws(q.ctor) {
                Some(t) => declares_checked(facts, &t.printed),
                None => util::method_class(facts, q.ctor).is_some_and(|c| {
                    p.framework_methods(c, "<init>")
                        .iter()
                        .any(|f| f.id == Some(q.ctor) && declares_checked(facts, &f.decl.throws))
                }),
            };
            consider(throws, 0, Some(q.ctor), params);
        }
    } else {
        for f in p.framework_methods(sup, "<init>") {
            let a = f.decl.access;
            if !(a.is_public() || a.is_protected()) {
                continue;
            }
            // Every accessible constructor counts for the casts, also one whose parameter
            // types the program cannot name (it cannot be chosen).
            if let Some((ps, _)) = dexrs_ir::split_method_descriptor(&f.descriptor) {
                arities.push(ps.len());
            }
            let Some(params) = descriptor_params(facts, &f.descriptor) else {
                continue;
            };
            consider(declares_checked(facts, &f.decl.throws), 0, f.id, params);
        }
    }
    let (throws, _, n, ctor, params) = best.ok_or(NO_PLAIN_SUPER)?;
    if throws {
        return Err(ALL_THROW);
    }
    let ambiguous = arities.iter().filter(|&&a| a == n).count() > 1;
    // The cast types, as the class sees the constructor's parameters (an erasure would not
    // convert to a type argument the class binds: `(Number) null` for `Base<Integer>`'s
    // `Base(T extends Number)`).
    let seen = match ctor {
        Some(c) if ambiguous && params.iter().any(JType::is_reference) => {
            seen_ctor_params(facts, class, c, fuel)
        }
        _ => Vec::new(),
    };
    let args = params
        .iter()
        .enumerate()
        .map(|(i, t)| {
            if t.is_primitive() {
                crate::expr::util::default_value(t)
            } else if ambiguous {
                let ty = seen
                    .get(i)
                    .cloned()
                    .flatten()
                    .filter(JType::is_reference)
                    .unwrap_or_else(|| t.clone());
                Expr::synth(
                    ExprKind::Cast {
                        ty: ty.clone(),
                        e: Box::new(walk::null_of(JType::Null)),
                    },
                    ty,
                )
            } else {
                walk::null_of(JType::Null)
            }
        })
        .collect();
    Ok(SuperFirst::Defaults(ctor, args))
}

/// The erased parameter types of method descriptor `desc`, `None` when one names a class
/// the program does not intern.
fn descriptor_params(facts: &UnitFacts<'_>, desc: &str) -> Option<Vec<JType>> {
    let (params, _) = dexrs_ir::split_method_descriptor(desc)?;
    params
        .into_iter()
        .map(|d| {
            let elem = d.trim_start_matches('[');
            let dims = d.len().saturating_sub(elem.len());
            let mut t = match elem {
                "Z" => JType::BOOLEAN,
                "B" => JType::BYTE,
                "S" => JType::SHORT,
                "C" => JType::CHAR,
                "I" => JType::INT,
                "J" => JType::LONG,
                "F" => JType::FLOAT,
                "D" => JType::DOUBLE,
                _ => JType::class(facts.symbols().lookup_type(elem)?),
            };
            for _ in 0..dims {
                t = t.array_of();
            }
            Some(t)
        })
        .collect()
}

/// The number of top-level statements before the constructor call of `stmts`, comments
/// aside; `None` without a call.
fn prologue_len(stmts: &[Stmt]) -> Option<usize> {
    let at = util::ctor_call_at(stmts)?;
    Some(
        stmts
            .iter()
            .take(at)
            .filter(|s| !matches!(s, Stmt::Comment(_)))
            .count(),
    )
}

/// How one statement before the call is classified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// (a): a store of a parameter or a constant into a field the class declares.
    Store(FieldId),
    /// (b): a statement that does not use `this`.
    Free,
}

/// Proves the rewrite of constructor `m` of class `c`.
#[allow(
    clippy::too_many_lines,
    reason = "the conditions of the row, in the order the contract states them"
)]
fn plan(
    facts: &UnitFacts<'_>,
    unit: &UnitAst,
    c: &ClassAst,
    m: &MethodAst,
    chains: &mut Chains,
    fuel: &mut Fuel,
) -> Result<Plan, &'static str> {
    let class = c.ty;
    let known = facts.plan.known();
    let stmts = &m.body.stmts;
    let at = util::ctor_call_at(stmts).ok_or("no constructor call")?;
    let Some(Stmt::CtorCall {
        kind,
        outer,
        ctor,
        args,
        ..
    }) = stmts.get(at)
    else {
        return Err("no constructor call");
    };
    let target = (*ctor).ok_or("constructor call of an unknown constructor")?;
    if args.iter().chain(outer.as_ref()).any(util::expr_uses_this) {
        return Err("constructor call arguments use this");
    }
    // An inner class's argument computed from its enclosing instance: in the call.
    if let Some(p) = inline_outer(facts, m, at, args, outer.as_ref()) {
        return Ok(p);
    }
    // The outer-instance fields of a class the plan's inner-class table makes inner and
    // other units create or extend: those units drop the outer argument, so the store is
    // the inner-classes pass's to drop, never to move (once moved, that pass no longer
    // sees the class's outer parameter).
    let table_fields: BTreeSet<FieldId> = facts
        .plan
        .inner(c.id)
        .filter(|d| {
            d.dropped
                .keys()
                .any(|x| !facts.all_refs_in_unit(crate::plan::RefKey::Method(*x)))
        })
        .map(|d| d.fields().collect())
        .unwrap_or_default();
    // Classify the prologue.
    let mut kinds: Vec<(usize, Kind)> = Vec::new();
    for (i, s) in stmts.iter().enumerate().take(at) {
        if matches!(s, Stmt::Comment(_)) {
            continue;
        }
        if let Some(f) = own_store(facts, class, m, s) {
            if table_fields.contains(&f) {
                return Err("a store the plan's inner-class table drops");
            }
            kinds.push((i, Kind::Store(f)));
        } else if !util::stmts_use_this(std::slice::from_ref(s)) {
            kinds.push((i, Kind::Free));
        } else {
            return inline_all(facts, unit, m, at, args, outer.as_ref())
                .ok_or("a statement before the call uses this");
        }
    }
    // A parameter a moved store reads keeps its value up to the new place: nothing between
    // writes it.
    let rest: Vec<Stmt> = stmts
        .get(..at)
        .unwrap_or_default()
        .iter()
        .cloned()
        .chain(args.iter().chain(outer.as_ref()).cloned().map(Stmt::Expr))
        .collect();
    let written = written_locals(&rest).ok_or("code too deep to search")?;
    for (i, k) in &kinds {
        if let Kind::Store(_) = k {
            let read = stmts
                .get(*i)
                .and_then(walk::as_assignment)
                .and_then(|(_, v)| walk::as_local(strip_repairs(v)));
            if read.is_some_and(|l| written.contains(&l)) {
                return Err("a stored parameter is assigned before the call");
            }
        }
    }
    let stores: Vec<FieldId> = kinds
        .iter()
        .filter_map(|(_, k)| match k {
            Kind::Store(f) => Some(*f),
            Kind::Free => None,
        })
        .collect();
    let free: Vec<usize> = kinds
        .iter()
        .filter(|(_, k)| *k == Kind::Free)
        .map(|(i, _)| *i)
        .collect();
    // Condition (i) for the call's chain, (ii) for the class and the chain.
    let pure = chain_pure(facts, target, true, chains, fuel).map(|w| w.fields);
    let pure_ok = match (&pure, kind) {
        (Ok(writes), CtorKind::This) => stores.iter().all(|f| !writes.contains(f)),
        (Ok(_), CtorKind::Super) => true,
        (Err(_), _) => false,
    };
    // After `this(..)` Java takes every blank final field as assigned (JLS §16.9): a store
    // into one cannot follow it.
    if *kind == CtorKind::This
        && stores
            .iter()
            .any(|f| field_access(facts, *f).is_some_and(AccessFlags::is_final))
    {
        return Err("a final field stored before this(..)");
    }
    let (no_ovr, contain) = if *kind == CtorKind::Super && !stores.is_empty() && !pure_ok {
        let o = no_override(facts, class, chains, fuel);
        // The chain's calls on `this` run the bodies it names only when nothing overrides
        // them: read it only then.
        let k = if o.is_ok() {
            contained(facts, target, chains, fuel)
        } else {
            Err(o.err().unwrap_or(OVERRIDES))
        };
        (o, k)
    } else {
        (Err(OVERRIDES), Err(OVERRIDES))
    };
    // Without a framework class set `java.lang.Object`'s methods are unknown, so (ii)'s
    // first half cannot see a `finalize()` override: ask for it directly.
    let unshadowed =
        no_ovr.is_ok() && contain.is_ok() && no_finalizer(facts, class, chains, fuel).is_ok();
    // (iii) a chain that keeps `this` to itself entirely: stores move whatever the class
    // overrides, since nothing the chain runs can reach the object.
    let sealed = if *kind == CtorKind::Super && !stores.is_empty() && !pure_ok && !unshadowed {
        sealed(facts, class, target, chains, fuel)
    } else {
        Err(OVERRIDES)
    };
    // (i) with a pure listed framework constructor ending the chain: what (i) allows, read
    // only once the conditions read without it have failed (their verdicts unchanged).
    let listed_ok = !pure_ok
        && *kind == CtorKind::Super
        && (!(stores.is_empty() || unshadowed || sealed.is_ok()) || !free.is_empty())
        && chain_pure_listed(facts, target, chains, fuel).is_ok();
    let stores_ok = stores.is_empty() || pure_ok || unshadowed || sealed.is_ok() || listed_ok;
    let all: BTreeSet<usize> = kinds.iter().map(|(i, _)| *i).collect();
    if !stores_ok {
        return Err(match pure {
            Err(why) if *kind == CtorKind::Super => match no_ovr {
                Err(o) => {
                    // A chain that keeps `this` to itself failed (iii) for another reason
                    // (a finalizer); otherwise the strict chain's and (ii)'s reasons.
                    let weak = chain_pure(facts, target, false, chains, fuel);
                    if weak.is_ok_and(|w| w.calls.is_empty() && !w.framework_end) {
                        sealed.err().unwrap_or(why)
                    } else {
                        combined(why, o)
                    }
                }
                // (ii)'s first half holds: the chain lets `this` escape, or a finalizer
                // could see the object.
                Ok(()) => contain.err().or(sealed.err()).unwrap_or(why),
            },
            Err(why) => why,
            Ok(_) => "the delegated constructor stores a moved field",
        });
    }
    if free.is_empty() {
        return Ok(Plan {
            method: m.id,
            class,
            moved: all,
            pre: None,
            args: Vec::new(),
            inline: None,
            whole: None,
            shared: BTreeMap::new(),
            what: match (kind, pure_ok) {
                (CtorKind::This, _) => "stores moved after this(..) (pure delegate chain)",
                (CtorKind::Super, true) => "stores moved after the call (pure superclass chain)",
                (CtorKind::Super, false) if unshadowed => {
                    "stores moved after the call (no override)"
                }
                (CtorKind::Super, false) if sealed == Ok(true) => {
                    "stores moved after the call (listed framework constructor keeps this to itself)"
                }
                (CtorKind::Super, false) if sealed.is_err() => {
                    "stores moved after the call (pure superclass chain)"
                }
                (CtorKind::Super, false) => {
                    "stores moved after the call (chain keeps this to itself)"
                }
            },
        });
    }
    // (b) under (i): every free statement after the call. A qualifier's null check runs
    // first, so the statements may follow it only when the first is that same check.
    let free_stmts: Vec<Stmt> = free.iter().filter_map(|i| stmts.get(*i)).cloned().collect();
    let free_writes = written_locals(&free_stmts).ok_or("code too deep to search")?;
    let qualifier_ok = outer.as_ref().is_none_or(|q| {
        walk::as_local(strip_repairs(q)).is_some_and(|l| {
            free_stmts
                .first()
                .is_some_and(|s| super::inner::is_null_check(s, l, facts))
        })
    });
    let args_free = args
        .iter()
        .chain(outer.as_ref())
        .all(|a| util::is_pure_value(known, a) && !reads_any(a, &free_writes));
    if (pure_ok || listed_ok) && args_free && qualifier_ok {
        return Ok(Plan {
            method: m.id,
            class,
            moved: all,
            pre: None,
            args: Vec::new(),
            inline: None,
            whole: None,
            shared: BTreeMap::new(),
            what: if *kind == CtorKind::This {
                "statements moved after this(..) (pure delegate chain)"
            } else {
                "statements moved after the call (pure superclass chain)"
            },
        });
    }
    // One check of a parameter the call passes: wrapped in exact order.
    let pre_err: Option<&'static str> = 'pre: {
        if chains.blocks {
            break 'pre None;
        }
        let [i] = free.as_slice() else {
            break 'pre None;
        };
        let Some((x, object_slot)) = stmts.get(*i).and_then(|s| check_of(facts, m, s)) else {
            break 'pre None;
        };
        if outer.is_some() {
            // The qualifier is evaluated and checked before the arguments.
            break 'pre Some("a check before a qualified superclass call");
        }
        let Some(k) = args
            .iter()
            .position(|a| walk::as_local(strip_repairs(a)) == Some(x))
        else {
            break 'pre Some("a checked parameter the call does not pass");
        };
        if !args.iter().take(k).all(|a| util::is_pure_value(known, a)) {
            break 'pre Some("an argument before the checked one has effects");
        }
        let declared = m.body.local(x).map(|d| &d.ty);
        if declared.is_none_or(|t| !t.is_reference()) {
            break 'pre Some("a check of a primitive parameter");
        }
        // The helper's T takes what the check needs of x.
        let object = facts.program.object_type();
        let bound = match declared {
            _ if object_slot => None,
            Some(t @ JType::Class { ty, .. }) => (*ty != object).then(|| t.raw()),
            _ => break 'pre Some("a check that needs the type of its parameter"),
        };
        let Some(check) = stmts.get(*i) else {
            break 'pre Some("no check");
        };
        let Some(helper) = pre_helper(facts, check, x, bound, m.id) else {
            break 'pre Some("check too deep to copy");
        };
        let helper = match name_helper(facts, c, chains, helper, PRE) {
            Ok(h) => h,
            Err(e) => break 'pre Some(e),
        };
        return Ok(Plan {
            method: m.id,
            class,
            moved: all.into_iter().filter(|j| j != i).collect(),
            pre: Some(Pre {
                stmt: *i,
                arg: k,
                helper,
            }),
            args: Vec::new(),
            inline: None,
            whole: None,
            shared: BTreeMap::new(),
            what: "parameter check wrapped in the call",
        });
    };
    // A this-free prologue that only computes one argument: into a helper.
    let arg_err = if stores.is_empty() && outer.is_none() {
        match arg_plan(facts, unit, c, m, chains, at, &free, args, fuel) {
            Ok(p) => return Ok(p),
            Err(e) => e,
        }
    } else {
        None
    };
    if let Some(e) = pre_err.or(arg_err) {
        return Err(e);
    }
    Err(match (pure_ok, args_free && qualifier_ok) {
        (false, _) => match chain_pure(facts, target, true, chains, fuel) {
            Err(why) => why,
            Ok(_) => "the delegated constructor stores a moved field",
        },
        (true, false) if !qualifier_ok => "statements before a qualified superclass call",
        (true, false) => "the call's arguments depend on the statements before it",
        (true, true) => "statements before the call",
    })
}

/// The plan of constructor `m` (its call at top-level statement `at`, passing `args` with
/// qualifier `outer`) whose prologue is one declaration `T x = e;` of a value that reads an
/// enclosing instance (`Outer.this`, which the inner-classes pass reads the dropped outer
/// parameter as) and otherwise does not use `this`, when `x` is read once, as a whole
/// argument of the call, after arguments free of effects: `e` goes in that argument's
/// place (JLS §8.8.7.1 allows `Outer.this` in the arguments, as the outer parameter it
/// stands for), evaluated at the same point (d8 computes such an argument in statements
/// before the call: the HTTP/2 ping runnable's `super("OkHttp %s ping %08x%08x", new Object[]{g.this.f, ..})`).
fn inline_outer(
    facts: &UnitFacts<'_>,
    m: &MethodAst,
    at: usize,
    args: &[Expr],
    outer: Option<&Expr>,
) -> Option<Plan> {
    let known = facts.plan.known();
    let mut prologue = m
        .body
        .stmts
        .iter()
        .enumerate()
        .take(at)
        .filter(|(_, s)| !matches!(s, Stmt::Comment(_)));
    let (
        i,
        Stmt::Declare {
            local: x,
            init: Some(_),
        },
    ) = prologue.next()?
    else {
        return None;
    };
    if prologue.next().is_some() {
        return None;
    }
    // `this` only as an enclosing instance, at least once.
    let (mut enclosing, mut other, mut local_class) = (false, false, false);
    let w = walk::for_each_node(
        std::slice::from_ref(m.body.stmts.get(i)?),
        &mut |s| local_class |= matches!(s, Stmt::LocalClass(_)),
        &mut |n| match &n.kind {
            ExprKind::OuterThis(_) => enclosing = true,
            _ => other |= util::names_this(n),
        },
    );
    if w.truncated || other || local_class || !enclosing {
        return None;
    }
    let k = args.iter().position(|a| walk::as_local(a) == Some(*x))?;
    if !args
        .iter()
        .take(k)
        .chain(outer)
        .all(|a| util::is_pure_value(known, a))
    {
        return None;
    }
    // `x` is read there alone.
    let mut reads = 0usize;
    let w = walk::for_each_expr(&m.body.stmts, &mut |n| {
        reads += usize::from(walk::as_local(n) == Some(*x));
    });
    if w.truncated || reads != 1 {
        return None;
    }
    Some(Plan {
        method: m.id,
        class: util::method_class(facts, m.id)?,
        moved: BTreeSet::new(),
        pre: None,
        args: Vec::new(),
        inline: Some((i, k)),
        whole: None,
        shared: BTreeMap::new(),
        what: "an argument reading the enclosing instance computed in the call",
    })
}

/// The plan of constructor `m` (its call at top-level statement `at`, passing `args`,
/// without a qualifier `outer`) whose prologue only declares locals the arguments read, one
/// of them creating an anonymous class: each value goes where it is read, when the
/// arguments then do the same things in the same order ([`Decls`]). An anonymous class in
/// the arguments has no enclosing instance (JLS §15.9.2), so its code may not read this
/// class's, nor a local the rewrite removes; javac compiles `super(C.class, new M(A.class)
/// { .. })` to these statements.
fn inline_all(
    facts: &UnitFacts<'_>,
    unit: &UnitAst,
    m: &MethodAst,
    at: usize,
    args: &[Expr],
    outer: Option<&Expr>,
) -> Option<Plan> {
    if outer.is_some() {
        return None;
    }
    let class = util::method_class(facts, m.id)?;
    let prologue = m.body.stmts.get(..at)?;
    let (uses, seen) = walk::local_uses(&m.body);
    if seen.truncated {
        return None;
    }
    let mut declared: Vec<(LocalId, &Expr)> = Vec::new();
    for s in prologue {
        match s {
            Stmt::Comment(_) => {}
            Stmt::Declare {
                local,
                init: Some(e),
            } if util::effectively_final_in(Some(&uses), &m.body, *local) => {
                declared.push((*local, e));
            }
            _ => return None,
        }
    }
    let mut bodies = BTreeSet::new();
    let w = walk::for_each_expr(&m.body.stmts, &mut |e| {
        if let ExprKind::New { body: Some(b), .. } = &e.kind {
            bodies.insert(*b);
        }
    });
    let gone: BTreeSet<LocalId> = declared.iter().map(|(l, _)| *l).collect();
    if w.truncated || !bodies.iter().all(|b| stands_alone(unit, *b, class, &gone)) {
        return None;
    }
    let mut decls = Decls::new(class).with_bodies(bodies);
    for (l, e) in declared {
        decls.declare(facts, l, e).ok()?;
    }
    // The arguments as one expression that evaluates them in order.
    let list = Expr::synth(ExprKind::ArrayLit(args.to_vec()), JType::Null);
    let ExprKind::ArrayLit(args) = decls.take(facts, &list, true).ok()?.kind else {
        return None;
    };
    // Nothing after the call reads a local that went.
    let after = m.body.stmts.get(at + 1..).unwrap_or_default();
    if !util::surely_none(after, |e| {
        walk::as_local(e).is_some_and(|l| gone.contains(&l))
    }) || args.iter().any(|a| {
        let mut named = false;
        let w = walk::for_each_expr_in(a, &mut |x| {
            named |= matches!(
                x.kind,
                ExprKind::This | ExprKind::Super | ExprKind::OuterSuper(_)
            ) || matches!(x.kind, ExprKind::OuterThis(t) if t == class);
        });
        named || w.truncated
    }) {
        return None;
    }
    Some(Plan {
        method: m.id,
        class,
        moved: BTreeSet::new(),
        pre: None,
        args: Vec::new(),
        inline: None,
        whole: Some(args),
        shared: BTreeMap::new(),
        what: "arguments creating anonymous classes computed in the call",
    })
}

/// Whether the code of anonymous class `body` of `unit`, and of the classes its code
/// creates, reads neither the instance of `class` around it nor a captured local of `gone`.
fn stands_alone(
    unit: &UnitAst,
    body: dexrs_model::ClassId,
    class: TypeId,
    gone: &BTreeSet<LocalId>,
) -> bool {
    let mut queue = vec![body];
    let mut seen = BTreeSet::new();
    while let Some(id) = queue.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Some(c) = unit.class(id) else {
            return false;
        };
        let captures = |locals: &[LocalDecl]| {
            locals
                .iter()
                .any(|l| matches!(l.role, LocalRole::Captured(x) if gone.contains(&x)))
        };
        let mut ok = true;
        let mut created: Vec<dexrs_model::ClassId> = Vec::new();
        let mut visit = |e: &Expr| match &e.kind {
            ExprKind::OuterThis(t) | ExprKind::OuterSuper(t) => ok &= *t != class,
            ExprKind::New { body: Some(b), .. } => created.push(*b),
            _ => {}
        };
        let mut walked = true;
        for m in &c.members {
            walked &= match m {
                MemberAst::Method(x) => {
                    !captures(&x.body.locals)
                        && !walk::for_each_expr(&x.body.stmts, &mut visit).truncated
                }
                MemberAst::Synth(x) => {
                    !captures(&x.body.locals)
                        && !walk::for_each_expr(&x.body.stmts, &mut visit).truncated
                }
                MemberAst::Field(f) => {
                    !captures(&f.locals)
                        && f.init
                            .as_ref()
                            .is_none_or(|e| !walk::for_each_expr_in(e, &mut visit).truncated)
                }
                MemberAst::Class(k) => {
                    queue.push(*k);
                    true
                }
            };
        }
        queue.append(&mut created);
        // Classes its methods declare locally are read with them.
        for m in c.methods() {
            for s in walk::find_stmts(&m.body.stmts, |s| matches!(s, Stmt::LocalClass(_))).items {
                if let Stmt::LocalClass(k) = s {
                    queue.push(*k);
                }
            }
        }
        if !ok || !walked {
            return false;
        }
    }
    true
}

/// Proves the `dexrs$arg` form of constructor `m` (its call at top-level statement `at`,
/// unqualified, passing `args`): the prologue, the statements `free` (none a store), only
/// computes the value of argument `k`, the first argument with an effect or reading what the
/// statements write (the first one when none does), every argument before it being free of
/// effects. The statements then move, in order, into a synthesised `private static` helper
/// that takes the constructor parameters they read and returns that argument's value, called
/// in its place: they run at the same point of the evaluation, after the pure arguments
/// before `k`. `Err(None)` when the form does not apply (no argument to compute), else
/// `Err(Some(reason))`.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the form's conditions, in the order the contract states them"
)]
fn arg_plan(
    facts: &UnitFacts<'_>,
    unit: &UnitAst,
    c: &ClassAst,
    m: &MethodAst,
    chains: &mut Chains,
    at: usize,
    free: &[usize],
    args: &[Expr],
    fuel: &mut Fuel,
) -> Result<Plan, Option<&'static str>> {
    let known = facts.plan.known();
    let stmts = &m.body.stmts;
    if args.is_empty() || free.is_empty() {
        return Err(None);
    }
    // Declarations of a value that reads the same anywhere (a literal, a static final field:
    // d8 keeps a Kotlin `INSTANCE` in one register, mobywatel androidx.lifecycle.w0) that
    // only arguments read: the value goes into those arguments.
    let after = stmts.get(at.saturating_add(1)..).unwrap_or_default();
    // Each statement's reads and writes, the arguments' and the statements after the call's
    // reads: walked once, charged to the fuel, and looked up from then on (a prologue can
    // hold tens of thousands of statements).
    let flow = Flow::new(stmts, free, fuel)?;
    let (after_reads, after_nodes) = read_locals(after);
    fuel.consume(after_nodes).map_err(|_| Some("budget"))?;
    let (shared, args_owned) = shared_args(facts, free, stmts, args, &flow, after_reads.as_ref())?;
    let orig: &[Expr] = args;
    let args: &[Expr] = &args_owned;
    let free_owned: Vec<usize> = free
        .iter()
        .copied()
        .filter(|i| !shared.contains_key(i))
        .collect();
    let free: &[usize] = &free_owned;
    let orig_reads = arg_reads(orig).ok_or(Some("code too deep to search"))?;
    if free.is_empty() {
        // Only shared values: each is read where its first reader was.
        return shared_order(known, &shared, &[], &orig_reads, args).map(|()| Plan {
            method: m.id,
            class: c.ty,
            moved: BTreeSet::new(),
            pre: None,
            args: Vec::new(),
            inline: None,
            whole: None,
            shared,
            what: "values read the same anywhere moved into the arguments",
        });
    }
    let written: BTreeSet<LocalId> = free.iter().flat_map(|i| flow.writes(*i)).copied().collect();
    let reads = arg_reads(args).ok_or(Some("code too deep to search"))?;
    // The argument the statements compute.
    let k = args
        .iter()
        .zip(&reads)
        .position(|(a, r)| !util::is_pure_value(known, a) || !r.is_disjoint(&written))
        .unwrap_or(0);
    if args.get(k).is_none() {
        return Err(None);
    }
    let one = !reads
        .iter()
        .enumerate()
        .any(|(j, r)| j != k && !r.is_disjoint(&written));
    // Otherwise consecutive groups, each computing one argument in argument order (Kotlin's
    // `$default` constructors default one parameter after another).
    let groups: Vec<(usize, Vec<usize>)> = if one {
        vec![(k, free.to_vec())]
    } else {
        split_groups(facts, args, &reads, free, stmts, &flow, fuel).map_err(Some)?
    };
    shared_order(known, &shared, &groups, &orig_reads, args)?;
    // What the statements write is gone after the call: the declared variables, and the
    // parameters they assign (`shared_args` kept the shared values read there).
    if after_reads
        .as_ref()
        .is_none_or(|r| !r.is_disjoint(&written))
    {
        return Err(Some("a value computed before the call is used after it"));
    }
    if !chains.blocks
        && facts
            .plan
            .throws(m.id)
            .is_some_and(|t| !t.undeclarable.is_empty())
    {
        return Err(Some(
            "the constructor raises an exception it may not declare",
        ));
    }
    let mut helpers: Vec<ArgHelper> = Vec::with_capacity(groups.len());
    for (k, idx) in &groups {
        if chains.blocks {
            helpers.push(group_block(stmts, *k, idx)?);
            continue;
        }
        helpers.push(group_helper(
            facts, unit, c, m, chains, at, args, *k, idx, fuel,
        )?);
    }
    Ok(Plan {
        method: m.id,
        class: c.ty,
        moved: BTreeSet::new(),
        pre: None,
        args: helpers,
        inline: None,
        whole: None,
        shared,
        what: if groups.len() > 1 {
            "arguments computed in helpers"
        } else {
            "argument computed in a helper"
        },
    })
}

/// What each statement of a prologue reads and writes, from one walk of each: every pass
/// over the statements after it is a lookup, so that the work stays linear in the
/// prologue's length.
struct Flow {
    /// By statement index: the locals the statement reads (any variable it names).
    reads: BTreeMap<usize, BTreeSet<LocalId>>,
    /// By statement index: the locals it declares or assigns.
    writes: BTreeMap<usize, BTreeSet<LocalId>>,
}

/// No locals.
static NO_LOCALS: BTreeSet<LocalId> = BTreeSet::new();

impl Flow {
    /// Walks statements `idx` of `stmts` once each, charging their nodes to `fuel`.
    fn new(stmts: &[Stmt], idx: &[usize], fuel: &mut Fuel) -> Result<Self, Option<&'static str>> {
        let mut out = Self {
            reads: BTreeMap::new(),
            writes: BTreeMap::new(),
        };
        for i in idx {
            let one = stmts.get(*i).map(std::slice::from_ref).unwrap_or_default();
            let (reads, nodes) = read_locals(one);
            let reads = reads.ok_or(Some("code too deep to search"))?;
            let writes = written_locals(one).ok_or(Some("code too deep to search"))?;
            fuel.consume(nodes).map_err(|_| Some("budget"))?;
            out.reads.insert(*i, reads);
            out.writes.insert(*i, writes);
        }
        Ok(out)
    }

    /// The locals statement `i` reads.
    fn reads(&self, i: usize) -> &BTreeSet<LocalId> {
        self.reads.get(&i).unwrap_or(&NO_LOCALS)
    }

    /// The locals statement `i` declares or assigns.
    fn writes(&self, i: usize) -> &BTreeSet<LocalId> {
        self.writes.get(&i).unwrap_or(&NO_LOCALS)
    }

    /// The number of entries of the statements `idx`, what an indexed pass over them costs.
    fn size(&self, idx: &[usize]) -> u64 {
        idx.iter()
            .map(|i| self.reads(*i).len() + self.writes(*i).len() + 1)
            .fold(0u64, |a, n| a.saturating_add(n as u64))
    }
}

/// The locals statements `stmts` name (`None` when the walk could not see all of them), with
/// the nodes walked.
fn read_locals(stmts: &[Stmt]) -> (Option<BTreeSet<LocalId>>, u64) {
    let mut out = BTreeSet::new();
    let w = walk::for_each_node(stmts, &mut |_| {}, &mut |x| {
        if let Some(l) = walk::as_local(x) {
            out.insert(l);
        }
    });
    let nodes = (w.nodes as u64).saturating_add(1);
    ((!w.truncated).then_some(out), nodes)
}

/// The locals each of `args` names; `None` when a walk could not see all of them.
fn arg_reads(args: &[Expr]) -> Option<Vec<BTreeSet<LocalId>>> {
    args.iter()
        .map(|a| {
            let mut out = BTreeSet::new();
            let w = walk::for_each_expr_in(a, &mut |x| {
                if let Some(l) = walk::as_local(x) {
                    out.insert(l);
                }
            });
            (!w.truncated).then_some(out)
        })
        .collect()
}

/// The prologue declarations among `free` whose value reads the same anywhere
/// ([`shared_value`]) and that only the call's arguments `args` read (no other statement
/// reads or writes the variable, before the call or after it: `after_reads`, `None` when
/// unknown), by statement index with the variable and the value; and the arguments with
/// those values in place of the variables.
#[allow(
    clippy::type_complexity,
    reason = "the declarations and the arguments they change"
)]
fn shared_args(
    facts: &UnitFacts<'_>,
    free: &[usize],
    stmts: &[Stmt],
    args: &[Expr],
    flow: &Flow,
    after_reads: Option<&BTreeSet<LocalId>>,
) -> Result<(BTreeMap<usize, (LocalId, Expr)>, Vec<Expr>), Option<&'static str>> {
    // How many statements name each variable.
    let mut touched: BTreeMap<LocalId, usize> = BTreeMap::new();
    for i in free {
        for l in flow.reads(*i).union(flow.writes(*i)) {
            *touched.entry(*l).or_default() += 1;
        }
    }
    let reads = arg_reads(args).ok_or(Some("code too deep to search"))?;
    let mut shared: BTreeMap<usize, (LocalId, Expr)> = BTreeMap::new();
    for i in free {
        let Some(
            s @ Stmt::Declare {
                local,
                init: Some(e),
            },
        ) = stmts.get(*i)
        else {
            continue;
        };
        if !shared_value(facts, s) {
            continue;
        }
        let by_args = reads.iter().any(|r| r.contains(local));
        // The declaration itself names it once.
        let by_stmts = touched.get(local).copied().unwrap_or(0) > 1;
        let after = after_reads.is_none_or(|r| r.contains(local));
        if by_args && !by_stmts && !after {
            shared.insert(*i, (*local, e.clone()));
        }
    }
    let subst: BTreeMap<LocalId, Expr> = shared.values().cloned().collect();
    let mut out = args.to_vec();
    for a in &mut out {
        if !util::subst_locals_expr(a, &subst) {
            return Err(Some("code too deep to search"));
        }
    }
    Ok((shared, out))
}

/// Whether the values `shared` moves into the call's arguments (the original arguments
/// read `orig_reads`; `args` once the values are in place) are read first where they were:
/// every statement before a declaration runs before the first argument reading its
/// variable (the statements of the groups `groups` of the arguments up to that one, in
/// their helpers), every statement after it later, and the arguments before that one are
/// free of effects (they ran after the value was read). Each value is checked against
/// bounds of the groups computed once.
fn shared_order(
    known: &crate::plan::KnownTypes,
    shared: &BTreeMap<usize, (LocalId, Expr)>,
    groups: &[(usize, Vec<usize>)],
    orig_reads: &[BTreeSet<LocalId>],
    args: &[Expr],
) -> Result<(), Option<&'static str>> {
    const ORDER: &str = "a value read the same anywhere would be read out of order";
    if shared.is_empty() {
        return Ok(());
    }
    // The first argument reading each variable.
    let mut first_reader: BTreeMap<LocalId, usize> = BTreeMap::new();
    for (k, r) in orig_reads.iter().enumerate() {
        for l in r {
            first_reader.entry(*l).or_insert(k);
        }
    }
    // Groups in argument order: the largest statement of those up to each one, the
    // smallest of those from each one on.
    let mut order: Vec<(usize, usize, usize)> = groups
        .iter()
        .map(|(k, idx)| {
            let lo = idx.iter().copied().min().unwrap_or(usize::MAX);
            let hi = idx.iter().copied().max().unwrap_or(0);
            (*k, lo, hi)
        })
        .collect();
    order.sort_unstable();
    let mut max_upto: Vec<usize> = Vec::with_capacity(order.len());
    let mut hi = 0usize;
    for (_, _, h) in &order {
        hi = hi.max(*h);
        max_upto.push(hi);
    }
    let mut min_from: Vec<usize> = vec![usize::MAX; order.len()];
    let mut lo = usize::MAX;
    for (j, (_, l, _)) in order.iter().enumerate().rev() {
        lo = lo.min(*l);
        if let Some(x) = min_from.get_mut(j) {
            *x = lo;
        }
    }
    let impure = args
        .iter()
        .position(|a| !util::is_pure_value(known, a))
        .unwrap_or(args.len());
    for (si, (l, _)) in shared {
        let r = *first_reader.get(l).ok_or(Some(ORDER))?;
        // Groups of the arguments up to r: order[..cut]; after it: order[cut..].
        let cut = order.partition_point(|(k, _, _)| *k <= r);
        let before_ok = cut == 0 || max_upto.get(cut - 1).is_some_and(|h| h < si);
        let after_ok = min_from.get(cut).is_none_or(|l| l > si);
        if !before_ok || !after_ok || impure < r {
            return Err(Some(ORDER));
        }
    }
    Ok(())
}

/// Why [`split_groups`] refuses a prologue.
const MANY_ARGUMENTS: &str = "statements before the call compute more than one argument";

/// The prologue statements `free` of a constructor whose call passes `args` (which read
/// `reads`), split into consecutive groups each computing one argument, when they split so.
/// Statements join a group when one reads what another writes (directly or through others
/// of the group), and the group computes the argument that reads what its statements write;
/// a group no argument reads (statements run for their effects alone) joins the group before
/// it, or the first one. Every group computes one argument, the groups follow each other in
/// argument order, every argument without a group is free of effects, and so is the
/// argument of every group but the last (it is evaluated, in its helper, before the later
/// groups run). Then each group runs, in its helper, at its argument's place in the
/// left-to-right evaluation, in the order the statements ran. `Err` otherwise, with why.
///
/// A declaration of a literal or of a read of a static final field ([`shared_value`]: d8
/// keeps a Kotlin `INSTANCE` or a constant in one register for several computations,
/// mobywatel androidx.lifecycle.w0.<init>(y0)) joins no group by itself: it is copied into
/// every group whose statements read it, when no argument reads it directly and its first
/// copy runs where it ran (every statement before it in an earlier group or before it in
/// that group, every statement after it later). The later copies read the same value again:
/// a literal, or a final static field of a class the first copy initialised.
///
/// Every step is a lookup in indexes built once from `flow` (the statements' reads and
/// writes), charged to `fuel`: no pair of statements is compared.
fn split_groups(
    facts: &UnitFacts<'_>,
    args: &[Expr],
    reads: &[BTreeSet<LocalId>],
    free: &[usize],
    stmts: &[Stmt],
    flow: &Flow,
    fuel: &mut Fuel,
) -> Result<Vec<(usize, Vec<usize>)>, &'static str> {
    let known = facts.plan.known();
    let n = free.len();
    fuel.consume(flow.size(free).saturating_mul(2))
        .map_err(|_| "budget")?;
    let at = |i: usize| free.get(i).copied().ok_or(MANY_ARGUMENTS);
    // The statements reading each variable, and the arguments reading it.
    let mut readers: BTreeMap<LocalId, Vec<usize>> = BTreeMap::new();
    for (i, x) in free.iter().enumerate() {
        for l in flow.reads(*x) {
            readers.entry(*l).or_default().push(i);
        }
    }
    let mut arg_readers: BTreeMap<LocalId, BTreeSet<usize>> = BTreeMap::new();
    for (k, r) in reads.iter().enumerate() {
        for l in r {
            arg_readers.entry(*l).or_default().insert(k);
        }
    }
    // The shared values: read by another statement, by no argument.
    let mut shared: Vec<bool> = Vec::with_capacity(n);
    for (i, x) in free.iter().enumerate() {
        let w = flow.writes(*x);
        let s = stmts.get(*x).is_some_and(|s| shared_value(facts, s))
            && !w.iter().any(|l| arg_readers.contains_key(l))
            && w.iter()
                .any(|l| readers.get(l).is_some_and(|rs| rs.iter().any(|j| *j != i)));
        shared.push(s);
    }
    let is_shared = |i: usize| shared.get(i).copied().unwrap_or(false);
    // Union-find over the other statements: a statement joins every earlier one whose
    // writes it reads. Per variable, the earlier writers not yet joined to a reader wait;
    // a reader joins them and the set of those joined before, which then stands for all.
    let mut parent: Vec<usize> = (0..n).collect();
    let mut waiting: BTreeMap<LocalId, Vec<usize>> = BTreeMap::new();
    let mut joined: BTreeMap<LocalId, usize> = BTreeMap::new();
    for (j, x) in free.iter().enumerate() {
        if is_shared(j) {
            continue;
        }
        for l in flow.reads(*x) {
            let mut any = false;
            if let Some(ws) = waiting.remove(l) {
                for i in ws {
                    union(&mut parent, i, j);
                    any = true;
                }
            }
            if let Some(r) = joined.get(l).copied() {
                union(&mut parent, r, j);
                any = true;
            }
            if any {
                joined.insert(*l, j);
            }
        }
        for l in flow.writes(*x) {
            waiting.entry(*l).or_default().push(j);
        }
    }
    // The argument each group computes.
    let mut computes: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for (i, x) in free.iter().enumerate() {
        if is_shared(i) {
            continue;
        }
        let r = root(&mut parent, i);
        let ks = computes.entry(r).or_default();
        for l in flow.writes(*x) {
            if let Some(a) = arg_readers.get(l) {
                ks.extend(a.iter().copied());
            }
        }
    }
    let mut owner: Vec<Option<usize>> = Vec::with_capacity(n);
    for i in 0..n {
        if is_shared(i) {
            owner.push(None);
            continue;
        }
        let r = root(&mut parent, i);
        let ks = computes.get(&r).ok_or(MANY_ARGUMENTS)?;
        if ks.len() > 1 {
            return Err(MANY_ARGUMENTS);
        }
        owner.push(ks.iter().next().copied());
    }
    // Statements of no argument join the group before them (the first group when none is).
    let first = owner
        .iter()
        .flatten()
        .next()
        .copied()
        .ok_or(MANY_ARGUMENTS)?;
    let mut prev = first;
    let mut own: Vec<Option<usize>> = Vec::with_capacity(n);
    for (i, o) in owner.iter().enumerate() {
        if is_shared(i) {
            own.push(None);
            continue;
        }
        let k = o.unwrap_or(prev);
        prev = k;
        own.push(Some(k));
    }
    let placed: Vec<usize> = own.iter().flatten().copied().collect();
    if placed.windows(2).any(|w| matches!(w, [a, b] if a > b)) {
        return Err(MANY_ARGUMENTS);
    }
    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    // The group of each statement, by statement index.
    let mut group_of: BTreeMap<usize, usize> = BTreeMap::new();
    for (i, k) in own.iter().enumerate() {
        let Some(k) = k else {
            continue;
        };
        let x = at(i)?;
        match groups.last_mut() {
            Some((g, idx)) if g == k => idx.push(x),
            _ => groups.push((*k, vec![x])),
        }
        group_of.insert(x, groups.len().saturating_sub(1));
    }
    // Each shared value into every group that reads it, its first copy in place: every
    // statement of an earlier group runs before it (the largest statement of the groups up
    // to each one), every one of a later group after it (the smallest from each one on). A
    // copy made into a later group comes before every later shared value, so it fails
    // those whose first reader is an earlier group: recorded as the last group a copy went
    // into. Copies join their groups once all are known.
    let mut max_upto: Vec<usize> = Vec::with_capacity(groups.len());
    let mut hi = 0usize;
    for (_, idx) in &groups {
        hi = hi.max(idx.iter().copied().max().unwrap_or(0));
        max_upto.push(hi);
    }
    let mut min_from: Vec<usize> = vec![usize::MAX; groups.len()];
    let mut lo = usize::MAX;
    for (g, (_, idx)) in groups.iter().enumerate().rev() {
        lo = lo.min(idx.iter().copied().min().unwrap_or(usize::MAX));
        if let Some(x) = min_from.get_mut(g) {
            *x = lo;
        }
    }
    let mut copies: Vec<Vec<usize>> = vec![Vec::new(); groups.len()];
    let mut last_copy: Option<usize> = None;
    for (i, sh) in shared.iter().enumerate() {
        if !*sh {
            continue;
        }
        let x = at(i)?;
        let mut into: BTreeSet<usize> = BTreeSet::new();
        for l in flow.writes(x) {
            for j in readers.get(l).map_or(&[][..], Vec::as_slice) {
                if let Some(g) = free.get(*j).and_then(|y| group_of.get(y)) {
                    into.insert(*g);
                }
            }
        }
        let first = *into.first().ok_or(MANY_ARGUMENTS)?;
        let before_ok = first == 0 || max_upto.get(first - 1).is_some_and(|h| *h < x);
        let after_ok =
            min_from.get(first + 1).is_none_or(|l| *l > x) && last_copy.is_none_or(|g| g <= first);
        if !before_ok || !after_ok {
            return Err(MANY_ARGUMENTS);
        }
        for g in &into {
            if let Some(c) = copies.get_mut(*g) {
                c.push(x);
            }
        }
        last_copy = into.last().copied().max(last_copy);
    }
    for ((_, idx), c) in groups.iter_mut().zip(copies) {
        if !c.is_empty() {
            idx.extend(c);
            idx.sort_unstable();
        }
    }
    let last = groups.last().map(|g| g.0).ok_or(MANY_ARGUMENTS)?;
    let ok = args
        .iter()
        .enumerate()
        .all(|(k, a)| k == last || util::is_pure_value(known, a));
    if groups.len() > 1 && ok {
        Ok(groups)
    } else {
        Err(MANY_ARGUMENTS)
    }
}

/// Whether statement `s` declares a value that reads the same wherever it is copied: a
/// literal, or a read of a static final field (of the program or the framework; written
/// only by its class's initialiser, which the first read runs).
fn shared_value(facts: &UnitFacts<'_>, s: &Stmt) -> bool {
    let Stmt::Declare { init: Some(e), .. } = s else {
        return false;
    };
    match &strip_repairs(e).kind {
        // A Kotlin object is the static final field that holds it.
        ExprKind::Lit(_) | ExprKind::ObjectRef(_) => true,
        ExprKind::Field { obj: None, field } => facts
            .program
            .field_decl(*field)
            .is_some_and(|d| d.access.is_static() && d.access.is_final()),
        _ => false,
    }
}

/// The representative of `i`'s set in union-find array `parent`, halving the path walked
/// (bounded by its length).
fn root(parent: &mut [usize], mut i: usize) -> usize {
    for _ in 0..parent.len() {
        let p = parent.get(i).copied().unwrap_or(i);
        if p == i {
            break;
        }
        let gp = parent.get(p).copied().unwrap_or(p);
        if let Some(x) = parent.get_mut(i) {
            *x = gp;
        }
        i = gp;
    }
    i
}

/// Joins the sets of `i` and `j` in union-find array `parent`.
fn union(parent: &mut [usize], i: usize, j: usize) {
    let (a, b) = (root(parent, i), root(parent, j));
    if a != b {
        if let Some(x) = parent.get_mut(b) {
            *x = a;
        }
    }
}

/// The `dexrs$arg` helper of one group: the statements `idx` of constructor `m`, then
/// `return args[k];`, taking the constructor parameters they use.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the form's conditions, in the order the contract states them"
)]
fn group_helper(
    facts: &UnitFacts<'_>,
    unit: &UnitAst,
    c: &ClassAst,
    m: &MethodAst,
    chains: &mut Chains,
    at: usize,
    args: &[Expr],
    k: usize,
    idx: &[usize],
    fuel: &mut Fuel,
) -> Result<ArgHelper, Option<&'static str>> {
    let stmts = &m.body.stmts;
    let prologue: Vec<Stmt> = idx.iter().filter_map(|i| stmts.get(*i)).cloned().collect();
    let written = written_locals(&prologue).ok_or(Some("code too deep to search"))?;
    let Some(value) = args.get(k) else {
        return Err(None);
    };
    // The helper's code: the statements, then `return value;`.
    let mut code = prologue;
    code.push(Stmt::Return(Some(value.clone())));
    let mut bad_stmt: Option<&'static str> = None;
    let mut bad_expr: Option<&'static str> = None;
    let mut bound: BTreeSet<LocalId> = BTreeSet::new();
    let mut lambda_params: BTreeSet<LocalId> = BTreeSet::new();
    let mut read: BTreeSet<LocalId> = BTreeSet::new();
    let mut returns = 0usize;
    let w = walk::for_each_node(
        &code,
        &mut |st| match st {
            Stmt::Declare { local, .. } => {
                bound.insert(*local);
            }
            Stmt::ForEach { var, .. } => {
                bound.insert(*var);
            }
            Stmt::Try {
                resources, catches, ..
            } => {
                bound.extend(resources.iter().map(|r| r.local));
                bound.extend(catches.iter().map(|c| c.param));
            }
            Stmt::Return(_) => {
                // Only the helper's own last statement returns (lambda bodies' returns are
                // expressions' statements, visited too: they count as well, which refuses
                // a block lambda, conservatively).
                returns += 1;
            }
            Stmt::LocalClass(_) => {
                bad_stmt.get_or_insert("a local class before the call");
            }
            _ => {}
        },
        &mut |e| match &e.kind {
            ExprKind::Local(l) => {
                read.insert(*l);
            }
            ExprKind::Lambda { params, .. } => lambda_params.extend(params.iter().copied()),
            ExprKind::Cast { ty, .. }
            | ExprKind::InstanceOf { ty, .. }
            | ExprKind::New { ty, .. }
            | ExprKind::NewArray { ty, .. }
            | ExprKind::ClassLit(ty)
                if mentions_vars(ty, 0) =>
            {
                bad_expr.get_or_insert("a type variable in the statements before the call");
            }
            ExprKind::Call { type_args, .. }
            | ExprKind::SynthCall { type_args, .. }
            | ExprKind::ExternCall { type_args, .. }
            | ExprKind::MethodRef { type_args, .. }
                if type_args.iter().any(|t| mentions_vars(t, 0)) =>
            {
                bad_expr.get_or_insert("a type variable in the statements before the call");
            }
            _ => {}
        },
    );
    if w.truncated {
        return Err(Some("code too deep to search"));
    }
    if returns > 1 {
        return Err(Some("a return before the call"));
    }
    if let Some(why) = bad_stmt.or(bad_expr) {
        return Err(Some(why));
    }
    bound.extend(lambda_params);
    if fuel.consume(w.nodes as u64 + 1).is_err() {
        return Err(Some("budget"));
    }
    // The constructor parameters the code uses, in order; every other variable it uses is
    // its own.
    let params: Vec<LocalId> = m
        .params
        .iter()
        .map(|p| p.local)
        .filter(|l| read.contains(l) || written.contains(l))
        .collect();
    if read
        .iter()
        .chain(&bound)
        .any(|l| !params.contains(l) && !bound.contains(l))
    {
        return Err(Some(
            "the statements before the call read a variable they do not declare",
        ));
    }
    if bound.iter().any(|l| params.contains(l)) {
        return Err(Some("the statements before the call redeclare a parameter"));
    }
    // Types: a static helper names no type variable of the class or the constructor. A
    // parameter takes its declared type, erased when it names one (the constructor passes
    // it, a subtype of the erasure); the result takes the argument's type, else the called
    // constructor's parameter type, else its descriptor's.
    let scope = crate::Scope::for_method(facts, unit, c, m);
    let typer = crate::typing::Typer::new(&scope, fuel.remaining().min(1 << 20));
    let mut param_types: Vec<(LocalId, JType)> = Vec::with_capacity(params.len());
    for l in &params {
        let ty = m
            .body
            .local(*l)
            .map(|d| d.ty.clone())
            .ok_or(Some("no parameter"))?;
        let ty = if mentions_vars(&ty, 0) {
            typer.erasure(&ty)
        } else {
            ty
        };
        if mentions_vars(&ty, 0) || !denotable(&ty, 0) {
            return Err(Some("a parameter type the helper cannot name"));
        }
        param_types.push((*l, ty));
    }
    for l in &bound {
        let d = m.body.local(*l).ok_or(Some("no variable"))?;
        if mentions_vars(&d.ty, 0) || !matches!(d.role, LocalRole::Var | LocalRole::Param) {
            return Err(Some("a variable type the helper cannot name"));
        }
    }
    let usable = |t: &JType| !mentions_vars(t, 0) && denotable(t, 0) && !t.is_void();
    let own = typer.ty(value);
    let ret = if own.sure && usable(&own.ty) && !matches!(own.ty, JType::Null) {
        Some(own.ty)
    } else {
        None
    };
    let ret = ret.or_else(|| {
        let Some(Stmt::CtorCall {
            kind,
            ctor: Some(t),
            ..
        }) = stmts.get(at)
        else {
            return None;
        };
        let recv = match kind {
            CtorKind::Super => typer.super_type(c.ty),
            CtorKind::This => Some(typer.this_type(c.ty)),
        }
        .map(crate::typing::Typed::sure);
        let (ps, _) = typer.params_of(*t, InvokeKind::Direct, recv.as_ref(), &[], args)?;
        ps.get(k)
            .filter(|p| p.sure && usable(&p.ty))
            .map(|p| p.ty.clone())
    });
    let ret = ret.or_else(|| {
        let Some(Stmt::CtorCall { ctor: Some(t), .. }) = stmts.get(at) else {
            return None;
        };
        let d = util::param_types(facts, *t).get(k).copied()?;
        let ty = dexrs_types::Type::of_descriptor(facts.symbols(), d)?;
        crate::typing::type_to_jtype(&ty, facts.sigs)
    });
    if typer.settle(fuel).is_err() {
        return Err(Some("budget"));
    }
    let ret = ret.ok_or(Some("an argument type the helper cannot name"))?;
    // The helper.
    let mut h = SynthMethodAst::new(
        ARG.into(),
        MemberKey::Method(m.id),
        AccessFlags(AccessFlags::PRIVATE.0 | AccessFlags::STATIC.0),
        ret,
    );
    h.throws = facts
        .plan
        .throws(m.id)
        .map(|t| t.printed.iter().map(|x| JType::class(*x)).collect())
        .unwrap_or_default();
    let mut map: BTreeMap<LocalId, LocalId> = BTreeMap::new();
    for (l, ty) in &param_types {
        let mut d = m.body.local(*l).cloned().ok_or(Some("no parameter"))?;
        d.ty = ty.clone();
        d.role = LocalRole::Param;
        d.values.clear();
        let n = h.body.add_local(d).ok_or(Some("too many variables"))?;
        h.params.push(JParam {
            local: n,
            annotations: Vec::new(),
        });
        map.insert(*l, n);
    }
    for l in &bound {
        let mut d = m.body.local(*l).cloned().ok_or(Some("no variable"))?;
        d.values.clear();
        let n = h.body.add_local(d).ok_or(Some("too many variables"))?;
        map.insert(*l, n);
    }
    if !util::renumber(&mut code, &map, 0) {
        return Err(Some("code too deep to search"));
    }
    h.body.stmts = code;
    let helper = name_helper(facts, c, chains, h, ARG).map_err(Some)?;
    Ok(ArgHelper {
        stmts: idx.iter().copied().collect(),
        arg: k,
        params: param_types,
        helper: Some(helper),
    })
}

/// One group in Kotlin's form: the statements `idx` go into a block in argument `k`'s place.
/// A `return` or a jump would leave the block, and a local class or a `try` before the call
/// is left alone (kotlinc spills the uninitialised object around a `try` in an argument).
fn group_block(stmts: &[Stmt], k: usize, idx: &[usize]) -> Result<ArgHelper, Option<&'static str>> {
    for s in idx.iter().filter_map(|i| stmts.get(*i)) {
        let bad = walk::find_stmts(std::slice::from_ref(s), |s| {
            matches!(
                s,
                Stmt::Return(_)
                    | Stmt::LocalClass(_)
                    | Stmt::Try { .. }
                    | Stmt::Synchronized { .. }
            )
        });
        if !bad.surely_none() {
            return Err(Some(
                "a return, try or local class in the statements before the call",
            ));
        }
    }
    Ok(ArgHelper {
        stmts: idx.iter().copied().collect(),
        arg: k,
        params: Vec::new(),
        helper: None,
    })
}

/// Whether `t` names a type variable (of a class, a method or a synthesised method).
fn mentions_vars(t: &JType, depth: usize) -> bool {
    if depth > walk::WALK_DEPTH {
        return true;
    }
    match t {
        JType::Prim(_) | JType::Null => false,
        JType::TypeVar { .. } => true,
        JType::Array(c) => mentions_vars(c, depth + 1),
        JType::Class { args, outer, .. } => {
            outer
                .as_deref()
                .is_some_and(|o| mentions_vars(o, depth + 1))
                || args
                    .iter()
                    .any(|a| a.ty().is_some_and(|x| mentions_vars(x, depth + 1)))
        }
        JType::Wildcard(a) => a.ty().is_some_and(|x| mentions_vars(x, depth + 1)),
        JType::Intersection(parts) => parts.iter().any(|p| mentions_vars(p, depth + 1)),
    }
}

/// Whether `t` can be written in a declaration: no captured wildcard, `null` or
/// intersection in it.
fn denotable(t: &JType, depth: usize) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    match t {
        JType::Prim(_) | JType::TypeVar { .. } => true,
        JType::Array(c) => denotable(c, depth + 1),
        JType::Class { args, outer, .. } => {
            outer.as_deref().is_none_or(|o| denotable(o, depth + 1))
                && args
                    .iter()
                    .all(|a| a.ty().is_none_or(|x| denotable(x, depth + 1)))
        }
        JType::Wildcard(_) | JType::Null | JType::Intersection(_) => false,
    }
}

/// The reason a store stays: why the chain is not pure (`why`) together with why the
/// class does not escape condition (ii) (`other`), as the reports group them.
fn combined(why: &'static str, other: &'static str) -> &'static str {
    match (why, other) {
        (_, UNKNOWN_SUPERTYPE) => UNKNOWN_SUPERTYPE,
        ("a framework constructor in the superclass chain", OVERRIDES) => {
            "framework superclass constructor, and the class overrides a supertype's method"
        }
        ("a superclass constructor calls a method", OVERRIDES) => {
            "superclass constructor calls a method, and the class overrides a supertype's method"
        }
        ("a superclass constructor calls a method on this", OVERRIDES) => {
            "superclass constructor calls a method on this, and the class overrides a supertype's method"
        }
        (
            "a superclass constructor computes a value"
            | "a superclass constructor computes an argument"
            | "a superclass constructor stores a computed value",
            OVERRIDES,
        ) => {
            "superclass constructor computes a value, and the class overrides a supertype's method"
        }
        ("a superclass constructor branches or throws", OVERRIDES) => {
            "superclass constructor branches, and the class overrides a supertype's method"
        }
        _ => why,
    }
}

/// The access flags of field `f`'s definition.
fn field_access(facts: &UnitFacts<'_>, f: FieldId) -> Option<AccessFlags> {
    let (def, i) = facts.program.field_def(f)?;
    def.fields.get(i).map(|d| d.access)
}

/// The field of `this.f = v;` when `f` is an instance field class `class` declares and
/// `v` is a parameter of `m` or a constant (casts that only repair the static type aside).
fn own_store(facts: &UnitFacts<'_>, class: TypeId, m: &MethodAst, s: &Stmt) -> Option<FieldId> {
    let (t, v) = walk::as_assignment(s)?;
    let f = util::this_field(t)?;
    if util::field_class(facts, f) != Some(class) {
        return None;
    }
    let (def, i) = facts.program.field_def(f)?;
    if def.ty != class || def.fields.get(i).is_none_or(|d| d.access.is_static()) {
        return None;
    }
    let v = strip_repairs(v);
    let ok = match &v.kind {
        ExprKind::Lit(_) => true,
        ExprKind::Local(l) => util::param_index(m, *l).is_some(),
        _ => false,
    };
    ok.then_some(f)
}

/// The locals `stmts` declare or assign (an increment included); `None` when the walk could
/// not see all of them.
fn written_locals(stmts: &[Stmt]) -> Option<BTreeSet<LocalId>> {
    let mut declared = BTreeSet::new();
    let mut assigned = BTreeSet::new();
    let w = walk::for_each_node(
        stmts,
        &mut |s| {
            if let Stmt::Declare { local, .. } = s {
                declared.insert(*local);
            }
        },
        &mut |e| {
            let target = match &e.kind {
                ExprKind::Assign { target, .. } => Some(target),
                ExprKind::Unary { op, e: t } if op.is_increment() => Some(t),
                _ => None,
            };
            if let Some(l) = target.and_then(|t| walk::as_local(t)) {
                assigned.insert(l);
            }
        },
    );
    declared.extend(assigned);
    (!w.truncated).then_some(declared)
}

/// Whether `e` reads one of `locals` (a walk too deep counts as reading).
fn reads_any(e: &Expr, locals: &BTreeSet<LocalId>) -> bool {
    let mut hit = false;
    let w = walk::for_each_expr_in(e, &mut |x| {
        hit |= walk::as_local(x).is_some_and(|l| locals.contains(&l));
    });
    hit || w.truncated
}

/// The parameter `x` when statement `s` is a check of it alone: a call whose receiver and
/// arguments are `x` and constants (`Objects.requireNonNull(x)`, `x.getClass()`, Kotlin's
/// `Intrinsics.checkNotNullParameter(x, "x")`, renamed or not), reading `x` once; with
/// whether the call takes `x` where an `Object` goes (the receiver of a method
/// `java.lang.Object` declares, a parameter of type `Object`, or behind a cast), so that
/// the check compiles on any reference type.
fn check_of(facts: &UnitFacts<'_>, m: &MethodAst, s: &Stmt) -> Option<(LocalId, bool)> {
    let Stmt::Expr(e) = s else {
        return None;
    };
    let ExprKind::Call {
        recv,
        target: InvokeTarget::Method(callee),
        args,
        type_args,
        ..
    } = &e.kind
    else {
        return None;
    };
    if !type_args.is_empty() {
        return None;
    }
    let object = facts.program.object_type();
    let params = util::param_types(facts, *callee);
    // The slots in order: the receiver, then the arguments by position.
    let slots = recv
        .iter()
        .map(|r| (&**r, util::method_class(facts, *callee)))
        .chain(
            args.iter()
                .enumerate()
                .map(|(j, a)| (a, params.get(j).copied())),
        );
    let mut x: Option<(LocalId, bool)> = None;
    for (part, slot) in slots {
        let bare = strip_repairs(part);
        match &bare.kind {
            ExprKind::Lit(_) => {}
            ExprKind::Local(l) if x.is_none() && util::param_index(m, *l).is_some() => {
                let cast = !std::ptr::eq(bare, part);
                x = Some((*l, cast || slot == Some(object)));
            }
            _ => return None,
        }
    }
    x
}

/// The most constructors a chain may hold before the pass gives up on it.
const CHAIN_BOUND: usize = 256;

/// One constructor of a chain: the fields it stores into, the constructor it calls
/// (`None` for `java.lang.Object`'s, and for a framework constructor ending a chain read
/// not strictly), the calls it makes on `this` (read not strictly: the caller's class,
/// the method referenced and the invoke kind), whether it is a framework constructor that
/// may run anything, and whether it is one the plan lists as keeping `this` to itself.
#[derive(Clone, Debug)]
struct Link {
    fields: BTreeSet<FieldId>,
    next: Option<MethodId>,
    calls: Vec<(TypeId, MethodId, InvokeKind)>,
    framework: bool,
    listed: bool,
    /// Whether it attaches the object to itself ([`attaches`]).
    attaches: bool,
}

/// What a chain holds: the fields its constructors store, the calls they make on `this`,
/// whether a framework constructor ends it, and whether a listed one does
/// ([`crate::ThisKeepingCtors`]: it counts as a program constructor keeping `this` to
/// itself).
#[derive(Debug, Default)]
struct Walked {
    fields: BTreeSet<FieldId>,
    calls: Vec<(TypeId, MethodId, InvokeKind)>,
    framework_end: bool,
    listed_end: bool,
    attaches: bool,
}

/// Whether the chain of constructors that a call of `ctor` runs is pure (condition (i)):
/// what it holds, or why it is not. With `strict` off it answers the weaker question
/// whether the chain keeps `this` to itself (see [`link`]); [`contained`] then checks the
/// calls on `this` it records. Bounded by [`CHAIN_BOUND`] constructors; each constructor is
/// read once per run.
fn chain_pure(
    facts: &UnitFacts<'_>,
    ctor: MethodId,
    strict: bool,
    chains: &mut Chains,
    fuel: &mut Fuel,
) -> Result<Walked, &'static str> {
    chain_read(facts, ctor, strict, false, chains, fuel)
}

/// [`chain_pure`] read strictly, where a framework constructor the plan's table lists as
/// pure ([`crate::ThisKeepingCtor::pure`]) ends the chain as `java.lang.Object`'s does.
fn chain_pure_listed(
    facts: &UnitFacts<'_>,
    ctor: MethodId,
    chains: &mut Chains,
    fuel: &mut Fuel,
) -> Result<Walked, &'static str> {
    chain_read(facts, ctor, true, true, chains, fuel)
}

/// [`chain_pure`], with `listed_pure` as in [`chain_pure_listed`].
fn chain_read(
    facts: &UnitFacts<'_>,
    ctor: MethodId,
    strict: bool,
    listed_pure: bool,
    chains: &mut Chains,
    fuel: &mut Fuel,
) -> Result<Walked, &'static str> {
    let mut cur = ctor;
    let mut out = Walked::default();
    for _ in 0..CHAIN_BOUND {
        let l = if let Some(r) = chains.links.get(&(cur, strict, listed_pure)) {
            r.clone()
        } else {
            let r = link(facts, cur, strict, listed_pure, chains, fuel);
            chains.links.insert((cur, strict, listed_pure), r.clone());
            r
        }?;
        out.fields.extend(l.fields);
        out.calls.extend(l.calls);
        out.framework_end |= l.framework;
        out.listed_end |= l.listed;
        out.attaches |= l.attaches;
        match l.next {
            None => return Ok(out),
            Some(n) => cur = n,
        }
    }
    Err("superclass chain too long")
}

/// Whether `m` names `attachInterface(IInterface, String)` ([`crate::ATTACH_INTERFACE`]).
fn is_attach_interface(facts: &UnitFacts<'_>, m: MethodId) -> bool {
    let (name, proto) = crate::ATTACH_INTERFACE;
    util::method_name(facts, m) == Some(name)
        && facts
            .symbols()
            .get_method(m)
            .is_some_and(|s| facts.symbols().proto_descriptor(s.proto) == proto)
}

/// Whether `attachInterface(..)` called on any instance of `class` is `android.os.Binder`'s:
/// the first superclass outside the program is `Binder`, and no program class between, nor
/// a subclass, declares the method.
fn attaches_to_binder(
    facts: &UnitFacts<'_>,
    class: TypeId,
    fuel: &mut Fuel,
) -> Result<(), &'static str> {
    const WHY: &str = "a superclass constructor lets this escape";
    let p = facts.program;
    let mut set = with_subclasses(facts, class)?;
    let mut binder = false;
    for t in p.superclass_chain(class).take(CHAIN_BOUND) {
        if p.class(t).is_none() {
            binder = util::desc(facts, t) == "Landroid/os/Binder;";
            break;
        }
        set.insert(t);
    }
    for t in &set {
        for md in p.class(*t).iter().flat_map(|d| &d.methods) {
            fuel.consume(1).map_err(|_| "budget")?;
            binder &= !is_attach_interface(facts, md.id);
        }
    }
    if binder { Ok(()) } else { Err(WHY) }
}

/// The most creations inside one another [`quiet_creation`] reads.
const MAX_CREATING: usize = 16;

/// Whether creating an object through constructor `ctor` has no effect any other code can
/// see: the constructor is listed ([`crate::QUIET_CREATIONS`]) or its chain is pure
/// (condition (i)), and no class or interface the creation may initialise has a static
/// initialiser of the program or declares `finalize()`. Err is why not.
fn quiet_creation(
    facts: &UnitFacts<'_>,
    ctor: MethodId,
    chains: &mut Chains,
    fuel: &mut Fuel,
) -> Result<(), &'static str> {
    const WHY: &str = "a superclass constructor creates an object with an effect";
    if let Some(r) = chains.creations.get(&ctor) {
        return *r;
    }
    let p = facts.program;
    let class = util::method_class(facts, ctor).ok_or(WHY)?;
    if p.class(class).is_none() {
        let sym = facts.symbols();
        let listed = crate::QUIET_CREATIONS.contains(&sym.type_desc(class))
            && util::param_types(facts, ctor).is_empty();
        return if listed { Ok(()) } else { Err(WHY) };
    }
    if chains.creating >= MAX_CREATING {
        return Err(WHY);
    }
    // A constructor that creates its own class again never ends.
    chains.creations.insert(ctor, Err(WHY));
    chains.creating += 1;
    let r = (|| {
        let mut seen: BTreeSet<TypeId> = BTreeSet::new();
        let mut todo = vec![class];
        while let Some(t) = todo.pop() {
            if !seen.insert(t) {
                continue;
            }
            fuel.consume(1).map_err(|_| "budget")?;
            let Some(def) = p.class(t) else {
                if t == p.object_type()
                    || p.is_framework(t)
                    || crate::QUIET_CREATIONS.contains(&facts.symbols().type_desc(t))
                {
                    continue;
                }
                return Err(WHY);
            };
            let runs = def.methods.iter().any(|m| {
                facts
                    .symbols()
                    .get_method(m.id)
                    .and_then(|s| facts.symbols().get_string(s.name))
                    .is_none_or(|n| n == "<clinit>" || n == "finalize")
            });
            if runs || seen.len() > BOUND {
                return Err(WHY);
            }
            todo.extend(def.superclass);
            todo.extend(def.interfaces.iter().copied());
        }
        chain_pure_listed(facts, ctor, chains, fuel).map(|_| ())
    })();
    chains.creating -= 1;
    chains.creations.insert(ctor, r);
    r
}

/// Reads constructor `ctor` of a chain. Strict (condition (i)): it only stores its
/// parameters or constants into fields its own class declares and calls the next
/// constructor (its superclass's, or one of its own class) on `this` with parameters or
/// constants, without branching. Not strict: `this` is used only as the object of reads
/// and stores of fields its class declares (a store of `this` itself excluded), as the
/// receiver of the one next-constructor call, and as the receiver of virtual or private
/// calls (recorded, for [`contained`] to check), whatever else the code computes; a
/// framework constructor ends the chain, as one that may run anything unless the plan lists
/// it as keeping `this` to itself ([`listed`]). Read strictly, a new object whose creation
/// has no effect ([`quiet_creation`]) counts as a constant.
fn link(
    facts: &UnitFacts<'_>,
    ctor: MethodId,
    strict: bool,
    listed_pure: bool,
    chains: &mut Chains,
    fuel: &mut Fuel,
) -> Result<Link, &'static str> {
    let class = util::method_class(facts, ctor).ok_or("an unknown constructor")?;
    let end = |framework, listed| Link {
        fields: BTreeSet::new(),
        next: None,
        calls: Vec::new(),
        framework,
        listed,
        attaches: false,
    };
    if class == facts.program.object_type() {
        return Ok(end(false, false));
    }
    // `java.lang.Enum(String, int)` only stores its parameters into its own fields
    // (`name`, `ordinal`) and calls `Object()`, in every class library: it ends a chain
    // as `java.lang.Object`'s constructor does.
    if facts.program.class(class).is_none()
        && util::is_method(
            facts,
            ctor,
            "Ljava/lang/Enum;",
            "<init>",
            "(Ljava/lang/String;I)V",
        )
    {
        return Ok(end(false, false));
    }
    if facts.program.class(class).is_none() {
        // A framework constructor the table lists as pure ends a pure chain as
        // `java.lang.Object`'s does.
        if strict && listed_pure && is_listed_pure(facts, class, ctor) {
            return Ok(end(false, false));
        }
        let keeps = listed(facts, class, ctor);
        return if !strict && (keeps || facts.program.is_framework(class)) {
            Ok(end(!keeps, keeps))
        } else {
            Err("a framework constructor in the superclass chain")
        };
    }
    let ir = facts
        .ir(ctor)
        .ok_or("a superclass constructor without code")?;
    fuel.consume(ir.insts.len() as u64 + ir.blocks.len() as u64 + 1)
        .map_err(|_| "budget")?;
    let this = *ir.params.first().ok_or("a constructor without this")?;
    let params: BTreeSet<ValueId> = ir.params.iter().skip(1).copied().collect();
    let mut consts: BTreeSet<ValueId> = BTreeSet::new();
    let mut attaches = false;
    // The objects created whose constructor has not run.
    let mut created: BTreeSet<ValueId> = BTreeSet::new();
    let mut fields: BTreeSet<FieldId> = BTreeSet::new();
    let mut calls: Vec<(TypeId, MethodId, InvokeKind)> = Vec::new();
    let mut next: Option<MethodId> = None;
    let superclass = facts.program.class(class).and_then(|d| d.superclass);
    let own = |f: FieldId| util::field_class(facts, f) == Some(class);
    for b in &ir.blocks {
        match &b.term {
            Terminator::Return(None) | Terminator::Goto(_) => {}
            _ if strict => return Err("a superclass constructor branches or throws"),
            t => {
                if t.uses().contains(&Some(this)) {
                    return Err("a superclass constructor lets this escape");
                }
            }
        }
        for id in &b.insts {
            let inst = ir.inst(*id).ok_or("malformed code")?;
            let plain =
                |v: &ValueId, consts: &BTreeSet<ValueId>| params.contains(v) || consts.contains(v);
            match &inst.op {
                Op::Const { dst, .. } => {
                    consts.insert(*dst);
                }
                Op::InstancePut {
                    obj, field, value, ..
                } if *obj == this && own(*field) && *value != this => {
                    if strict && !plain(value, &consts) {
                        return Err("a superclass constructor stores a computed value");
                    }
                    fields.insert(*field);
                }
                Op::InstanceGet { obj, field, .. } if !strict && *obj == this && own(*field) => {}
                Op::Invoke {
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(t),
                    args,
                    dst: None,
                } if util::is_ctor(facts, *t) && ir.operands_of(*args).first() == Some(&this) => {
                    let a = ir.operands_of(*args);
                    let callee = util::method_class(facts, *t);
                    if next.is_some() || !(callee == superclass || callee == Some(class)) {
                        return Err("a superclass constructor creates or calls another");
                    }
                    if a.iter().skip(1).any(|v| *v == this) {
                        return Err("a superclass constructor lets this escape");
                    }
                    if strict && !a.iter().skip(1).all(|v| plain(v, &consts)) {
                        return Err("a superclass constructor computes an argument");
                    }
                    next = Some(*t);
                }
                Op::NewInstance { dst, .. } if strict => {
                    created.insert(*dst);
                }
                Op::Invoke {
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(t),
                    args,
                    dst: None,
                } if strict
                    && util::is_ctor(facts, *t)
                    && ir
                        .operands_of(*args)
                        .first()
                        .is_some_and(|v| created.contains(v)) =>
                {
                    let a = ir.operands_of(*args);
                    if !a.iter().skip(1).all(|v| plain(v, &consts)) {
                        return Err("a superclass constructor computes an argument");
                    }
                    quiet_creation(facts, *t, chains, fuel)?;
                    consts.extend(a.first().copied());
                }
                op if strict => {
                    return Err(match op {
                        Op::Invoke { args, .. } if ir.operands_of(*args).first() == Some(&this) => {
                            "a superclass constructor calls a method on this"
                        }
                        Op::Invoke { .. } => "a superclass constructor calls a method",
                        Op::InstancePut { .. } => {
                            "a superclass constructor stores into another object"
                        }
                        _ => "a superclass constructor computes a value",
                    });
                }
                Op::Invoke {
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(t),
                    args,
                    ..
                } if ir.operands_of(*args).first() == Some(&this)
                    && ir.operands_of(*args).get(2).is_some_and(|v| *v != this)
                    && is_attach_interface(facts, *t) =>
                {
                    attaches = true;
                }
                Op::Invoke {
                    kind: k @ (InvokeKind::Virtual | InvokeKind::Direct),
                    target: InvokeTarget::Method(t),
                    args,
                    ..
                } if !util::is_ctor(facts, *t)
                    && ir.operands_of(*args).first() == Some(&this)
                    && !ir.operands_of(*args).iter().skip(1).any(|v| *v == this) =>
                {
                    calls.push((class, *t, *k));
                }
                op => {
                    let uses_this = op.fixed_uses().contains(&Some(this))
                        || op.list().is_some_and(|l| ir.operands_of(l).contains(&this));
                    if uses_this {
                        return Err("a superclass constructor lets this escape");
                    }
                }
            }
        }
    }
    let next = next.ok_or("a superclass constructor calls no constructor")?;
    Ok(Link {
        fields,
        next: Some(next),
        calls,
        framework: false,
        listed: false,
        attaches,
    })
}

/// Whether constructor `ctor` of framework class `class` is one the plan's table lists as
/// keeping `this` to itself ([`crate::ThisKeepingCtors`]), by class and prototype descriptor.
fn listed(facts: &UnitFacts<'_>, class: TypeId, ctor: MethodId) -> bool {
    let symbols = facts.symbols();
    let Some(sym) = symbols.get_method(ctor) else {
        return false;
    };
    util::method_name(facts, ctor) == Some("<init>")
        && facts.plan.this_keeping_ctors().contains(
            util::desc(facts, class),
            &symbols.proto_descriptor(sym.proto),
        )
}

/// Whether constructor `ctor` of framework class `class` is one the plan's table lists as
/// pure ([`crate::ThisKeepingCtor::pure`]), by class and prototype descriptor.
fn is_listed_pure(facts: &UnitFacts<'_>, class: TypeId, ctor: MethodId) -> bool {
    let symbols = facts.symbols();
    let Some(sym) = symbols.get_method(ctor) else {
        return false;
    };
    util::method_name(facts, ctor) == Some("<init>")
        && facts.plan.this_keeping_ctors().is_pure(
            util::desc(facts, class),
            &symbols.proto_descriptor(sym.proto),
        )
}

/// Whether the chain a `super(..)` call of `ctor` runs keeps `this` to itself (the second
/// half of condition (ii), read once (ii)'s first half holds for the calling class): its
/// program constructors pass [`link`] read not strictly, and every call they make on
/// `this` runs a program method whose body keeps `this` to itself ([`keeps_this`]).
fn contained(
    facts: &UnitFacts<'_>,
    ctor: MethodId,
    chains: &mut Chains,
    fuel: &mut Fuel,
) -> Result<(), &'static str> {
    let start = util::method_class(facts, ctor).ok_or("an unknown constructor")?;
    let walked = chain_pure(facts, ctor, false, chains, fuel)?;
    if walked.attaches {
        attaches_to_binder(facts, start, fuel)?;
    }
    for (caller, m, kind) in walked.calls {
        let (callee, declaring) = call_target(facts, start, caller, m, kind)?;
        let r = if let Some(r) = chains.callees.get(&callee) {
            *r
        } else {
            let r = keeps_this(facts, callee, declaring, fuel);
            chains.callees.insert(callee, r);
            r
        };
        r?;
    }
    Ok(())
}

/// The method a call on `this` of `m` with `kind`, made by a chain constructor of class
/// `caller`, runs, and its class, when the program defines it and no override can stand
/// in: a private method of `caller` itself (`invoke-direct`), or (`invoke-virtual`) a
/// method of a class of the superclass chain from `start` that no class between `start`
/// and it redeclares (with (ii)'s first half, the calling class and its subclasses declare
/// no override either).
fn call_target(
    facts: &UnitFacts<'_>,
    start: TypeId,
    caller: TypeId,
    m: MethodId,
    kind: InvokeKind,
) -> Result<(MethodId, TypeId), &'static str> {
    let p = facts.program;
    let unknown = "a superclass constructor calls a method on this the program does not define";
    let (cid, i) = p.resolve_method_def(m, kind).ok_or(unknown)?;
    let def = p.get_class_by_id(cid).ok_or(unknown)?;
    let md = def.methods.get(i).ok_or(unknown)?;
    let a = md.access;
    if def.is_interface() || a.is_abstract() || a.is_static() || a.is_native() {
        return Err("a superclass constructor calls a method on this without a known body");
    }
    match kind {
        InvokeKind::Direct if a.is_private() && def.ty == caller => {}
        InvokeKind::Virtual => {
            let sym = p.symbols().get_method(md.id).ok_or(unknown)?;
            let mut found = false;
            for t in std::iter::once(start)
                .chain(p.superclass_chain(start))
                .take(CHAIN_BOUND)
            {
                if t == def.ty {
                    found = true;
                    break;
                }
                let redeclared = p
                    .symbols()
                    .find_method(t, sym.name, sym.proto)
                    .is_some_and(|x| p.method_def(x).is_some());
                if redeclared {
                    return Err("a superclass overrides a method the chain calls on this");
                }
            }
            if !found {
                return Err("a superclass constructor calls a method on this outside the chain");
            }
        }
        _ => return Err("a superclass constructor calls a method on this"),
    }
    Ok((md.id, def.ty))
}

/// Whether method `m` of class `class` keeps `this` to itself: it uses `this` only as the
/// object of reads and stores of fields `class` declares (a store of `this` itself
/// excluded), with no call on it.
fn keeps_this(
    facts: &UnitFacts<'_>,
    m: MethodId,
    class: TypeId,
    fuel: &mut Fuel,
) -> Result<(), &'static str> {
    let escape = "a method a superclass constructor calls on this lets this escape";
    let ir = facts
        .ir(m)
        .ok_or("a superclass constructor calls a method on this without code")?;
    fuel.consume(ir.insts.len() as u64 + ir.blocks.len() as u64 + 1)
        .map_err(|_| "budget")?;
    let this = *ir.params.first().ok_or(escape)?;
    let own = |f: FieldId| util::field_class(facts, f) == Some(class);
    for b in &ir.blocks {
        if b.term.uses().contains(&Some(this)) {
            return Err(escape);
        }
        for id in &b.insts {
            let inst = ir.inst(*id).ok_or("malformed code")?;
            match &inst.op {
                Op::InstanceGet { obj, field, .. } if *obj == this && own(*field) => {}
                Op::InstancePut {
                    obj, field, value, ..
                } if *obj == this && own(*field) && *value != this => {}
                op => {
                    let uses_this = op.fixed_uses().contains(&Some(this))
                        || op.list().is_some_and(|l| ir.operands_of(l).contains(&this));
                    if uses_this {
                        return Err(escape);
                    }
                }
            }
        }
    }
    Ok(())
}

/// Whether the chain a `super(..)` call of `ctor` from class `class` runs keeps `this` to
/// itself entirely (condition (iii), for stores): its constructors, read not strictly
/// ([`link`]), make no call on `this` and reach `java.lang.Object` through program classes
/// or end at a framework constructor the plan lists as keeping `this` to itself (which
/// counts as a program constructor doing so up to `java.lang.Object`), and no class the
/// object can be an instance of declares `finalize()` ([`no_finalizer`]). `Ok(true)` when a
/// listed framework constructor ends the chain.
/// Then no code but the chain's own can reach the object until the call returns (the chain
/// passes `this` nowhere, and reads and writes only fields of its own classes, never the
/// fields `class` declares), and if the chain throws the object is never reachable at all;
/// so the class's stores into its own fields are unobservable until the call returns,
/// whatever the class or its subclasses override.
fn sealed(
    facts: &UnitFacts<'_>,
    class: TypeId,
    ctor: MethodId,
    chains: &mut Chains,
    fuel: &mut Fuel,
) -> Result<bool, &'static str> {
    let w = chain_pure(facts, ctor, false, chains, fuel)?;
    if !w.calls.is_empty() {
        return Err("a superclass constructor calls a method on this");
    }
    if w.framework_end {
        return Err("a framework constructor in the superclass chain");
    }
    if w.attaches {
        attaches_to_binder(facts, class, fuel)?;
    }
    no_finalizer(facts, class, chains, fuel)?;
    Ok(w.listed_end)
}

/// Whether no class an instance of `class` can have, `class` itself, its superclasses and
/// its program subclasses, declares an instance method `finalize()V` (`java.lang.Object`'s
/// does nothing; a framework superclass is not read: [`sealed`] excludes every one but a
/// listed constructor's class, whose chain the table certifies free of `finalize()`).
/// Cached per class; bounded by [`BOUND`] subclasses.
fn no_finalizer(
    facts: &UnitFacts<'_>,
    class: TypeId,
    chains: &mut Chains,
    fuel: &mut Fuel,
) -> Result<(), &'static str> {
    if let Some(r) = chains.finalizers.get(&class) {
        return *r;
    }
    let r = (|| {
        let p = facts.program;
        let mut set = with_subclasses(facts, class)?;
        set.extend(p.superclass_chain(class).take(CHAIN_BOUND));
        for t in &set {
            let Some(def) = p.class(*t) else {
                continue;
            };
            for md in &def.methods {
                fuel.consume(1).map_err(|_| "budget")?;
                let finalize = !md.access.is_static()
                    && util::method_name(facts, md.id) == Some("finalize")
                    && facts
                        .symbols()
                        .get_method(md.id)
                        .is_some_and(|s| facts.symbols().proto_descriptor(s.proto) == "()V");
                if finalize {
                    return Err(FINALIZER);
                }
            }
        }
        Ok(())
    })();
    chains.finalizers.insert(class, r);
    r
}

/// Class `class` and its program subclasses, transitively; bounded by [`BOUND`].
fn with_subclasses(facts: &UnitFacts<'_>, class: TypeId) -> Result<BTreeSet<TypeId>, &'static str> {
    let p = facts.program;
    let mut set: BTreeSet<TypeId> = BTreeSet::from([class]);
    let mut todo: Vec<TypeId> = vec![class];
    while let Some(t) = todo.pop() {
        for s in p.subclasses(t) {
            let ty = p.class_by_id(*s).ty;
            if set.insert(ty) {
                if set.len() > BOUND {
                    return Err("too many subclasses");
                }
                todo.push(ty);
            }
        }
    }
    Ok(set)
}

/// Whether neither class `class` nor any program subclass declares a method that overrides
/// a method of a proper supertype (the first half of condition (ii)), every supertype of
/// those classes (interfaces included) being known: defined, a framework class, or
/// `java.lang.Object`. Cached per class; bounded by [`BOUND`] classes each way.
fn no_override(
    facts: &UnitFacts<'_>,
    class: TypeId,
    chains: &mut Chains,
    fuel: &mut Fuel,
) -> Result<(), &'static str> {
    if let Some(r) = chains.no_override.get(&class) {
        return *r;
    }
    let r = (|| {
        let p = facts.program;
        let mut chain = p.superclass_chain(class);
        for _ in chain.by_ref() {}
        if chain.end() != Some(dexrs_model::ChainEnd::Root) {
            return Err("the superclass chain is not known to its root");
        }
        // The class and its program subclasses, transitively.
        let set = with_subclasses(facts, class)?;
        // Every supertype of them is known: `overridden_by` stops at an unknown one, and
        // what it would have found there is an override all the same.
        let object = p.object_type();
        let mut seen: BTreeSet<TypeId> = BTreeSet::new();
        let mut todo: Vec<TypeId> = set.iter().copied().collect();
        while let Some(t) = todo.pop() {
            if !seen.insert(t) {
                continue;
            }
            fuel.consume(1).map_err(|_| "budget")?;
            if seen.len() > 2 * BOUND {
                return Err("too many supertypes");
            }
            match p.class(t) {
                Some(def) => {
                    todo.extend(def.superclass);
                    todo.extend(def.interfaces.iter().copied());
                }
                None if t == object || p.is_framework(t) => {}
                None => return Err(UNKNOWN_SUPERTYPE),
            }
        }
        for t in &set {
            let Some(def) = p.class(*t) else {
                continue;
            };
            for md in &def.methods {
                fuel.consume(1).map_err(|_| "budget")?;
                for o in p.overridden_by(md.id) {
                    fuel.consume(1).map_err(|_| "budget")?;
                    let inside = match o {
                        Overridden::Method(x) => {
                            util::method_class(facts, x).is_some_and(|c| set.contains(&c))
                        }
                        Overridden::Framework { .. } => false,
                    };
                    if !inside {
                        return Err(OVERRIDES);
                    }
                }
            }
        }
        Ok(())
    })();
    chains.no_override.insert(class, r);
    r
}

/// Applies plan `p` to the unit; returns whether it found the constructor as planned.
/// Nothing changes when it does not.
fn rewrite(unit: &mut UnitAst, p: &Plan, w: &Where) -> bool {
    let Some(m) = w
        .method(p.method)
        .and_then(|pos| util::method_at_mut(unit, pos))
    else {
        return false;
    };
    let Some(at) = util::ctor_call_at(&m.body.stmts) else {
        return false;
    };
    // The planned shape, checked before anything changes.
    for h in &p.args {
        let arg_there = matches!(
            m.body.stmts.get(at),
            Some(Stmt::CtorCall { args, .. }) if h.arg < args.len()
        );
        if h.stmts.iter().any(|i| *i >= at) || !arg_there {
            return false;
        }
    }
    if p.shared.keys().any(|i| *i >= at) {
        return false;
    }
    if let Some((i, k)) = p.inline {
        let there = matches!(
            m.body.stmts.get(at),
            Some(Stmt::CtorCall { args, .. }) if k < args.len()
        ) && matches!(
            m.body.stmts.get(i),
            Some(Stmt::Declare { init: Some(_), .. })
        );
        if i >= at || !there {
            return false;
        }
    }
    if let Some(pre) = &p.pre {
        let arg_there = matches!(
            m.body.stmts.get(at),
            Some(Stmt::CtorCall { args, .. }) if pre.arg < args.len()
        );
        if pre.stmt >= at || !arg_there {
            return false;
        }
    }
    let mut stmts = std::mem::take(&mut m.body.stmts);
    // `at` indexes `stmts`: the call is its last statement once the rest is split off.
    let after = stmts.split_off(at.saturating_add(1).min(stmts.len()));
    let Some(mut call) = stmts.pop() else {
        m.body.stmts = after;
        return false;
    };
    let mut before: Vec<Stmt> = Vec::with_capacity(stmts.len() + after.len() + 1);
    let mut moved: Vec<Stmt> = Vec::new();
    let pre_at = p.pre.as_ref().map(|x| x.stmt);
    let mut inlined: Option<Expr> = None;
    // Kotlin's form: the statements of each argument's block (a shared value's in several).
    let mut blocks: Vec<Vec<Stmt>> = p
        .args
        .iter()
        .map(|h| {
            let own = h.stmts.iter().filter(|_| h.helper.is_none());
            own.filter_map(|i| stmts.get(*i)).cloned().collect()
        })
        .collect();
    for (i, s) in stmts.into_iter().enumerate() {
        if pre_at == Some(i) || p.args.iter().any(|a| a.stmts.contains(&i)) {
            // The check, or the computation, goes into the helper.
        } else if p.shared.contains_key(&i) {
            // Its value goes into the arguments that read it.
        } else if p.inline.is_some_and(|(j, _)| j == i) {
            if let Stmt::Declare { init: Some(e), .. } = s {
                inlined = Some(e);
            }
        } else if p.whole.is_some() {
            // Its value went where the arguments read it.
        } else if p.moved.contains(&i) {
            moved.push(s);
        } else {
            before.push(s);
        }
    }
    if let (Some(new), Stmt::CtorCall { args, .. }) = (&p.whole, &mut call) {
        args.clone_from(new);
    }
    if let (Some((_, k)), Some(e), Stmt::CtorCall { args, .. }) = (p.inline, inlined, &mut call) {
        if let Some(a) = args.get_mut(k) {
            *a = e;
        }
    }
    if let (Some(pre), Stmt::CtorCall { args, .. }) = (&p.pre, &mut call) {
        if let Some(a) = args.get_mut(pre.arg) {
            let ty = a.ty.clone();
            let arg = walk::take_expr(a);
            *a = Expr::synth(
                ExprKind::SynthCall {
                    class: p.class,
                    name: pre.helper.name.clone(),
                    recv: None,
                    type_args: Vec::new(),
                    args: vec![arg],
                },
                ty,
            );
        }
    }
    let mut declared: BTreeSet<LocalId> = BTreeSet::new();
    for (h, block) in p.args.iter().zip(&mut blocks) {
        let Stmt::CtorCall { args, .. } = &mut call else {
            break;
        };
        let Some(helper) = &h.helper else {
            if let Some(a) = args.get_mut(h.arg) {
                let value = walk::take_expr(a);
                *a = block_value(m, std::mem::take(block), value, &mut declared);
            }
            continue;
        };
        if let Some(a) = args.get_mut(h.arg) {
            let call_args = h
                .params
                .iter()
                .map(|(l, _)| {
                    let ty = m.body.local(*l).map_or(JType::Null, |d| d.ty.clone());
                    Expr::local(*l, ty)
                })
                .collect();
            let new = Expr::synth(
                ExprKind::SynthCall {
                    class: p.class,
                    name: helper.name.clone(),
                    recv: None,
                    type_args: Vec::new(),
                    args: call_args,
                },
                helper.ret.clone(),
            );
            // The value's own nodes keep their provenance in the helper.
            *a = new;
        }
    }
    if let Stmt::CtorCall { args, .. } = &mut call {
        let subst: BTreeMap<LocalId, Expr> = p.shared.values().cloned().collect();
        for a in args.iter_mut() {
            util::subst_locals_expr(a, &subst);
        }
    }
    before.push(call);
    before.extend(moved);
    before.extend(after);
    m.body.stmts = before;
    let helpers = p
        .pre
        .as_ref()
        .map(|x| &x.helper)
        .into_iter()
        .chain(p.args.iter().filter_map(|x| x.helper.as_ref()));
    if let Some(c) = unit.classes.iter_mut().find(|c| c.ty == p.class) {
        for helper in helpers {
            if c.synth_method(&helper.name).is_none() {
                c.members.push(MemberAst::Synth(helper.clone()));
            }
        }
    }
    true
}

/// `run { stmts; value }`, or `value` alone when nothing else is left: Kotlin's form of the
/// statements computing an argument of the call of constructor `m`. A parameter they assign
/// becomes a variable of the block that starts as it (Kotlin's parameters are read-only), and
/// a variable another block (`declared`) declares, a shared value's, one of its own; nothing
/// outside the block reads what its statements write (the plan's condition).
fn block_value(
    m: &mut MethodAst,
    mut stmts: Vec<Stmt>,
    value: Expr,
    declared: &mut BTreeSet<LocalId>,
) -> Expr {
    let ty = value.ty.clone();
    let mut own: BTreeSet<LocalId> = BTreeSet::new();
    walk::for_each_stmt(&stmts, &mut |s| {
        if let Stmt::Declare { local, .. } = s {
            own.insert(*local);
        }
    });
    let written = written_locals(&stmts).unwrap_or_default();
    let mut map: BTreeMap<LocalId, LocalId> = BTreeMap::new();
    let mut starts: Vec<Stmt> = Vec::new();
    for l in written {
        let param = !own.contains(&l) && util::param_index(m, l).is_some();
        if !param && !declared.contains(&l) {
            continue;
        }
        let Some(mut d) = m.body.local(l).cloned() else {
            continue;
        };
        d.role = LocalRole::Var;
        d.is_final = false;
        d.values.clear();
        let t = d.ty.clone();
        let Some(n) = m.body.add_local(d) else {
            continue;
        };
        map.insert(l, n);
        if param {
            starts.push(Stmt::Declare {
                local: n,
                init: Some(Expr::local(l, t)),
            });
        }
    }
    declared.extend(own);
    // The value goes with the statements while they are renumbered.
    stmts.push(Stmt::Expr(value));
    if !map.is_empty() {
        util::renumber(&mut stmts, &map, 0);
    }
    let value = match stmts.pop() {
        Some(Stmt::Expr(v)) => v,
        _ => walk::null_of(ty.clone()),
    };
    starts.append(&mut stmts);
    // `val x = e; x` is `e`.
    let last = matches!(
        starts.last(),
        Some(Stmt::Declare { local, init: Some(_) }) if walk::as_local(&value) == Some(*local)
    );
    let value = match starts.pop() {
        Some(Stmt::Declare { init: Some(e), .. }) if last => e,
        s => {
            starts.extend(s);
            value
        }
    };
    if starts.iter().all(|s| matches!(s, Stmt::Comment(_))) {
        return value;
    }
    Expr::synth(
        ExprKind::Run(Box::new(dexrs_ast::KBlock {
            stmts: starts,
            value: Some(Box::new(value)),
        })),
        ty,
    )
}

/// The helper `private static <T> T dexrs$pre(T x) { check; return x; }` for `check` of
/// parameter `x`, with `T` bounded by `bound` when there is one, caused by constructor
/// `cause` (named [`PRE`] until [`name_helper`] names it).
fn pre_helper(
    facts: &UnitFacts<'_>,
    check: &Stmt,
    x: LocalId,
    bound: Option<JType>,
    cause: MethodId,
) -> Option<SynthMethodAst> {
    let t = JType::TypeVar {
        owner: JTypeVarOwner::Synth,
        index: 0,
        name: "T".into(),
    };
    let mut s = SynthMethodAst::new(
        PRE.into(),
        MemberKey::Method(cause),
        AccessFlags(AccessFlags::PRIVATE.0 | AccessFlags::STATIC.0),
        t.clone(),
    );
    s.type_params.push(JTypeParam {
        name: "T".into(),
        bounds: bound.into_iter().collect(),
    });
    let mut decl = LocalDecl::param(t.clone());
    if let Some(n) = facts.symbols().lookup_string("x") {
        decl = decl.named(n);
    }
    let p = s.body.add_local(decl)?;
    s.params.push(JParam {
        local: p,
        annotations: Vec::new(),
    });
    let mut body = vec![check.clone()];
    let subst = BTreeMap::from([(x, Expr::local(p, t.clone()))]);
    if !util::subst_locals(&mut body, &subst) {
        return None;
    }
    // The check reads nothing else (`check_of` proved it).
    body.push(Stmt::Return(Some(Expr::local(p, t))));
    s.body.stmts = body;
    Some(s)
}

/// Names helper `h` of class `c`, a `dexrs$pre` or a `dexrs$arg` one by `base`: the name of
/// an identical helper the class has or the plans gave it, else the first free name of the
/// base (`base`, `base$2`, ..): one no other helper has and no method the class declares
/// prints under (the alias table assigns no such name, but a program may declare one: a
/// class dex-rs printed, compiled and decompiled again). A class gets at most
/// [`MAX_HELPERS`] helpers of both kinds together.
fn name_helper(
    facts: &UnitFacts<'_>,
    c: &ClassAst,
    chains: &mut Chains,
    mut h: SynthMethodAst,
    base: &str,
) -> Result<SynthMethodAst, &'static str> {
    let known = chains.helpers.entry(c.ty).or_insert_with(|| {
        c.synth_methods()
            .filter(|s| is_helper_name(&s.name, PRE) || is_helper_name(&s.name, ARG))
            .cloned()
            .collect()
    });
    if let Some(found) = known
        .iter()
        .find(|s| is_helper_name(&s.name, base) && same_helper(s, &h))
    {
        h.name = found.name.clone();
        return Ok(h);
    }
    if known.len() >= MAX_HELPERS {
        return Err(if base == PRE {
            "too many parameter-check helpers in the class"
        } else {
            "too many helpers in the class"
        });
    }
    let free = (1..=MAX_HELPERS)
        .map(|n| {
            if n == 1 {
                base.to_owned()
            } else {
                format!("{base}${n}")
            }
        })
        .find(|name| {
            !known.iter().any(|s| *s.name == **name)
                && c.synth_method(name).is_none()
                && !util::declares_method_named(facts, c, name)
        });
    let Some(name) = free else {
        return Err("too many helpers in the class");
    };
    h.name = name.into();
    known.push(h.clone());
    Ok(h)
}

/// Whether helpers `a` and `b` are the same code: type parameters, signature and body,
/// provenance aside.
fn same_helper(a: &SynthMethodAst, b: &SynthMethodAst) -> bool {
    let param_types = |s: &SynthMethodAst| -> Vec<Option<JType>> {
        s.params
            .iter()
            .map(|p| s.body.local(p.local).map(|d| d.ty.clone()))
            .collect()
    };
    a.type_params == b.type_params
        && a.ret == b.ret
        && param_types(a) == param_types(b)
        && a.body.stmts.len() == b.body.stmts.len()
        && a.body
            .stmts
            .iter()
            .zip(&b.body.stmts)
            .all(|(x, y)| util::same_stmt(x, y))
}

/// Whether `name` is one this pass gives a `dexrs$arg` helper (`dexrs$arg`, `dexrs$arg$2`,
/// ..), whose body legalise rewrites (`crate::expr::legalise::rewrites_synth`).
pub(crate) fn is_arg_helper_name(name: &str) -> bool {
    is_helper_name(name, ARG)
}

/// Whether `name` is one this pass gives its helpers of base `base` (`dexrs$pre`,
/// `dexrs$arg`).
fn is_helper_name(name: &str, base: &str) -> bool {
    name == base
        || name
            .strip_prefix(base)
            .and_then(|r| r.strip_prefix('$'))
            .is_some_and(|n| n.parse::<usize>().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_names_are_recognised() {
        assert!(is_helper_name("dexrs$pre", PRE));
        assert!(is_helper_name("dexrs$pre$2", PRE));
        assert!(!is_helper_name("dexrs$pre$x", PRE));
        assert!(!is_helper_name("dexrs$sneaky", PRE));
        assert!(is_helper_name("dexrs$arg$64", ARG));
        assert!(!is_helper_name("dexrs$arg", PRE));
    }

    #[test]
    fn a_prologue_counts_statements_before_the_call() {
        let call = Stmt::CtorCall {
            kind: CtorKind::Super,
            outer: None,
            ctor: None,
            args: Vec::new(),
            implicit: false,
        };
        let s = vec![
            Stmt::Comment("c".into()),
            Stmt::Return(None),
            call.clone(),
            Stmt::Return(None),
        ];
        assert_eq!(prologue_len(&s), Some(1));
        assert_eq!(prologue_len(&[call]), Some(0));
        assert_eq!(prologue_len(&[Stmt::Return(None)]), None);
    }

    #[test]
    fn the_reasons_name_an_unknown_supertype_first() {
        assert_eq!(
            combined("a superclass constructor calls a method", UNKNOWN_SUPERTYPE),
            UNKNOWN_SUPERTYPE
        );
        assert_eq!(
            combined("a superclass constructor calls a method", OVERRIDES),
            "superclass constructor calls a method, and the class overrides a supertype's method"
        );
    }
}
