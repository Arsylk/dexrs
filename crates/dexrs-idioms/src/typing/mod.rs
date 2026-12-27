//! JLS typing of printed expressions: [`java_type`] (`docs/DECOMPILE.md` §8).
//!
//! The SSA type table no longer describes the code once passes rewrite it, so every
//! decision about types in the passes, legalise and finish goes through these rules, which
//! type an expression as javac would type its printed form:
//!
//! - **Members** (JLS §15.11, §15.12): a field or method's declared type, generic when the
//!   unit's signatures give it (the unit's own methods as their declarations print), with
//!   the receiver's type arguments substituted through its view of the declaring class
//!   ([`UnitSignatures::as_super`]); a raw receiver gives the erasure (JLS §4.8). A method's
//!   own type parameters take explicit type arguments, or are inferred from the argument
//!   types (JLS §18.2): the type a parameter must equal (`List<T>` against `List<A>`), else
//!   the least upper bound of the types below it (`T`, `? extends T`), provided it lies
//!   below the types above it (`? super T`); one that stays unbound gives its bound's
//!   erasure where it is the result or an array's element, and leaves a raw class where it
//!   is a type argument (`docs/TYPES.md` §3.2). `getClass()` is
//!   `Class<? extends |R|>` (JLS §4.3.2) and an array's `clone()` its array type (§10.7).
//!   A type that would name a type variable out of scope is erased.
//! - **Conditionals** (JLS §15.25): boolean, numeric (same type; a primitive and its box;
//!   `byte` with `short`; a narrow type with an `int` constant it can represent; otherwise
//!   binary numeric promotion) and reference conditionals (the least upper bound of the
//!   boxed operands).
//! - **Operators**: unary and binary numeric promotion (JLS §5.6) after unboxing, string
//!   concatenation for `+` with a `String` operand (§15.18.1), `boolean` for comparisons,
//!   conditional operators and `instanceof`, the left operand's promoted type for shifts,
//!   `boolean` or promotion for `&`, `|`, `^` (§15.22).
//! - **Others**: a literal's type, a local's declared type, `this` as its class with its
//!   own type variables as arguments, `super` as the generic superclass (as the interface
//!   the class sees, for a member of a direct superinterface: `Iface.super`), `T.class` as
//!   `Class<T>` with primitives boxed (§15.8.2), assignments as their variable, casts,
//!   creations and arrays as written.
//!
//! What the rules cannot decide (a member the program does not describe, a raw node, a
//! lambda, whose type is its target's) falls back to the type the expression carries.
//! Internally every result also says whether it is sure; [`check_types`](crate::check_types)
//! rejects only what is surely wrong. A generic method's result whose type arguments name
//! a type parameter inferred from the arguments is not sure: javac also infers from the
//! assignment or invocation target (JLS §18.5.2), which may give a wider type.
//!
//! # Work
//!
//! A query types each node once (the results are kept for the rest of the query) and
//! spends one work unit per node typed and per step of subtyping or inference. The plain
//! entry points ([`java_type`], [`check_types`](crate::check_types)) run under a budget of
//! [`STEPS_BASE`] plus [`STEPS_PER_NODE`] per statement and expression; the `_with_fuel`
//! ones charge the caller's [`Fuel`]. A query whose budget runs out answers what it
//! cannot decide as not sure, so nothing about it fails, and reports the exhaustion.

mod castable;
pub(crate) mod convert;
mod subtype;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use dexrs_ast::{
    ClassAst, Expr, ExprKind, JBinOp, JType, JTypeArg, JTypeVarOwner, JUnOp, Literal, MethodAst,
};
use dexrs_ir::{Fuel, FuelExhausted, InvokeTarget};
use dexrs_model::{FieldId, InvokeKind, MethodId, Prim, Program, Subtype, TypeId};
use dexrs_types::{Type, TypeArg, TypeVar, TypeVarOwner, UnitSignatures, Variance};

use crate::index::Lookup;
use crate::plan::KnownTypes;
use crate::scope::Scope;

pub use convert::{jtype_to_type, owner_from_j, owner_to_j, type_to_jtype};
pub(crate) use subtype::{Ctx, widens_prim};

/// How deep the typing of one expression follows its operands; past it the expression's
/// own type is used. Twice what `dexrs_ast::verify` accepts.
const TYPE_DEPTH: usize = 2 * dexrs_ast::MAX_DEPTH;

/// How many enclosing classes and methods the scope chain follows.
const SCOPE_CHAIN: usize = 16;

/// The work units a typing query without fuel of its own may spend per statement and
/// expression it types ([`java_type`], [`check_types`](crate::check_types)).
pub const STEPS_PER_NODE: u64 = 256;

/// The work units such a query may spend besides.
pub const STEPS_BASE: u64 = 4_096;

/// The budget of a query without fuel of its own over `nodes` statements and expressions.
pub(crate) fn default_steps(nodes: usize) -> u64 {
    let nodes = u64::try_from(nodes).unwrap_or(u64::MAX);
    STEPS_BASE.saturating_add(STEPS_PER_NODE.saturating_mul(nodes))
}

/// The JLS type of the printed form of `expr` in `scope` (see the module documentation),
/// under a budget of [`STEPS_BASE`] plus [`STEPS_PER_NODE`] per node of `expr`; what the
/// budget does not reach keeps the type it carries.
#[must_use]
pub fn java_type(expr: &Expr, scope: &Scope<'_>) -> JType {
    let nodes = crate::walk::for_each_expr_in(expr, &mut |_| {}).nodes;
    Typer::new(scope, default_steps(nodes)).ty(expr).ty
}

/// [`java_type`], charging `fuel` one work unit per node typed and per step of subtyping
/// and inference.
///
/// # Errors
///
/// [`FuelExhausted`] when the fuel runs out before the type is decided; the fuel is then
/// empty.
pub fn java_type_with_fuel(
    expr: &Expr,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> Result<JType, FuelExhausted> {
    let t = Typer::new(scope, fuel.remaining());
    let ty = t.ty(expr).ty;
    t.settle(fuel)?;
    Ok(ty)
}

/// A type and whether the rules decided it (rather than falling back to a guess).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Typed {
    pub(crate) ty: JType,
    pub(crate) sure: bool,
}

impl Typed {
    pub(crate) const fn sure(ty: JType) -> Self {
        Self { ty, sure: true }
    }

    pub(crate) const fn unsure(ty: JType) -> Self {
        Self { ty, sure: false }
    }

    const fn and(mut self, sure: bool) -> Self {
        self.sure = self.sure && sure;
        self
    }
}

/// A member's declared types, generic where known.
#[derive(Clone, Debug)]
pub(crate) struct MemberSig {
    /// The class that declares it.
    pub(crate) declaring: TypeId,
    /// The parameter types (none for a field).
    pub(crate) params: Vec<Type>,
    /// The result (the field's type for a field).
    pub(crate) ret: Type,
    /// How many type parameters the method declares.
    pub(crate) type_params: usize,
    /// Whether the last parameter is variable-arity.
    pub(crate) varargs: bool,
    /// Whether the member is static.
    pub(crate) is_static: bool,
    /// Whether these are the declared types (not a descriptor's erasure standing in for a
    /// generic declaration the unit's signatures do not hold).
    pub(crate) sure: bool,
}

/// What constrains a method type parameter, from the argument types (JLS §18.2): types
/// it equals, types below it and types above it.
#[derive(Clone, Debug, Default)]
struct VarBounds {
    /// Wildcard arguments met where the variable must equal them: the variable is the
    /// capture of that wildcard (`<T> S<T> of(Class<T>)` of a `Class<? extends X>`).
    captures: Vec<TypeArg>,
    /// Whether the variable occurs in the arguments of a type a raw type argument would have
    /// to be a subtype of (`Seq<? extends Seq<? extends T>>` of a `Seq<Seq>`): no type does.
    unmet: bool,
    /// The upper bounds of the `? extends X` arguments a `? extends T` parameter meets: the
    /// capture of each lies below the variable.
    below: Vec<Type>,
    eq: Vec<Type>,
    lower: Vec<Type>,
    upper: Vec<Type>,
}

impl VarBounds {
    /// Whether nothing constrains the variable.
    fn is_empty(&self) -> bool {
        !self.unmet
            && self.captures.is_empty()
            && self.below.is_empty()
            && self.eq.is_empty()
            && self.lower.is_empty()
            && self.upper.is_empty()
    }
}

/// What a method type parameter of a call is bound to.
#[derive(Clone, Debug)]
struct MethodVar {
    /// The type, or the wildcard whose capture it is.
    arg: TypeArg,
    /// Whether an equality fixes it (JLS §18.4), so that the target of the call cannot
    /// widen it.
    exact: bool,
}

/// How an argument type relates to the parameter type it meets in [`Typer::unify`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bound {
    /// The argument's type is a subtype of the parameter's (compatibility, `? extends`).
    Lower,
    /// The two are the same type (a type argument).
    Equal,
    /// The argument's type is a supertype of the parameter's (`? super`).
    Upper,
}

/// The typing rules over one scope: one query ([`java_type`] or one
/// [`check_types`](crate::check_types) run), with its budget and the types it has computed.
pub(crate) struct Typer<'s, 'a> {
    pub(crate) scope: &'s Scope<'a>,
    lookup: Lookup<'a>,
    /// The budget the query started with.
    start: u64,
    /// The work units left.
    work: Cell<u64>,
    /// Whether a step found the budget spent.
    spent: Cell<bool>,
    /// Whether the node being typed was cut at [`TYPE_DEPTH`] somewhere; its type is then
    /// not kept, so that a later query from nearer by types it in full.
    cut: Cell<bool>,
    /// The types computed, by node address and whether the node was typed standalone (a
    /// call as a receiver). The tree a query types is borrowed for the whole query, so an
    /// address names one node; the map is only looked up, never iterated.
    memo: RefCell<BTreeMap<(usize, bool), Typed>>,
}

/// The types a query decided, by node address and whether the node was typed standalone
/// ([`Typer::into_memo`]).
pub(crate) type TypeMemo = BTreeMap<(usize, bool), Typed>;

impl<'s, 'a> Typer<'s, 'a> {
    /// Seeds the query with the types an earlier query over the same scope decided, of a
    /// tree that is still borrowed, unchanged (so that an address still names its node).
    pub(crate) fn seed(&self, memo: TypeMemo) {
        *self.memo.borrow_mut() = memo;
    }

    /// The types the query decided, its seed included.
    pub(crate) fn into_memo(self) -> TypeMemo {
        self.memo.into_inner()
    }

    /// A query over `scope` with a budget of `units` work units.
    pub(crate) fn new(scope: &'s Scope<'a>, units: u64) -> Self {
        Self {
            scope,
            lookup: Lookup::new(scope.unit(), scope.index()),
            start: units,
            work: Cell::new(units),
            spent: Cell::new(false),
            cut: Cell::new(false),
            memo: RefCell::new(BTreeMap::new()),
        }
    }

