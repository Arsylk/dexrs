//! Supertypes R8 left unimplemented (`docs/DECOMPILE.md` §9): the erased form of a method
//! that a printed generic supertype requires.
//!
//! R8 merges a bridge into its target and keeps only the erased form (`compare(Object,
//! Object)`, `compareTo(Object)`, `Object next()`), while the class's `Signature` still
//! names the generic supertype (`implements Comparator<c>`). Printed as it is, javac rejects
//! the class: it does not implement `compare(c, c)`, or `compare(Object, Object)` clashes
//! with it by erasure, or `Object next()` has an incompatible return type. Such a method
//! prints with the parameter and return types the supertype requires, substituted through
//! the class's view of it (`public int compare(c o1, c o2)`), so that javac regenerates the
//! bridge; its leading casts become no-ops. A narrowed return type casts the returned values
//! that are not of it ([`cast_returns`]): R8 erases what the method returns along with it
//! (a field whose `Signature` names the source type while its descriptor says `Object`).
//!
//! A method takes the substituted form when its class prints its generic header, the method
//! is an instance method that is neither private, generic itself (no `Signature` of its
//! own) nor a bridge javac regenerates (a bridge whose target R8 renamed prints, and takes
//! the form too: `add(int, l)` calling the renamed `m0(int, l)` in a class extending
//! `ArrayList<l>`), and a method it overrides has a generic signature without
//! type parameters of its own whose parameter types, substituted with the type arguments
//! through which the class sees the overridden method's class, erase to other types than
//! the method's descriptor (or whose return type does, or whose return type is a type
//! variable the descriptor's `Object` stands for), while neither the class nor any of its
//! supertypes declares another method of that name with those erased parameter types (a
//! bridge beside its target, an overload, or an inherited implementation: kotlinc's bridge
//! `compare(Object, Object)` calling the `compare(String, String)` an open superclass
//! declares, which the narrowed form would override and so call itself). The return type
//! then prints substituted whenever it differs from the descriptor's (`V put(K, V)`, not
//! `Object put(K, V)`, which javac rejects against `Map<K, V>`'s). The overridden method's
//! signature comes from the declarations view, framework methods included; a signature
//! naming a type variable of an enclosing class, a parameter type that does not print, or a
//! class view that is raw leaves the method as it is.
//!
//! The casts [`cast_returns`] adds are the price of the narrowed return javac requires: a
//! value the erased form returns unchecked is cast to the narrowed class, which can throw
//! only where the original program held a value of another class under the supertype's type
//! argument (heap pollution through a raw or unchecked path). A type variable takes an
//! unchecked cast, which never throws.

use std::collections::BTreeSet;

use dexrs_ast::{Expr, ExprKind, JType, Literal, Stmt};
use dexrs_idioms::walk::{self, PartMut};
use dexrs_model::{ClassDef, ClassId, MethodDef, MethodId, Overridden, Program, Symbols, TypeId};
use dexrs_types::signature::{SigType, SigTypeArg, parse_method};
use dexrs_types::{Type, TypeArg, TypeVar, TypeVarOwner, UnitSignatures, Variance};

/// The printed types of a method that takes the form its generic supertype requires.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Substituted {
    /// The parameter types.
    pub params: Vec<JType>,
    /// The return type, when it differs from the descriptor's.
    pub ret: Option<JType>,
}

