//! Legalise's receiver clause for method calls, the counterpart of the field clause: a call
//! that member lookup from the receiver's static type (JLS §15.12.1) would bind to another
//! method than the one called is written through a cast of the receiver to the class the
//! reference names, `((Declaring) recv).m(..)`.
//!
//! Two cases make lookup from the receiver's type `R` bind elsewhere when `R` is a proper
//! subclass of the reference's class `D`:
//! - the called method is private (`invoke-direct`): private methods are not inherited
//!   (JLS §8.4.8), so `recv.m()` names nothing of `R`'s or another class's method; d8 and the
//!   accessors pass both produce this (`s.who()` for `((Outer) s).who()`);
//! - a class from `R` up to `D` (exclusive) declares a method of the same name and descriptor
//!   that does not override the called one: a private or static method, or one that cannot
//!   override it across packages (the called method package-private in another package).
//!
//! Overloads of another descriptor are the overload clause's. The superclass chain is
//! followed through classes the program describes (DEX-defined or in the class set), at most
//! 64 of them; a call whose chain leaves them is left as it is. `super` calls, static calls
//! and receivers of an interface type the reference's class does not extend by superclasses
//! are left alone, except that a private or static method of the receiver's own class with
//! the same name and descriptor always takes the cast. An extern call (`docs/DEOBF.md`
//! §2.2) is judged the same way, keyed on the class, name and descriptor it names.
//!
//! Lookup is by printed name (`docs/DECOMPILE.md` §8, "Legalise and printed names"): the
//! called method's alias against each DEX class's methods under their aliases, so that a
//! method the alias table renamed to the name of another class's method is seen as javac
//! sees it; which method dispatch reaches stays the model's resolution of the reference.
//! Methods of the called method's DEX name count too ([`LookupNames`]): they can only add a
//! cast, and keep the output with no plugin what it was before lookups went by printed
//! names.

use dexrs_ast::{Expr, ExprKind, JType, UnitAst};
use dexrs_ir::Fuel;
use std::collections::BTreeMap;

use dexrs_model::{AccessFlags, InvokeKind, MethodId, Subtype, TypeId};

use crate::expr::cx::{Cx, rewrite_code, rewrite_inits};
use crate::expr::overload::{LookupNames, methods_named};
use crate::expr::util::cast;
use crate::facts::UnitFacts;
use crate::walk;

/// How many superclasses the lookup follows.
const MAX_CHAIN: usize = 64;

/// The package part of class descriptor `d` (`La/b/C;` gives `La/b`).
fn package(d: &str) -> &str {
    d.rsplit_once('/').map_or("", |(p, _)| p)
}

/// Whether access flags `a` are package-private (none of public, protected, private).
const fn package_private(a: AccessFlags) -> bool {
    !a.is_public() && !a.is_protected() && !a.is_private()
}

/// What a class declares under a method's name and descriptor.
#[derive(Clone, Copy, Debug)]
enum Declared {
    /// The program does not describe the class.
    Unknown,
    /// No such method.
    Nothing,
    /// A method with these access flags.
    Method(AccessFlags),
}

/// The method named as `names` say with descriptor `desc` that class `ty` declares itself;
/// a DEX class's methods are found through the pass run's index by printed and DEX name, a
/// framework class's by their own names.
fn declared(cx: &Cx<'_>, ty: TypeId, names: LookupNames<'_>, desc: &str) -> Declared {
    let symbols = cx.symbols();
    let program = cx.program();
    let found = if let Some(def) = program.class(ty) {
        methods_named(cx, ty, def, names).into_iter().find_map(|i| {
            let md = def.methods.get(i)?;
            cx.charge(1);
            let s = symbols.get_method(md.id)?;
            (symbols.proto_descriptor(s.proto) == desc).then_some(md.access)
        })
    } else if program.class_decl(ty).is_some() {
        names.iter().find_map(|name| {
            let methods = program.framework_methods(ty, name);
            cx.charge(methods.len() as u64 + 1);
            methods
                .iter()
                .find(|fm| &*fm.descriptor == desc)
                .map(|fm| fm.decl.access)
        })
    } else {
        return Declared::Unknown;
    };
    found.map_or(Declared::Nothing, Declared::Method)
}

/// Whether a call of `m` (invoked as `kind`, reference class `owner`) on a receiver of class
/// `from` would bind another method; `None` when it cannot tell.
fn binds_elsewhere(
    cx: &Cx<'_>,
    m: MethodId,
    kind: InvokeKind,
    from: TypeId,
    owner: TypeId,
) -> Option<bool> {
    let symbols = cx.symbols();
    let sym = symbols.get_method(m)?;
    let names = LookupNames::of_method(cx, m)?;
    let desc = symbols.proto_descriptor(sym.proto);
    // The called method's declaration decides what can override it.
    let target = cx.program().resolve_method_decl(m, kind);
    lookup_binds_elsewhere(cx, (names, &desc), kind, target.as_ref(), from, owner)
}

