//! Legalise's captured-type clause: a variable an anonymous or local class captures has, in
//! the class's code, the declared type of the variable it names in the code that holds the
//! class. The inner-classes pass reads a captured synthetic field as that variable but types
//! it by the field, which holds the erasure (javac's `val$l` is a raw `List`, with no
//! signature, for a `List<T> l`) or another parameterization (kotlinc's `$f` is a
//! `Function1<T, R>` for a `Function1<? super T, ? extends R> f`); the printed name binds to
//! the enclosing variable, whose type javac checks the class's code against. Where the
//! enclosing variable's declared type (a class or array type) has the erasure of the field's
//! or is a subclass of it that sees it with other type arguments (a `CancellableImpl<Object>`
//! captured as a `Continuation<Unit>`), the captured variable and its reads take the declared
//! type, so that the slot clause after this one casts what javac needs (`l.add((T) o)`), or
//! the body drops a tier at finish.
//!
//! It runs in legalise, not in the inner-classes pass: that pass checks its rewrite on the
//! code as it is, where the cast does not exist yet, and the class passes leave every body
//! the type check accepted as it did (a class pass alone never makes a body fail). A
//! variable typed by a type variable keeps the field's type (its erasure needs the
//! variable's bounds). A class finish places later (not placed in any body here) keeps the
//! field's type. Expressions built on a retyped read (`l.get(0)`) keep the type they were
//! given; the typing recomputes theirs from the declarations.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ClassAst, ExprKind, JType, JTypeArg, JTypeVarOwner, LocalId, LocalRole, MemberAst, Stmt,
    UnitAst,
};
use dexrs_ir::Fuel;
use dexrs_model::{ClassId, Subtype};

use crate::facts::UnitFacts;
use crate::jtype_to_type;
use crate::walk;

/// `t` as anonymous class `c` names it: a type variable of the name of one of `c`'s own type
/// parameters is that one.
fn inside(t: &JType, c: &ClassAst, depth: usize) -> JType {
    if depth > dexrs_ast::MAX_TYPE_DEPTH {
        return t.clone();
    }
    let arg = |x: &JType| inside(x, c, depth + 1);
    match t {
        JType::TypeVar { name, .. } => c
            .type_params
            .iter()
            .position(|p| p.name == *name)
            .and_then(|i| u16::try_from(i).ok())
            .map_or_else(
                || t.clone(),
                |index| JType::TypeVar {
                    owner: JTypeVarOwner::Class(c.ty),
                    index,
                    name: name.clone(),
                },
            ),
        JType::Array(e) => arg(e).array_of(),
        JType::Class { ty, args, outer } => JType::Class {
            ty: *ty,
            args: args
                .iter()
                .map(|a| match a {
                    JTypeArg::Type(x) => JTypeArg::Type(arg(x)),
                    JTypeArg::Extends(x) => JTypeArg::Extends(arg(x)),
                    JTypeArg::Super(x) => JTypeArg::Super(arg(x)),
                    JTypeArg::Any => JTypeArg::Any,
                })
                .collect(),
            outer: outer.clone(),
        },
        other => other.clone(),
    }
}

/// How deep classes nested in each other's methods hand a type inwards.
const NESTED: usize = 8;

/// Runs the clause over `unit`; returns whether it retyped a variable. A class inside a class
/// captures the variable the outer one captured, so the types move inwards a level a round.
pub(crate) fn run(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let mut changed = false;
    for _ in 0..NESTED {
        if !round(unit, facts, fuel) {
            break;
        }
        changed = true;
    }
    changed
}

/// One round of the clause over `unit`.
fn round(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    if fuel.consume(crate::class::util::unit_size(unit)).is_err() {
        return false;
    }
    // The variables each class captures, by the enclosing table's ids.
    let mut captures: BTreeMap<ClassId, BTreeSet<LocalId>> = BTreeMap::new();
    for c in &unit.classes {
        for m in c.methods() {
            for d in &m.body.locals {
                if let LocalRole::Captured(o) = d.role {
                    captures.entry(c.id).or_default().insert(o);
                }
            }
        }
    }
    if captures.is_empty() {
        return false;
    }
    // Each class placed in a method body (a local class declaration, an anonymous class
    // creation, block lambdas included): the declared types its captured variables name in
    // that method's table (the first placement found).
    let mut holders: BTreeMap<ClassId, BTreeMap<LocalId, JType>> = BTreeMap::new();
    for c in &unit.classes {
        for m in c.methods() {
            // With whether it is anonymous.
            let mut placed: Vec<(ClassId, bool)> = Vec::new();
            walk::for_each_stmt(&m.body.stmts, &mut |s| {
                if let Stmt::LocalClass(id) = s {
                    placed.push((*id, false));
                }
            });
            walk::for_each_expr(&m.body.stmts, &mut |e| {
                if let ExprKind::New { body: Some(id), .. } = &e.kind {
                    placed.push((*id, true));
                }
            });
            for (id, anonymous) in placed {
                let Some(os) = captures.get(&id) else {
                    continue;
                };
                // An anonymous class prints without the type parameters its signature
                // declares (kotlinc copies the enclosing method's): their names are the
                // enclosing ones there.
                let own = unit.class(id).filter(|_| anonymous);
                holders.entry(id).or_insert_with(|| {
                    os.iter()
                        .filter_map(|o| {
                            let ty = &m.body.local(*o)?.ty;
                            Some((*o, own.map_or_else(|| ty.clone(), |c| inside(ty, c, 0))))
                        })
                        .collect()
                });
            }
        }
    }
    // Whether `a` is a subclass of `b` that sees it with other type arguments: javac does not
    // convert the one to the other.
    let below = |a: &JType, b: &JType| {
        let (Some(x), JType::Class { ty: y, args, .. }) = (a.class_id(), b) else {
            return false;
        };
        !args.is_empty()
            && facts.program.is_subtype(x, *y) == Subtype::Yes
            && jtype_to_type(b).is_some_and(|b| {
                let view = jtype_to_type(a).and_then(|a| facts.sigs.as_super(&a, *y));
                !matches!(&b, dexrs_types::Type::Class { args, .. } if view.as_ref() == Some(args))
            })
    };
    let mut changed = false;
    for (id, types) in &holders {
        let Some(c) = unit.class_mut(*id) else {
            continue;
        };
        for m in &mut c.members {
            let MemberAst::Method(m) = m else {
                continue;
            };
            let mut retyped: BTreeMap<LocalId, JType> = BTreeMap::new();
            for (j, d) in m.body.locals.iter_mut().enumerate() {
                let LocalRole::Captured(o) = d.role else {
                    continue;
                };
                let Some(declared) = types.get(&o) else {
                    continue;
                };
                if matches!(declared, JType::Class { .. } | JType::Array(_))
                    && *declared != d.ty
                    && (declared.raw() == d.ty.raw() || below(declared, &d.ty))
                {
                    if let Some(l) = LocalId::from_index(j) {
                        d.ty = declared.clone();
                        retyped.insert(l, declared.clone());
                    }
                }
            }
            if retyped.is_empty() {
                continue;
            }
            changed = true;
            walk::rewrite_exprs(&mut m.body.stmts, |e| {
                if let ExprKind::Local(l) = e.kind {
                    if let Some(t) = retyped.get(&l) {
                        if e.ty != *t {
                            e.ty = t.clone();
                            return true;
                        }
                    }
                }
                false
            });
        }
    }
    changed
}