/// The substituted form of method `m` (`def` in class `class`), or `None` when it keeps its
/// own (module docs). `generic_header` says whether the class prints its generic header.
/// `erased` lists the classes printed with erased headers.
pub(crate) fn substituted(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    class: &ClassDef,
    def: &MethodDef,
    generic_header: bool,
    erased: &BTreeSet<ClassId>,
) -> Option<Substituted> {
    let access = program.method_decl(def.id).map_or(def.access, |d| d.access);
    if !generic_header
        || access.is_static()
        || access.is_private()
        || access.is_constructor()
        || sigs.method(def.id).is_some_and(|g| g.from_signature)
        || crate::plan::bridges::regenerated(program, class, def, erased).is_some()
    {
        return None;
    }
    let s = program.symbols();
    let sym = s.get_method(def.id)?;
    let name = s.get_string(sym.name)?;
    if name == "<init>" || name == "<clinit>" {
        return None;
    }
    let proto = s.get_proto(sym.proto)?;
    let own_params: Vec<Type> = proto
        .params
        .iter()
        .map(|&t| Type::of_descriptor(s, t))
        .collect::<Option<_>>()?;
    let own_ret = Type::of_descriptor(s, proto.ret);
    let this = sigs.this_type(class.ty);
    for o in program.overridden_by(def.id) {
        let Some((declaring, signature)) = overridden_signature(program, &o) else {
            continue;
        };
        if declaring == class.ty {
            continue;
        }
        let Some(found) = substitute(program, sigs, &this, declaring, &signature) else {
            continue;
        };
        let (params, ret) = found;
        if params.len() != own_params.len() {
            continue;
        }
        let erased: Vec<Type> = params.iter().map(|t| sigs.erasure(program, t)).collect();
        let params_differ = erased != own_params;
        // The substituted return, when the descriptor's is a reference type it differs from:
        // by erasure (a narrowed class), or only as a type (`V` standing for `Object`).
        let ret_new = match (&ret, &own_ret) {
            (Some(r), Some(own)) if matches!(own, Type::Class { .. } | Type::Array(_)) => {
                (r != own).then_some(r)
            }
            _ => None,
        };
        let ret_differs =
            ret_new.is_some_and(|r| own_ret.as_ref() != Some(&sigs.erasure(program, r)));
        // A type variable (or an array of one) the descriptor's erasure stands for: the
        // erased return does not override the supertype's (JLS §8.4.8.3).
        let ret_var = ret_new.is_some_and(is_type_var);
        if !params_differ && !ret_differs && !ret_var {
            continue;
        }
        // The supertype's types only narrow the method's: each erases to a subtype of the
        // descriptor's.
        let narrows = erased
            .iter()
            .zip(&own_params)
            .all(|(new, own)| narrower(program, new, own))
            && match (&ret, &own_ret) {
                (Some(r), Some(own)) if ret_differs => {
                    narrower(program, &sigs.erasure(program, r), own)
                }
                _ => true,
            };
        if !narrows {
            continue;
        }
        if params_differ
            && (declares(s, class, def.id, sym.name, &erased)
                || inherits(program, class.ty, name, &erased))
        {
            continue;
        }
        let params: Vec<JType> = params
            .iter()
            .map(|t| dexrs_idioms::type_to_jtype(t, sigs))
            .collect::<Option<_>>()?;
        let ret = match ret_new.map(|r| dexrs_idioms::type_to_jtype(r, sigs)) {
            Some(Some(r)) => Some(r),
            // A return that must change and does not print leaves the method as it is.
            Some(None) if ret_differs || ret_var => return None,
            Some(None) | None => None,
        };
        return Some(Substituted { params, ret });
    }
    None
}

/// How deep [`cast_returns`] follows nested statement lists.
const MAX_RETURN_WALK: usize = 512;

/// Casts the value of every `return` of `stmts` (outside lambda bodies and local classes)
/// whose class is not a subclass of the class of `ret`, the narrowed return type the method
/// now declares: R8 erased the type of what the method returns along with its own (a field
/// whose `Signature` names the source type while its descriptor says `Object`), and the
/// value is of the narrowed type, which the supertype's callers rely on.
pub(crate) fn cast_returns(program: &Program<'_>, stmts: &mut [Stmt], ret: &JType) {
    cast_in(program, stmts, ret, 0);
}

fn cast_in(program: &Program<'_>, stmts: &mut [Stmt], ret: &JType, depth: usize) {
    if depth > MAX_RETURN_WALK {
        return;
    }
    for s in stmts {
        if let Stmt::Return(Some(e)) = s {
            if needs_cast(program, &e.ty, ret) {
                // The cast stands for no instruction; its operand keeps its provenance.
                let old = std::mem::replace(e, Expr::lit(Literal::Null, JType::Null));
                *e = Expr::new(
                    ExprKind::Cast {
                        ty: ret.clone(),
                        e: Box::new(old),
                    },
                    ret.clone(),
                    None,
                );
            }
            continue;
        }
        walk::stmt_parts_mut(s, &mut |part| match part {
            PartMut::Stmts(list) => cast_in(program, list, ret, depth + 1),
            PartMut::Stmt(one) => cast_in(program, std::slice::from_mut(one), ret, depth + 1),
            PartMut::Expr(_) => {}
        });
    }
}

/// Whether a value of type `from` needs a cast to be returned as `to`: both are classes and
/// `from`'s is not `to`'s or a subclass of it, both are arrays whose components need one,
/// `to` is an array and `from` is `java.lang.Object`, or `to` is a type variable and `from`
/// is a class, an array or another type variable (an unchecked cast, legal whatever its
/// bound, which never throws).
fn needs_cast(program: &Program<'_>, from: &JType, to: &JType) -> bool {
    match (from, to) {
        (JType::Array(a), JType::Array(b)) => needs_cast(program, a, b),
        (_, JType::TypeVar { .. }) => {
            matches!(
                from,
                JType::Class { .. } | JType::Array(_) | JType::TypeVar { .. }
            ) && from != to
        }
        (_, JType::Array(_)) => from.class_id() == Some(program.object_type()),
        _ => match (from.class_id(), to.class_id()) {
            (Some(a), Some(b)) => a != b && program.is_subtype(a, b) != dexrs_model::Subtype::Yes,
            _ => false,
        },
    }
}