    /// Takes one work unit; `false` when none is left (the budget is then spent).
    pub(crate) fn step(&self) -> bool {
        let w = self.work.get();
        if w == 0 {
            self.spent.set(true);
            return false;
        }
        self.work.set(w - 1);
        true
    }

    /// Whether the budget ran out: some answer fell back for lack of work units.
    pub(crate) fn exhausted(&self) -> bool {
        self.spent.get()
    }

    /// Charges `fuel` with the work spent (all of it when the budget ran out).
    pub(crate) fn settle(&self, fuel: &mut Fuel) -> Result<(), FuelExhausted> {
        if self.exhausted() {
            let _ = fuel.consume(fuel.remaining().saturating_add(1));
            return Err(FuelExhausted);
        }
        fuel.consume(self.start.saturating_sub(self.work.get()))
    }

    pub(crate) fn program(&self) -> &'a Program<'a> {
        self.scope.program()
    }

    pub(crate) fn sigs(&self) -> &'a UnitSignatures {
        self.scope.sigs()
    }

    pub(crate) fn known(&self) -> &'a KnownTypes {
        self.scope.known()
    }

    // -----------------------------------------------------------------------------------
    // The unit's declarations

    /// The unit's class of type `ty`.
    pub(crate) fn unit_class(&self, ty: TypeId) -> Option<&'a ClassAst> {
        self.lookup.class(ty)
    }

    fn unit_method(&self, m: MethodId) -> Option<(&'a ClassAst, &'a MethodAst)> {
        self.lookup.method(m)
    }

    /// The name of type variable `v`: as the signatures declare it, else as the unit's
    /// declaration prints it, else `T<index>`.
    pub(crate) fn name_of(&self, v: TypeVar) -> Box<str> {
        if let Some(p) = self.sigs().type_param(v) {
            return p.name.clone();
        }
        let params = match v.owner {
            TypeVarOwner::Class(c) => self.unit_class(c).map(|c| c.type_params.as_slice()),
            TypeVarOwner::Method(m) => self.unit_method(m).map(|(_, m)| m.type_params.as_slice()),
        };
        params
            .and_then(|p| p.get(usize::from(v.index)))
            .map_or_else(|| format!("T{}", v.index).into(), |p| p.name.clone())
    }

    /// The source type of an inferred type, variables named by [`name_of`](Self::name_of).
    pub(crate) fn to_j(&self, t: &Type) -> Option<JType> {
        convert::to_j(t, &|v| self.name_of(v), dexrs_types::MAX_TYPE_DEPTH + 8)
    }

    /// The source form of an inferred type argument.
    pub(crate) fn arg_to_j(&self, a: &TypeArg) -> Option<JTypeArg> {
        convert::arg_to_j(a, &|v| self.name_of(v), dexrs_types::MAX_TYPE_DEPTH + 8)
    }

    /// The bounds of a type variable, `None` when nothing describes its owner.
    pub(crate) fn var_bounds(&self, owner: JTypeVarOwner, index: u16) -> Option<Vec<JType>> {
        let Some(owner_t) = convert::owner_from_j(owner) else {
            let p = self.scope.synth()?.type_params.get(usize::from(index))?;
            return Some(p.bounds.clone());
        };
        let v = TypeVar {
            owner: owner_t,
            index,
        };
        if let Some(p) = self.sigs().type_param(v) {
            // A bound naming a class the program does not intern is a hole: the bounds are
            // then unknown, not absent (which would mean `Object` alone).
            return p.bounds.iter().map(|b| self.to_j(b)).collect();
        }
        let params = match owner_t {
            TypeVarOwner::Class(c) => self.unit_class(c).map(|c| c.type_params.as_slice()),
            TypeVarOwner::Method(m) => self.unit_method(m).map(|(_, m)| m.type_params.as_slice()),
        }?;
        params.get(usize::from(index)).map(|p| p.bounds.clone())
    }

    /// The erasure of a source type (JLS §4.6).
    pub(crate) fn erasure(&self, t: &JType) -> JType {
        match t {
            JType::TypeVar { owner, index, .. } => {
                let first = self
                    .var_bounds(*owner, *index)
                    .and_then(|b| b.into_iter().next());
                match first {
                    // A bound that is itself a variable: one more step, through the types
                    // crate, which bounds the chain.
                    Some(b @ JType::TypeVar { .. }) => convert::jtype_to_type(&b)
                        .map(|x| self.sigs().erasure(self.program(), &x))
                        .and_then(|x| self.to_j(&x))
                        .unwrap_or_else(|| self.object()),
                    Some(b) => b.raw(),
                    None => self.object(),
                }
            }
            JType::Array(c) => self.erasure(c).array_of(),
            JType::Wildcard(a) => match &**a {
                JTypeArg::Type(x) | JTypeArg::Extends(x) => self.erasure(x),
                JTypeArg::Any | JTypeArg::Super(_) => self.object(),
            },
            other => other.raw(),
        }
    }

    /// `java.lang.Object`.
    pub(crate) fn object(&self) -> JType {
        JType::class(self.program().object_type())
    }

    /// The box class type of `p`, `None` when the program does not know it.
    pub(crate) fn boxed(&self, p: Prim) -> Option<JType> {
        self.known().box_of(p).map(JType::class)
    }

    /// The primitive a type unboxes to (itself for a primitive; through a type variable's
    /// bound), `None` for any other type.
    pub(crate) fn unboxed(&self, t: &JType) -> Option<Prim> {
        match t {
            JType::Prim(p) if *p != Prim::Void => Some(*p),
            JType::Class { ty, .. } => self.known().unbox(*ty),
            JType::TypeVar { owner, index, .. } => {
                let b = self.var_bounds(*owner, *index)?;
                b.first().and_then(|x| match x {
                    JType::Class { ty, .. } => self.known().unbox(*ty),
                    _ => None,
                })
            }
            _ => None,
        }
    }

    /// Whether `t` is `java.lang.String`.
    pub(crate) fn is_string(&self, t: &JType) -> bool {
        matches!(t, JType::Class { ty, .. } if Some(*ty) == self.known().string)
    }

    /// The type of class `ty` seen from inside it: with its own type variables as
    /// arguments.
    pub(crate) fn this_type(&self, ty: TypeId) -> JType {
        if self.sigs().class(ty).is_some() {
            if let Some(t) = self.to_j(&self.sigs().this_type(ty)) {
                return t;
            }
        }
        match self.unit_class(ty) {
            Some(c) if !c.type_params.is_empty() => JType::generic(
                ty,
                c.type_params
                    .iter()
                    .enumerate()
                    .filter_map(|(i, p)| {
                        Some(JTypeArg::Type(JType::TypeVar {
                            owner: JTypeVarOwner::Class(ty),
                            index: u16::try_from(i).ok()?,
                            name: p.name.clone(),
                        }))
                    })
                    .collect(),
            ),
            _ => JType::class(ty),
        }
    }

    /// The generic superclass of class `ty`.
    pub(crate) fn super_type(&self, ty: TypeId) -> Option<JType> {
        if let Some(s) = self.sigs().class(ty).and_then(|c| c.superclass.as_ref()) {
            if let Some(t) = self.to_j(s) {
                return Some(t);
            }
        }
        if let Some(s) = self.unit_class(ty).and_then(|c| c.superclass.clone()) {
            return Some(s);
        }
        self.program().superclass(ty).map(JType::class)
    }

    /// Whether `ty` is an interface: from the unit's declaration, else the class
    /// definition's access flags (its declaration's `class_access`, read without decoding
    /// the class's `Signature` per question), else the declaration of a class no entry
    /// defines.
    pub(crate) fn is_interface(&self, ty: TypeId) -> Option<bool> {
        if let Some(c) = self.unit_class(ty) {
            return Some(c.kind.is_interface());
        }
        let program = self.program();
        match program.class(ty) {
            Some(def) => Some(def.access.is_interface()),
            None => program
                .class_decl(ty)
                .map(|d| d.class_access.is_interface()),
        }
    }

    // -----------------------------------------------------------------------------------
    // Scope of type variables

    /// The classes and methods whose type variables are in scope, innermost first.
    fn scope_chain(&self) -> Vec<TypeVarOwner> {
        let mut out = Vec::new();
        if let Some(m) = self.scope.method() {
            out.push(TypeVarOwner::Method(m));
        }
        let mut cur = Some(self.scope.class());
        let mut n = 0;
        while let Some(c) = cur {
            n += 1;
            if n > SCOPE_CHAIN || out.contains(&TypeVarOwner::Class(c)) {
                break;
            }
            out.push(TypeVarOwner::Class(c));
            cur = match self.sigs().class(c).and_then(|g| g.outer) {
                Some(dexrs_types::GenericScope::Class(t)) => Some(t),
                Some(dexrs_types::GenericScope::Method(m)) => {
                    out.push(TypeVarOwner::Method(m));
                    self.declaring_of(m)
                }
                None => match self.program().class_decl(c).map(|d| d.enclosing) {
                    Some(dexrs_model::Enclosing::Class(t)) => Some(t),
                    Some(dexrs_model::Enclosing::Method(m)) => {
                        out.push(TypeVarOwner::Method(m));
                        self.declaring_of(m)
                    }
                    Some(dexrs_model::Enclosing::None) | None => None,
                },
            };
        }
        out
    }

    fn declaring_of(&self, m: MethodId) -> Option<TypeId> {
        self.sigs()
            .method(m)
            .map(|g| g.declaring)
            .or_else(|| self.program().symbols().get_method(m).map(|s| s.class))
    }

    /// `t`, or its erasure (and not sure) when it names a type variable out of scope.
    fn scoped(&self, t: &Type, sure: bool) -> Typed {
        if t.is_generic() && !vars_in_scope(t, &self.scope_chain()) {
            let e = self.sigs().erasure(self.program(), t);
            return self
                .to_j(&e)
                .map_or_else(|| Typed::unsure(self.object()), Typed::unsure);
        }
        match self.to_j(t) {
            Some(j) => Typed { ty: j, sure },
            None => Typed::unsure(self.object()),
        }
    }

    // -----------------------------------------------------------------------------------
    // Members

    /// The declared types of method `m`, invoked as `kind`: as the unit prints its own
    /// method, else from the unit's signatures, else from the descriptor.
    pub(crate) fn method_sig(&self, m: MethodId, kind: InvokeKind) -> Option<MemberSig> {
        if let Some((c, ast)) = self.unit_method(m) {
            let params: Option<Vec<Type>> = ast
                .params
                .iter()
                .map(|p| {
                    ast.body
                        .local(p.local)
                        .and_then(|d| convert::jtype_to_type(&d.ty))
                })
                .collect();
            if let (Some(params), Some(ret)) = (params, convert::jtype_to_type(&ast.ret)) {
                return Some(MemberSig {
                    declaring: c.ty,
                    params,
                    ret,
                    type_params: ast.type_params.len(),
                    varargs: ast.access.is_varargs(),
                    is_static: ast.kind.is_static(),
                    sure: true,
                });
            }
        }
        let decl = self.program().resolve_method_decl(m, kind);
        let access = decl
            .as_ref()
            .map(|(_, d)| d.access)
            .or_else(|| self.program().method_decl(m).map(|d| d.access));
        let varargs = access.is_some_and(dexrs_model::AccessFlags::is_varargs);
        let is_static = access.map_or(
            kind == InvokeKind::Static,
            dexrs_model::AccessFlags::is_static,
        );
        if let Some(g) = self.sigs().method(m) {
            return Some(MemberSig {
                declaring: g.declaring,
                params: g.params.to_vec(),
                ret: g.ret.clone(),
                type_params: g.type_params.len(),
                varargs,
                is_static,
                sure: true,
            });
        }
        let symbols = self.program().symbols();
        let sym = symbols.get_method(m)?;
        let proto = symbols.get_proto(sym.proto)?;
        let mut sure = decl.as_ref().is_some_and(|(_, d)| d.signature.is_none());
        let mut params = Vec::with_capacity(proto.params.len());
        for p in &proto.params {
            if let Some(t) = Type::of_descriptor(symbols, *p) {
                params.push(t);
            } else {
                sure = false;
                params.push(Type::class(self.program().object_type()));
            }
        }
        let ret = if symbols.prim(proto.ret) == Some(Prim::Void) {
            Type::Prim(Prim::Void)
        } else if let Some(t) = Type::of_descriptor(symbols, proto.ret) {
            t
        } else {
            sure = false;
            Type::class(self.program().object_type())
        };
        Some(MemberSig {
            declaring: decl.map_or(sym.class, |(t, _)| t),
            params,
            ret,
            type_params: 0,
            varargs,
            is_static,
            sure,
        })
    }

    /// The declared types of the framework method an extern call names (`docs/DEOBF.md`
    /// §2.2): the declaration [`dexrs_types::resolve_framework_method`] finds from `class`
    /// with `name` and `descriptor`, generic as the unit's signatures hold it under the
    /// entry's key, else its descriptor's erasure (sure when the declaration has no
    /// signature). A declaration with type parameters of its own is used by its erasure
    /// (`dexrs_types::ExternGeneric`). `None` for a malformed descriptor.
    pub(crate) fn extern_sig(
        &self,
        class: TypeId,
        name: &str,
        descriptor: &str,
        kind: InvokeKind,
    ) -> Option<MemberSig> {
        let decl = dexrs_types::resolve_framework_method(self.program(), class, name, descriptor);
        let access = decl.as_ref().map(|(_, d)| d.access);
        let varargs = access.is_some_and(dexrs_model::AccessFlags::is_varargs);
        let is_static = access.map_or(
            kind == InvokeKind::Static,
            dexrs_model::AccessFlags::is_static,
        );
        let key = dexrs_ir::ExternMethod {
            class,
            name: name.into(),
            descriptor: descriptor.into(),
        };
        if let Some(g) = self.sigs().extern_method(&key) {
            return Some(MemberSig {
                declaring: g.declaring,
                params: g.params.to_vec(),
                ret: g.ret.clone(),
                type_params: 0,
                varargs,
                is_static,
                sure: true,
            });
        }
        let (param_descs, ret_desc) = key.descriptor_parts()?;
        let symbols = self.program().symbols();
        let object = Type::class(self.program().object_type());
        let mut sure = decl.as_ref().is_some_and(|(_, d)| d.signature.is_none());
        let mut of_desc = |d: &str| {
            Type::of_descriptor_text(symbols, d).unwrap_or_else(|| {
                sure = false;
                object.clone()
            })
        };
        let params: Vec<Type> = param_descs.iter().map(|d| of_desc(d)).collect();
        let ret = if ret_desc == "V" {
            Type::Prim(Prim::Void)
        } else {
            of_desc(ret_desc)
        };
        Some(MemberSig {
            declaring: decl.map_or(class, |(t, _)| t),
            params,
            ret,
            type_params: 0,
            varargs,
            is_static,
            sure,
        })
    }

    /// The type of an extern call: its declaration's result with the receiver's type
    /// arguments substituted (JLS §15.12), as for a call of a method the class set
    /// declares.
    #[allow(
        clippy::too_many_arguments,
        reason = "the parts of an extern call, passed apart to avoid matching twice"
    )]
    fn extern_call(
        &self,
        e: &Expr,
        class: TypeId,
        name: &str,
        descriptor: &str,
        kind: InvokeKind,
        recv: Option<&Expr>,
        depth: usize,
    ) -> Typed {
        let Some(sig) = self.extern_sig(class, name, descriptor, kind) else {
            return Typed::unsure(e.ty.clone());
        };
        let (mut ret, mut sure) = (sig.ret.clone(), sig.sure);
        if !sig.is_static {
            if let Some(r) = recv.map(|r| self.receiver_type(r, depth, Some(class))) {
                let (t, s) = self.through_receiver(&ret, sig.declaring, &r);
                ret = t;
                sure &= s;
            }
        }
        self.scoped(&ret, sure)
    }

    /// The parameter types of an extern call on a receiver of type `recv`: the receiver's
    /// type arguments substituted, as [`params_of`](Self::params_of) gives them for a
    /// method the class set declares; and whether the last parameter is variable-arity.
    pub(crate) fn extern_params(
        &self,
        class: TypeId,
        name: &str,
        descriptor: &str,
        kind: InvokeKind,
        recv: Option<&Typed>,
    ) -> Option<(Vec<Typed>, bool)> {
        let sig = self.extern_sig(class, name, descriptor, kind)?;
        let mut out = Vec::with_capacity(sig.params.len());
        for p in &sig.params {
            let (mut sub, mut sure) = (p.clone(), sig.sure);
            if !sig.is_static {
                if let Some(r) = recv {
                    let (x, s) = self.through_receiver(p, sig.declaring, r);
                    sub = x;
                    sure &= s;
                }
            }
            out.push(self.scoped(&sub, sure));
        }
        Some((out, sig.varargs))
    }

    /// The receiver of an extern call, typed as [`receiver_type`](Self::receiver_type)
    /// does with the class the call names.
    pub(crate) fn extern_receiver(&self, r: &Expr, class: TypeId) -> Typed {
        self.receiver_type(r, 0, Some(class))
    }

    /// The declared type of field `f`.
    pub(crate) fn field_sig(&self, f: FieldId) -> Option<MemberSig> {
        let field = |declaring, ret, is_static, sure| MemberSig {
            declaring,
            params: Vec::new(),
            ret,
            type_params: 0,
            varargs: false,
            is_static,
            sure,
        };
        if let Some((c, ast)) = self.lookup.field(f) {
            if let Some(t) = convert::jtype_to_type(&ast.ty) {
                return Some(field(c.ty, t, ast.access.is_static(), true));
            }
        }
        let decl = self.program().resolve_field_decl(f);
        let is_static = decl.as_ref().is_some_and(|(_, d)| d.access.is_static());
        if let Some(g) = self.sigs().field(f) {
            return Some(field(g.declaring, g.ty.clone(), is_static, true));
        }
        let symbols = self.program().symbols();
        let sym = symbols.get_field(f)?;
        let t = Type::of_descriptor(symbols, sym.ty)?;
        let sure = decl.as_ref().is_some_and(|(_, d)| d.signature.is_none());
        Some(field(
            decl.map_or(sym.class, |(t, _)| t),
            t,
            is_static,
            sure,
        ))
    }

    /// Member type `t` of class `declaring`, seen through a receiver of type `recv`: the
    /// receiver's type arguments for `declaring` substituted, or the erasure for a raw
    /// receiver (JLS §4.8).
    pub(crate) fn through_receiver(
        &self,
        t: &Type,
        declaring: TypeId,
        recv: &Typed,
    ) -> (Type, bool) {
        if !t.is_generic() {
            return (t.clone(), true);
        }
        let generic = self
            .sigs()
            .class(declaring)
            .is_some_and(|c| !c.type_params.is_empty());
        if !generic {
            return (t.clone(), true);
        }
        let erased = || self.sigs().erasure(self.program(), t);
        let Some(r) = convert::jtype_to_type(&recv.ty) else {
            return (erased(), false);
        };
        let Some(args) = self.sigs().as_super(&r, declaring) else {
            let raw = matches!(&r, Type::Class { args, .. } if args.is_empty());
            return (erased(), raw && recv.sure);
        };
        match self
            .sigs()
            .substitute_class_args(t, TypeVarOwner::Class(declaring), &args)
        {
            Some(x) => (x, recv.sure),
            None => (erased(), false),
        }
    }

    /// The type of a receiver expression, `super` and `T.super` included. `owner` is the
    /// class the member's reference names: a `super` receiver of a member of a direct
    /// superinterface prints `Iface.super` and is that interface as the class sees it.
    pub(crate) fn receiver_type(&self, r: &Expr, depth: usize, owner: Option<TypeId>) -> Typed {
        let class = self.scope.class();
        match &r.kind {
            ExprKind::Super => match owner.filter(|o| self.is_direct_interface(class, *o)) {
                Some(iface) => self.interface_view(iface),
                None => self
                    .super_type(class)
                    .map_or_else(|| Typed::unsure(self.object()), Typed::sure),
            },
            ExprKind::OuterSuper(t) => {
                if self.is_interface(*t) == Some(true) {
                    self.interface_view(*t)
                } else {
                    self.super_type(*t)
                        .map_or_else(|| Typed::unsure(self.object()), Typed::sure)
                }
            }
            // A method invocation as a receiver is a standalone expression (JLS §15.12).
            _ => self.typed(r, depth, true),
        }
    }

    /// The receiver of a call of `m`, typed as [`receiver_type`](Self::receiver_type)
    /// does with the class `m`'s reference names.
    pub(crate) fn call_receiver(&self, r: &Expr, m: MethodId) -> Typed {
        let owner = self.program().symbols().get_method(m).map(|s| s.class);
        self.receiver_type(r, 0, owner)
    }

    /// Interface `iface` as the scope's class sees it (`Iface.super`): through the
    /// signatures, else as the unit's declaration of the class lists it, else raw.
    fn interface_view(&self, iface: TypeId) -> Typed {
        let class = self.scope.class();
        let this = convert::jtype_to_type(&self.this_type(class));
        if let Some(args) = this.and_then(|x| self.sigs().as_super(&x, iface)) {
            return self.scoped(&Type::Class { ty: iface, args }, true);
        }
        let declared = self.unit_class(class).and_then(|c| {
            c.interfaces
                .iter()
                .find(|i| i.class_id() == Some(iface))
                .cloned()
        });
        Typed::sure(declared.unwrap_or_else(|| JType::class(iface)))
    }

    /// Whether `iface` is an interface class `class` lists, as the printer decides to
    /// print `Iface.super`: from the unit's declaration, else the program's (the class
    /// definition's interface list, which its declaration copies, without decoding its
    /// `Signature` per question; the declaration for a class no entry defines).
    fn is_direct_interface(&self, class: TypeId, iface: TypeId) -> bool {
        if let Some(c) = self.unit_class(class) {
            return c.interfaces.iter().any(|i| i.class_id() == Some(iface));
        }
        let program = self.program();
        match program.class(class) {
            Some(def) => def.interfaces.contains(&iface),
            None => program
                .class_decl(class)
                .is_some_and(|d| d.interfaces.contains(&iface)),
        }
    }

    // -----------------------------------------------------------------------------------
    // Expressions

    /// The type of `e`.
    pub(crate) fn ty(&self, e: &Expr) -> Typed {
        self.ty_at(e, 0)
    }

    /// The type of `e` where nothing gives it a target: a receiver, the operand of a cast, of
    /// `instanceof` or of `==` (JLS §15.12: a generic call there is a standalone expression).
    pub(crate) fn standalone(&self, e: &Expr) -> Typed {
        self.typed(e, 0, true)
    }

    pub(crate) fn ty_at(&self, e: &Expr, depth: usize) -> Typed {
        self.typed(e, depth, false)
    }

    /// The type of `e`, kept for the rest of the query; `standalone` for a call typed as a
    /// receiver.
    fn typed(&self, e: &Expr, depth: usize, standalone: bool) -> Typed {
        let standalone = standalone && matches!(e.kind, ExprKind::Call { .. });
        let key = (std::ptr::from_ref(e).addr(), standalone);
        if let Some(t) = self.memo.borrow().get(&key) {
            return t.clone();
        }
        if depth > TYPE_DEPTH {
            self.cut.set(true);
            return Typed::unsure(e.ty.clone());
        }
        if !self.step() {
            return Typed::unsure(e.ty.clone());
        }
        let outer = self.cut.replace(false);
        let t = self.compute(e, depth, standalone);
        let cut = self.cut.get();
        self.cut.set(outer || cut);
        if self.exhausted() {
            // Decided with some step answered for lack of work units: not sure.
            return t.and(false);
        }
        if !cut {
            self.memo.borrow_mut().insert(key, t.clone());
        }
        t
    }

    fn compute(&self, e: &Expr, depth: usize, standalone: bool) -> Typed {
        let d = depth + 1;
        match &e.kind {
            ExprKind::Lit(l) => self.literal(l, e),
            ExprKind::Local(id) => self
                .scope
                .local_type(*id)
                .map_or_else(|| Typed::unsure(e.ty.clone()), |t| Typed::sure(t.clone())),
            ExprKind::This => Typed::sure(self.this_type(self.scope.class())),
            ExprKind::OuterThis(t) => Typed::sure(self.this_type(*t)),
            ExprKind::Super | ExprKind::OuterSuper(_) => self.receiver_type(e, depth, None),
            ExprKind::Field { obj, field } => self.field(e, obj.as_deref(), *field, d),
            ExprKind::ArrayIndex { arr, .. } => {
                let a = self.ty_at(arr, d);
                match a.ty {
                    JType::Array(c) => Typed {
                        ty: *c,
                        sure: a.sure,
                    },
                    _ => Typed::unsure(e.ty.clone()),
                }
            }
            ExprKind::ArrayLength(_) => Typed::sure(JType::INT),
            ExprKind::Call {
                recv,
                target,
                kind,
                type_args,
                args,
            } => self.call(
                e,
                recv.as_deref(),
                *target,
                *kind,
                type_args,
                args,
                d,
                standalone,
            ),
            ExprKind::SynthCall {
                class, name, args, ..
            } => self.synth_call(e, *class, name, args, d),
            ExprKind::ExternCall {
                class,
                name,
                descriptor,
                kind,
                recv,
                ..
            } => self.extern_call(e, *class, name, descriptor, *kind, recv.as_deref(), d),
            ExprKind::New { ty, .. } => {
                // `new C<>(..)` (printed when an argument is a wildcard) is inferred from
                // its context.
                let diamond = matches!(ty, JType::Class { args, .. } if args.iter().any(JTypeArg::is_wildcard));
                Typed {
                    ty: ty.clone(),
                    sure: !diamond,
                }
            }
            ExprKind::NewArray { ty, .. } | ExprKind::Cast { ty, .. } => Typed::sure(ty.clone()),
            ExprKind::ArrayLit(_) => Typed::sure(e.ty.clone()),
            ExprKind::Unary { op, e: x } => self.unary(e, *op, x, d),
            ExprKind::Binary { op, l, r } => self.binary(e, *op, l, r, d),
            ExprKind::Assign { target, .. } => self.ty_at(target, d),
            ExprKind::Cond { t, e: f, .. } => self.cond(t, f, d),
            ExprKind::InstanceOf { .. } => Typed::sure(JType::BOOLEAN),
            ExprKind::ClassLit(t) => self.class_literal(e, t),
            ExprKind::ExternField { descriptor, .. } => self.extern_field(e, descriptor),
            // Lambdas, method refs, raw nodes, and Kotlin nodes (`docs/KOTLIN.md` §8).
            _ => Typed::unsure(e.ty.clone()),
        }
    }

    fn literal(&self, l: &Literal, e: &Expr) -> Typed {
        Typed::sure(match l {
            Literal::Null => JType::Null,
            Literal::Bool(_) => JType::BOOLEAN,
            Literal::Byte(_) => JType::BYTE,
            Literal::Short(_) => JType::SHORT,
            Literal::Char(_) => JType::CHAR,
            Literal::Int(_) => JType::INT,
            Literal::Long(_) => JType::LONG,
            Literal::Float(_) => JType::FLOAT,
            Literal::Double(_) => JType::DOUBLE,
            Literal::Str(_) => match self.known().string {
                Some(s) => JType::class(s),
                None => return Typed::unsure(e.ty.clone()),
            },
        })
    }

    fn class_literal(&self, e: &Expr, t: &JType) -> Typed {
        let Some(class) = self.known().class else {
            return Typed::unsure(e.ty.clone());
        };
        let arg = match t {
            JType::Prim(Prim::Void) => self.known().void.map(JType::class),
            JType::Prim(p) => self.boxed(*p),
            other => Some(self.erasure(other)),
        };
        match arg {
            Some(a) => Typed::sure(JType::generic(class, vec![JTypeArg::Type(a)])),
            None => Typed::unsure(JType::class(class)),
        }
    }

    fn field(&self, e: &Expr, obj: Option<&Expr>, f: FieldId, depth: usize) -> Typed {
        let Some(sig) = self.field_sig(f) else {
            return Typed::unsure(e.ty.clone());
        };
        let (t, sure) = match obj {
            Some(o) if !sig.is_static => {
                let r = self.receiver_type(o, depth, None);
                self.through_receiver(&sig.ret, sig.declaring, &r)
            }
            _ => (sig.ret.clone(), true),
        };
        self.scoped(&t, sure && sig.sure)
    }

    /// The type of a read of a framework static field without a `FieldId`: its descriptor's
    /// type, sure when the program interns it (the stage creates such a read only then).
    fn extern_field(&self, e: &Expr, descriptor: &str) -> Typed {
        match Type::of_descriptor_text(self.program().symbols(), descriptor) {
            Some(t) => self.scoped(&t, true),
            None => Typed::unsure(e.ty.clone()),
        }
    }

    /// The type of a call of a synthesised method: its return type, or, when that is one of
    /// its own type variables that a parameter has as its type (`<T> T dexrs$pre(T x)`), the
    /// type of the argument there, which is what javac infers (JLS §18.5.2).
    fn synth_call(
        &self,
        e: &Expr,
        class: TypeId,
        name: &str,
        args: &[Expr],
        depth: usize,
    ) -> Typed {
        let Some(s) = self.unit_class(class).and_then(|c| c.synth_method(name)) else {
            return self.enum_member_call(e, class, name, args);
        };
        if let JType::TypeVar {
            owner: JTypeVarOwner::Synth,
            index,
            ..
        } = &s.ret
        {
            let at = s.params.iter().position(|p| {
                s.body.local(p.local).is_some_and(|d| {
                    matches!(&d.ty, JType::TypeVar { owner: JTypeVarOwner::Synth, index: i, .. } if i == index)
                })
            });
            return match at.and_then(|i| args.get(i)) {
                Some(arg) => {
                    let bound = self.ty_at(arg, depth);
                    // A primitive argument is boxed to bind the variable.
                    match bound.ty.prim().and_then(|p| self.boxed(p)) {
                        Some(boxed) => Typed {
                            ty: boxed,
                            sure: bound.sure,
                        },
                        None => bound,
                    }
                }
                // Bound by no parameter: inferred from the context, as before.
                None => Typed::sure(s.ret.clone()),
            };
        }
        Typed::sure(s.ret.clone())
    }

    /// The type of `values()` or `valueOf(..)` called as a member of an enum of the unit
    /// that javac generates (the enums pass calls them so when R8 removed or renamed them, so
    /// that they have no method id): `E[]` and `E`.
    fn enum_member_call(&self, e: &Expr, class: TypeId, name: &str, args: &[Expr]) -> Typed {
        let is_enum = self
            .unit_class(class)
            .is_some_and(|c| c.kind == dexrs_ast::JClassKind::Enum);
        match (is_enum, name, args.len()) {
            (true, "values", 0) => Typed::sure(JType::class(class).array_of()),
            (true, "valueOf", 1) => Typed::sure(JType::class(class)),
            _ => Typed::unsure(e.ty.clone()),
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "the parts of a call expression, passed apart to avoid matching twice"
    )]
    fn call(
        &self,
        e: &Expr,
        recv: Option<&Expr>,
        target: InvokeTarget,
        kind: InvokeKind,
        type_args: &[JType],
        args: &[Expr],
        depth: usize,
        standalone: bool,
    ) -> Typed {
        let m = match target {
            InvokeTarget::Method(m) => m,
            // An `Extern` target never reaches the AST (it is an `ExternCall` there).
            InvokeTarget::Polymorphic { .. }
            | InvokeTarget::CallSite(_)
            | InvokeTarget::Extern(_) => {
                return Typed::unsure(e.ty.clone());
            }
        };
        let Some(sig) = self.method_sig(m, kind) else {
            return Typed::unsure(e.ty.clone());
        };
        let owner = self.program().symbols().get_method(m).map(|s| s.class);
        let recv_t = recv.map(|r| self.receiver_type(r, depth, owner));
        if let Some(special) = self.special_call(m, &sig, recv_t.as_ref()) {
            return special;
        }
        let (mut ret, mut sure) = (sig.ret.clone(), sig.sure);
        if !sig.is_static {
            if let Some(r) = &recv_t {
                let (t, s) = self.through_receiver(&ret, sig.declaring, r);
                ret = t;
                sure &= s;
            }
        }
        if ret.is_generic() && self.converts_unchecked(&sig, args, depth) {
            return self.scoped(&self.sigs().erasure(self.program(), &sig.ret), sig.sure);
        }
        if sig.type_params > 0 && mentions_method_vars(&ret, m) {
            let explicit = !type_args.is_empty() && type_args.len() == sig.type_params;
            let mut bindings =
                self.bind_method_vars(m, &sig, recv_t.as_ref(), type_args, args, depth);
            if standalone && !explicit && args.iter().all(|a| self.ty_at(a, depth).sure) {
                let bounds = self.method_var_bounds(m, &sig, recv_t.as_ref(), args, depth, false);
                for (i, (b, vb)) in bindings.iter_mut().zip(&bounds).enumerate() {
                    if b.is_none() && vb.is_empty() {
                        *b = self.unconstrained(m, i);
                    }
                }
            }
            // A variable inferred from what lies below it inside a type argument of the
            // result: in an assignment or invocation context javac also infers it from the
            // target (JLS §18.5.2), which may give a wider type; as a receiver it does not.
            let poly = !explicit
                && !standalone
                && in_type_arg(&ret, m, 0)
                && !bindings.iter().all(|b| b.as_ref().is_some_and(|b| b.exact));
            let (t, all_bound) = self.apply_method_vars(&ret, m, &bindings);
            ret = t;
            sure &= all_bound && !poly;
        }
        self.scoped(&ret, sure)
    }

    /// Whether class `ty` is declared with type parameters: as the unit prints it, else as the
    /// signatures say.
    pub(crate) fn is_generic_class(&self, ty: TypeId) -> bool {
        match self.unit_class(ty) {
            Some(c) => !c.type_params.is_empty(),
            None => self
                .sigs()
                .class(ty)
                .is_some_and(|c| !c.type_params.is_empty()),
        }
    }

    /// Whether a value of type `t` is a raw `target`: `target` is generic, and `t`, a class type
    /// below it, is raw itself (JLS §4.8: then so are its supertypes) or reaches it through a
    /// supertype its declaration leaves raw.
    pub(crate) fn sees_raw(&self, t: &JType, target: TypeId) -> bool {
        let JType::Class { ty, args, .. } = t else {
            return false;
        };
        if !args.is_empty()
            || !self.is_generic_class(target)
            || self.program().is_subtype(*ty, target) != Subtype::Yes
        {
            return false;
        }
        if self.is_generic_class(*ty) {
            return true;
        }
        // Without a view and with the class described, some step up to the target is raw.
        self.sigs().class(*ty).is_some()
            && convert::jtype_to_type(t)
                .and_then(|x| self.sigs().as_super(&x, target))
                .is_none()
    }

    /// Whether a call of a method declared as `sig` with `args` needs an unchecked conversion: an
    /// argument of a raw type meets a parameterized parameter type. The call's type is then the
    /// erasure of the declared result (JLS §15.12.2.6), and javac binds no type parameter.
    fn converts_unchecked(&self, sig: &MemberSig, args: &[Expr], depth: usize) -> bool {
        sig.params.iter().zip(args).enumerate().any(|(i, (p, a))| {
            let Type::Class { ty, args: pa } = p else {
                return false;
            };
            if pa.is_empty() || (sig.varargs && i + 1 == sig.params.len()) {
                return false;
            }
            let t = self.ty_at(a, depth);
            // `C<?, ?>` takes a raw `C` without a warning (JLS §5.1.9).
            let unbounded = pa.iter().all(|x| matches!(x, TypeArg::Wildcard(None)));
            !unbounded && t.sure && self.sees_raw(&t.ty, *ty)
        })
    }

    /// Type `t` seen as its supertype class `owner`, with the type arguments the signatures
    /// give it (JLS §4.10.2), or `owner` itself when it is not generic; `None` when the
    /// signatures do not say.
    pub(crate) fn view_as(&self, t: &JType, owner: TypeId) -> Option<JType> {
        let generic = self
            .sigs()
            .class(owner)
            .is_some_and(|c| !c.type_params.is_empty());
        if !generic {
            return Some(JType::class(owner));
        }
        let r = convert::jtype_to_type(t)?;
        let args = self.sigs().as_super(&r, owner)?;
        self.to_j(&Type::Class { ty: owner, args })
    }

    /// For each declared parameter of `m` invoked as `kind`, whether its type mentions a
    /// type variable of `m` itself, so that a call infers it from the arguments (JLS
    /// §18.5.1). `None` when the program does not describe `m`.
    pub(crate) fn params_with_method_vars(
        &self,
        m: MethodId,
        kind: InvokeKind,
    ) -> Option<Vec<bool>> {
        let sig = self.method_sig(m, kind)?;
        Some(
            sig.params
                .iter()
                .map(|p| sig.type_params > 0 && mentions_method_vars(p, m))
                .collect(),
        )
    }

    /// Whether the declared result of method `m` invoked as `kind` mentions a type variable
    /// `m` declares itself (`<U> U pick(U u)`); `None` when the program does not describe
    /// `m`.
    pub(crate) fn ret_with_method_vars(&self, m: MethodId, kind: InvokeKind) -> Option<bool> {
        let sig = self.method_sig(m, kind)?;
        Some(sig.type_params > 0 && mentions_method_vars(&sig.ret, m))
    }

    /// The declared result of method `m` invoked as `kind` on a receiver of type `recv`: the
    /// receiver's type arguments substituted, as [`params_of`](Self::params_of) gives the
    /// parameters (the method's own type variables are left as they are: a caller that
    /// cannot infer them uses the erasure, see
    /// [`ret_with_method_vars`](Self::ret_with_method_vars)). `None` when the program does
    /// not describe `m`.
    pub(crate) fn ret_of(&self, m: MethodId, kind: InvokeKind, recv: &Typed) -> Option<Typed> {
        let sig = self.method_sig(m, kind)?;
        let (t, sure) = if sig.is_static {
            (sig.ret.clone(), sig.sure)
        } else {
            let (x, s) = self.through_receiver(&sig.ret, sig.declaring, recv);
            (x, s && sig.sure)
        };
        Some(self.scoped(&t, sure))
    }

    /// The parameter types of a call of `m` invoked as `kind` on a receiver of type `recv`
    /// with `args`: the receiver's type arguments and the method's bound type parameters
    /// substituted, unbound ones erased; and whether the last parameter is
    /// variable-arity. `None` when the program does not describe `m`.
    pub(crate) fn params_of(
        &self,
        m: MethodId,
        kind: InvokeKind,
        recv: Option<&Typed>,
        type_args: &[JType],
        args: &[Expr],
    ) -> Option<(Vec<Typed>, bool)> {
        let sig = self.method_sig(m, kind)?;
        let bindings = if sig.type_params > 0 {
            self.bind_method_vars(m, &sig, recv, type_args, args, 0)
        } else {
            Vec::new()
        };
        // The receiver's view of the declaring class, when it holds wildcards: a parameter
        // naming the class's variables then takes their captures (JLS §5.1.10), which only
        // `null` (or, for `? super L`, an `L`) fits.
        let view: Option<Vec<JTypeArg>> = match (recv, sig.is_static) {
            (Some(r), false) => convert::jtype_to_type(&r.ty)
                .and_then(|x| self.sigs().as_super(&x, sig.declaring))
                .and_then(|a| {
                    a.iter()
                        .map(|x| self.arg_to_j(x))
                        .collect::<Option<Vec<_>>>()
                })
                .filter(|a| a.iter().any(JTypeArg::is_wildcard)),
            _ => None,
        };
        let mut out = Vec::with_capacity(sig.params.len());
        for p in &sig.params {
            let mut t = p.clone();
            if sig.type_params > 0 && mentions_method_vars(&t, m) {
                // An unbound variable erases to its bound, which accepts more: still sure.
                t = self.apply_method_vars(&t, m, &bindings).0;
            }
            let (mut sub, mut sure) = (t.clone(), sig.sure);
            if !sig.is_static {
                if let Some(r) = recv {
                    let (x, s) = self.through_receiver(&t, sig.declaring, r);
                    sub = x;
                    sure &= s;
                }
            }
            let mut typed = self.scoped(&sub, sure);
            if let (Some(view), true) = (&view, typed.sure) {
                if let Some(j) = self.to_j(&t) {
                    typed = Typed::sure(subst_captures(
                        &j,
                        JTypeVarOwner::Class(sig.declaring),
                        view,
                        0,
                    ));
                }
            }
            out.push(typed);
        }
        Some((out, sig.varargs))
    }

    /// `getClass()` and an array's `clone()`.
    fn special_call(&self, m: MethodId, sig: &MemberSig, recv: Option<&Typed>) -> Option<Typed> {
        if !sig.params.is_empty() || sig.is_static {
            return None;
        }
        let symbols = self.program().symbols();
        let name = symbols.get_string(symbols.get_method(m)?.name)?;
        match name {
            "getClass" if self.known().class.is_some() => {
                let class = self.known().class?;
                let r = match recv {
                    Some(r) => self.erasure(&r.ty),
                    None => self.this_type(self.scope.class()).raw(),
                };
                Some(Typed {
                    ty: JType::generic(class, vec![JTypeArg::Extends(r)]),
                    sure: recv.is_none_or(|r| r.sure),
                })
            }
            "clone" => match recv {
                Some(r) if matches!(r.ty, JType::Array(_)) => Some(r.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// The types bound to the method type parameters of `m`: the explicit type arguments,
    /// else what the arguments give each (JLS §18.2, §18.4): the type it must equal, else the
    /// least upper bound of the types below it, provided every bound holds. `None` for one
    /// that stays unbound (only upper bounds, or bounds that disagree).
    fn bind_method_vars(
        &self,
        m: MethodId,
        sig: &MemberSig,
        recv: Option<&Typed>,
        type_args: &[JType],
        args: &[Expr],
        depth: usize,
    ) -> Vec<Option<MethodVar>> {
        if !type_args.is_empty() && type_args.len() == sig.type_params {
            return type_args
                .iter()
                .map(|t| {
                    Some(MethodVar {
                        arg: TypeArg::Type(convert::jtype_to_type(t)?),
                        exact: true,
                    })
                })
                .collect();
        }
        self.method_var_bounds(m, sig, recv, args, depth, false)
            .iter()
            .map(|b| self.solve(b))
            .collect()
    }

    /// The type a type parameter `index` of `m` takes in a call that nothing constrains and
    /// that has no target (a receiver, `Observable.empty().delay(..)`): its bound, or `Object`
    /// (JLS §18.4); `None` for a bound that names a type variable.
    fn unconstrained(&self, m: MethodId, index: usize) -> Option<MethodVar> {
        let v = TypeVar {
            owner: TypeVarOwner::Method(m),
            index: u16::try_from(index).ok()?,
        };
        let bound = match self.sigs().type_param(v)?.bounds.as_ref() {
            [] => Type::class(self.program().object_type()),
            [b @ Type::Class { args, .. }] if args.is_empty() => b.clone(),
            _ => return None,
        };
        Some(MethodVar {
            arg: TypeArg::Type(bound),
            exact: true,
        })
    }

    /// What the arguments `args` of a call of `m` give its type parameters (JLS §18.2); with
    /// `only_sure`, only the arguments whose types the rules decide.
    fn method_var_bounds(
        &self,
        m: MethodId,
        sig: &MemberSig,
        recv: Option<&Typed>,
        args: &[Expr],
        depth: usize,
        only_sure: bool,
    ) -> Vec<VarBounds> {
        let mut bounds: Vec<VarBounds> = vec![VarBounds::default(); sig.type_params];
        let n = sig.params.len();
        for (i, a) in args.iter().enumerate() {
            // Each argument is typed once, whatever slot it fills.
            let at = self.ty_at(a, depth);
            let declared = match sig.params.get(i) {
                Some(p) if !(sig.varargs && i + 1 == n) => p.clone(),
                Some(p) => {
                    // The variable-arity slot: the array itself or its component.
                    if matches!(at.ty, JType::Array(_)) && args.len() == n {
                        p.clone()
                    } else {
                        p.component().cloned().unwrap_or_else(|| p.clone())
                    }
                }
                None if sig.varargs => match sig.params.last().and_then(Type::component) {
                    Some(c) => c.clone(),
                    None => break,
                },
                None => break,
            };
            if only_sure && !at.sure {
                continue;
            }
            let declared = match (recv, sig.is_static) {
                (Some(r), false) => self.through_receiver(&declared, sig.declaring, r).0,
                _ => declared,
            };
            if let Some(t) = convert::jtype_to_type(&at.ty) {
                self.unify(&declared, &t, m, Bound::Lower, &mut bounds, 0);
            }
        }
        bounds
    }

    /// The type parameters of the method call `e` calls, by index, for which javac surely finds
    /// no type (JLS §18.3): what the arguments whose types are decided, and `target`, the
    /// type the call must convert to, give one contradicts itself. Empty when nothing does.
    pub(crate) fn unsolvable_vars(&self, e: &Expr, target: Option<&JType>) -> Vec<u16> {
        let ExprKind::Call {
            recv,
            target: InvokeTarget::Method(m),
            kind,
            type_args,
            args,
        } = &e.kind
        else {
            return Vec::new();
        };
        let Some(sig) = self
            .method_sig(*m, *kind)
            .filter(|s| s.sure && s.type_params > 0 && type_args.is_empty())
        else {
            return Vec::new();
        };
        let r = recv.as_deref().map(|r| self.call_receiver(r, *m));
        if r.as_ref().is_some_and(|r| !r.sure) {
            return Vec::new();
        }
        let mut bounds = self.method_var_bounds(*m, &sig, r.as_ref(), args, 0, true);
        if let Some(t) = target.and_then(convert::jtype_to_type) {
            let ret = match (&r, sig.is_static) {
                (Some(r), false) => self.through_receiver(&sig.ret, sig.declaring, r).0,
                _ => sig.ret.clone(),
            };
            self.unify(&ret, &t, *m, Bound::Upper, &mut bounds, 0);
        }
        // The declared bounds, where they are plain classes.
        for (i, b) in bounds.iter_mut().enumerate().filter(|(_, b)| !b.is_empty()) {
            let declared = u16::try_from(i).ok().and_then(|index| {
                self.sigs().type_param(TypeVar {
                    owner: TypeVarOwner::Method(*m),
                    index,
                })
            });
            for x in declared.iter().flat_map(|p| p.bounds.iter()) {
                if matches!(x, Type::Class { args, .. } if args.is_empty()) {
                    b.upper.push(x.clone());
                }
            }
        }
        bounds
            .iter()
            .enumerate()
            .filter(|(_, b)| self.contradicts(b))
            .filter_map(|(i, _)| u16::try_from(i).ok())
            .collect()
    }

    /// Whether no type surely meets the bounds `b`. An unchecked conversion below a bound is
    /// one javac makes.
    fn contradicts(&self, b: &VarBounds) -> bool {
        let below = |s: &Type, t: &Type| match (self.to_j(s), self.to_j(t)) {
            (Some(s), Some(t)) => self.subtype_unchecked(&s, &t),
            _ => Subtype::Unknown,
        };
        // Each capture is a type of its own.
        if b.unmet || b.captures.len() + usize::from(!b.eq.is_empty()) > 1 {
            return true;
        }
        if let Some(c) = b.captures.first() {
            return !b.below.is_empty()
                || match c {
                    TypeArg::Wildcard(Some((Variance::Super, x))) => {
                        b.lower.iter().any(|l| below(l, x) == Subtype::No)
                    }
                    TypeArg::Wildcard(Some((Variance::Extends, x))) => {
                        !b.lower.is_empty() || b.upper.iter().any(|u| below(x, u) == Subtype::No)
                    }
                    _ => !b.lower.is_empty(),
                };
        }
        if let Some((first, rest)) = b.eq.split_first() {
            let same = |x: &Type| match (self.to_j(first), self.to_j(x)) {
                (Some(a), Some(b)) => same_type(&a, &b),
                _ => true,
            };
            return rest.iter().any(|x| !same(x))
                || b.lower
                    .iter()
                    .chain(&b.below)
                    .any(|l| below(l, first) == Subtype::No)
                || b.upper.iter().any(|u| below(first, u) == Subtype::No);
        }
        b.lower
            .iter()
            .chain(&b.below)
            .any(|l| b.upper.iter().any(|u| below(l, u) == Subtype::No))
    }

    /// The arguments of generic method call `e` that surely do not convert to their parameters
    /// whatever its type parameters are, because of type arguments that name none of them (a
    /// `Fn<Object, Object>` for a `Fn<? super T, Unit>`), each with the parameter's class,
    /// which it converts to unchecked.
    pub(crate) fn mismatched_args(&self, e: &Expr) -> Vec<(usize, JType)> {
        let ExprKind::Call {
            recv,
            target: InvokeTarget::Method(m),
            kind,
            type_args,
            args,
        } = &e.kind
        else {
            return Vec::new();
        };
        let Some(sig) = self
            .method_sig(*m, *kind)
            .filter(|s| s.sure && s.type_params > 0 && type_args.is_empty())
        else {
            return Vec::new();
        };
        let through = recv.as_deref().map(|x| self.call_receiver(x, *m));
        let fixed = sig.params.len() - usize::from(sig.varargs && !sig.params.is_empty());
        let mut out = Vec::new();
        for (at, (arg, param)) in args.iter().zip(sig.params.iter().take(fixed)).enumerate() {
            if !mentions_method_vars(param, *m) {
                continue;
            }
            let (param, sure) = match (&through, sig.is_static) {
                (Some(recv), false) => self.through_receiver(param, sig.declaring, recv),
                _ => (param.clone(), true),
            };
            let Type::Class { ty, args: want } = &param else {
                continue;
            };
            let have = self.ty(arg);
            if !sure || !have.sure {
                continue;
            }
            let Some(have) = convert::jtype_to_type(&have.ty)
                .and_then(|x| self.sigs().as_super(&x, *ty))
                .filter(|x| x.len() == want.len())
            else {
                continue;
            };
            let clash = want.iter().zip(have.iter()).any(|(wanted, seen)| {
                let free = |a: &TypeArg| match a {
                    TypeArg::Type(t) | TypeArg::Wildcard(Some((_, t))) => {
                        !mentions_method_vars(t, *m)
                    }
                    TypeArg::Wildcard(None) => true,
                };
                free(wanted)
                    && match (self.arg_to_j(wanted), self.arg_to_j(seen)) {
                        (Some(wanted), Some(seen)) => {
                            self.contains(&wanted, &seen, 0) == Subtype::No
                        }
                        _ => false,
                    }
            });
            if clash {
                out.push((at, JType::class(*ty)));
            }
        }
        out
    }

    /// The arguments of call `e` that give some variable of `vars`, type parameters of the
    /// method it calls, a type through the type arguments they see the parameter's class with,
    /// each with that class, which as a raw type would give it none (JLS §18.2.2, the
    /// unchecked conversion).
    pub(crate) fn args_binding(&self, e: &Expr, vars: &[u16]) -> Vec<(usize, JType)> {
        let ExprKind::Call {
            target: InvokeTarget::Method(m),
            kind,
            args,
            ..
        } = &e.kind
        else {
            return Vec::new();
        };
        let Some(sig) = self.method_sig(*m, *kind) else {
            return Vec::new();
        };
        let fixed = sig.params.len() - usize::from(sig.varargs && !sig.params.is_empty());
        let owner = TypeVarOwner::Method(*m);
        args.iter()
            .zip(sig.params.iter().take(fixed))
            .enumerate()
            .filter_map(|(at, (arg, param))| {
                let Type::Class { ty, .. } = param else {
                    return None;
                };
                let mut named = false;
                visit_vars(
                    param,
                    &mut |v| named |= v.owner == owner && vars.contains(&v.index),
                    0,
                );
                let have = self.ty(arg);
                let sees = convert::jtype_to_type(&have.ty)
                    .and_then(|t| self.sigs().as_super(&t, *ty))
                    .is_some();
                (named && have.sure && sees).then(|| (at, JType::class(*ty)))
            })
            .collect()
    }

    /// Collects in `out` what argument type `a` gives the type variables of `m` in
    /// parameter type `p`, `a` relating to `p` as `kind` says (JLS §18.2.2, §18.2.3).
    #[allow(
        clippy::many_single_char_names,
        reason = "the JLS's names: S and T for the types compared, a and b for the operands"
    )]
    fn unify(
        &self,
        p: &Type,
        a: &Type,
        m: MethodId,
        kind: Bound,
        out: &mut [VarBounds],
        depth: usize,
    ) {
        if depth > SCOPE_CHAIN * 4 || !self.step() {
            return;
        }
        match p {
            Type::TypeVar(v) if v.owner == TypeVarOwner::Method(m) => {
                let boxed = match a {
                    Type::Prim(q) => self.known().box_of(*q).map(Type::class),
                    Type::Null | Type::Hole(_) | Type::Bottom => None,
                    other => Some(other.clone()),
                };
                if let (Some(b), Some(vb)) = (boxed, out.get_mut(usize::from(v.index))) {
                    match kind {
                        Bound::Lower => vb.lower.push(b),
                        Bound::Equal => vb.eq.push(b),
                        Bound::Upper => vb.upper.push(b),
                    }
                }
            }
            Type::Array(pc) => {
                // An array of a raw type converts as the type itself does (JLS §5.1.9): not
                // a level of type arguments. The types' own bound limits the recursion.
                if let Type::Array(ac) = a {
                    self.unify(pc, ac, m, kind, out, depth);
                }
            }
            Type::Class { ty, args } if !args.is_empty() => {
                let aargs = match (kind, a) {
                    (Bound::Lower, _) => self.sigs().as_super(a, *ty),
                    (Bound::Equal, Type::Class { ty: at, args: aa }) if at == ty => {
                        Some(aa.clone())
                    }
                    // `P <: A` for a parameterized P: what P gives the parameters of A's class
                    // (JLS §18.2.3), each contained in A's argument.
                    (Bound::Upper, Type::Class { ty: at, args: want }) if !want.is_empty() => {
                        let Some(have) = self.sigs().as_super(p, *at) else {
                            return;
                        };
                        for (h, w) in have.iter().zip(want.iter()) {
                            let (TypeArg::Type(h), Some((w, k))) = (
                                h,
                                match w {
                                    TypeArg::Type(w) => Some((w, Bound::Equal)),
                                    TypeArg::Wildcard(Some((Variance::Extends, w))) => {
                                        Some((w, Bound::Upper))
                                    }
                                    TypeArg::Wildcard(Some((Variance::Super, w))) => {
                                        Some((w, Bound::Lower))
                                    }
                                    TypeArg::Wildcard(None) => None,
                                },
                            ) else {
                                continue;
                            };
                            self.unify(h, w, m, k, out, depth + 1);
                        }
                        return;
                    }
                    _ => None,
                };
                let Some(aargs) = aargs else {
                    let raw = self.to_j(a).is_some_and(|a| self.sees_raw(&a, *ty));
                    let other = kind == Bound::Equal
                        && matches!(a, Type::Class { .. } | Type::TypeVar(_) | Type::Array(_));
                    if (raw && depth > 0 && kind == Bound::Lower) || other {
                        visit_vars(
                            p,
                            &mut |v| {
                                if v.owner == TypeVarOwner::Method(m) {
                                    if let Some(vb) = out.get_mut(usize::from(v.index)) {
                                        vb.unmet = true;
                                    }
                                }
                            },
                            0,
                        );
                    }
                    return;
                };
                for (pa, aa) in args.iter().zip(aargs.iter()) {
                    if let (TypeArg::Type(Type::TypeVar(v)), TypeArg::Wildcard(_)) = (pa, aa) {
                        if v.owner == TypeVarOwner::Method(m) {
                            // Only the argument's own type is captured (JLS §5.1.10), not one
                            // inside its type arguments, which no type equals.
                            if let (Bound::Lower, Some(vb)) =
                                (kind, out.get_mut(usize::from(v.index)))
                            {
                                vb.captures.push(aa.clone());
                            }
                            continue;
                        }
                    }
                    if let (
                        Bound::Lower,
                        TypeArg::Wildcard(Some((Variance::Extends, Type::TypeVar(v)))),
                        TypeArg::Wildcard(Some((Variance::Extends, at))),
                    ) = (kind, pa, aa)
                    {
                        if v.owner == TypeVarOwner::Method(m) {
                            if let Some(vb) = out.get_mut(usize::from(v.index)) {
                                vb.below.push(at.clone());
                            }
                            continue;
                        }
                    }
                    let next = match (kind, pa, aa) {
                        (_, TypeArg::Type(pt), TypeArg::Type(at)) => Some((pt, at, Bound::Equal)),
                        (
                            Bound::Equal,
                            TypeArg::Wildcard(Some((v1, pt))),
                            TypeArg::Wildcard(Some((v2, at))),
                        ) if v1 == v2 => Some((pt, at, Bound::Equal)),
                        (
                            Bound::Lower,
                            TypeArg::Wildcard(Some((Variance::Extends, pt))),
                            TypeArg::Type(at) | TypeArg::Wildcard(Some((Variance::Extends, at))),
                        ) => Some((pt, at, Bound::Lower)),
                        // `? super T` contains `S` when `T <: S`: an upper bound of T.
                        (
                            Bound::Lower,
                            TypeArg::Wildcard(Some((Variance::Super, pt))),
                            TypeArg::Type(at) | TypeArg::Wildcard(Some((Variance::Super, at))),
                        ) => Some((pt, at, Bound::Upper)),
                        _ => None,
                    };
                    if let Some((pt, at, k)) = next {
                        self.unify(pt, at, m, k, out, depth + 1);
                    }
                }
            }
            _ => {}
        }
    }

    /// The type a method type variable takes from its bounds: the one it must equal, else
    /// the least upper bound of those below it, provided it lies above every lower bound
    /// and below every upper bound. `None` when nothing below or equal determines it or a
    /// bound fails or cannot be decided. A variable whose only bound is one wildcard's
    /// capture takes the wildcard, which stands for the capture as an argument.
    fn solve(&self, b: &VarBounds) -> Option<MethodVar> {
        if let ([only], [], [], [], []) = (&*b.captures, &*b.eq, &*b.lower, &*b.below, &*b.upper) {
            return Some(MethodVar {
                arg: only.clone(),
                exact: true,
            });
        }
        if let ([], [], [], [only], []) = (&*b.captures, &*b.eq, &*b.lower, &*b.below, &*b.upper) {
            // The variable is the capture unless the call's target widens it.
            return Some(MethodVar {
                arg: TypeArg::Wildcard(Some((Variance::Extends, only.clone()))),
                exact: false,
            });
        }
        let lower: Vec<Type> = b.lower.iter().chain(&b.below).cloned().collect();
        let (t, check_lower) = match b.eq.split_first() {
            Some((first, rest)) => {
                if rest.iter().any(|x| x != first) {
                    return None;
                }
                (first.clone(), true)
            }
            None => (self.join_candidates(&lower)?, false),
        };
        let tj = self.to_j(&t)?;
        if check_lower {
            for l in &lower {
                if self.subtype(&self.to_j(l)?, &tj) != Subtype::Yes {
                    return None;
                }
            }
        }
        for u in &b.upper {
            if self.subtype(&tj, &self.to_j(u)?) != Subtype::Yes {
                return None;
            }
        }
        Some(MethodVar {
            arg: TypeArg::Type(t),
            exact: check_lower,
        })
    }

    /// The single type the candidates agree on, or their least upper bound when it is
    /// sure; `None` otherwise (and for no candidate).
    fn join_candidates(&self, cands: &[Type]) -> Option<Type> {
        let (first, rest) = cands.split_first()?;
        let mut acc = self.to_j(first)?;
        for c in rest {
            let j = self.to_j(c)?;
            let l = self.lub(&acc, &j);
            if !l.sure {
                return None;
            }
            acc = l.ty;
        }
        convert::jtype_to_type(&acc)
    }

    /// `t` with the bound method type variables of `m` replaced and the unbound ones
    /// erased (a raw class where one is a type argument); the flag says whether every
    /// variable `t` names was bound.
    fn apply_method_vars(
        &self,
        t: &Type,
        m: MethodId,
        bindings: &[Option<MethodVar>],
    ) -> (Type, bool) {
        let owner = TypeVarOwner::Method(m);
        let substituted = self
            .sigs()
            .substitute(t, &mut |v| {
                if v.owner != owner {
                    return None;
                }
                bindings
                    .get(usize::from(v.index))?
                    .as_ref()
                    .map(|b| b.arg.clone())
            })
            .unwrap_or_else(|| t.clone());
        if !mentions_method_vars(&substituted, m) {
            return (substituted, true);
        }
        (self.erase_method_vars(&substituted, m, 0), false)
    }

    fn erase_method_vars(&self, t: &Type, m: MethodId, depth: usize) -> Type {
        match t {
            Type::TypeVar(v) if v.owner == TypeVarOwner::Method(m) => {
                self.sigs().erasure(self.program(), t)
            }
            Type::Array(c) if depth < dexrs_types::MAX_TYPE_DEPTH => {
                Type::Array(Box::new(self.erase_method_vars(c, m, depth + 1)))
            }
            Type::Class { ty, .. } if mentions_method_vars(t, m) => Type::class(*ty),
            other => other.clone(),
        }
    }

    fn unary(&self, e: &Expr, op: JUnOp, x: &Expr, depth: usize) -> Typed {
        if op == JUnOp::Not {
            return Typed::sure(JType::BOOLEAN);
        }
        let t = self.ty_at(x, depth);
        if op.is_increment() {
            return t;
        }
        match self.unboxed(&t.ty).and_then(unary_promotion) {
            Some(p) => Typed {
                ty: JType::Prim(p),
                sure: t.sure,
            },
            None => Typed::unsure(e.ty.clone()),
        }
    }

    #[allow(
        clippy::many_single_char_names,
        reason = "the JLS's names: S and T for the types compared, a and b for the operands"
    )]
    fn binary(&self, e: &Expr, op: JBinOp, l: &Expr, r: &Expr, depth: usize) -> Typed {
        if op.is_comparison() || matches!(op, JBinOp::CondAnd | JBinOp::CondOr) {
            return Typed::sure(JType::BOOLEAN);
        }
        let a = self.ty_at(l, depth);
        let b = self.ty_at(r, depth);
        let sure = a.sure && b.sure;
        if op == JBinOp::Add && (self.is_string(&a.ty) || self.is_string(&b.ty)) {
            let s = if self.is_string(&a.ty) { a.ty } else { b.ty };
            return Typed { ty: s, sure };
        }
        let (pa, pb) = (self.unboxed(&a.ty), self.unboxed(&b.ty));
        let out = match (pa, pb) {
            (Some(x), Some(y)) if op.is_shift() => unary_promotion(x).filter(|_| is_integral(y)),
            (Some(Prim::Boolean), Some(Prim::Boolean)) if op.is_bitwise() => Some(Prim::Boolean),
            (Some(x), Some(y)) => binary_promotion(x, y),
            _ => None,
        };
        match out {
            Some(p) => Typed {
                ty: JType::Prim(p),
                sure,
            },
            None => Typed::unsure(e.ty.clone()),
        }
    }

    /// JLS §15.25.
    #[allow(
        clippy::many_single_char_names,
        reason = "the JLS's names: S and T for the types compared, a and b for the operands"
    )]
    fn cond(&self, t: &Expr, f: &Expr, depth: usize) -> Typed {
        let a = self.ty_at(t, depth);
        let b = self.ty_at(f, depth);
        let sure = a.sure && b.sure;
        if same_type(&a.ty, &b.ty) {
            return a.and(sure);
        }
        let (pa, pb) = (self.unboxed(&a.ty), self.unboxed(&b.ty));
        match (pa, pb) {
            (Some(Prim::Boolean), Some(Prim::Boolean)) => {
                return Typed {
                    ty: JType::BOOLEAN,
                    sure,
                };
            }
            (Some(x), Some(y)) if is_numeric(x) && is_numeric(y) => {
                let p = if x == y {
                    x
                } else if matches!(
                    (x, y),
                    (Prim::Byte, Prim::Short) | (Prim::Short, Prim::Byte)
                ) {
                    Prim::Short
                } else if is_narrow(x) && fits_int_constant(f, &b, y, x, self) {
                    x
                } else if is_narrow(y) && fits_int_constant(t, &a, x, y, self) {
                    y
                } else {
                    match binary_promotion(x, y) {
                        Some(p) => p,
                        None => return Typed::unsure(self.object()),
                    }
                };
                return Typed {
                    ty: JType::Prim(p),
                    sure,
                };
            }
            _ => {}
        }
        // A reference conditional: the least upper bound of the boxed operands.
        let boxed = |x: &Typed| -> Option<JType> {
            match &x.ty {
                JType::Prim(p) => self.boxed(*p),
                other => Some(other.clone()),
            }
        };
        let (Some(ba), Some(bb)) = (boxed(&a), boxed(&b)) else {
            return Typed::unsure(self.object());
        };
        self.lub(&ba, &bb).and(sure)
    }

    /// The least upper bound of two reference types, as far as it is sure: one when the
    /// other is a subtype of it, the hierarchy's join of two classes (with their common
    /// arguments, raw otherwise), arrays component-wise.
    #[allow(
        clippy::many_single_char_names,
        reason = "the JLS's names: S and T for the types compared, a and b for the operands"
    )]
    pub(crate) fn lub(&self, a: &JType, b: &JType) -> Typed {
        if same_type(a, b) {
            return Typed::sure(a.clone());
        }
        if !self.step() {
            return Typed::unsure(self.object());
        }
        match (a, b) {
            (JType::Null, x) | (x, JType::Null) => return Typed::sure(x.clone()),
            _ => {}
        }
        if self.subtype(a, b) == dexrs_model::Subtype::Yes {
            return Typed::sure(b.clone());
        }
        if self.subtype(b, a) == dexrs_model::Subtype::Yes {
            return Typed::sure(a.clone());
        }
        match (a, b) {
            (JType::Array(x), JType::Array(y)) if x.is_reference() && y.is_reference() => {
                let c = self.lub(x, y);
                Typed {
                    ty: c.ty.array_of(),
                    sure: c.sure,
                }
            }
            _ => {
                let (Some(x), Some(y)) = (self.erasure(a).class_id(), self.erasure(b).class_id())
                else {
                    return Typed::unsure(self.object());
                };
                let l = self.program().lub(x, y);
                let object = self.program().object_type();
                if l.widened || l.ty == object {
                    // Interfaces both implement would make the real bound an intersection.
                    return Typed::unsure(self.object());
                }
                let common = (|| {
                    let ta = convert::jtype_to_type(a)?;
                    let tb = convert::jtype_to_type(b)?;
                    let xa = self.sigs().as_super(&ta, l.ty)?;
                    let xb = self.sigs().as_super(&tb, l.ty)?;
                    (xa == xb).then_some(Type::Class { ty: l.ty, args: xa })
                })();
                match common.and_then(|t| self.to_j(&t)) {
                    Some(t) => Typed::sure(t),
                    None => Typed::sure(JType::class(l.ty)),
                }
            }
        }
    }
}

