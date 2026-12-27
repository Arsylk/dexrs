//! Legalise's invoke-super clause, the last rule of the accessors row of
//! `docs/DECOMPILE.md` §8: an `invoke-super` whose receiver is another object than `this`
//! (a parameter of a static method: R8 staticizes methods, kotlinc compiles `$suspendImpl`
//! as static methods taking `$this`; or any value of the class, once R8 inlined a method
//! into another) has no Java form, so it prints through a synthesised private instance
//! helper of that class,
//!
//! ```text
//! private R dexrs$super$m(P1 a, ..) { return super.m(a, ..); }
//! ```
//!
//! called as `p.dexrs$super$m(..)`. An `invoke-super` resolves from the class's superclass
//! (or, for a default method, from the superinterface it names) with `p` as the receiver,
//! exactly what `super.m(..)` inside an instance method of the class does with `this`
//! bound to `p`.
//!
//! Legalise applies the rule after the fixpoint, so that the accessors pass first folds every
//! accessor call it can into `super.m(..)` at its call sites (it recognises the raw form);
//! what is left, in an accessor still called or in any other method, takes the helper.
//! Conditions: the method is printed; the receiver's type is the class or a subclass of it
//! (a subclass-typed receiver is cast to the class, since a private method is no member of
//! the subclass); the call names a method of a proper superclass or of an interface the
//! class implements directly, without explicit type arguments. An interface takes a helper
//! too (kotlinc's `access$m$jd(I)`), for a method of an interface it extends directly; one
//! that calls its own default method has no Java form and is left alone.
//!
//! The helper's parameters take the called method's parameter types seen through the
//! class's supertype, or their descriptor's erasures where those name a type variable or
//! cannot be written (a class's type variables in the static method's code are the static
//! method's own, which the instance helper cannot name; the helper then casts the argument
//! of its `super` call to the type seen through the supertype, an unchecked cast, where
//! that names the class's own variables). Its result is the called method's result seen
//! through the same supertype when that names no type variable, else the erasure: never the
//! call's type, which the static method's receiver types (a `C<String>` parameter makes a
//! `T` result `String`, which `super.m()` in the helper does not return). A result typed by
//! the called method's own type variables is always the erasure (the helper's `super` call
//! infers them from its erased arguments). The call site casts the erased result where it
//! needs more (legalise's slots clause). It declares the checked
//! exceptions the called method declares. One helper serves every call of the same method in
//! the class: named `dexrs$super$<name>` after the method's printed name, then
//! `dexrs$super$<name>$2`, .. when another method of the class already has that name (a name
//! the alias table never assigns), at most [`MAX_HELPERS`] per class (every synthesised
//! method of the class with the prefix counts); a call needing one more is left alone and
//! its method keeps its tier drop.
//!
//! A helper the class has is recognised by its body, `return super.m(..)`, or, when finish's
//! incremental round set its body aside, by its name (`dexrs$super$<name>` or with a `$N`
//! suffix) and its parameter types, which must be those the call's helper would take: then
//! it is reused, so that a round never adds a second helper for the same method. It is
//! reused so only for a method of a superclass, only when no interface the class
//! implements directly declares a method of that printed name and those parameters (whose
//! helper, `I.super.m(..)`, would have the same name and parameters but call another
//! method), and only when no supertype declares a method whose helper the name could also
//! be (`dexrs$super$m$2` is the second helper of `m` and the first of a method printed
//! `m$2`); otherwise a new helper is planned.
//!
//! **Cost.** The class's helpers and the names its methods take are read once per class,
//! and each name tried for a helper costs a unit, all charged to the fuel; a call whose
//! method got no helper (no free name, a type unknown, the class at [`MAX_HELPERS`]) is
//! remembered, so that the class's later calls of the method cost one lookup.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Expr, ExprKind, JParam, JType, LocalDecl, MemberAst, MemberKey, Stmt, SynthMethodAst, UnitAst,
};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::{AccessFlags, InvokeKind, MethodId, Subtype, TypeId};