/// The class declaring overridden method `o` and its generic signature, when it has one.
fn overridden_signature(program: &Program<'_>, o: &Overridden) -> Option<(TypeId, String)> {
    let s = program.symbols();
    match o {
        Overridden::Method(id) => {
            let declaring = s.get_method(*id)?.class;
            let sig = program.method_decl(*id)?.signature?;
            Some((declaring, sig.into()))
        }
        Overridden::Framework {
            ty,
            name,
            descriptor,
        } => {
            let sig = program
                .framework_methods(*ty, name)
                .into_iter()
                .find(|f| f.descriptor == *descriptor)?
                .decl
                .signature?;
            Some((*ty, sig.into()))
        }
    }
}

/// The parameter and return types of the method signature `signature` of class
/// `declaring`, its type variables replaced by the type arguments through which `this`
/// sees that class; `None` for a generic method, a raw view, or a type variable the class
/// does not declare.
fn substitute(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    this: &Type,
    declaring: TypeId,
    signature: &str,
) -> Option<(Vec<Type>, Option<Type>)> {
    let sig = parse_method(signature).ok()?;
    if !sig.type_params.is_empty() {
        return None;
    }
    let args = sigs.as_super(this, declaring)?;
    let vars: Vec<&str> = sigs
        .class(declaring)?
        .type_params
        .iter()
        .map(|p| p.name.as_ref())
        .collect();
    let s = program.symbols();
    let owner = TypeVarOwner::Class(declaring);
    let one = |t: &SigType| -> Option<Type> {
        let t = sig_type(s, t, &vars, declaring)?;
        sigs.substitute_class_args(&t, owner, &args)
    };
    let params = sig.params.iter().map(one).collect::<Option<Vec<_>>>()?;
    let ret = match &sig.ret {
        Some(r) => Some(one(r)?),
        None => None,
    };
    Some((params, ret))
}

/// The type a signature spells, its type variables those of class `owner` named `vars`;
/// `None` for a class the program does not intern, a variable `owner` does not declare, or
/// a class nested in a parameterized one (whose outer arguments [`Type`] cannot hold).
pub(crate) fn sig_type(s: &Symbols, t: &SigType, vars: &[&str], owner: TypeId) -> Option<Type> {
    match t {
        SigType::Base(p) => Some(Type::Prim(*p)),
        SigType::TypeVar(name) => {
            let index = vars.iter().position(|v| *v == name.as_ref())?;
            Some(Type::TypeVar(TypeVar {
                owner: TypeVarOwner::Class(owner),
                index: u16::try_from(index).ok()?,
            }))
        }
        SigType::Array { dims, elem } => {
            let mut out = sig_type(s, elem, vars, owner)?;
            for _ in 0..*dims {
                out = Type::Array(Box::new(out));
            }
            Some(out)
        }
        SigType::Class(c) => {
            let (last, outer) = c.parts.split_last()?;
            if outer.iter().any(|p| !p.args.is_empty()) {
                return None;
            }
            let ty = s.lookup_type(&c.descriptor())?;
            let args = last
                .args
                .iter()
                .map(|a| {
                    Some(match a {
                        SigTypeArg::Any => TypeArg::Wildcard(None),
                        SigTypeArg::Exact(t) => TypeArg::Type(sig_type(s, t, vars, owner)?),
                        SigTypeArg::Extends(t) => TypeArg::Wildcard(Some((
                            Variance::Extends,
                            sig_type(s, t, vars, owner)?,
                        ))),
                        SigTypeArg::Super(t) => {
                            TypeArg::Wildcard(Some((Variance::Super, sig_type(s, t, vars, owner)?)))
                        }
                    })
                })
                .collect::<Option<Box<[_]>>>()?;
            Some(Type::Class { ty, args })
        }
    }
}

/// Whether erased type `new` is `own` or a subtype of it: a subclass, an array of
/// subtypes of the same dimensions, or any reference type for `java.lang.Object`.
pub(crate) fn narrower(program: &Program<'_>, new: &Type, own: &Type) -> bool {
    match (new, own) {
        (Type::Class { .. } | Type::Array(_), Type::Class { ty: b, .. })
            if *b == program.object_type() =>
        {
            true
        }
        (Type::Class { ty: a, .. }, Type::Class { ty: b, .. }) => {
            a == b || program.is_subtype(*a, *b) == dexrs_model::Subtype::Yes
        }
        (Type::Array(a), Type::Array(b)) => narrower(program, a, b),
        (a, b) => a == b,
    }
}