/// `t` with the type variables of `owner` replaced by `args`, a wildcard argument by its
/// capture: [`JType::Wildcard`], the type only `null` (or, below a lower bound, a value of
/// that bound) converts to.
fn subst_captures(t: &JType, owner: JTypeVarOwner, args: &[JTypeArg], depth: usize) -> JType {
    if depth > dexrs_ast::MAX_TYPE_DEPTH * 2 {
        return t.clone();
    }
    let d = depth + 1;
    match t {
        JType::TypeVar {
            owner: o, index, ..
        } if *o == owner => match args.get(usize::from(*index)) {
            Some(JTypeArg::Type(x)) => x.clone(),
            Some(a) => JType::Wildcard(Box::new(a.clone())),
            None => t.clone(),
        },
        JType::Class { ty, args: a, outer } => JType::Class {
            ty: *ty,
            args: a
                .iter()
                .map(|x| match x {
                    JTypeArg::Type(y) => JTypeArg::Type(subst_captures(y, owner, args, d)),
                    JTypeArg::Extends(y) => JTypeArg::Extends(subst_captures(y, owner, args, d)),
                    JTypeArg::Super(y) => JTypeArg::Super(subst_captures(y, owner, args, d)),
                    JTypeArg::Any => JTypeArg::Any,
                })
                .collect(),
            outer: outer.clone(),
        },
        JType::Array(c) => subst_captures(c, owner, args, d).array_of(),
        other => other.clone(),
    }
}