use crate::expr::cx::{Cx, rewrite_methods};
use crate::expr::legalise::catches::declared_throws;
use crate::expr::util::cast;
use crate::facts::UnitFacts;
use crate::walk;

/// The prefix of the helpers' names.
pub(crate) const SUPER_PREFIX: &str = "dexrs$super$";

/// The most helpers one class gets.
pub(crate) const MAX_HELPERS: usize = 64;

/// One class's helpers: the method each calls (`None` while unknown) and its name.
type ClassHelpers = Vec<(Option<MethodId>, Box<str>)>;

/// The helpers of the classes, by class and the method they call: those the classes had
/// when the clause started, then those it plans.
#[derive(Default)]
struct Helpers {
    /// Per class: the method each helper calls (`None` while unknown: a helper whose body
    /// finish set aside, or a synthesised method with the prefix and another body) and its
    /// name.
    names: BTreeMap<TypeId, ClassHelpers>,
    /// Per class: the names its methods take (every synthesised method's, every printed
    /// method's under its alias or its own name) and those of the helpers planned since, so
    /// that a helper's name is found with one lookup per candidate.
    taken: BTreeMap<TypeId, BTreeSet<Box<str>>>,
    /// The methods a class's calls got no helper for (no free name, a type the helper
    /// needs unknown, or the class at [`MAX_HELPERS`]): a later call of the same method in
    /// the class is left alone at once, since none of these can change within a run.
    refused: BTreeSet<(TypeId, MethodId)>,
    /// The helpers planned in this run, by class, in the order they were first needed.
    new: Vec<(TypeId, SynthMethodAst)>,
}

impl Helpers {
    /// The helpers class `cx.class` already declares, read once per class (its members
    /// charged to the fuel): every synthesised method named with [`SUPER_PREFIX`], with the
    /// method it calls when its body shows it.
    fn existing(&mut self, cx: &Cx<'_>) -> &mut ClassHelpers {
        let class = cx.class;
        self.names.entry(class.ty).or_insert_with(|| {
            cx.charge(class.members.len() as u64);
            class
                .synth_methods()
                .filter(|s| s.name.starts_with(SUPER_PREFIX))
                .map(|s| (helper_target(s), s.name.clone()))
                .collect()
        })
    }

    /// The names the methods of class `cx.class` take, built once per class (its members
    /// charged to the fuel), with the helpers planned for it since.
    fn taken(&mut self, cx: &Cx<'_>) -> &mut BTreeSet<Box<str>> {
        let class = cx.class;
        self.taken.entry(class.ty).or_insert_with(|| {
            cx.charge(class.members.len() as u64);
            let aliases = cx.facts.plan.aliases();
            let mut out: BTreeSet<Box<str>> =
                class.synth_methods().map(|s| s.name.clone()).collect();
            for m in class.methods().filter(|m| m.hidden.is_none()) {
                let name = aliases
                    .method(m.id)
                    .map(|a| &*a.name)
                    .or_else(|| crate::class::util::method_name(cx.facts, m.id));
                if let Some(n) = name {
                    out.insert(n.into());
                }
            }
            out
        })
    }
}

/// Whether `n` is a helper name's `$N` suffix, without the `$`: decimal digits.
fn is_suffix(n: &str) -> bool {
    !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
}

/// Whether `name` is one this clause gives the helpers of a method printed as `base`'s
/// suffix (`base`, `base$2`, ..).
fn is_helper_name(name: &str, base: &str) -> bool {
    name == base
        || name
            .strip_prefix(base)
            .and_then(|r| r.strip_prefix('$'))
            .is_some_and(is_suffix)
}

/// The printed names, other than `printed`, of the methods whose helper could be named
/// `name`: `dexrs$super$<s>` is the first helper of a method printed `s`, and the `$N`-th
/// of a method printed as `s` without its `$N` suffix.
fn other_owners<'n>(name: &'n str, printed: &str) -> Vec<&'n str> {
    let Some(s) = name.strip_prefix(SUPER_PREFIX) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if s != printed {
        out.push(s);
    }
    if let Some((stem, n)) = s.rsplit_once('$') {
        if is_suffix(n) && stem != printed {
            out.push(stem);
        }
    }
    out
}