/// Whether class `class` declares a method other than `except` named `name` whose
/// parameters are `params` (erased).
fn declares(
    s: &Symbols,
    class: &ClassDef,
    except: MethodId,
    name: dexrs_model::StringId,
    params: &[Type],
) -> bool {
    class.methods.iter().any(|m| {
        m.id != except
            && s.get_method(m.id).is_some_and(|x| {
                x.name == name
                    && s.get_proto(x.proto).is_some_and(|p| {
                        p.params.len() == params.len()
                            && p.params
                                .iter()
                                .zip(params)
                                .all(|(&a, b)| Type::of_descriptor(s, a).as_ref() == Some(b))
                    })
            })
    })
}

/// Whether `t` is a type variable or an array of one.
pub(crate) fn is_type_var(t: &Type) -> bool {
    match t {
        Type::TypeVar(_) => true,
        Type::Array(e) => is_type_var(e),
        _ => false,
    }
}

/// How many supertypes [`inherits`] visits at most; past it the method counts as inherited,
/// which leaves it in its erased form.
const MAX_INHERITED_WALK: usize = 4096;

/// Whether a proper supertype of class `ty` (a superclass or an interface, of the program or
/// the framework) declares an instance method named `name` that is neither private nor a
/// constructor and whose parameters erase to `params`: a method taking the substituted form
/// would override it.
pub(crate) fn inherits(program: &Program<'_>, ty: TypeId, name: &str, params: &[Type]) -> bool {
    inherits_except(program, ty, name, params, &BTreeSet::new())
}

/// [`inherits`], the methods of `renamed` not counted: they print under another name.
pub(crate) fn inherits_except(
    program: &Program<'_>,
    ty: TypeId,
    name: &str,
    params: &[Type],
    renamed: &BTreeSet<MethodId>,
) -> bool {
    let s = program.symbols();
    let mut queue: Vec<TypeId> = Vec::new();
    let mut seen: BTreeSet<TypeId> = BTreeSet::from([ty]);
    let push = |t: TypeId, queue: &mut Vec<TypeId>, seen: &mut BTreeSet<TypeId>| {
        if let Some(d) = program.class_decl(t) {
            for sup in d.superclass.into_iter().chain(d.interfaces.iter().copied()) {
                if seen.insert(sup) {
                    queue.push(sup);
                }
            }
        }
    };
    push(ty, &mut queue, &mut seen);
    let mut visited = 0usize;
    while let Some(t) = queue.pop() {
        visited += 1;
        if visited > MAX_INHERITED_WALK {
            return true;
        }
        let found = if let Some(def) = program.class(t) {
            def.methods.iter().any(|m| {
                !m.access.is_static()
                    && !m.access.is_private()
                    && !m.access.is_constructor()
                    && !renamed.contains(&m.id)
                    && s.get_method(m.id).is_some_and(|x| {
                        s.get_string(x.name) == Some(name)
                            && s.get_proto(x.proto).is_some_and(|p| {
                                p.params.len() == params.len()
                                    && p.params.iter().zip(params).all(|(&a, b)| {
                                        Type::of_descriptor(s, a).as_ref() == Some(b)
                                    })
                            })
                    })
            })
        } else {
            program.framework_methods(t, name).iter().any(|f| {
                !f.decl.access.is_static()
                    && !f.decl.access.is_private()
                    && !f.decl.access.is_constructor()
                    && descriptor_params(s, &f.descriptor).is_some_and(|p| p == params)
            })
        };
        if found {
            return true;
        }
        push(t, &mut queue, &mut seen);
    }
    false
}

/// The parameter types of method descriptor `d`, `None` when one is not interned.
fn descriptor_params(s: &Symbols, d: &str) -> Option<Vec<Type>> {
    let inner = d.strip_prefix('(')?.split_once(')')?.0;
    let mut out = Vec::new();
    let mut rest = inner;
    while !rest.is_empty() {
        let dims = rest.len() - rest.trim_start_matches('[').len();
        let after = rest.get(dims..)?;
        let len = if after.starts_with('L') {
            after.find(';')?.checked_add(1)?
        } else {
            1
        };
        let end = dims.checked_add(len)?;
        let one = rest.get(..end)?;
        out.push(Type::of_descriptor(s, s.lookup_type(one)?)?);
        rest = rest.get(end..)?;
    }
    Some(out)
}