/// Whether every type variable `t` names is in `chain`.
fn vars_in_scope(t: &Type, chain: &[TypeVarOwner]) -> bool {
    let mut ok = true;
    visit_vars(t, &mut |v| ok &= chain.contains(&v.owner), 0);
    ok
}

/// Calls `f` on every type variable of `t`.
fn visit_vars(t: &Type, f: &mut impl FnMut(TypeVar), depth: usize) {
    if depth > dexrs_types::MAX_TYPE_DEPTH {
        return;
    }
    match t {
        Type::TypeVar(v) => f(*v),
        Type::Array(c) => visit_vars(c, f, depth + 1),
        Type::Class { args, .. } => {
            for a in args {
                match a {
                    TypeArg::Type(x) | TypeArg::Wildcard(Some((_, x))) => {
                        visit_vars(x, f, depth + 1);
                    }
                    TypeArg::Wildcard(None) => {}
                }
            }
        }
        _ => {}
    }
}

/// Whether a type variable of method `m` occurs in `t` inside a type argument.
fn in_type_arg(t: &Type, m: MethodId, depth: usize) -> bool {
    match t {
        Type::Array(c) if depth <= dexrs_types::MAX_TYPE_DEPTH => in_type_arg(c, m, depth + 1),
        Type::Class { args, .. } => args.iter().any(|a| match a {
            TypeArg::Type(x) | TypeArg::Wildcard(Some((_, x))) => mentions_method_vars(x, m),
            TypeArg::Wildcard(None) => false,
        }),
        _ => false,
    }
}