/// The parameter types of synthesised method `s`, from its local table (which finish's
/// incremental round keeps when it sets the body aside).
fn param_types(s: &SynthMethodAst) -> Vec<Option<&JType>> {
    s.params
        .iter()
        .map(|p| s.body.local(p.local).map(|d| &d.ty))
        .collect()
}

/// How many classes [`iface_declares`] visits at most.
const MAX_IFACES: usize = 64;

/// Whether an interface the class `cx` describes implements directly, or one of their
/// superinterfaces, declares a method printed as `name` with parameter descriptors `key`;
/// `true` when the walk cannot tell (a class the program does not describe, or too many).
fn iface_declares(cx: &Cx<'_>, name: &str, key: &str) -> bool {
    let program = cx.program();
    let Some(decl) = program.class_decl(cx.class.ty) else {
        return true;
    };
    let mut queue: Vec<TypeId> = decl.interfaces.to_vec();
    let mut seen: Vec<TypeId> = Vec::new();
    while let Some(t) = queue.pop() {
        if seen.contains(&t) {
            continue;
        }
        if seen.len() >= MAX_IFACES {
            return true;
        }
        seen.push(t);
        cx.charge(1);
        if let Some(def) = program.class(t) {
            for i in crate::expr::overload::methods_named(
                cx,
                t,
                def,
                crate::expr::overload::LookupNames::new(name, None),
            ) {
                let Some(md) = def.methods.get(i) else {
                    continue;
                };
                if crate::expr::overload::key_of(cx, md.id).is_none_or(|k| &*k == key) {
                    return true;
                }
            }
        } else {
            for f in program.framework_methods(t, name) {
                cx.charge(1);
                if crate::expr::overload::key_of_descriptor(&f.descriptor)
                    .is_none_or(|k| &*k == key)
                {
                    return true;
                }
            }
        }
        match program.class_decl(t) {
            Some(d) => queue.extend(d.interfaces.iter().copied()),
            None => return true,
        }
    }
    false
}

/// Whether a proper superclass of the class `cx` describes, or an interface it implements
/// (directly, through its superclasses or through superinterfaces), declares a method
/// printed as `name`, whatever its parameters: a method a `super` call of the class could
/// name. `true` when the walk cannot tell (a class the program does not describe, or more
/// than [`MAX_IFACES`] of them). Each class visited is charged to the fuel.
fn supertypes_declare(cx: &Cx<'_>, name: &str) -> bool {
    let program = cx.program();
    let Some(decl) = program.class_decl(cx.class.ty) else {
        return true;
    };
    let mut queue: Vec<TypeId> = decl.interfaces.to_vec();
    queue.extend(decl.superclass);
    let mut seen: Vec<TypeId> = Vec::new();
    while let Some(t) = queue.pop() {
        if seen.contains(&t) {
            continue;
        }
        if seen.len() >= MAX_IFACES {
            return true;
        }
        seen.push(t);
        cx.charge(1);
        let declared = match program.class(t) {
            Some(def) => !crate::expr::overload::methods_named(
                cx,
                t,
                def,
                crate::expr::overload::LookupNames::new(name, None),
            )
            .is_empty(),
            None => !program.framework_methods(t, name).is_empty(),
        };
        if declared {
            return true;
        }
        match program.class_decl(t) {
            Some(d) => {
                queue.extend(d.interfaces.iter().copied());
                queue.extend(d.superclass);
            }
            None => return true,
        }
    }
    false
}

/// The method the helper `s` calls through `super`, when it is one this clause makes.
fn helper_target(s: &SynthMethodAst) -> Option<MethodId> {
    let [Stmt::Return(Some(e)) | Stmt::Expr(e)] = s.body.stmts.as_slice() else {
        return None;
    };
    match &e.kind {
        ExprKind::Call {
            kind: InvokeKind::Super,
            target: InvokeTarget::Method(m),
            recv: Some(r),
            ..
        } if matches!(r.kind, ExprKind::Super) => Some(*m),
        _ => None,
    }
}