/// Whether a call of the method named as `names` say with descriptor `desc`, invoked as
/// `kind`, whose declaration is `target`, would bind another method from a receiver of
/// class `from` than from the reference's class `owner`; `None` when it cannot tell.
fn lookup_binds_elsewhere(
    cx: &Cx<'_>,
    (names, desc): (LookupNames<'_>, &str),
    kind: InvokeKind,
    target: Option<&(TypeId, dexrs_model::MethodDecl)>,
    from: TypeId,
    owner: TypeId,
) -> Option<bool> {
    let symbols = cx.symbols();
    let program = cx.program();
    let subclass = cx.subtype(&JType::class(from), &JType::class(owner)) == Subtype::Yes;
    if !subclass {
        return Some(false);
    }
    // A private method is no member of a subclass.
    if kind == InvokeKind::Direct {
        return Some(true);
    }
    let target_pkg = target
        .filter(|(_, d)| package_private(d.access))
        .map(|(t, _)| package(symbols.type_desc(*t)));
    let mut cur = from;
    for _ in 0..MAX_CHAIN {
        if cur == owner {
            return Some(false);
        }
        match declared(cx, cur, names, desc) {
            Declared::Unknown => return None,
            Declared::Nothing => {}
            Declared::Method(access) => {
                if access.is_private() || access.is_static() {
                    return Some(true);
                }
                if let Some(p) = target_pkg {
                    if package(symbols.type_desc(cur)) != p {
                        return Some(true);
                    }
                }
                // An override: lookup finds it, and dispatch reaches the same method.
                return Some(false);
            }
        }
        match program.superclass(cur) {
            Some(s) => cur = s,
            // An interface reference: only the receiver's own class matters.
            None => return Some(false),
        }
    }
    None
}

/// The receiver `recv` (of class `from`) seen as class `owner`, with the type arguments
/// its type has for it when the signatures give them, else raw.
fn view(cx: &Cx<'_>, recv: &JType, owner: TypeId) -> JType {
    cx.with_typer(|t| t.view_as(recv, owner))
        .unwrap_or_else(|| JType::class(owner))
}

/// What [`binds_elsewhere`] answered, per called method, invocation kind and receiver class,
/// for the bodies of one run of the clause.
type Answers = BTreeMap<(MethodId, u8, TypeId), Option<bool>>;

/// A key for invocation kind `k` in [`Answers`].
const fn kind_key(k: InvokeKind) -> u8 {
    match k {
        InvokeKind::Direct => 0,
        InvokeKind::Virtual => 1,
        InvokeKind::Interface => 2,
        _ => 3,
    }
}

/// Casts the receiver of extern call `e` when lookup from its type would bind another
/// method than the one its class, name and descriptor name.
fn rewrite_extern(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let ExprKind::ExternCall {
        recv: Some(recv),
        class,
        name,
        descriptor,
        kind,
        ..
    } = &mut e.kind
    else {
        return false;
    };
    if matches!(kind, InvokeKind::Super | InvokeKind::Static)
        || matches!(recv.kind, ExprKind::Super | ExprKind::OuterSuper(_))
    {
        return false;
    }
    let owner = *class;
    let Some(rt) = cx.sure_type(recv) else {
        return false;
    };
    let JType::Class { ty: from, .. } = cx.erasure(&rt) else {
        return false;
    };
    if from == owner {
        return false;
    }
    let target = dexrs_types::resolve_framework_method(cx.program(), owner, name, descriptor);
    let key = (LookupNames::new(name, None), &**descriptor);
    if lookup_binds_elsewhere(cx, key, *kind, target.as_ref(), from, owner) != Some(true) {
        return false;
    }
    let to = view(cx, &rt, owner);
    let old = walk::take_expr(recv);
    walk::replace_expr(recv, cast(to, old));
    true
}

/// Casts the receiver of call `e` when lookup from its type would bind another method.
fn rewrite_expr(cx: &Cx<'_>, e: &mut Expr, answers: &mut Answers) -> bool {
    if matches!(e.kind, ExprKind::ExternCall { .. }) {
        return rewrite_extern(cx, e);
    }
    let ExprKind::Call {
        recv: Some(recv),
        target,
        kind,
        ..
    } = &mut e.kind
    else {
        return false;
    };
    if matches!(kind, InvokeKind::Super | InvokeKind::Static)
        || matches!(recv.kind, ExprKind::Super | ExprKind::OuterSuper(_))
    {
        return false;
    }
    let Some(m) = target.method() else {
        return false;
    };
    let Some(owner) = cx.symbols().get_method(m).map(|s| s.class) else {
        return false;
    };
    if matches!(recv.kind, ExprKind::This) && cx.class.ty == owner {
        return false;
    }
    let Some(rt) = cx.sure_type(recv) else {
        return false;
    };
    let Some(from) = cx.erased_class(&rt) else {
        return false;
    };
    if from == owner {
        return false;
    }
    let answer = *answers
        .entry((m, kind_key(*kind), from))
        .or_insert_with(|| binds_elsewhere(cx, m, *kind, from, owner));
    if answer != Some(true) {
        return false;
    }
    let to = view(cx, &rt, owner);
    let old = walk::take_expr(recv);
    walk::replace_expr(recv, cast(to, old));
    true
}

/// Runs the clause over every body and initialiser of `unit`.
pub(crate) fn run(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let mut answers = Answers::new();
    let a = rewrite_code(
        unit,
        facts,
        fuel,
        |m| {
            walk::any_expr(&m.body.stmts, |e| {
                matches!(
                    e.kind,
                    ExprKind::Call { recv: Some(_), .. }
                        | ExprKind::ExternCall { recv: Some(_), .. }
                )
            })
        },
        super::rewrites_synth,
        |cx, stmts| {
            let cx: &Cx<'_> = cx;
            walk::rewrite_exprs(stmts, |e| rewrite_expr(cx, e, &mut answers)).changed
        },
    );
    let b = rewrite_inits(unit, facts, fuel, |cx, e, _| {
        let cx: &Cx<'_> = cx;
        walk::rewrite_expr_tree(e, |x| rewrite_expr(cx, x, &mut answers)).changed
    });
    a | b
}

#[cfg(test)]
mod tests {
    use super::package;

    #[test]
    fn packages_of_descriptors() {
        assert_eq!(package("La/b/C;"), "La/b");
        assert_eq!(package("LC;"), "");
        assert_ne!(package("La/C;"), package("Lb/C;"));
    }
}