/// Whether `t` names a type variable of method `m`.
fn mentions_method_vars(t: &Type, m: MethodId) -> bool {
    let mut hit = false;
    visit_vars(t, &mut |v| hit |= v.owner == TypeVarOwner::Method(m), 0);
    hit
}

/// Whether two source types are the same type: structurally, type variables by owner and
/// index, enclosing types ignored.
pub(crate) fn same_type(a: &JType, b: &JType) -> bool {
    same_at(a, b, 0)
}

#[allow(
    clippy::many_single_char_names,
    reason = "the JLS's names: S and T for the types compared, a and b for the operands"
)]
fn same_at(a: &JType, b: &JType, depth: usize) -> bool {
    if depth > dexrs_types::MAX_TYPE_DEPTH {
        return false;
    }
    let d = depth + 1;
    match (a, b) {
        (JType::Prim(x), JType::Prim(y)) => x == y,
        (
            JType::Class {
                ty: x, args: xa, ..
            },
            JType::Class {
                ty: y, args: ya, ..
            },
        ) => x == y && xa.len() == ya.len() && xa.iter().zip(ya).all(|(p, q)| same_arg(p, q, d)),
        (JType::Array(x), JType::Array(y)) => same_at(x, y, d),
        (
            JType::TypeVar {
                owner: o1,
                index: i1,
                ..
            },
            JType::TypeVar {
                owner: o2,
                index: i2,
                ..
            },
        ) => o1 == o2 && i1 == i2,
        (JType::Wildcard(x), JType::Wildcard(y)) => same_arg(x, y, d),
        (JType::Null, JType::Null) => true,
        (JType::Intersection(x), JType::Intersection(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same_at(p, q, d))
        }
        _ => false,
    }
}