/// The supertype of the class `cx` describes that a `super` call of a method of class
/// `owner` searches: the superclass when `owner` is a proper superclass, the interface
/// itself when the class implements it directly; `None` otherwise.
///
/// Whether the class implements `owner` directly is read from its definition's interface
/// list (what its declaration copies), not from the declaration, which decodes the class's
/// `Signature` each time: once per `invoke-super`, that made a class with a long signature
/// cost its calls times its signature's parts.
fn searched_super(cx: &Cx<'_>, owner: TypeId) -> Option<JType> {
    let class = cx.class.ty;
    let program = cx.program();
    if owner == class {
        return None;
    }
    let is_interface = cx.with_typer(|t| t.is_interface(owner))?;
    if !is_interface && cx.class.kind.is_interface() {
        return None;
    }
    if is_interface {
        let direct = match program.class(class) {
            Some(def) => def.interfaces.contains(&owner),
            None => program
                .class_decl(class)
                .is_some_and(|d| d.interfaces.contains(&owner)),
        };
        if !direct {
            return None;
        }
        let this = cx.with_typer(|t| t.this_type(class));
        return Some(
            cx.with_typer(|t| t.view_as(&this, owner))
                .unwrap_or_else(|| JType::class(owner)),
        );
    }
    if program.is_subtype(class, owner) != Subtype::Yes {
        return None;
    }
    cx.with_typer(|t| t.super_type(class))
}

/// Builds the helper named `name` that calls `target` through `super` (through supertype
/// `via`) for a call with arguments `args` in the static method `cx` describes; `None` when
/// a type it needs is unknown.
fn build(
    cx: &Cx<'_>,
    target: MethodId,
    args: &[Expr],
    via: &JType,
    name: &str,
) -> Option<SynthMethodAst> {
    let facts = cx.facts;
    let cause = cx.method()?.id;
    let via_typed = crate::typing::Typed::sure(via.clone());
    let (seen, _) =
        cx.with_typer(|t| t.params_of(target, InvokeKind::Super, Some(&via_typed), &[], args))?;
    let by_args = cx
        .with_typer(|t| t.params_with_method_vars(target, InvokeKind::Super))
        .unwrap_or_default();
    let declared = crate::class::util::param_types(facts, target);
    if seen.len() != declared.len() || seen.len() != args.len() {
        return None;
    }
    // Each parameter: its type seen through the supertype when that names no type
    // variable (a class's variables in the static method's code are the method's own, which
    // the instance helper cannot name), else the descriptor's erasure, with the argument of
    // the `super` call cast to the seen type when the class's variables can write it.
    let mut params: Vec<(JType, Option<JType>)> = Vec::with_capacity(seen.len());
    for (i, (through, desc)) in seen.iter().zip(declared).enumerate() {
        let erased = crate::class::util::erased_type(facts, *desc)?;
        let generic = !by_args.get(i).copied().unwrap_or(true);
        if through.sure && generic && crate::class::util::writable(&through.ty, false, 0) {
            params.push((through.ty.clone(), None));
        } else if through.sure
            && generic
            && crate::class::util::writable(&through.ty, true, 0)
            && through.ty != erased
        {
            params.push((erased, Some(through.ty.clone())));
        } else {
            params.push((erased, None));
        }
    }
    // The result: a primitive (or `void`) as the descriptor says, a reference as the
    // method's result seen through the supertype (as the helper's `super` call types it,
    // never as the call site's receiver does) when that names no type variable, else its
    // erasure (legalise casts it where the static method needs more).
    let erased_ret =
        crate::class::util::erased_type(facts, crate::class::util::return_type(facts, target)?)?;
    // A result typed by the method's own type variables: the helper's `super` call infers
    // them from its erased arguments, so only the erasure converts.
    let own_vars = cx
        .with_typer(|t| t.ret_with_method_vars(target, InvokeKind::Super))
        .unwrap_or(false);
    let ret = if erased_ret.is_reference() && !own_vars {
        match cx.with_typer(|t| t.ret_of(target, InvokeKind::Super, &via_typed)) {
            Some(t)
                if t.sure
                    && t.ty.is_reference()
                    && crate::class::util::writable(&t.ty, false, 0) =>
            {
                t.ty
            }
            _ => erased_ret,
        }
    } else {
        erased_ret
    };
    let mut helper = SynthMethodAst::new(
        name.into(),
        MemberKey::Method(cause),
        AccessFlags::PRIVATE,
        ret.clone(),
    );
    let mut call_args = Vec::with_capacity(params.len());
    for (p, seen) in params {
        let local = helper.body.add_local(LocalDecl::param(p.clone()))?;
        helper.params.push(JParam {
            local,
            annotations: Vec::new(),
        });
        let arg = Expr::local(local, p);
        call_args.push(match seen {
            Some(t) => cast(t, arg),
            None => arg,
        });
    }
    helper.throws = declared_throws(cx, target, InvokeKind::Super);
    let this = JType::class(cx.class.ty);
    let call = Expr::synth(
        ExprKind::Call {
            recv: Some(Box::new(Expr::synth(ExprKind::Super, this))),
            target: InvokeTarget::Method(target),
            kind: InvokeKind::Super,
            type_args: Vec::new(),
            args: call_args,
        },
        ret.clone(),
    );
    helper.body.stmts.push(if ret.is_void() {
        Stmt::Expr(call)
    } else {
        Stmt::Return(Some(call))
    });
    Some(helper)
}

/// The name of the helper of the class `cx` describes that calls `m` through `super`,
/// planning it (for a call with `args`, through supertype `via`) when the class has none;
/// `None` when the class has [`MAX_HELPERS`] already, no name is free or the helper cannot
/// be built. A refusal is remembered for the class and method.
fn helper_for(
    cx: &Cx<'_>,
    helpers: &mut Helpers,
    m: MethodId,
    args: &[Expr],
    via: &JType,
) -> Option<Box<str>> {
    let key = (cx.class.ty, m);
    if helpers.refused.contains(&key) {
        return None;
    }
    let found = find_or_plan(cx, helpers, m, args, via);
    if found.is_none() {
        helpers.refused.insert(key);
    }
    found
}

/// [`helper_for`] without the memory of refusals.
fn find_or_plan(
    cx: &Cx<'_>,
    helpers: &mut Helpers,
    m: MethodId,
    args: &[Expr],
    via: &JType,
) -> Option<Box<str>> {
    let class = cx.class.ty;
    let known = helpers.existing(cx);
    if let Some((_, n)) = known.iter().find(|(t, _)| *t == Some(m)) {
        return Some(n.clone());
    }
    let printed = cx.facts.plan.aliases().method_name(cx.symbols(), m);
    let base = format!("{SUPER_PREFIX}{printed}");
    // A helper whose body finish set aside: the one of this name whose parameters are those
    // this call's helper takes, when it surely calls the same method (a superclass's, with
    // no interface method its name and parameters could stand for, and a name no other
    // method of the supertypes could have given it: `dexrs$super$m$2` is also the first
    // helper of a method printed `m$2`).
    if known
        .iter()
        .any(|(t, n)| t.is_none() && is_helper_name(n, &base))
    {
        let owner_is_class = cx
            .symbols()
            .get_method(m)
            .and_then(|s| cx.with_typer(|t| t.is_interface(s.class)))
            == Some(false);
        let key = crate::expr::overload::key_of(cx, m);
        let probe = build(cx, m, args, via, &base)?;
        let wanted = param_types(&probe);
        let found: Vec<usize> = known
            .iter()
            .enumerate()
            .filter(|(_, (t, n))| {
                t.is_none()
                    && is_helper_name(n, &base)
                    && cx
                        .class
                        .synth_method(n)
                        .is_some_and(|s| !s.access.is_static() && param_types(s) == wanted)
            })
            .map(|(i, _)| i)
            .collect();
        if let ([i], true, Some(key)) = (found.as_slice(), owner_is_class, key) {
            let unambiguous = known.get(*i).is_some_and(|(_, n)| {
                other_owners(n, printed)
                    .into_iter()
                    .all(|o| !supertypes_declare(cx, o))
            });
            if unambiguous && !iface_declares(cx, printed, &key) {
                let entry = known.get_mut(*i)?;
                entry.0 = Some(m);
                return Some(entry.1.clone());
            }
        }
    }
    if helpers.existing(cx).len() >= MAX_HELPERS {
        return None;
    }
    let taken = helpers.taken(cx);
    let name: Box<str> = (1..=MAX_HELPERS)
        .map(|k| {
            if k == 1 {
                base.clone()
            } else {
                format!("{base}${k}")
            }
        })
        .find(|n| cx.charge(1) && !taken.contains(n.as_str()))?
        .into();
    let helper = build(cx, m, args, via, &name)?;
    helpers.taken(cx).insert(name.clone());
    helpers
        .names
        .entry(class)
        .or_default()
        .push((Some(m), name.clone()));
    helpers.new.push((class, helper));
    Some(name)
}