fn same_arg(a: &JTypeArg, b: &JTypeArg, depth: usize) -> bool {
    match (a, b) {
        (JTypeArg::Any, JTypeArg::Any) => true,
        (JTypeArg::Type(x), JTypeArg::Type(y))
        | (JTypeArg::Extends(x), JTypeArg::Extends(y))
        | (JTypeArg::Super(x), JTypeArg::Super(y)) => same_at(x, y, depth),
        _ => false,
    }
}

/// Whether `p` is a numeric primitive.
pub(crate) const fn is_numeric(p: Prim) -> bool {
    !matches!(p, Prim::Boolean | Prim::Void)
}

/// Whether `p` is an integral primitive.
pub(crate) const fn is_integral(p: Prim) -> bool {
    matches!(
        p,
        Prim::Byte | Prim::Short | Prim::Char | Prim::Int | Prim::Long
    )
}

/// Whether `p` is `byte`, `short` or `char`.
const fn is_narrow(p: Prim) -> bool {
    matches!(p, Prim::Byte | Prim::Short | Prim::Char)
}

/// Unary numeric promotion (JLS §5.6): `byte`, `short` and `char` to `int`; `None` for a
/// type that is not numeric.
pub(crate) const fn unary_promotion(p: Prim) -> Option<Prim> {
    match p {
        Prim::Byte | Prim::Short | Prim::Char | Prim::Int => Some(Prim::Int),
        Prim::Long | Prim::Float | Prim::Double => Some(p),
        Prim::Boolean | Prim::Void => None,
    }
}

/// Binary numeric promotion (JLS §5.6); `None` when an operand is not numeric.
pub(crate) const fn binary_promotion(a: Prim, b: Prim) -> Option<Prim> {
    if !is_numeric(a) || !is_numeric(b) {
        return None;
    }
    Some(match (a, b) {
        (Prim::Double, _) | (_, Prim::Double) => Prim::Double,
        (Prim::Float, _) | (_, Prim::Float) => Prim::Float,
        (Prim::Long, _) | (_, Prim::Long) => Prim::Long,
        _ => Prim::Int,
    })
}

/// Whether `e`, of type `ty` that unboxes to `int`, is a constant expression whose value
/// the narrow type `narrow` can represent (JLS §15.25's third numeric row), the other
/// operand being of type `narrow` or its box.
fn fits_int_constant(e: &Expr, ty: &Typed, prim: Prim, narrow: Prim, t: &Typer<'_, '_>) -> bool {
    prim == Prim::Int
        && matches!(ty.ty, JType::Prim(Prim::Int))
        && subtype::int_constant(e, t).is_some_and(|v| subtype::fits(v, narrow))
}