/// Whether `r`, the receiver of an `invoke-super`, is another object than `this`.
const fn other_object(r: &Expr) -> bool {
    !matches!(
        r.kind,
        ExprKind::Super | ExprKind::OuterSuper(_) | ExprKind::This | ExprKind::OuterThis(_)
    )
}

/// Rewrites `e` when it is an `invoke-super` on another object than `this`.
fn rewrite_expr(cx: &Cx<'_>, e: &mut Expr, helpers: &mut Helpers) -> bool {
    let ExprKind::Call {
        recv: Some(r),
        target: InvokeTarget::Method(m),
        kind: InvokeKind::Super,
        type_args,
        args,
    } = &e.kind
    else {
        return false;
    };
    if cx.method().is_none() || !type_args.is_empty() || !other_object(r) {
        return false;
    }
    let class = cx.class.ty;
    let Some(owner) = cx.symbols().get_method(*m).map(|s| s.class) else {
        return false;
    };
    let Some(via) = searched_super(cx, owner) else {
        return false;
    };
    // The receiver: the class, or a subclass (cast to the class).
    let Some(rt) = cx.sure_type(r) else {
        return false;
    };
    let JType::Class { ty: rc, .. } = cx.erasure(&rt) else {
        return false;
    };
    let upcast = if rc == class {
        false
    } else if cx.subtype(&JType::class(rc), &JType::class(class)) == Subtype::Yes {
        true
    } else {
        return false;
    };
    let (m, args) = (*m, args.clone());
    let Some(name) = helper_for(cx, helpers, m, &args, &via) else {
        return false;
    };
    let mut recv = walk::take_expr(match &mut e.kind {
        ExprKind::Call { recv: Some(r), .. } => r,
        _ => return false,
    });
    if upcast {
        // Raw: the class's type variables are not in scope in a static method.
        recv = cast(JType::class(class), recv);
    }
    let ty = e.ty.clone();
    walk::replace_expr(
        e,
        Expr::synth(
            ExprKind::SynthCall {
                class,
                name,
                recv: Some(Box::new(recv)),
                type_args: Vec::new(),
                args,
            },
            ty,
        ),
    );
    true
}

/// Whether `m`'s body holds an `invoke-super` on something other than `this`.
fn has_raw_super(m: &dexrs_ast::MethodAst) -> bool {
    walk::any_expr(&m.body.stmts, |e| {
        matches!(
            &e.kind,
            ExprKind::Call {
                kind: InvokeKind::Super,
                recv: Some(r),
                ..
            } if other_object(r)
        )
    })
}

/// Runs the clause over every method of `unit`.
pub(crate) fn run(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let mut helpers = Helpers::default();
    let changed = rewrite_methods(
        unit,
        facts,
        fuel,
        |m| m.hidden.is_none() && has_raw_super(m),
        |cx, stmts| {
            let cx: &Cx<'_> = cx;
            walk::rewrite_exprs(stmts, |e| rewrite_expr(cx, e, &mut helpers)).changed
        },
    );
    for (class, helper) in helpers.new {
        if let Some(c) = unit.classes.iter_mut().find(|c| c.ty == class) {
            if c.synth_method(&helper.name).is_none() {
                c.members.push(MemberAst::Synth(helper));
            }
        }
    }
    changed
}
