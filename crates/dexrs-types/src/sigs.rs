//! Generic declarations of one unit: [`UnitSignatures`], built once per unit through the
//! declarations view before the unit's methods are inferred, and read-only afterwards
//! (`docs/TYPES.md` §5, `docs/DECOMPILE.md` §5).
//!
//! The builder reads the `Signature` of every class, method and field it is given (the
//! unit's own methods and classes, the callees and fields their code names, and the
//! classes on the way up their hierarchies), parses it with [`signature`](crate::signature),
//! resolves class names to the program's [`TypeId`]s and type variable names to
//! [`TypeVar`]s through the scope of the declaration (the method, its class, and for an
//! inner, local or anonymous class the enclosing class or method), and validates it
//! against the descriptor:
//!
//! - a method `Signature` applies to the descriptor's parameters after removing those that
//!   `MethodParameters` marks synthetic (`0x1000`) or mandated (`0x8000`); when the
//!   method has no `MethodParameters` and the signature lists fewer parameters than the
//!   descriptor, it is aligned from the end (javac leaves the outer instance and an
//!   enum's name and ordinal out of the signature), and the leading parameters keep their
//!   descriptor types;
//! - every aligned parameter type, the result, a field's type and a class's superclass
//!   and interfaces must erase to the descriptor's type.
//!
//! A signature that cannot be parsed, names a type variable that is not in scope, has a
//! parameter count that still differs, or erases to another type is ignored for that
//! member, which keeps its descriptor types, and the reason is listed in
//! [`UnitSignatures::ignored`].
//!
//! For a Kotlin unit the builder also keeps the Kotlin facts of the methods and fields it
//! names ([`SignaturesBuilder::kotlin_methods`], [`SignaturesBuilder::kotlin_fields`]) and
//! the members the runtime map resolved to a null-check role
//! ([`SignaturesBuilder::null_checks`]), in `dexrs-types` vocabulary (`docs/KOTLIN.md`
//! §2.3); inference reads them for the nullability of a Kotlin method.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::OnceLock;

use dexrs_ir::{
    ConstValue, ExternMethod, FieldTarget, Fuel, InvokeTarget, LocalRange, MethodIr, Op,
};
use dexrs_model::{
    AccessFlags, ClassDecl, Enclosing, FieldId, InvokeKind, MethodDecl, MethodId, Prim, Program,
    Subtype, TypeId,
};

use crate::declared::{KotlinDecl, KotlinSlot};
use crate::error::Error;
use crate::framework::resolve_framework_method;
use crate::lattice::{
    Candidates, MAX_TYPE_DEPTH, MAX_TYPE_NODES, Type, TypeArg, TypeVar, TypeVarOwner, Variance,
};
use crate::signature::{self, SigClass, SigType, SigTypeArg, SigTypeParam, prim_desc};

/// How many enclosing classes and methods a scope chain follows at most.
const MAX_SCOPE_DEPTH: u32 = 16;
/// How many classes one builder describes at most; past it, further classes are erased.
const MAX_CLASSES: usize = 4096;
/// How many supertypes one walk up a hierarchy visits at most.
const MAX_SUPER_WALK: usize = 256;
/// A class with more direct supertypes than this starts a walk up its hierarchy
/// ([`UnitSignatures::as_super_in`]) from its [`StartWalk`]: the expansion of its own
/// supertypes summarised once per set, instead of being rebuilt by every walk.
const LAZY_START: usize = 64;
/// How many nodes one substitution may visit and build.
pub(crate) const SUBST_WORK: u64 = 4 * MAX_TYPE_NODES as u64;
/// How many nodes one walk up a hierarchy ([`UnitSignatures::as_super`]) may visit and
/// build, its substitutions included.
pub(crate) const WALK_WORK: u64 = 16 * MAX_TYPE_NODES as u64;
/// How many interfaces a class signature may list for one out of its place to be looked up.
const MAX_REORDERED: usize = 64;
/// The work a builder does at most unless [`SignaturesBuilder::with_limit`] says otherwise.
const BUILD_LIMIT: u64 = 1 << 24;

/// A type parameter, resolved: its name and its bounds, the class bound first.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TypeParam {
    /// The name the signature gives it.
    pub name: Box<str>,
    /// The bounds; empty for a parameter bounded by `java.lang.Object` only. A bound
    /// naming a class the program does not intern is a hole.
    pub bounds: Box<[Type]>,
}

/// What encloses a declaration's type variables.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GenericScope {
    /// The type variables of this class are in scope (an inner class).
    Class(TypeId),
    /// The type variables of this method are in scope (a local or anonymous class).
    Method(MethodId),
}

/// The generic declaration of a class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassGeneric {
    /// The class.
    pub ty: TypeId,
    /// Its type parameters.
    pub type_params: Box<[TypeParam]>,
    /// Its superclass, generic when the signature gives it; `None` for a root.
    pub superclass: Option<Type>,
    /// Its interfaces, generic when the signature gives them.
    pub interfaces: Box<[Type]>,
    /// The enclosing declaration whose type variables are in scope: the enclosing class
    /// of a nested class (followed even for a static one, whose signature can name none
    /// of them in valid code), the enclosing method of a local or anonymous class.
    pub outer: Option<GenericScope>,
    /// Whether a valid signature was applied; `false` gives the declaration's erasure.
    pub from_signature: bool,
}

/// The generic declaration of a method, aligned with its descriptor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MethodGeneric {
    /// The method, as the code references it.
    pub method: MethodId,
    /// The class that declares it (where resolution found it).
    pub declaring: TypeId,
    /// Its type parameters.
    pub type_params: Box<[TypeParam]>,
    /// One type per descriptor parameter: the signature's where it applies, the
    /// descriptor's erasure elsewhere.
    pub params: Box<[Type]>,
    /// The result, `Prim(Void)` for `void`.
    pub ret: Type,
    /// The thrown types the signature lists.
    pub throws: Box<[Type]>,
    /// Whether a valid signature was applied.
    pub from_signature: bool,
}

/// The generic declaration of the framework method an `Extern` call names without a
/// `MethodId` (`docs/DEOBF.md` §2.2), aligned with the entry's descriptor: the
/// declaration [`resolve_framework_method`](crate::resolve_framework_method) finds from
/// the entry's class.
///
/// A declaration with type parameters of its own is used by its erasure: its type
/// variables would need an owner, and a [`TypeVarOwner::Method`] is a `MethodId`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternGeneric {
    /// The class that declares it (where resolution found it).
    pub declaring: TypeId,
    /// One type per descriptor parameter: the signature's where it applies, the
    /// descriptor's erasure elsewhere.
    pub params: Box<[Type]>,
    /// The result, `Prim(Void)` for `void`.
    pub ret: Type,
    /// The thrown types the signature lists.
    pub throws: Box<[Type]>,
    /// Whether a valid signature was applied.
    pub from_signature: bool,
}

/// The generic declaration of a field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldGeneric {
    /// The field, as the code references it.
    pub field: FieldId,
    /// The class that declares it.
    pub declaring: TypeId,
    /// Its type.
    pub ty: Type,
    /// Whether a valid signature was applied.
    pub from_signature: bool,
}

/// A declaration whose signature was ignored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SignedMember {
    /// A class.
    Class(TypeId),
    /// A method.
    Method(MethodId),
    /// A field.
    Field(FieldId),
    /// A local variable of a method's debug info, by its index in `meta.locals`.
    Local {
        /// The method.
        method: MethodId,
        /// The local range.
        local: u32,
    },
}

/// Why a signature was ignored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IgnoreReason {
    /// It does not follow the grammar.
    Malformed(Error),
    /// It names a type variable that is not in scope.
    UnknownTypeVariable(Box<str>),
    /// Its parameter (or interface) count differs from the descriptor's after the
    /// alignment rule.
    ParamCount {
        /// The parameters the signature lists.
        signature: usize,
        /// The descriptor's parameters that remain.
        descriptor: usize,
    },
    /// A type erases to another type than the descriptor's.
    Erasure {
        /// The erasure of the signature's type.
        signature: Box<str>,
        /// The descriptor's type.
        descriptor: Box<str>,
    },
    /// A type nests more deeply than [`MAX_TYPE_DEPTH`] levels, array dimensions
    /// included (each type argument may wrap its type in 255 dimensions).
    TooDeep,
    /// It is valid by itself, but javac rejects it beside the declarations of the class's
    /// supertypes ([`PrintedDecls`]).
    Hierarchy,
}

/// One ignored signature and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IgnoredSignature {
    /// The declaration.
    pub member: SignedMember,
    /// The reason.
    pub reason: IgnoreReason,
}

/// The declarations that print otherwise than their `Signature` says, decided once for the
/// whole program so that a class, its subclasses and every unit that names them agree
/// (`docs/DECOMPILE.md` §9, "Headers and overrides"). A builder that is given them
/// ([`SignaturesBuilder::with_printed`]) describes these classes and methods as listed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrintedDecls {
    /// The classes whose header prints otherwise, by type.
    pub classes: BTreeMap<TypeId, ClassGeneric>,
    /// The methods that print otherwise, by the id of their definition.
    pub methods: BTreeMap<MethodId, MethodGeneric>,
}

/// The generic declarations one unit needs: its own classes and methods, the callees and
/// fields its code names, and the classes on the way up their hierarchies.
///
/// Built once per unit by [`builder`](Self::builder) (or [`of_irs`](Self::of_irs)) and
/// read-only afterwards, so every method of the unit can be inferred in parallel against
/// it. A declaration that is not in it is used by its erasure.
#[derive(Clone, Debug, Default)]
pub struct UnitSignatures {
    classes: BTreeMap<TypeId, ClassGeneric>,
    methods: BTreeMap<MethodId, MethodGeneric>,
    /// The `Extern` callees, keyed by their entry (class, name, descriptor).
    externs: BTreeMap<ExternMethod, ExternGeneric>,
    fields: BTreeMap<FieldId, FieldGeneric>,
    ignored: Vec<IgnoredSignature>,
    /// The Kotlin facts of the methods the unit names (`docs/KOTLIN.md` §2.3).
    kotlin_methods: BTreeMap<MethodId, KotlinDecl>,
    /// The Kotlin facts of the fields the unit names.
    kotlin_fields: BTreeMap<FieldId, KotlinSlot>,
    /// The members resolved to a null-check role, sorted and without duplicates.
    null_checks: Vec<MethodId>,
    /// `java.lang.Object` of the program the set was built over; `None` for an empty set.
    object: Option<TypeId>,
    /// Whether the builder ran out of work units.
    exhausted: bool,
    /// Whether the Kotlin facts were cut short by the work limit (they never mark the
    /// set [`exhausted`](Self::budget_exhausted)).
    kotlin_exhausted: bool,
    /// The start of a walk up the hierarchy of each class with more than [`LAZY_START`]
    /// direct supertypes, computed on the first walk (the set is read-only by then).
    starts: OnceLock<BTreeMap<TypeId, StartWalk>>,
}

/// What the first step of a breadth-first walk up the hierarchy of class `c` does
/// ([`UnitSignatures::as_super_in`]) from the type `c` when `c` is not generic or the type
/// is raw, and from `c<T..>`, `c` seen through its own type variables as `this` sees it
/// ([`UnitSignatures::this_type`]), when `c` is generic. Every walk from such a start takes
/// the same first step, so it is computed once; the walks then charge it in one go and pop
/// the queued supertypes from it, building only those they visit (at most
/// `MAX_SUPER_WALK`) instead of all of `c`'s supertypes, which a class implementing tens of
/// thousands of interfaces once made quadratic. A walk from `c` with other arguments, and a
/// class with many supertypes reached past the start, still expands them itself (each walk
/// bounded by [`WALK_WORK`]).
#[derive(Clone, Debug)]
struct StartWalk {
    /// Whether the class is generic: the `raw` step applies only to a raw type then.
    generic: bool,
    /// The step from the class not generic, or raw.
    raw: StartStep,
    /// The step from the generic class seen through its own type variables, with those
    /// arguments; `None` for a class that is not generic.
    own: Option<(Box<[TypeArg]>, StartStep)>,
}

/// One summarised first step of [`StartWalk`].
#[derive(Clone, Debug)]
struct StartStep {
    /// The units the step charges, one at a time (every charge of the step is of one
    /// unit): one per supertype, and the nodes each queued supertype's measure (a class
    /// that is not generic) or substitution (a generic one through its own variables)
    /// charges. When `fails`, the units up to and including the failing one's charges.
    units: u64,
    /// A supertype nests deeper than [`MAX_TYPE_DEPTH`], or its substitution would pass
    /// [`MAX_TYPE_DEPTH`] or [`MAX_TYPE_NODES`]: the walk ends there, with `None`.
    fails: bool,
    /// The supertypes the step queues, in order: as declared for a class that is not
    /// generic, erased for a raw generic one, substituted for one through its own
    /// variables.
    queued: Box<[(TypeId, Box<[TypeArg]>)]>,
}

impl StartWalk {
    /// The first steps of a walk from class `info` of `sigs`.
    fn of(sigs: &UnitSignatures, info: &ClassGeneric) -> Self {
        let generic = !info.type_params.is_empty();
        let raw = StartStep::of(info, |sup, g| {
            if generic {
                // A raw type sees its supertypes erased.
                Some(sup.raw())
            } else {
                measure(sup, g)?;
                Some(sup.clone())
            }
        });
        let own = match sigs.this_type(info.ty) {
            Type::Class { args, .. } if generic => {
                let step = StartStep::of(info, |sup, g| {
                    sigs.substitute_class_args_in(sup, TypeVarOwner::Class(info.ty), &args, g)
                });
                Some((args, step))
            }
            _ => None,
        };
        Self { generic, raw, own }
    }
}

impl StartStep {
    /// The first step of a walk from class `info`, each supertype the walk has not seen
    /// (all but the class itself) built by `build`, which charges the [`Growth`] it is
    /// given one unit at a time and gives `None` where the walk ends.
    fn of(info: &ClassGeneric, mut build: impl FnMut(&Type, &mut Growth) -> Option<Type>) -> Self {
        let mut units: u64 = 0;
        let mut queued = Vec::new();
        for sup in info.superclass.iter().chain(info.interfaces.iter()) {
            units = units.saturating_add(1);
            // The walk has seen the class itself only.
            if sup.class_id().is_none_or(|c| c == info.ty) {
                continue;
            }
            // Unbounded: only the shape of the supertype can end the walk here.
            let mut g = Growth::new(u64::MAX);
            let built = build(sup, &mut g);
            units = units.saturating_add(g.used());
            let Some(sup) = built else {
                return Self {
                    units,
                    fails: true,
                    queued: Box::default(),
                };
            };
            if let Type::Class { ty, args } = sup {
                queued.push((ty, args));
            }
        }
        Self {
            units,
            fails: false,
            queued: queued.into_boxed_slice(),
        }
    }
}

impl UnitSignatures {
    /// An empty set: every declaration is used by its erasure.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A builder over `program`, which must be finished.
    pub fn builder<'p, 'a>(program: &'p Program<'a>) -> SignaturesBuilder<'p, 'a> {
        SignaturesBuilder {
            program,
            out: Self {
                object: Some(program.object_type()),
                ..Self::default()
            },
            missing: HashSet::new(),
            in_progress: Vec::new(),
            walked: HashSet::new(),
            named_methods: BTreeSet::new(),
            named_fields: BTreeSet::new(),
            queried_methods: BTreeSet::new(),
            queried_fields: BTreeSet::new(),
            null_checks: BTreeSet::new(),
            work: 0,
            kotlin_work: 0,
            limit: BUILD_LIMIT,
            printed: None,
            arities: RefCell::new(HashMap::new()),
        }
    }

    /// The signatures of everything the methods `irs` declare and name: each method
    /// itself, its class, the callees and fields its code names and the classes it
    /// allocates, casts to or tests (see [`SignaturesBuilder::add_ir`]).
    pub fn of_irs<'i>(program: &Program<'_>, irs: impl IntoIterator<Item = &'i MethodIr>) -> Self {
        let mut b = Self::builder(program);
        for ir in irs {
            b.add_ir(ir);
        }
        b.finish()
    }

    /// The generic declaration of class `ty`.
    #[must_use]
    pub fn class(&self, ty: TypeId) -> Option<&ClassGeneric> {
        self.classes.get(&ty)
    }

    /// The generic declaration of method `m`.
    #[must_use]
    pub fn method(&self, m: MethodId) -> Option<&MethodGeneric> {
        self.methods.get(&m)
    }

    /// The generic declaration of field `f`.
    #[must_use]
    pub fn field(&self, f: FieldId) -> Option<&FieldGeneric> {
        self.fields.get(&f)
    }

    /// The generic declaration of the framework method `Extern` entry `e` names, under
    /// the key (class, name, descriptor) (`docs/DEOBF.md` §2.2).
    #[must_use]
    pub fn extern_method(&self, e: &ExternMethod) -> Option<&ExternGeneric> {
        self.externs.get(e)
    }

    /// Every `Extern` callee's declaration with its entry, in key order.
    pub fn externs(&self) -> impl Iterator<Item = (&ExternMethod, &ExternGeneric)> {
        self.externs.iter()
    }

    /// The classes described, in `TypeId` order.
    pub fn classes(&self) -> impl Iterator<Item = &ClassGeneric> {
        self.classes.values()
    }

    /// `java.lang.Object` of the program the set was built over, `None` for an empty set.
    #[must_use]
    pub const fn object(&self) -> Option<TypeId> {
        self.object
    }

    /// Describes class `info.ty` as `info` from now on: the plan tries the headers a class
    /// can print with on one set.
    pub fn replace_class(&mut self, info: ClassGeneric) {
        self.classes.insert(info.ty, info);
        self.starts = OnceLock::new();
    }

    /// The methods described, in `MethodId` order.
    pub fn methods(&self) -> impl Iterator<Item = &MethodGeneric> {
        self.methods.values()
    }

    /// The fields described, in `FieldId` order.
    pub fn fields(&self) -> impl Iterator<Item = &FieldGeneric> {
        self.fields.values()
    }

    /// The signatures that were ignored, in the order they were met.
    #[must_use]
    pub fn ignored(&self) -> &[IgnoredSignature] {
        &self.ignored
    }

    /// The Kotlin facts of method `m` the builder was given
    /// ([`SignaturesBuilder::kotlin_methods`]): what a call of `m` takes its result's
    /// nullability from. `None` for a Java method and for a set built without them.
    #[must_use]
    pub fn kotlin_method(&self, m: MethodId) -> Option<&KotlinDecl> {
        self.kotlin_methods.get(&m)
    }

    /// The Kotlin facts of field `f` the builder was given
    /// ([`SignaturesBuilder::kotlin_fields`]).
    #[must_use]
    pub fn kotlin_field(&self, f: FieldId) -> Option<&KotlinSlot> {
        self.kotlin_fields.get(&f)
    }

    /// Whether `m` is a member the runtime map resolved to a null-check role
    /// ([`SignaturesBuilder::null_checks`]): a call of it proves its first argument
    /// non-null once it returns.
    #[must_use]
    pub fn is_null_check(&self, m: MethodId) -> bool {
        self.null_checks.binary_search(&m).is_ok()
    }

    /// The null-check members, sorted.
    #[must_use]
    pub fn null_checks(&self) -> &[MethodId] {
        &self.null_checks
    }

    /// Whether the builder ran out of work units ([`SignaturesBuilder::with_limit`]):
    /// the declarations it had not reached are used by their erasure.
    #[must_use]
    pub fn budget_exhausted(&self) -> bool {
        self.exhausted
    }

    /// Whether the Kotlin facts ([`SignaturesBuilder::kotlin_methods`],
    /// [`kotlin_fields`](SignaturesBuilder::kotlin_fields),
    /// [`null_checks`](SignaturesBuilder::null_checks)) were cut short by the work limit:
    /// the members not asked about have no Kotlin facts, so their values are `Unknown`.
    /// Unlike [`budget_exhausted`](Self::budget_exhausted) it changes no type.
    #[must_use]
    pub fn kotlin_exhausted(&self) -> bool {
        self.kotlin_exhausted
    }

    /// The declaration of type variable `v`, when its owner is described.
    #[must_use]
    pub fn type_param(&self, v: TypeVar) -> Option<&TypeParam> {
        let params = match v.owner {
            TypeVarOwner::Class(c) => &self.classes.get(&c)?.type_params,
            TypeVarOwner::Method(m) => &self.methods.get(&m)?.type_params,
        };
        params.get(usize::from(v.index))
    }

    /// The type of class `ty` seen from inside it: the class with its own type variables
    /// as arguments (`Box<T>` in `Box`), raw when it declares none.
    #[must_use]
    pub fn this_type(&self, ty: TypeId) -> Type {
        let n = self.classes.get(&ty).map_or(0, |c| c.type_params.len());
        Type::Class {
            ty,
            args: (0..n)
                .filter_map(|i| u16::try_from(i).ok())
                .map(|index| {
                    TypeArg::Type(Type::TypeVar(TypeVar {
                        owner: TypeVarOwner::Class(ty),
                        index,
                    }))
                })
                .collect(),
        }
    }

    /// The erasure of `t` (JLS §4.6): type arguments dropped, a type variable replaced
    /// by the erasure of its first bound (`java.lang.Object` when it has none or its
    /// owner is not described), `null` and holes kept. An array deeper than
    /// [`MAX_TYPE_DEPTH`], which no descriptor or signature gives, erases to
    /// `java.lang.Object`, so the erasure is always a bounded type.
    #[must_use]
    pub fn erasure(&self, program: &Program<'_>, t: &Type) -> Type {
        self.erase(t, program.object_type())
    }

    fn erase(&self, t: &Type, object: TypeId) -> Type {
        let mut dims = 0usize;
        let mut cur = t;
        let mut hops = 0;
        loop {
            match cur {
                Type::Array(_) if dims >= MAX_TYPE_DEPTH => break Type::class(object),
                Type::Array(c) => {
                    dims += 1;
                    cur = c;
                }
                Type::TypeVar(v) if hops < MAX_SCOPE_DEPTH => {
                    hops += 1;
                    match self.type_param(*v).and_then(|p| p.bounds.first()) {
                        Some(b) if !b.is_hole() => cur = b,
                        _ => break wrap(Type::class(object), dims),
                    }
                }
                Type::TypeVar(_) => break wrap(Type::class(object), dims),
                Type::Class { ty, .. } => break wrap(Type::class(*ty), dims),
                other => break wrap(other.clone(), dims),
            }
        }
    }

    /// The type a wildcard argument without an upper bound (`?`, `? super X`) gives
    /// variable `v` where it is not itself a type argument: the erasure of `v`'s first
    /// bound, `java.lang.Object` when it has none (`docs/TYPES.md` §3.2). `None` for a
    /// set that was not built over a program.
    fn var_upper(&self, v: TypeVar) -> Option<Type> {
        Some(self.erase(&Type::TypeVar(v), self.object?))
    }

    /// The type arguments with which `t` sees its supertype `target`: `t`'s own
    /// arguments when `t` is `target`, otherwise those its generic superclasses and
    /// interfaces give, substituted along the way (`ArrayList<String>` sees `List` as
    /// `List<String>`). `None` when `t` is raw, `target` is not a supertype that the
    /// described classes reach, `target` is not parameterized there, or the walk would
    /// build a type past [`MAX_TYPE_DEPTH`] or [`MAX_TYPE_NODES`] (a chain of generic
    /// supertypes that wraps or repeats its variable): the caller then uses the
    /// erasure.
    #[must_use]
    pub fn as_super(&self, t: &Type, target: TypeId) -> Option<Box<[TypeArg]>> {
        self.as_super_in(t, target, &mut Growth::new(WALK_WORK))
    }

    /// [`as_super`](Self::as_super), charging the nodes it visits and builds to `g`.
    pub(crate) fn as_super_in(
        &self,
        t: &Type,
        target: TypeId,
        g: &mut Growth,
    ) -> Option<Box<[TypeArg]>> {
        let (ty, args) = match t {
            Type::Class { ty, args } => (*ty, args),
            Type::TypeVar(v) => {
                g.take(1)?;
                let bound = self.type_param(*v)?.bounds.first()?;
                return match bound {
                    Type::TypeVar(_) => None,
                    b => self.as_super_in(b, target, g),
                };
            }
            _ => return None,
        };
        if ty == target {
            g.take(args.len().saturating_add(1))?;
            return (!args.is_empty()).then(|| args.clone());
        }
        let mut queue: VecDeque<(TypeId, Box<[TypeArg]>)> = VecDeque::new();
        queue.push_back((ty, args.clone()));
        // The supertypes the start's summarised first step queued, ahead of `queue`: they
        // come off first, in order, as the step would have queued them before anything
        // else ([`StartWalk`]).
        let mut first: &[(TypeId, Box<[TypeArg]>)] = &[];
        let mut seen = HashSet::new();
        let mut visited = 0;
        loop {
            let (cur, cur_args) = if let Some(((t, a), rest)) = first.split_first() {
                first = rest;
                (*t, a.clone())
            } else if let Some(next) = queue.pop_front() {
                next
            } else {
                break;
            };
            visited += 1;
            if visited > MAX_SUPER_WALK {
                break;
            }
            g.take(1)?;
            if cur == target {
                return (!cur_args.is_empty()).then_some(cur_args);
            }
            if !seen.insert(cur) {
                continue;
            }
            let Some(info) = self.classes.get(&cur) else {
                continue;
            };
            let generic = !info.type_params.is_empty();
            if visited == 1 {
                if let Some(start) = self.start_walk(cur) {
                    debug_assert_eq!(start.generic, generic);
                    let step = if !generic || cur_args.is_empty() {
                        Some(&start.raw)
                    } else {
                        start
                            .own
                            .as_ref()
                            .filter(|(own, _)| **own == *cur_args)
                            .map(|(_, step)| step)
                    };
                    if let Some(step) = step {
                        g.take_units(step.units)?;
                        if step.fails {
                            return None;
                        }
                        first = &step.queued;
                        continue;
                    }
                }
            }
            for sup in info.superclass.iter().chain(info.interfaces.iter()) {
                g.take(1)?;
                if sup.class_id().is_none_or(|c| seen.contains(&c)) {
                    continue;
                }
                let sup = if !generic {
                    measure(sup, g)?;
                    sup.clone()
                } else if cur_args.is_empty() {
                    // A raw type sees its supertypes erased.
                    sup.raw()
                } else {
                    self.substitute_class_args_in(sup, TypeVarOwner::Class(cur), &cur_args, g)?
                };
                if let Type::Class { ty, args } = sup {
                    queue.push_back((ty, args));
                }
            }
        }
        None
    }

    /// The summarised first step of a walk from class `c` ([`StartWalk`]), for a class with
    /// more than [`LAZY_START`] direct supertypes.
    fn start_walk(&self, c: TypeId) -> Option<&StartWalk> {
        self.starts
            .get_or_init(|| {
                self.classes
                    .iter()
                    .filter(|(_, info)| {
                        info.interfaces.len() + usize::from(info.superclass.is_some()) > LAZY_START
                    })
                    .map(|(&t, info)| (t, StartWalk::of(self, info)))
                    .collect()
            })
            .get(&c)
    }

    /// `t` with its type variables replaced by the arguments `map` gives for them
    /// (`None` keeps a variable), approximating the capture of wildcard arguments by a
    /// supertype (JLS §5.1.10), so the result is a type Java source can declare and a
    /// supertype of what javac computes:
    ///
    /// - a variable that is itself a type argument takes the mapped argument as it is
    ///   (`Map<String, ?>.values()` is a `Collection<?>`);
    /// - elsewhere `? extends X` gives `X`, and `?` and `? super X` give the erasure of
    ///   the variable's first bound, `java.lang.Object` when it has none;
    /// - a type argument that the replacement made inexact (`Map.Entry<String, ?>` inside
    ///   `Set<Map.Entry<K, V>>`) becomes `? extends` itself
    ///   (`Set<? extends Map.Entry<String, ?>>`), and a lower bound that did becomes `?`.
    ///
    /// `None` when the result would nest deeper than [`MAX_TYPE_DEPTH`] or have more than
    /// [`MAX_TYPE_NODES`] nodes, or for an empty set (built over no program) that must
    /// bound a wildcard; the caller then uses the erasure.
    pub fn substitute(
        &self,
        t: &Type,
        map: &mut dyn FnMut(TypeVar) -> Option<TypeArg>,
    ) -> Option<Type> {
        self.substitute_in(t, map, &mut Growth::new(SUBST_WORK))
    }

    /// [`substitute`](Self::substitute), charging the nodes it visits and builds to `g`.
    pub(crate) fn substitute_in(
        &self,
        t: &Type,
        map: &mut dyn FnMut(TypeVar) -> Option<TypeArg>,
        g: &mut Growth,
    ) -> Option<Type> {
        let b = Subst { sigs: self, map, g }.ty(t, MAX_TYPE_DEPTH)?;
        (b.nodes <= MAX_TYPE_NODES).then_some(b.t)
    }

    /// Replaces the type variables of `owner` in `t` by `args` (the arguments of a
    /// parameterized type whose class is `owner`), as [`substitute`](Self::substitute)
    /// does.
    pub fn substitute_class_args(
        &self,
        t: &Type,
        owner: TypeVarOwner,
        args: &[TypeArg],
    ) -> Option<Type> {
        self.substitute_class_args_in(t, owner, args, &mut Growth::new(SUBST_WORK))
    }

    /// [`substitute_class_args`](Self::substitute_class_args), charging `g`.
    pub(crate) fn substitute_class_args_in(
        &self,
        t: &Type,
        owner: TypeVarOwner,
        args: &[TypeArg],
        g: &mut Growth,
    ) -> Option<Type> {
        self.substitute_in(
            t,
            &mut |v| {
                if v.owner != owner {
                    return None;
                }
                args.get(usize::from(v.index)).cloned()
            },
            g,
        )
    }

    /// The declared type of local variable `local` of method `method` from its generic
    /// signature: `Ok(None)` when it has none, `Ok(Some)` when the signature parses in
    /// the method's scope and erases to the declared type, else the reason it is
    /// ignored.
    pub fn local_type(
        &self,
        program: &Program<'_>,
        method: MethodId,
        local: &LocalRange,
    ) -> Result<Option<Type>, IgnoreReason> {
        let (Some(desc), Some(sig)) = (local.ty, local.signature) else {
            return Ok(None);
        };
        let Some(text) = program.symbols().get_string(sig) else {
            return Ok(None);
        };
        let start = if self.methods.contains_key(&method) {
            Some(GenericScope::Method(method))
        } else {
            program
                .symbols()
                .get_method(method)
                .map(|s| GenericScope::Class(s.class))
        };
        let r = Resolver {
            program,
            sigs: self,
            levels: scope_levels(self, start),
            own: None,
            arities: None,
        };
        let s = signature::parse_field(text).map_err(IgnoreReason::Malformed)?;
        r.checked(&s, desc).map(Some)
    }
}

#[cfg(test)]
impl UnitSignatures {
    /// A hand-built set for tests of other modules: `object` stands for
    /// `java.lang.Object`.
    pub(crate) fn for_tests(
        object: TypeId,
        classes: Vec<ClassGeneric>,
        methods: Vec<MethodGeneric>,
        fields: Vec<FieldGeneric>,
    ) -> Self {
        Self {
            classes: classes.into_iter().map(|c| (c.ty, c)).collect(),
            methods: methods.into_iter().map(|m| (m.method, m)).collect(),
            fields: fields.into_iter().map(|f| (f.field, f)).collect(),
            object: Some(object),
            ..Self::default()
        }
    }
}

fn wrap(mut t: Type, dims: usize) -> Type {
    for _ in 0..dims {
        t = Type::Array(Box::new(t));
    }
    t
}

/// The work one construction of types may still do, in nodes visited and built. The
/// inference charges [`used`](Self::used) to its fuel.
#[derive(Debug)]
pub(crate) struct Growth {
    used: u64,
    limit: u64,
}

impl Growth {
    /// A budget of `limit` nodes.
    pub(crate) const fn new(limit: u64) -> Self {
        Self { used: 0, limit }
    }

    /// The nodes visited and built so far.
    pub(crate) const fn used(&self) -> u64 {
        self.used
    }

    /// Takes `n` nodes; `None` once the budget is passed.
    pub(crate) fn take(&mut self, n: usize) -> Option<()> {
        self.used = self
            .used
            .saturating_add(u64::try_from(n).unwrap_or(u64::MAX));
        (self.used <= self.limit).then_some(())
    }

    /// Takes `n` nodes one at a time, as `n` calls of [`take`](Self::take)`(1)` that stop
    /// at the first `None` would: past the budget, `used` ends one past the limit (or one
    /// past where it was, when it was past already).
    pub(crate) fn take_units(&mut self, n: u64) -> Option<()> {
        if n == 0 {
            return Some(());
        }
        let room = self.limit.saturating_sub(self.used);
        if n <= room && self.used <= self.limit {
            self.used = self.used.saturating_add(n);
            Some(())
        } else {
            let ok = room.min(n);
            self.used = self.used.saturating_add(ok).saturating_add(1);
            None
        }
    }
}

/// The depth and node count of `t`, charged to `g`; `None` when `t` nests deeper than
/// [`MAX_TYPE_DEPTH`] (the walk stops there).
pub(crate) fn measure(t: &Type, g: &mut Growth) -> Option<(usize, usize)> {
    measure_within(t, MAX_TYPE_DEPTH, g)
}

fn measure_within(t: &Type, room: usize, g: &mut Growth) -> Option<(usize, usize)> {
    let below = room.checked_sub(1)?;
    g.take(1)?;
    match t {
        Type::Class { args, .. } => {
            let (mut depth, mut nodes) = (0usize, 1usize);
            for arg in args {
                let (arg_depth, arg_nodes) = match arg {
                    TypeArg::Type(x) | TypeArg::Wildcard(Some((_, x))) => {
                        measure_within(x, below, g)?
                    }
                    TypeArg::Wildcard(None) => (0, 1),
                };
                depth = depth.max(arg_depth);
                nodes = nodes.checked_add(arg_nodes)?;
            }
            Some((depth + 1, nodes))
        }
        Type::Array(component) => {
            let (depth, nodes) = measure_within(component, below, g)?;
            Some((depth + 1, nodes.checked_add(1)?))
        }
        _ => Some((1, 1)),
    }
}

/// A substituted type or argument, its size, and whether it only approximates the
/// capture of a wildcard by a supertype.
struct Built<T> {
    t: T,
    approx: bool,
    depth: usize,
    nodes: usize,
}

/// One substitution (see [`UnitSignatures::substitute`]).
struct Subst<'s, 'm> {
    sigs: &'s UnitSignatures,
    map: &'m mut dyn FnMut(TypeVar) -> Option<TypeArg>,
    g: &'m mut Growth,
}

impl Subst<'_, '_> {
    /// `t` where a type stands: the whole result, an array component or a wildcard's
    /// bound, within `room` levels.
    fn ty(&mut self, t: &Type, room: usize) -> Option<Built<Type>> {
        let below = room.checked_sub(1)?;
        self.g.take(1)?;
        match t {
            Type::TypeVar(v) => {
                let (x, approx) = match (self.map)(*v) {
                    None => return Some(Self::kept(t.clone())),
                    Some(TypeArg::Type(x)) => (x, false),
                    Some(TypeArg::Wildcard(Some((Variance::Extends, x)))) => (x, true),
                    Some(TypeArg::Wildcard(_)) => (self.sigs.var_upper(*v)?, true),
                };
                let (depth, nodes) = measure_within(&x, room, self.g)?;
                Some(Built {
                    t: x,
                    approx,
                    depth,
                    nodes,
                })
            }
            Type::Array(c) => {
                let b = self.ty(c, below)?;
                Some(Built {
                    t: Type::Array(Box::new(b.t)),
                    approx: b.approx,
                    depth: b.depth + 1,
                    nodes: b.nodes.checked_add(1)?,
                })
            }
            Type::Class { ty, args } if !args.is_empty() => {
                let mut out = Vec::with_capacity(args.len());
                let (mut approx, mut depth, mut nodes) = (false, 0usize, 1usize);
                for a in args {
                    let b = self.arg(a, below)?;
                    approx |= b.approx;
                    depth = depth.max(b.depth);
                    nodes = nodes.checked_add(b.nodes)?;
                    if nodes > MAX_TYPE_NODES {
                        return None;
                    }
                    out.push(b.t);
                }
                Some(Built {
                    t: Type::Class {
                        ty: *ty,
                        args: out.into(),
                    },
                    approx,
                    depth: depth + 1,
                    nodes,
                })
            }
            other => Some(Self::kept(other.clone())),
        }
    }

    /// `a` as a type argument of a class, within `room` levels.
    fn arg(&mut self, a: &TypeArg, room: usize) -> Option<Built<TypeArg>> {
        match a {
            TypeArg::Type(Type::TypeVar(v)) => {
                self.g.take(1)?;
                // A variable that is itself an argument takes the argument as it is.
                let Some(m) = (self.map)(*v) else {
                    return Some(Self::kept(a.clone()));
                };
                let approx = matches!(m, TypeArg::Wildcard(_));
                let (depth, nodes) = match &m {
                    TypeArg::Type(x) | TypeArg::Wildcard(Some((_, x))) => {
                        measure_within(x, room, self.g)?
                    }
                    TypeArg::Wildcard(None) => (0, 1),
                };
                Some(Built {
                    t: m,
                    approx,
                    depth,
                    nodes,
                })
            }
            TypeArg::Type(x) => {
                let b = self.ty(x, room)?;
                // An argument made inexact is widened to a wildcard that contains it.
                let t = if b.approx {
                    TypeArg::Wildcard(Some((Variance::Extends, b.t)))
                } else {
                    TypeArg::Type(b.t)
                };
                Some(Built {
                    t,
                    approx: b.approx,
                    depth: b.depth,
                    nodes: b.nodes,
                })
            }
            TypeArg::Wildcard(None) => {
                self.g.take(1)?;
                Some(Built {
                    t: TypeArg::Wildcard(None),
                    approx: false,
                    depth: 0,
                    nodes: 1,
                })
            }
            TypeArg::Wildcard(Some((Variance::Extends, x))) => {
                let b = self.ty(x, room)?;
                Some(Built {
                    t: TypeArg::Wildcard(Some((Variance::Extends, b.t))),
                    approx: b.approx,
                    depth: b.depth,
                    nodes: b.nodes,
                })
            }
            TypeArg::Wildcard(Some((Variance::Super, x))) => {
                // A lower bound must stay exact: one made inexact leaves `?`.
                let exact = |t: Type, approx: bool, depth: usize, nodes: usize| Built {
                    t: TypeArg::Wildcard(Some((Variance::Super, t))),
                    approx,
                    depth,
                    nodes,
                };
                let any = Built {
                    t: TypeArg::Wildcard(None),
                    approx: true,
                    depth: 0,
                    nodes: 1,
                };
                if let Type::TypeVar(v) = x {
                    self.g.take(1)?;
                    return match (self.map)(*v) {
                        None => Some(Self::kept(a.clone())),
                        Some(TypeArg::Type(lower)) => {
                            let (depth, nodes) = measure_within(&lower, room, self.g)?;
                            Some(exact(lower, false, depth, nodes))
                        }
                        Some(TypeArg::Wildcard(Some((Variance::Super, lower)))) => {
                            let (depth, nodes) = measure_within(&lower, room, self.g)?;
                            Some(exact(lower, true, depth, nodes))
                        }
                        Some(TypeArg::Wildcard(_)) => Some(any),
                    };
                }
                let b = self.ty(x, room)?;
                Some(if b.approx {
                    any
                } else {
                    exact(b.t, false, b.depth, b.nodes)
                })
            }
        }
    }

    /// A part the substitution leaves as it is (no variable of the map inside).
    fn kept<T>(t: T) -> Built<T> {
        Built {
            t,
            approx: false,
            depth: 1,
            nodes: 1,
        }
    }
}

/// Whether `sub` is a subtype of `sup` by erasure, through the program's hierarchy:
/// arrays covariant in their reference components, every reference a subtype of
/// `java.lang.Object`, an array of `Cloneable` and `java.io.Serializable`, `null` of
/// every reference, a type variable by its first bound.
#[must_use]
pub fn erased_subtype(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    sub: &Type,
    sup: &Type,
) -> Subtype {
    erased_subtype_by(program, sigs, sub, sup, |x, y| class_subtype(program, x, y))
}

/// [`erased_subtype`], asking `classes` whether one class type is a subtype of another (a
/// memo of [`class_subtype`]: type inference keeps one per method).
pub(crate) fn erased_subtype_by(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    sub: &Type,
    sup: &Type,
    classes: impl FnOnce(TypeId, TypeId) -> Subtype,
) -> Subtype {
    let sub = sigs.erasure(program, sub);
    let sup = sigs.erasure(program, sup);
    erased_subtype_of(program, &sub, &sup, classes)
}

/// Whether class type `sub` is a subtype of class type `sup`, exactly as
/// [`Program::is_subtype`] answers, at once when it is because the definition of `sub` lists
/// `sup`, an interface the program defines, among its interfaces. The model then finds `sup`
/// among the interfaces of `sub` itself, the first it reads; finding that by the reverse
/// index ([`Program::implementers`], a short list in class-id order) instead of walking
/// every interface of `sub` keeps a class implementing thousands of interfaces linear: each
/// `invoke-super` or `invoke-interface` of one of them asked that walk again. Both types must
/// be class descriptors: the model gives a `class_def` whose type is an array or primitive
/// descriptor a class id (an unverified entry) but answers by the array rules for it, so such
/// a definition, an index the model truncated, or any other shape is left to the model.
pub(crate) fn class_subtype(program: &Program<'_>, sub: TypeId, sup: TypeId) -> Subtype {
    let s = program.symbols();
    if sub != sup
        && sub != program.object_type()
        && program.is_finished()
        && s.is_class(sub)
        && s.is_class(sup)
    {
        if let (Some(c), Some(d)) = (program.class_id(sub), program.class(sup)) {
            if d.access.is_interface() && program.implementers(sup).binary_search(&c).is_ok() {
                return Subtype::Yes;
            }
        }
    }
    program.is_subtype(sub, sup)
}

fn erased_subtype_of(
    program: &Program<'_>,
    sub: &Type,
    sup: &Type,
    classes: impl FnOnce(TypeId, TypeId) -> Subtype,
) -> Subtype {
    let object = program.object_type();
    let symbols = program.symbols();
    let (mut a, mut b) = (sub, sup);
    loop {
        if a == b {
            return Subtype::Yes;
        }
        match (a, b) {
            (Type::Null, s) if s.is_reference() => return Subtype::Yes,
            (s, Type::Class { ty, .. }) if *ty == object && s.is_reference() => {
                return Subtype::Yes;
            }
            (Type::Class { ty: x, .. }, Type::Class { ty: y, .. }) => {
                return classes(*x, *y);
            }
            (Type::Array(_), Type::Class { ty, .. }) => {
                let d = symbols.get_type_string(*ty).map(|_| symbols.type_desc(*ty));
                return if matches!(d, Some("Ljava/lang/Cloneable;" | "Ljava/io/Serializable;")) {
                    Subtype::Yes
                } else {
                    Subtype::No
                };
            }
            (Type::Array(x), Type::Array(y)) => match (&**x, &**y) {
                (Type::Prim(_), Type::Prim(_)) => return Subtype::No,
                (x, y) if x.is_reference() && y.is_reference() => {
                    a = x;
                    b = y;
                }
                (Type::Hole(_), _) | (_, Type::Hole(_)) => return Subtype::Unknown,
                _ => return Subtype::No,
            },
            (Type::Hole(_), _) | (_, Type::Hole(_)) => return Subtype::Unknown,
            _ => return Subtype::No,
        }
    }
}

/// One level of a scope: the owner of the type variables and their names.
struct Level {
    owner: TypeVarOwner,
    names: Vec<Box<str>>,
}

/// The levels of the scope chain starting at `start`, innermost first, as far as `sigs`
/// describes it.
fn scope_levels(sigs: &UnitSignatures, start: Option<GenericScope>) -> Vec<Level> {
    let mut out = Vec::new();
    let mut cur = start;
    let mut depth = 0;
    while let Some(scope) = cur {
        depth += 1;
        if depth > MAX_SCOPE_DEPTH {
            break;
        }
        let (owner, params, next) = match scope {
            GenericScope::Class(c) => {
                let Some(info) = sigs.classes.get(&c) else {
                    break;
                };
                (TypeVarOwner::Class(c), &info.type_params, info.outer)
            }
            GenericScope::Method(m) => {
                let Some(info) = sigs.methods.get(&m) else {
                    break;
                };
                (
                    TypeVarOwner::Method(m),
                    &info.type_params,
                    Some(GenericScope::Class(info.declaring)),
                )
            }
        };
        out.push(Level {
            owner,
            names: params.iter().map(|p| p.name.clone()).collect(),
        });
        cur = next;
    }
    out
}

/// Resolves signature types in one scope.
struct Resolver<'r, 'a> {
    program: &'r Program<'a>,
    sigs: &'r UnitSignatures,
    /// The scope, innermost first.
    levels: Vec<Level>,
    /// The type parameters of the declaration being resolved, which `sigs` does not
    /// hold yet, with their owner.
    own: Option<(TypeVarOwner, &'r [TypeParam])>,
    /// How many type parameters each class declares, as far as the builder has asked.
    arities: Option<&'r Arities<'r>>,
}

/// The number of type parameters of the classes signatures name, and the declarations that
/// print otherwise.
struct Arities<'r> {
    printed: Option<&'r PrintedDecls>,
    known: &'r RefCell<HashMap<TypeId, Option<usize>>>,
}

impl Arities<'_> {
    /// How many type parameters class `ty` prints with; `None` for a class nothing
    /// declares.
    fn of(&self, program: &Program<'_>, ty: TypeId) -> Option<usize> {
        if let Some(c) = self.printed.and_then(|p| p.classes.get(&ty)) {
            return Some(c.type_params.len());
        }
        if let Some(&n) = self.known.borrow().get(&ty) {
            return n;
        }
        let n = program.class_decl(ty).map(|d| {
            d.signature
                .as_deref()
                .and_then(|text| signature::parse_class(text).ok())
                .map_or(0, |sig| sig.type_params.len())
        });
        self.known.borrow_mut().insert(ty, n);
        n
    }
}

impl Resolver<'_, '_> {
    /// The type variable `name` of the innermost level that declares it.
    fn lookup(&self, name: &str) -> Option<TypeVar> {
        for level in &self.levels {
            if let Some(i) = level.names.iter().position(|n| &**n == name) {
                return Some(TypeVar {
                    owner: level.owner,
                    index: u16::try_from(i).ok()?,
                });
            }
        }
        None
    }

    fn param(&self, v: TypeVar) -> Option<&TypeParam> {
        match self.own {
            Some((owner, params)) if owner == v.owner => params.get(usize::from(v.index)),
            _ => self.sigs.type_param(v),
        }
    }

    /// Resolves a signature type. A class the program does not intern becomes a hole;
    /// where its erasure was checked against a descriptor that cannot happen at the top
    /// level. A type that would nest deeper than [`MAX_TYPE_DEPTH`] (the parser allows 64
    /// levels of arguments with 255 array dimensions each) is refused before it is built.
    fn resolve(&self, t: &SigType) -> Result<Type, IgnoreReason> {
        self.resolve_depth(t).map(|(t, _)| t)
    }

    /// [`resolve`](Self::resolve), with the depth of the result.
    fn resolve_depth(&self, t: &SigType) -> Result<(Type, usize), IgnoreReason> {
        match t {
            SigType::Base(p) => Ok((Type::Prim(*p), 1)),
            SigType::TypeVar(name) => self
                .lookup(name)
                .map(|v| (Type::TypeVar(v), 1))
                .ok_or_else(|| IgnoreReason::UnknownTypeVariable(name.clone())),
            SigType::Array { dims, elem } => {
                let (e, depth) = self.resolve_depth(elem)?;
                let depth = depth + usize::from(*dims);
                if depth > MAX_TYPE_DEPTH {
                    return Err(IgnoreReason::TooDeep);
                }
                Ok((wrap(e, usize::from(*dims)), depth))
            }
            SigType::Class(c) => self.resolve_class(c),
        }
    }

    fn resolve_class(&self, c: &SigClass) -> Result<(Type, usize), IgnoreReason> {
        let Some(ty) = self.program.symbols().lookup_type(&c.descriptor()) else {
            // Type variables inside must still be in scope.
            for a in c.parts.iter().flat_map(|p| p.args.iter()) {
                if let SigTypeArg::Exact(t) | SigTypeArg::Extends(t) | SigTypeArg::Super(t) = a {
                    self.resolve_depth(t)?;
                }
            }
            return Ok((Type::Hole(Candidates::REF), 1));
        };
        let mut depth = 0;
        let mut args = Vec::with_capacity(c.args().len());
        for a in c.args() {
            let (arg, d) = match a {
                SigTypeArg::Any => (TypeArg::Wildcard(None), 0),
                SigTypeArg::Exact(t) => {
                    let (t, d) = self.resolve_depth(t)?;
                    (TypeArg::Type(t), d)
                }
                SigTypeArg::Extends(t) => {
                    let (t, d) = self.resolve_depth(t)?;
                    (TypeArg::Wildcard(Some((Variance::Extends, t))), d)
                }
                SigTypeArg::Super(t) => {
                    let (t, d) = self.resolve_depth(t)?;
                    (TypeArg::Wildcard(Some((Variance::Super, t))), d)
                }
            };
            depth = depth.max(d);
            args.push(arg);
        }
        // Type arguments on a class that does not declare as many parameters (R8 drops a
        // class's `Signature` and keeps those naming it) leave the raw type, which is all
        // Java can write.
        if !args.is_empty() {
            let declared = self
                .arities
                .and_then(|a| a.of(self.program, ty))
                .unwrap_or(args.len());
            if declared != args.len() {
                args.clear();
                depth = 0;
            }
        }
        let depth = depth + 1;
        if depth > MAX_TYPE_DEPTH {
            return Err(IgnoreReason::TooDeep);
        }
        Ok((
            Type::Class {
                ty,
                args: args.into(),
            },
            depth,
        ))
    }

    /// Resolves type parameters whose names are the first level of the scope.
    fn params(&self, params: &[SigTypeParam]) -> Result<Vec<TypeParam>, IgnoreReason> {
        params
            .iter()
            .map(|p| {
                let bounds = p
                    .class_bound
                    .iter()
                    .chain(p.interface_bounds.iter())
                    .map(|b| self.resolve(b))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(TypeParam {
                    name: p.name.clone(),
                    bounds: bounds.into(),
                })
            })
            .collect()
    }

    /// The erasure of a signature type as descriptor text; a type variable erases to its
    /// first bound.
    fn erasure(&self, t: &SigType) -> Result<String, IgnoreReason> {
        let mut out = String::new();
        let mut cur = t;
        loop {
            match cur {
                SigType::Base(p) => {
                    out.push_str(prim_desc(*p));
                    return Ok(out);
                }
                SigType::Class(c) => {
                    out.push_str(&c.descriptor());
                    return Ok(out);
                }
                SigType::Array { dims, elem } => {
                    for _ in 0..*dims {
                        out.push('[');
                    }
                    cur = elem;
                }
                SigType::TypeVar(name) => {
                    let v = self
                        .lookup(name)
                        .ok_or_else(|| IgnoreReason::UnknownTypeVariable(name.clone()))?;
                    self.var_erasure(v, &mut out);
                    return Ok(out);
                }
            }
        }
    }

    /// Appends the descriptor of the erasure of type variable `v`.
    fn var_erasure(&self, v: TypeVar, out: &mut String) {
        let symbols = self.program.symbols();
        let mut cur = self.param(v).and_then(|p| p.bounds.first());
        for _ in 0..MAX_SCOPE_DEPTH {
            match cur {
                Some(Type::Class { ty, .. }) => {
                    out.push_str(symbols.type_desc(*ty));
                    return;
                }
                Some(Type::Array(c)) => {
                    out.push('[');
                    cur = Some(&**c);
                }
                Some(Type::Prim(p)) => {
                    out.push_str(prim_desc(*p));
                    return;
                }
                Some(Type::TypeVar(w)) => cur = self.param(*w).and_then(|p| p.bounds.first()),
                _ => break,
            }
        }
        out.push_str("Ljava/lang/Object;");
    }

    /// Checks that `t` erases to descriptor type `desc`.
    fn check(&self, t: &SigType, desc: TypeId) -> Result<(), IgnoreReason> {
        self.check_text(t, self.program.symbols().type_desc(desc))
    }

    /// Checks that `t` erases to the type of descriptor text `d`.
    fn check_text(&self, t: &SigType, d: &str) -> Result<(), IgnoreReason> {
        let e = self.erasure(t)?;
        if e == d {
            Ok(())
        } else {
            Err(IgnoreReason::Erasure {
                signature: e.into(),
                descriptor: d.into(),
            })
        }
    }

    /// Checks `t` against descriptor type `desc` and resolves it.
    fn checked(&self, t: &SigType, desc: TypeId) -> Result<Type, IgnoreReason> {
        self.check(t, desc)?;
        self.resolve(t)
    }

    /// Checks `t` against the type of descriptor text `d` and resolves it.
    fn checked_text(&self, t: &SigType, d: &str) -> Result<Type, IgnoreReason> {
        self.check_text(t, d)?;
        self.resolve(t)
    }
}

/// Builds a [`UnitSignatures`]; see [`UnitSignatures::builder`].
///
/// The builder charges its work in work units, one per class, method and field it
/// describes, per supertype and instruction it visits and per byte of every signature it
/// parses, up to a limit ([`with_limit`](Self::with_limit), 2^24 by default). Past the
/// limit it describes nothing more: the declarations it did not reach are used by their
/// erasure and the set reports [`UnitSignatures::budget_exhausted`].
#[derive(Debug)]
pub struct SignaturesBuilder<'p, 'a> {
    program: &'p Program<'a>,
    out: UnitSignatures,
    missing: HashSet<TypeId>,
    in_progress: Vec<TypeId>,
    walked: HashSet<TypeId>,
    /// Every method the builder was given (own or callee), for the Kotlin facts.
    named_methods: BTreeSet<MethodId>,
    /// Every field the builder was given.
    named_fields: BTreeSet<FieldId>,
    /// The methods [`kotlin_methods`](Self::kotlin_methods) already asked about.
    queried_methods: BTreeSet<MethodId>,
    /// The fields [`kotlin_fields`](Self::kotlin_fields) already asked about.
    queried_fields: BTreeSet<FieldId>,
    /// Null-check members accumulated across [`null_checks`](Self::null_checks) calls.
    null_checks: BTreeSet<MethodId>,
    work: u64,
    /// The work units the Kotlin facts spent, kept apart from [`work`](Self::work) so
    /// that they never change what the declarations' budget decides.
    kotlin_work: u64,
    limit: u64,
    /// The declarations that print otherwise than their signatures say.
    printed: Option<&'p PrintedDecls>,
    /// The type parameter counts already read ([`Arities`]).
    arities: RefCell<HashMap<TypeId, Option<usize>>>,
}

impl<'p> SignaturesBuilder<'p, '_> {
    /// Describes the classes and methods `printed` lists as it says, not as their
    /// signatures do. Call it before anything is added.
    #[must_use]
    pub fn with_printed(mut self, printed: Option<&'p PrintedDecls>) -> Self {
        self.printed = printed;
        self
    }

    /// Limits the work of the builder to `units` work units.
    #[must_use]
    pub fn with_limit(mut self, units: u64) -> Self {
        self.limit = units;
        self
    }

    /// The work units spent so far.
    #[must_use]
    pub fn work(&self) -> u64 {
        self.work
    }

    /// Charges `n` work units; `false` (and the set marked exhausted) once the limit is
    /// passed.
    fn charge(&mut self, n: usize) -> bool {
        self.work = self
            .work
            .saturating_add(u64::try_from(n).unwrap_or(u64::MAX));
        if self.work > self.limit {
            self.out.exhausted = true;
        }
        !self.out.exhausted
    }

    /// Adds class `ty`, the classes and methods enclosing it whose type variables are in
    /// scope, and its supertypes.
    pub fn add_class(&mut self, ty: TypeId) {
        if !self.program.symbols().is_class(ty) || self.walked.contains(&ty) {
            return;
        }
        let mut queue = vec![ty];
        let mut queued = HashSet::from([ty]);
        let mut i = 0;
        while let Some(&cur) = queue.get(i) {
            i += 1;
            if i > MAX_SUPER_WALK || self.out.classes.len() >= MAX_CLASSES || !self.charge(1) {
                break;
            }
            if !self.walked.insert(cur) || !self.ensure_class(cur, 0) {
                continue;
            }
            let Some(info) = self.out.classes.get(&cur) else {
                continue;
            };
            let sups: Vec<TypeId> = info
                .superclass
                .iter()
                .chain(info.interfaces.iter())
                .filter_map(Type::class_id)
                .collect();
            for c in sups {
                // Only what the walk can still visit is queued.
                if queue.len() >= MAX_SUPER_WALK || !self.charge(1) {
                    break;
                }
                if queued.insert(c) {
                    queue.push(c);
                }
            }
        }
    }

    /// Adds the declaration of method `m` as its own definition declares it (a method
    /// of the unit), with its class.
    pub fn add_method(&mut self, m: MethodId) {
        if !self.out.exhausted {
            self.named_methods.insert(m);
        }
        if self.out.methods.contains_key(&m) {
            return;
        }
        let Some(sym) = self.program.symbols().get_method(m).copied() else {
            return;
        };
        self.add_class(sym.class);
        if let Some(decl) = self.program.method_decl(m) {
            self.method_from_decl(m, sym.class, &decl, 0);
        }
    }

    /// Adds the declaration that a call of kind `kind` to `m` reaches through resolution
    /// (a callee), with the class that declares it, the class the reference names and the
    /// class of its result, whose supertypes say what the result converts to.
    pub fn add_callee(&mut self, m: MethodId, kind: InvokeKind) {
        if !self.out.exhausted {
            self.named_methods.insert(m);
        }
        if self.out.methods.contains_key(&m) {
            return;
        }
        let Some(sym) = self.program.symbols().get_method(m).copied() else {
            return;
        };
        self.add_class(sym.class);
        if let Some(ret) = self.program.symbols().get_proto(sym.proto).map(|p| p.ret) {
            self.add_type(ret);
        }
        if let Some((declaring, decl)) = self.program.resolve_method_decl(m, kind) {
            self.add_class(declaring);
            self.method_from_decl(m, declaring, &decl, 0);
        }
    }

    /// Adds the declaration of field `f` that resolution reaches, with its class and the
    /// class of its type.
    pub fn add_field(&mut self, f: FieldId) {
        if !self.out.exhausted {
            self.named_fields.insert(f);
        }
        if self.out.fields.contains_key(&f) {
            return;
        }
        let symbols = self.program.symbols();
        let Some(sym) = symbols.get_field(f).copied() else {
            return;
        };
        self.add_class(sym.class);
        self.add_type(sym.ty);
        let Some(field_ty) = Type::of_descriptor(symbols, sym.ty) else {
            return;
        };
        let Some((declaring, decl)) = self.program.resolve_field_decl(f) else {
            return;
        };
        self.add_class(declaring);
        if !self.charge(1 + decl.signature.as_deref().map_or(0, str::len)) {
            return;
        }
        let mut generic = FieldGeneric {
            field: f,
            declaring,
            ty: field_ty,
            from_signature: false,
        };
        if let Some(text) = decl.signature.as_deref() {
            let r = Resolver {
                program: self.program,
                sigs: &self.out,
                levels: scope_levels(&self.out, Some(GenericScope::Class(declaring))),
                own: None,
                arities: Some(&Arities {
                    printed: self.printed,
                    known: &self.arities,
                }),
            };
            let resolved = signature::parse_field(text)
                .map_err(IgnoreReason::Malformed)
                .and_then(|s| r.checked(&s, sym.ty));
            match resolved {
                Ok(t) => {
                    generic.ty = t;
                    generic.from_signature = true;
                }
                Err(reason) => self.ignore(SignedMember::Field(f), reason),
            }
        }
        self.out.fields.insert(f, generic);
    }

    /// Adds the declaration that resolution reaches for the framework method `Extern`
    /// entry `e` names (`docs/DEOBF.md` §2.2), with the class the entry names and the
    /// class that declares it, under the key (class, name, descriptor). Nothing is added
    /// when the descriptor is malformed or names a class the program does not intern, or
    /// when nothing in the class set declares the method; such a call is typed by its
    /// descriptor alone.
    pub fn add_extern(&mut self, e: &ExternMethod) {
        if self.out.externs.contains_key(e) || !self.charge(1) {
            return;
        }
        self.add_class(e.class);
        let symbols = self.program.symbols();
        let Some((param_descs, ret_desc)) = e.descriptor_parts() else {
            return;
        };
        let Some(params) = param_descs
            .iter()
            .map(|d| Type::of_descriptor_text(symbols, d))
            .collect::<Option<Vec<Type>>>()
        else {
            return;
        };
        let ret = if ret_desc == "V" {
            Type::Prim(Prim::Void)
        } else {
            match Type::of_descriptor_text(symbols, ret_desc) {
                Some(t) => t,
                None => return,
            }
        };
        let Some((declaring, decl)) =
            resolve_framework_method(self.program, e.class, &e.name, &e.descriptor)
        else {
            return;
        };
        self.add_class(declaring);
        for d in param_descs.iter().chain([&ret_desc]) {
            if let Some(t) = symbols.lookup_type(d) {
                self.add_type(t);
            }
        }
        let size = decl.signature.as_deref().map_or(0, str::len);
        if !self.charge(1 + size) {
            return;
        }
        let mut generic = ExternGeneric {
            declaring,
            params: params.into(),
            ret,
            throws: Box::default(),
            from_signature: false,
        };
        let parsed = decl
            .signature
            .as_deref()
            .and_then(|text| signature::parse_method(text).ok())
            .filter(|sig| sig.type_params.is_empty());
        if let Some(sig) = parsed {
            let resolved =
                self.resolve_method(None, declaring, &sig, &decl, &param_descs, ret_desc);
            if let Ok((_, aligned, ret, throws)) = resolved {
                for (slot, t) in aligned {
                    if let Some(p) = generic.params.get_mut(slot) {
                        *p = t;
                    }
                }
                generic.ret = ret;
                generic.throws = throws.into();
                generic.from_signature = true;
            }
        }
        self.out.externs.insert(e.clone(), generic);
    }

    /// Adds everything method `ir` declares and names: the method itself (as the unit's
    /// own) and its class, every callee with the kind of its call (an `Extern` callee
    /// under its entry, [`add_extern`](Self::add_extern)), every field it reads or
    /// writes, and every class it allocates, casts to, tests or loads as a constant,
    /// together with the classes of its parameters and of the arrays it creates.
    pub fn add_ir(&mut self, ir: &MethodIr) {
        self.add_method(ir.method);
        let symbols = self.program.symbols();
        if let Some(sym) = symbols.get_method(ir.method) {
            if let Some(proto) = symbols.get_proto(sym.proto) {
                for &p in &proto.params {
                    self.add_type(p);
                }
                self.add_type(proto.ret);
            }
        }
        for inst in &ir.insts {
            if !self.charge(1) {
                return;
            }
            match inst.op {
                Op::Invoke {
                    kind,
                    target: InvokeTarget::Method(m),
                    ..
                } => self.add_callee(m, kind),
                Op::Invoke {
                    target: InvokeTarget::Extern(x),
                    ..
                } => {
                    if let Some(e) = ir.extern_method(x) {
                        self.add_extern(e);
                    }
                }
                Op::InstanceGet { field, .. }
                | Op::InstancePut { field, .. }
                | Op::StaticGet {
                    field: FieldTarget::Field(field),
                    ..
                }
                | Op::StaticPut { field, .. } => self.add_field(field),
                // An extern field (below) has no generic declaration the unit reads: it is
                // typed by its descriptor.
                Op::NewInstance { ty, .. }
                | Op::CheckCast { ty, .. }
                | Op::InstanceOf { ty, .. }
                | Op::NewArray { ty, .. }
                | Op::FilledNewArray { ty, .. }
                | Op::Const {
                    value: ConstValue::Class(ty),
                    ..
                } => self.add_type(ty),
                _ => {}
            }
        }
    }

    /// Adds the class of descriptor type `ty`, or of its element type for an array.
    fn add_type(&mut self, ty: TypeId) {
        let symbols = self.program.symbols();
        if let Some(c) = symbols.element_type(ty).filter(|&c| symbols.is_class(c)) {
            self.add_class(c);
        }
    }

    /// Charges `n` work units of the Kotlin facts; `false` (and the facts marked cut
    /// short) once the builder's limit is passed counting the declarations' work too.
    /// It never marks the set exhausted, so the declarations and types are what they are
    /// without Kotlin facts.
    fn charge_kotlin(&mut self, n: usize) -> bool {
        self.kotlin_work = self
            .kotlin_work
            .saturating_add(u64::try_from(n).unwrap_or(u64::MAX));
        if self.work.saturating_add(self.kotlin_work) > self.limit {
            self.out.kotlin_exhausted = true;
        }
        !self.out.kotlin_exhausted
    }

    /// Keeps the Kotlin facts `facts` gives for every method the builder has been given so
    /// far, its own ([`add_method`](Self::add_method)) and the callees
    /// ([`add_callee`](Self::add_callee)), [`add_ir`](Self::add_ir)'s included, asked in
    /// `MethodId` order (`docs/KOTLIN.md` §2.3: the driver's closure over the Kotlin plan).
    ///
    /// Call it after the `add_*` calls: a method added later is asked about only by a
    /// further call, which asks only about the methods not asked yet. A callee is asked
    /// about under the `MethodId` its invoke names, resolved or not (a library callee
    /// that only `--kotlin-lib` describes has no declaration in the program). Each
    /// question charges one work unit and each kept slot one more, apart from the
    /// declarations' work; past the builder's limit nothing more is asked and
    /// [`UnitSignatures::kotlin_exhausted`] says so.
    pub fn kotlin_methods(&mut self, facts: &dyn Fn(MethodId) -> Option<KotlinDecl>) {
        if self.out.kotlin_exhausted {
            return;
        }
        let todo: Vec<MethodId> = self
            .named_methods
            .difference(&self.queried_methods)
            .copied()
            .collect();
        for m in todo {
            if !self.charge_kotlin(1) {
                return;
            }
            self.queried_methods.insert(m);
            if let Some(decl) = facts(m) {
                let slots = decl
                    .params
                    .len()
                    .saturating_add(decl.fields.len())
                    .saturating_add(1);
                if !self.charge_kotlin(slots) {
                    return;
                }
                self.out.kotlin_methods.insert(m, decl);
            }
        }
    }

    /// Keeps the Kotlin facts `facts` gives for every field the builder has been given so
    /// far ([`add_field`](Self::add_field), [`add_ir`](Self::add_ir)'s included), asked in
    /// `FieldId` order, on the terms of [`kotlin_methods`](Self::kotlin_methods): a field
    /// is asked about under the `FieldId` its access names.
    pub fn kotlin_fields(&mut self, facts: &dyn Fn(FieldId) -> Option<KotlinSlot>) {
        if self.out.kotlin_exhausted {
            return;
        }
        let todo: Vec<FieldId> = self
            .named_fields
            .difference(&self.queried_fields)
            .copied()
            .collect();
        for f in todo {
            if !self.charge_kotlin(1) {
                return;
            }
            self.queried_fields.insert(f);
            if let Some(slot) = facts(f) {
                self.out.kotlin_fields.insert(f, slot);
            }
        }
    }

    /// Adds `members` to the null-check members: the methods the runtime map resolved to
    /// a null-check role (`checkNotNullParameter`, `checkNotNullExpressionValue`,
    /// `checkNotNull` and their pre-1.4 forms, `docs/KOTLIN.md` §2.2), each of which
    /// returns only when its first argument is not `null`. Empty for a Java unit. Kept
    /// sorted and without duplicates, whatever the order given; several calls
    /// accumulate. One work unit per member, on the terms of
    /// [`kotlin_methods`](Self::kotlin_methods): past the limit the list is not extended.
    pub fn null_checks(&mut self, members: Vec<MethodId>) {
        if self.out.kotlin_exhausted || members.is_empty() || !self.charge_kotlin(members.len()) {
            return;
        }
        self.null_checks.extend(members);
    }

    /// The finished set.
    #[must_use]
    pub fn finish(mut self) -> UnitSignatures {
        self.out.null_checks = self.null_checks.into_iter().collect();
        self.out
    }

    /// The finished set, its work charged to `fuel`; when `fuel` holds less, the set is
    /// marked exhausted ([`UnitSignatures::budget_exhausted`]) and `fuel` is emptied.
    #[must_use]
    pub fn finish_charged(mut self, fuel: &mut Fuel) -> UnitSignatures {
        self.out.null_checks = self.null_checks.into_iter().collect();
        let mut out = self.out;
        if fuel.consume(self.work).is_err() {
            out.exhausted = true;
        }
        // The Kotlin facts' work comes after the declarations', and too little fuel for it
        // marks only the facts (`kotlin_work` is 0 for a Java unit).
        if self.kotlin_work > 0 {
            let have = fuel.remaining();
            if have < self.kotlin_work {
                out.kotlin_exhausted = true;
            }
            let _ = fuel.consume(self.kotlin_work.min(have));
        }
        out
    }

    fn ignore(&mut self, member: SignedMember, reason: IgnoreReason) {
        self.out.ignored.push(IgnoredSignature { member, reason });
    }

    /// Describes class `ty` (and the scope enclosing it) unless it is already
    /// described; whether it is described afterwards.
    fn ensure_class(&mut self, ty: TypeId, depth: u32) -> bool {
        if self.out.classes.contains_key(&ty) {
            return true;
        }
        if depth > MAX_SCOPE_DEPTH
            || self.missing.contains(&ty)
            || self.in_progress.contains(&ty)
            || self.out.classes.len() >= MAX_CLASSES
        {
            return false;
        }
        let Some(decl) = self.program.class_decl(ty) else {
            self.missing.insert(ty);
            return false;
        };
        let size = decl.signature.as_deref().map_or(0, str::len);
        if !self.charge(1 + size + decl.interfaces.len()) {
            return false;
        }
        self.in_progress.push(ty);
        // The enclosing class is followed whether or not the nested class is static:
        // R8 rewrites the flags, names resolve innermost first, and a valid signature
        // names only variables that are in scope.
        let outer = match decl.enclosing {
            Enclosing::Class(o) if o != ty => self
                .ensure_class(o, depth + 1)
                .then_some(GenericScope::Class(o)),
            Enclosing::Method(m) => self
                .ensure_own_method(m, depth + 1)
                .then_some(GenericScope::Method(m)),
            _ => None,
        };
        self.in_progress.pop();
        let info = match self.printed.and_then(|p| p.classes.get(&ty)) {
            Some(info) => {
                if decl.signature.is_some() {
                    self.ignore(SignedMember::Class(ty), IgnoreReason::Hierarchy);
                }
                ClassGeneric {
                    outer,
                    ..info.clone()
                }
            }
            None => self.class_from_decl(ty, &decl, outer),
        };
        self.out.classes.insert(ty, info);
        true
    }

    fn class_from_decl(
        &mut self,
        ty: TypeId,
        decl: &ClassDecl,
        outer: Option<GenericScope>,
    ) -> ClassGeneric {
        let symbols = self.program.symbols();
        let raw = |t: TypeId| Type::of_descriptor(symbols, t);
        let mut info = ClassGeneric {
            ty,
            type_params: Box::default(),
            superclass: decl.superclass.and_then(raw),
            interfaces: decl.interfaces.iter().filter_map(|&i| raw(i)).collect(),
            outer,
            from_signature: false,
        };
        let Some(text) = decl.signature.as_deref() else {
            return info;
        };
        let sig = match signature::parse_class(text) {
            Ok(sig) => sig,
            Err(e) => {
                self.ignore(SignedMember::Class(ty), IgnoreReason::Malformed(e));
                return info;
            }
        };
        let mut levels = vec![Level {
            owner: TypeVarOwner::Class(ty),
            names: sig.type_params.iter().map(|p| p.name.clone()).collect(),
        }];
        levels.extend(scope_levels(&self.out, outer));
        let arities = Arities {
            printed: self.printed,
            known: &self.arities,
        };
        let names_only = Resolver {
            program: self.program,
            sigs: &self.out,
            levels,
            own: None,
            arities: Some(&arities),
        };
        let params = match names_only.params(&sig.type_params) {
            Ok(params) => params,
            Err(reason) => {
                self.ignore(SignedMember::Class(ty), reason);
                return info;
            }
        };
        let r = Resolver {
            own: Some((TypeVarOwner::Class(ty), params.as_slice())),
            ..names_only
        };
        // The type parameters stand on their own: a class keeps them, and each supertype
        // that does not match the declaration (R8 moved the class or dropped an interface)
        // prints raw by itself, so that the types naming the class stay valid.
        let mut wrong: Option<IgnoreReason> = None;
        let sup = SigType::Class(sig.superclass);
        match decl.superclass {
            Some(d) => match r.checked(&sup, d) {
                Ok(t) => info.superclass = Some(named(t)),
                Err(reason) => wrong = Some(reason),
            },
            None => {
                wrong = Some(IgnoreReason::Erasure {
                    signature: r.erasure(&sup).unwrap_or_default().into(),
                    descriptor: "".into(),
                });
            }
        }
        let listed: Vec<SigType> = sig.interfaces.into_iter().map(SigType::Class).collect();
        if listed.len() != decl.interfaces.len() {
            wrong = wrong.or(Some(IgnoreReason::ParamCount {
                signature: listed.len(),
                descriptor: decl.interfaces.len(),
            }));
        }
        let mut ifaces = Vec::with_capacity(decl.interfaces.len());
        for (i, &d) in decl.interfaces.iter().enumerate() {
            let Some(erased) = raw(d) else { continue };
            // Its own place in the list, else wherever the signature names it.
            let own = listed.get(i).map(|t| r.checked(t, d));
            let found = match own {
                Some(Ok(t)) => Some(t),
                other => {
                    if let Some(Err(reason)) = other {
                        wrong = wrong.or(Some(reason));
                    }
                    (listed.len() <= MAX_REORDERED)
                        .then(|| listed.iter().find_map(|t| r.checked(t, d).ok()))
                        .flatten()
                }
            };
            ifaces.push(found.map_or(erased, named));
        }
        info.interfaces = ifaces.into();
        info.type_params = params.into();
        info.from_signature = true;
        if let Some(reason) = wrong {
            self.ignore(SignedMember::Class(ty), reason);
        }
        info
    }

    /// Describes method `m` from its own definition, for the scope of a local class.
    fn ensure_own_method(&mut self, m: MethodId, depth: u32) -> bool {
        if self.out.methods.contains_key(&m) {
            return true;
        }
        let Some(sym) = self.program.symbols().get_method(m).copied() else {
            return false;
        };
        let Some(decl) = self.program.method_decl(m) else {
            return false;
        };
        self.method_from_decl(m, sym.class, &decl, depth);
        self.out.methods.contains_key(&m)
    }

    fn method_from_decl(&mut self, m: MethodId, declaring: TypeId, decl: &MethodDecl, depth: u32) {
        if self.out.methods.contains_key(&m) || depth > MAX_SCOPE_DEPTH {
            return;
        }
        let size = decl.signature.as_deref().map_or(0, str::len);
        if !self.charge(1 + size) {
            return;
        }
        let symbols = self.program.symbols();
        let Some(sym) = symbols.get_method(m).copied() else {
            return;
        };
        let Some(proto) = symbols.get_proto(sym.proto) else {
            return;
        };
        let Some(params) = proto
            .params
            .iter()
            .map(|&p| Type::of_descriptor(symbols, p))
            .collect::<Option<Vec<Type>>>()
        else {
            return;
        };
        let ret = if symbols.prim(proto.ret) == Some(Prim::Void) {
            Type::Prim(Prim::Void)
        } else {
            match Type::of_descriptor(symbols, proto.ret) {
                Some(t) => t,
                None => return,
            }
        };
        let mut generic = MethodGeneric {
            method: m,
            declaring,
            type_params: Box::default(),
            params: params.into(),
            ret,
            throws: Box::default(),
            from_signature: false,
        };
        // The declaring class carries the scope beyond the method (for the local and
        // anonymous classes inside it too), signature or not.
        self.ensure_class(declaring, depth + 1);
        // A reference may name the method through a subclass: the table lists definitions.
        let printed = self
            .printed
            .filter(|p| !p.methods.is_empty())
            .and_then(|p| {
                let def = if sym.class == declaring {
                    Some(m)
                } else {
                    symbols.lookup_method(declaring, symbols.get_string(sym.name)?, sym.proto)
                };
                p.methods.get(&def?)
            });
        if let Some(g) = printed {
            if decl.signature.is_some() {
                self.ignore(SignedMember::Method(m), IgnoreReason::Hierarchy);
            }
            self.out.methods.insert(
                m,
                MethodGeneric {
                    method: m,
                    declaring,
                    ..g.clone()
                },
            );
            return;
        }
        if let Some(text) = decl.signature.as_deref() {
            let resolved = signature::parse_method(text)
                .map_err(IgnoreReason::Malformed)
                .and_then(|sig| {
                    let params: Vec<&str> =
                        proto.params.iter().map(|&p| symbols.type_desc(p)).collect();
                    let ret = symbols.type_desc(proto.ret);
                    self.resolve_method(Some(m), declaring, &sig, decl, &params, ret)
                });
            match resolved {
                Ok((type_params, aligned, ret, throws)) => {
                    generic.type_params = type_params.into();
                    for (slot, t) in aligned {
                        if let Some(p) = generic.params.get_mut(slot) {
                            *p = t;
                        }
                    }
                    generic.ret = ret;
                    generic.throws = throws.into();
                    generic.from_signature = true;
                }
                Err(reason) => self.ignore(SignedMember::Method(m), reason),
            }
        }
        self.out.methods.insert(m, generic);
    }

    /// Resolves and aligns a method signature against the descriptor. Without a method
    /// id (an `Extern` callee) the signature's type parameters have no owner: the caller
    /// passes only signatures without any.
    #[allow(
        clippy::type_complexity,
        reason = "the parts of a method signature, returned together"
    )]
    fn resolve_method(
        &self,
        m: Option<MethodId>,
        declaring: TypeId,
        sig: &signature::MethodSignature,
        decl: &MethodDecl,
        desc_params: &[&str],
        desc_ret: &str,
    ) -> Result<(Vec<TypeParam>, Vec<(usize, Type)>, Type, Vec<Type>), IgnoreReason> {
        let mut levels = Vec::new();
        if let Some(m) = m {
            levels.push(Level {
                owner: TypeVarOwner::Method(m),
                names: sig.type_params.iter().map(|p| p.name.clone()).collect(),
            });
        }
        // A static method cannot reference its declaring class's type parameters (JLS §8.4.3.2);
        // kotlinc emits class type variables in static value-class `-impl` signatures, which
        // would be out of scope in Java and must fall back to the erased descriptor.
        if !decl.access.is_static() {
            levels.extend(scope_levels(
                &self.out,
                Some(GenericScope::Class(declaring)),
            ));
        }
        let arities = Arities {
            printed: self.printed,
            known: &self.arities,
        };
        let names_only = Resolver {
            program: self.program,
            sigs: &self.out,
            levels,
            own: None,
            arities: Some(&arities),
        };
        let type_params = match m {
            Some(_) => names_only.params(&sig.type_params)?,
            None => Vec::new(),
        };
        let r = Resolver {
            own: m.map(|m| (TypeVarOwner::Method(m), type_params.as_slice())),
            ..names_only
        };
        let slots = align(sig.params.len(), desc_params.len(), decl)?;
        let mut aligned = Vec::with_capacity(slots.len());
        for (s, slot) in sig.params.iter().zip(slots) {
            if let Some(&d) = desc_params.get(slot) {
                aligned.push((slot, r.checked_text(s, d)?));
            }
        }
        let ret = match &sig.ret {
            None if desc_ret == "V" => Type::Prim(Prim::Void),
            None => {
                return Err(IgnoreReason::Erasure {
                    signature: "V".into(),
                    descriptor: desc_ret.into(),
                });
            }
            Some(t) => r.checked_text(t, desc_ret)?,
        };
        let throws = sig
            .throws
            .iter()
            .filter_map(|t| r.resolve(t).ok())
            .collect();
        Ok((type_params, aligned, ret, throws))
    }
}

/// Supertype `t` as a header can write it: raw when an argument names a class the program
/// does not have.
fn named(t: Type) -> Type {
    if holds_hole(&t) { t.raw() } else { t }
}

/// Whether `t`, a type a signature gave (so of bounded depth), names an unknown class.
fn holds_hole(t: &Type) -> bool {
    match t {
        Type::Hole(_) => true,
        Type::Array(c) => holds_hole(c),
        Type::Class { args, .. } => args.iter().any(|a| match a {
            TypeArg::Type(x) | TypeArg::Wildcard(Some((_, x))) => holds_hole(x),
            TypeArg::Wildcard(None) => false,
        }),
        _ => false,
    }
}

/// Which descriptor parameter each signature parameter applies to (`docs/DECOMPILE.md`
/// §5): the parameters `MethodParameters` marks synthetic or mandated are skipped; when
/// the counts then agree, in order; without `MethodParameters`, a shorter signature is
/// aligned from the end.
fn align(sig: usize, desc: usize, decl: &MethodDecl) -> Result<Vec<usize>, IgnoreReason> {
    const IMPLICIT: AccessFlags = AccessFlags(0x1000 | 0x8000);
    let marked = decl.parameters.as_deref().filter(|p| p.len() == desc);
    let kept: Vec<usize> = match marked {
        Some(params) => params
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.access.intersects(IMPLICIT))
            .map(|(i, _)| i)
            .collect(),
        None => (0..desc).collect(),
    };
    if sig == kept.len() {
        return Ok(kept);
    }
    if marked.is_none() && sig < desc {
        return Ok((desc - sig..desc).collect());
    }
    Err(IgnoreReason::ParamCount {
        signature: sig,
        descriptor: kept.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_model::{Dex, ParamDecl, Role};

    #[test]
    fn class_subtyping_answers_as_the_model_does() {
        // The fast path of `class_subtype` (a class listing an interface it defines) and the
        // model agree on every pair of class types of fixtures with interface hierarchies,
        // shared lists, R8's merged ones and a program class extending the framework.
        let mut yes = 0usize;
        for name in [
            "java-interfaces.dex",
            "java-interfaces.r8.dex",
            "java-generics.dex",
            "java-inner.r8.dex",
            "smali-misc.dex",
        ] {
            let bytes = std::fs::read(dexrs_testkit::fixtures_dir().join(name)).unwrap();
            let mut p = Program::new();
            p.add_dex(name, Dex::open(&bytes).unwrap(), Role::Primary)
                .unwrap();
            p.finish().unwrap();
            let s = p.symbols();
            let types: Vec<TypeId> = s
                .type_ids()
                .filter(|&t| s.type_desc(t).starts_with('L'))
                .collect();
            for &x in &types {
                for &y in &types {
                    let got = class_subtype(&p, x, y);
                    assert_eq!(
                        got,
                        p.is_subtype(x, y),
                        "{name}: {} <: {}",
                        s.type_desc(x),
                        s.type_desc(y)
                    );
                    yes += usize::from(got == Subtype::Yes && x != y);
                }
            }
        }
        assert!(yes > 0);
    }

    #[test]
    fn class_subtyping_answers_as_the_model_does_for_every_listed_interface() {
        // Every (class, interface it lists) pair of every DEX file and APK under
        // fixtures/dex, the pairs the fast path answers, and every pair the reverse index
        // lists: the fast path and the model agree on each.
        let mut listed = 0usize;
        for f in dexrs_testkit::fixtures() {
            let artifact = dexrs_container::Artifact::open(&f.path)
                .unwrap_or_else(|e| panic!("{}: {e}", f.name));
            let entries = artifact
                .dex_entries()
                .unwrap_or_else(|e| panic!("{}: {e}", f.name));
            let mut p = Program::new();
            for e in &entries {
                let dex = e.open().unwrap_or_else(|err| panic!("{e}: {err}"));
                p.add_dex(&e.to_string(), dex, Role::Primary)
                    .unwrap_or_else(|err| panic!("{e}: {err}"));
            }
            p.finish().unwrap();
            let s = p.symbols();
            let check = |sub: TypeId, sup: TypeId| {
                assert_eq!(
                    class_subtype(&p, sub, sup),
                    p.is_subtype(sub, sup),
                    "{}: {} <: {}",
                    f.name,
                    s.type_desc(sub),
                    s.type_desc(sup)
                );
            };
            for c in p.classes() {
                for &t in c.interfaces.iter() {
                    check(c.ty, t);
                    listed += usize::from(p.class(t).is_some_and(|d| d.access.is_interface()));
                }
            }
            for i in p.classes().filter(|d| d.access.is_interface()) {
                for &c in p.implementers(i.ty) {
                    check(p.class_by_id(c).ty, i.ty);
                }
            }
        }
        assert!(listed > 0, "no fixture lists a defined interface");
    }

    /// `bytes` with the `class_idx` of `class_def` `def` set to type `ty`.
    fn with_class_idx(bytes: &[u8], def: u32, ty: u32) -> Vec<u8> {
        let dex = Dex::open(bytes).unwrap();
        let at = dex
            .class_defs()
            .record_offset(dexrs_model::ClassDefIdx(def))
            .unwrap()
            .0 as usize;
        let mut out = bytes.to_vec();
        out[at..at + 4].copy_from_slice(&ty.to_le_bytes());
        out
    }

    #[test]
    fn class_subtyping_leaves_definitions_of_array_types_to_the_model() {
        // An unverified entry can give an array type a `class_def` (`Dex::verify` refuses
        // it, the model accepts it): the model then answers by the array rules, and so must
        // the fast path, whether the array-typed definition lists the interface or is the
        // interface another class lists.
        let bytes =
            std::fs::read(dexrs_testkit::fixtures_dir().join("java-interfaces.dex")).unwrap();
        let dex = Dex::open(&bytes).unwrap();
        let defs: Vec<_> = dex.class_defs().iter().collect();
        let desc =
            |t: dexrs_model::TypeIdx| dex.type_desc(t).unwrap().to_string_lossy().into_owned();
        let ifaces: Vec<(usize, dexrs_model::TypeIdx)> = defs
            .iter()
            .enumerate()
            .filter(|(_, d)| d.access.is_interface())
            .map(|(i, d)| (i, d.class))
            .collect();
        // A class listing an interface the file defines, and that interface's definition.
        let (class_def, iface_def, iface, slot) = defs
            .iter()
            .enumerate()
            .filter(|(_, d)| !d.access.is_interface())
            .find_map(|(i, d)| {
                let list = dex.interfaces(d).ok()?;
                list.iter().enumerate().find_map(|(k, t)| {
                    let &(j, _) = ifaces.iter().find(|&&(_, x)| x == t)?;
                    let at = d.interfaces_off?.0 as usize + 4 + 2 * k;
                    Some((i, j, t, at))
                })
            })
            .expect("a class implementing an interface the file defines");
        let array = (0..dex.type_ids().len())
            .map(dexrs_model::TypeIdx)
            .find(|&t| desc(t).starts_with('['))
            .expect("an array type");
        let class_desc = desc(defs[class_def].class);
        let (iface_desc, array_desc) = (desc(iface), desc(array));
        let as_u32 = |i: usize| u32::try_from(i).unwrap();
        // The class's definition defines the array type, which lists the interface.
        let sub_patched = with_class_idx(&bytes, as_u32(class_def), array.0);
        // The interface's definition defines the array type, which the class lists.
        let mut sup_patched = with_class_idx(&bytes, as_u32(iface_def), array.0);
        let entry = u16::try_from(array.0).unwrap().to_le_bytes();
        sup_patched[slot..slot + 2].copy_from_slice(&entry);
        for (patched, sub, sup) in [
            (&sub_patched, &array_desc, &iface_desc),
            (&sup_patched, &class_desc, &array_desc),
        ] {
            let mut p = Program::new();
            p.add_dex("patched", Dex::open(patched).unwrap(), Role::Primary)
                .unwrap();
            p.finish().unwrap();
            let s = p.symbols();
            let (sub, sup) = (s.lookup_type(sub).unwrap(), s.lookup_type(sup).unwrap());
            // The shape the fast path would take: `sub` has a class id and the reverse index
            // lists it under `sup`, a defined interface.
            let c = p
                .class_id(sub)
                .expect("the patched definition gives a class id");
            assert!(p.class(sup).is_some_and(|d| d.access.is_interface()));
            assert!(p.implementers(sup).contains(&c), "{}", s.type_desc(sup));
            assert_eq!(p.is_subtype(sub, sup), Subtype::No);
            assert_eq!(class_subtype(&p, sub, sup), Subtype::No);
            let sigs = UnitSignatures::builder(&p).finish();
            assert_eq!(
                erased_subtype(&p, &sigs, &Type::class(sub), &Type::class(sup)),
                Subtype::No
            );
        }
    }

    fn decl(params: Option<&[u32]>) -> MethodDecl {
        MethodDecl {
            access: AccessFlags(0),
            signature: None,
            throws: Box::default(),
            parameters: params.map(|p| {
                p.iter()
                    .map(|&a| ParamDecl {
                        name: None,
                        access: AccessFlags(a),
                    })
                    .collect()
            }),
            annotation_default: None,
        }
    }

    #[test]
    fn alignment_skips_marked_parameters_and_aligns_from_the_end() {
        // Equal counts align in order.
        assert_eq!(align(2, 2, &decl(None)).unwrap(), vec![0, 1]);
        // An inner class constructor: the outer instance is mandated.
        assert_eq!(align(1, 2, &decl(Some(&[0x8000, 0]))).unwrap(), vec![1]);
        // A local class constructor: outer mandated, a capture synthetic at the end.
        assert_eq!(
            align(1, 3, &decl(Some(&[0x8000, 0, 0x1000]))).unwrap(),
            vec![1]
        );
        // No MethodParameters: an enum constructor's name and ordinal lead.
        assert_eq!(align(1, 3, &decl(None)).unwrap(), vec![2]);
        // A signature longer than the descriptor never aligns.
        assert!(matches!(
            align(3, 2, &decl(None)),
            Err(IgnoreReason::ParamCount {
                signature: 3,
                descriptor: 2
            })
        ));
        // With MethodParameters, the counts must agree after removal.
        assert!(matches!(
            align(1, 2, &decl(Some(&[0, 0]))),
            Err(IgnoreReason::ParamCount {
                signature: 1,
                descriptor: 2
            })
        ));
        // MethodParameters of another length are not used.
        assert_eq!(align(1, 2, &decl(Some(&[0]))).unwrap(), vec![1]);
    }

    /// A described class with `n` type parameters bounded by `java.lang.Object` (or by
    /// `bound` for the first one) and the given superclass.
    fn generic(ty: TypeId, n: usize, superclass: Option<Type>) -> ClassGeneric {
        ClassGeneric {
            ty,
            type_params: (0..n)
                .map(|i| TypeParam {
                    name: format!("T{i}").into(),
                    bounds: Box::default(),
                })
                .collect(),
            superclass,
            interfaces: Box::default(),
            outer: None,
            from_signature: true,
        }
    }

    /// A hand-built set over fake ids, `TypeId(0)` standing for `java.lang.Object`.
    fn set(classes: Vec<ClassGeneric>) -> UnitSignatures {
        UnitSignatures {
            classes: classes.into_iter().map(|c| (c.ty, c)).collect(),
            object: Some(TypeId(0)),
            ..UnitSignatures::default()
        }
    }

    fn var(owner: TypeVarOwner, index: u16) -> Type {
        Type::TypeVar(TypeVar { owner, index })
    }

    fn cls(ty: u32, args: Vec<TypeArg>) -> Type {
        Type::Class {
            ty: TypeId(ty),
            args: args.into(),
        }
    }

    fn of(t: Type) -> TypeArg {
        TypeArg::Type(t)
    }

    fn ext(t: Type) -> TypeArg {
        TypeArg::Wildcard(Some((Variance::Extends, t)))
    }

    fn sup(t: Type) -> TypeArg {
        TypeArg::Wildcard(Some((Variance::Super, t)))
    }

    const ANY: TypeArg = TypeArg::Wildcard(None);

    /// Runs `f` on a thread with the 2 MiB stack of `std::thread` and rayon workers.
    fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
        std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(f)
            .unwrap()
            .join()
            .unwrap()
    }

    #[test]
    fn substitution_maps_arguments_and_approximates_wildcard_captures() {
        // Class 7 declares T0..T3, T3 bounded by class 3 (a Number); 2 is a String.
        let owner = TypeVarOwner::Class(TypeId(7));
        let mut c7 = generic(TypeId(7), 4, None);
        c7.type_params[3].bounds = vec![Type::class(TypeId(3))].into();
        let sigs = set(vec![c7]);
        let t = |i| var(owner, i);
        let string = Type::class(TypeId(2));
        let number = Type::class(TypeId(3));
        let object = Type::class(TypeId(0));
        let args = [
            of(string.clone()),
            ext(number.clone()),
            ANY,
            sup(Type::class(TypeId(4))),
        ];
        let sub = |x: &Type| sigs.substitute_class_args(x, owner, &args).unwrap();
        // Where a type stands: the argument, an upper bound, else the variable's bound.
        assert_eq!(sub(&t(0)), string);
        assert_eq!(sub(&t(1)), number);
        assert_eq!(sub(&t(2)), object, "`?` gives T2's bound, Object");
        assert_eq!(sub(&t(3)), number, "`? super X` gives T3's declared bound");
        assert_eq!(
            sub(&Type::Array(Box::new(t(0)))),
            Type::Array(Box::new(string.clone()))
        );
        // As a type argument the wildcard itself is kept (`Map<String, ?>.values()` is a
        // `Collection<?>`).
        assert_eq!(sub(&cls(1, vec![of(t(1))])), cls(1, vec![args[1].clone()]));
        assert_eq!(sub(&cls(1, vec![of(t(2))])), cls(1, vec![ANY]));
        assert_eq!(sub(&cls(1, vec![of(t(3))])), cls(1, vec![args[3].clone()]));
        // A substituted wildcard below the top level widens its argument
        // (`Map<String, ?>.entrySet()` is a `Set<? extends Map.Entry<String, ?>>`).
        let entry = cls(6, vec![of(t(0)), of(t(2))]);
        assert_eq!(
            sub(&cls(5, vec![of(entry)])),
            cls(5, vec![ext(cls(6, vec![of(string.clone()), ANY]))])
        );
        // ... at every level up to the top.
        let deep = cls(5, vec![of(cls(5, vec![of(cls(6, vec![of(t(1))]))]))]);
        assert_eq!(
            sub(&deep),
            cls(
                5,
                vec![ext(cls(5, vec![ext(cls(6, vec![args[1].clone()]))]))]
            )
        );
        // An exact substitution keeps exact arguments.
        assert_eq!(
            sub(&cls(5, vec![of(cls(6, vec![of(t(0))]))])),
            cls(5, vec![of(cls(6, vec![of(string.clone())]))])
        );
        // Wildcards with a variable bound.
        assert_eq!(
            sub(&cls(1, vec![ext(t(0))])),
            cls(1, vec![ext(string.clone())])
        );
        assert_eq!(
            sub(&cls(1, vec![sup(t(0))])),
            cls(1, vec![sup(string.clone())])
        );
        assert_eq!(sub(&cls(1, vec![sup(t(3))])), cls(1, vec![args[3].clone()]));
        assert_eq!(
            sub(&cls(1, vec![sup(t(1))])),
            cls(1, vec![ANY]),
            "inexact lower bound"
        );
        assert_eq!(sub(&cls(1, vec![ext(t(2))])), cls(1, vec![ext(object)]));
        // Variables of another owner stay.
        let other = var(TypeVarOwner::Method(MethodId(0)), 0);
        assert_eq!(sub(&other), other);
        // An empty set (no program) cannot bound a wildcard: no substitution.
        let empty = UnitSignatures::new();
        assert_eq!(empty.substitute_class_args(&t(2), owner, &args), None);
        assert_eq!(
            empty.substitute_class_args(&t(0), owner, &args),
            Some(string)
        );
    }

    #[test]
    fn a_supertype_chain_that_repeats_its_variable_stays_bounded() {
        // `class P<A, B>`, `class A0<T>`, `class Ak<T> extends A(k-1)<P<T, T>>`: seen as
        // A0, `A40<String>` would have a 2^40-node argument.
        const N: u32 = 40;
        let p = 1000;
        let mut classes = vec![generic(TypeId(p), 2, None), generic(TypeId(1), 1, None)];
        for k in 2..=N + 1 {
            let t = var(TypeVarOwner::Class(TypeId(k)), 0);
            let sup = cls(k - 1, vec![of(cls(p, vec![of(t.clone()), of(t)]))]);
            classes.push(generic(TypeId(k), 1, Some(sup)));
        }
        let sigs = set(classes);
        let string = Type::class(TypeId(2000));
        let start = std::time::Instant::now();
        let (deep, short, used) = on_small_stack(move || {
            let top = cls(N + 1, vec![of(string.clone())]);
            let mut g = Growth::new(WALK_WORK);
            let deep = sigs.as_super_in(&top, TypeId(1), &mut g);
            // Five levels make a 63-node argument, well within the bounds.
            let five = cls(6, vec![of(string)]);
            (deep, sigs.as_super(&five, TypeId(1)), g.used())
        });
        assert_eq!(deep, None, "too large: the caller uses the erasure");
        assert!(used <= WALK_WORK + 64, "{used}");
        let short = short.expect("a small chain still substitutes");
        let (depth, nodes) =
            measure(&cls(1, short.into_vec()), &mut Growth::new(u64::MAX)).unwrap();
        assert_eq!(
            (depth, nodes),
            (7, 64),
            "A0<P nested five deep, String at 32 leaves>"
        );
        assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
    }

    #[test]
    fn a_supertype_chain_that_wraps_its_variable_in_arrays_stays_shallow() {
        // `class Ak<T> extends A(k-1)<T[]...[]>` with 255 dimensions, 200 classes: the
        // argument seen at A0 would nest 51,001 levels and overflow any stack.
        const N: u32 = 200;
        let mut classes = vec![generic(TypeId(1), 1, None)];
        for k in 2..=N + 1 {
            let mut t = var(TypeVarOwner::Class(TypeId(k)), 0);
            for _ in 0..255 {
                t = Type::Array(Box::new(t));
            }
            classes.push(generic(TypeId(k), 1, Some(cls(k - 1, vec![of(t)]))));
        }
        let sigs = set(classes);
        let (deep, one) = on_small_stack(move || {
            let string = Type::class(TypeId(2000));
            let deep = sigs.as_super(&cls(N + 1, vec![of(string.clone())]), TypeId(1));
            let one = sigs.as_super(&cls(2, vec![of(string)]), TypeId(1));
            (deep, one)
        });
        assert_eq!(deep, None);
        // One hop is 256 levels deep, within the bound.
        let one = one.expect("one hop substitutes");
        let [TypeArg::Type(t)] = &*one else {
            panic!("{one:?}")
        };
        assert_eq!(t.depth(), 256);
        assert!(!t.deeper_than(MAX_TYPE_DEPTH));
    }

    fn generics_program() -> Program<'static> {
        static BYTES: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| {
            std::fs::read(dexrs_testkit::fixtures_dir().join("java-generics.dex")).unwrap()
        });
        let mut p = Program::new();
        p.add_dex(
            "java-generics.dex",
            dexrs_model::Dex::open(&BYTES).unwrap(),
            dexrs_model::Role::Primary,
        )
        .unwrap();
        p.finish().unwrap();
        p
    }

    #[test]
    fn a_signature_nesting_arrays_in_arguments_past_the_bound_is_refused() {
        // 64 levels of `List<[[...[` with 255 dimensions each: 16,384 levels resolved.
        let mut text = String::new();
        for _ in 0..63 {
            text.push_str("Ljava/util/List<");
            text.push_str(&"[".repeat(255));
        }
        text.push_str("Ljava/lang/Object;");
        text.push_str(&">;".repeat(63));
        let reason = on_small_stack(move || {
            let p = generics_program();
            let sigs = UnitSignatures::builder(&p).finish();
            let r = Resolver {
                program: &p,
                sigs: &sigs,
                levels: Vec::new(),
                own: None,
                arities: None,
            };
            let parsed = signature::parse_field(&text).unwrap();
            let deep = r.resolve(&parsed).err();
            // One level of 255 dimensions resolves.
            let one = format!("Ljava/util/List<{}Ljava/lang/Object;>;", "[".repeat(255));
            let shallow = r
                .resolve(&signature::parse_field(&one).unwrap())
                .map(|t| t.depth());
            (deep, shallow)
        });
        assert_eq!(reason, (Some(IgnoreReason::TooDeep), Ok(257)));
    }

    #[test]
    fn the_builder_stops_at_its_work_limit() {
        let p = generics_program();
        let class = p
            .symbols()
            .lookup_type("Lfx/java/generics/Generics;")
            .unwrap();
        let mut full = UnitSignatures::builder(&p);
        full.add_class(class);
        let work = full.work();
        let full = full.finish();
        assert!(work > 0 && !full.budget_exhausted());
        assert!(full.class(class).is_some());
        let mut cut = UnitSignatures::builder(&p).with_limit(1);
        cut.add_class(class);
        let cut = cut.finish_charged(&mut Fuel::new(1_000_000));
        assert!(cut.budget_exhausted());
        assert!(
            cut.class(class).is_none(),
            "nothing past the limit is described"
        );
        // Charged to fuel: fuel that lacks the work exhausts the set.
        let mut b = UnitSignatures::builder(&p);
        b.add_class(class);
        let mut fuel = Fuel::new(work - 1);
        assert!(b.finish_charged(&mut fuel).budget_exhausted());
        assert!(fuel.is_exhausted());
    }

    #[test]
    fn the_erasure_of_an_array_past_the_bound_is_object() {
        let sigs = set(Vec::new());
        let mut t = Type::class(TypeId(5));
        for _ in 0..MAX_TYPE_DEPTH + 10 {
            t = Type::Array(Box::new(t));
        }
        let e = on_small_stack(move || sigs.erase(&t, TypeId(0)));
        assert_eq!(e, Type::class(TypeId(0)));
    }

    /// The walk of [`UnitSignatures::as_super_in`] as it was before [`StartWalk`]: every
    /// walk expands its start's supertypes itself. The reference the summarised walk must
    /// match, result and work charged alike.
    fn as_super_reference(
        sigs: &UnitSignatures,
        t: &Type,
        target: TypeId,
        g: &mut Growth,
    ) -> Option<Box<[TypeArg]>> {
        let (ty, args) = match t {
            Type::Class { ty, args } => (*ty, args),
            Type::TypeVar(v) => {
                g.take(1)?;
                let bound = sigs.type_param(*v)?.bounds.first()?;
                return match bound {
                    Type::TypeVar(_) => None,
                    b => as_super_reference(sigs, b, target, g),
                };
            }
            _ => return None,
        };
        if ty == target {
            g.take(args.len().saturating_add(1))?;
            return (!args.is_empty()).then(|| args.clone());
        }
        let mut queue: VecDeque<(TypeId, Box<[TypeArg]>)> = VecDeque::new();
        queue.push_back((ty, args.clone()));
        let mut seen = HashSet::new();
        let mut visited = 0;
        while let Some((cur, cur_args)) = queue.pop_front() {
            visited += 1;
            if visited > MAX_SUPER_WALK {
                break;
            }
            g.take(1)?;
            if cur == target {
                return (!cur_args.is_empty()).then_some(cur_args);
            }
            if !seen.insert(cur) {
                continue;
            }
            let Some(info) = sigs.classes.get(&cur) else {
                continue;
            };
            let generic = !info.type_params.is_empty();
            for sup in info.superclass.iter().chain(info.interfaces.iter()) {
                g.take(1)?;
                if sup.class_id().is_none_or(|c| seen.contains(&c)) {
                    continue;
                }
                let sup = if !generic {
                    measure(sup, g)?;
                    sup.clone()
                } else if cur_args.is_empty() {
                    sup.raw()
                } else {
                    sigs.substitute_class_args_in(sup, TypeVarOwner::Class(cur), &cur_args, g)?
                };
                if let Type::Class { ty, args } = sup {
                    queue.push_back((ty, args));
                }
            }
        }
        None
    }

    /// A hierarchy with many direct supertypes: class 100 (not generic) and class 101
    /// (generic in one variable) each list `n` interfaces 1000.. (every third generic in
    /// one variable and given `String` or, for 101, its variable; every fifth extending
    /// interface 5000, generic, through its own variable), interface 1003 twice, itself,
    /// and, when `deep` is set, an interface whose argument nests past [`MAX_TYPE_DEPTH`]
    /// at position `n / 2`.
    fn wide(n: u32, deep: bool) -> UnitSignatures {
        let string = Type::class(TypeId(2));
        let mut classes = vec![generic(TypeId(5000), 1, None)];
        let list = |own: TypeId, arg: &Type| -> Vec<Type> {
            let mut out = Vec::new();
            for k in 0..n {
                let ty = TypeId(1000 + k);
                if deep && k == n / 2 {
                    let mut t = string.clone();
                    for _ in 0..=MAX_TYPE_DEPTH {
                        t = cls(1000 + 3 * k, vec![of(t)]);
                    }
                    out.push(t);
                    continue;
                }
                out.push(if k % 3 == 0 {
                    cls(ty.0, vec![of(arg.clone())])
                } else {
                    Type::class(ty)
                });
                if k == 3 {
                    out.push(Type::class(ty));
                    out.push(Type::class(own));
                }
            }
            out
        };
        let c100 = ClassGeneric {
            interfaces: list(TypeId(100), &string).into(),
            ..generic(TypeId(100), 0, Some(Type::class(TypeId(0))))
        };
        let t101 = var(TypeVarOwner::Class(TypeId(101)), 0);
        let c101 = ClassGeneric {
            interfaces: list(TypeId(101), &t101).into(),
            ..generic(TypeId(101), 1, Some(Type::class(TypeId(0))))
        };
        classes.push(c100);
        classes.push(c101);
        for k in 0..n {
            let ty = TypeId(1000 + k);
            let params = usize::from(k % 3 == 0);
            let sup5000 = (k % 5 == 0).then(|| {
                if params == 1 {
                    cls(5000, vec![of(var(TypeVarOwner::Class(ty), 0))])
                } else {
                    cls(5000, vec![of(string.clone())])
                }
            });
            classes.push(ClassGeneric {
                interfaces: sup5000.into_iter().collect(),
                ..generic(ty, params, None)
            });
        }
        set(classes)
    }

    #[test]
    fn a_walk_from_a_class_with_many_supertypes_answers_as_before() {
        // The summarised first step (`StartWalk`) gives every walk the result and the work
        // the walk that expanded its start itself gave: from a class that is not generic,
        // from a raw generic one, from a generic one through its own variables (as `this`
        // sees it) and from a parameterised one (which expands itself), to each of its
        // supertypes, to a supertype of those, to one it does not reach, and to itself, on
        // budgets from a few nodes to the default, with a supertype that nests too deep and
        // without one.
        let string = Type::class(TypeId(2));
        let mut compared = 0usize;
        let mut found = 0usize;
        for deep in [false, true] {
            let sigs = wide(300, deep);
            let starts = [
                Type::class(TypeId(100)),
                Type::class(TypeId(101)),
                sigs.this_type(TypeId(101)),
                cls(101, vec![of(string.clone())]),
            ];
            assert_eq!(
                starts[2],
                cls(101, vec![of(var(TypeVarOwner::Class(TypeId(101)), 0))])
            );
            let mut targets: Vec<TypeId> = (0..300).map(|k| TypeId(1000 + k)).collect();
            targets.extend([TypeId(5000), TypeId(100), TypeId(101), TypeId(4242)]);
            for start in &starts {
                for &target in &targets {
                    for limit in [3, 40, 401, 1000, 4000, WALK_WORK, u64::MAX / 2] {
                        let mut a = Growth::new(limit);
                        let mut b = Growth::new(limit);
                        let got = sigs.as_super_in(start, target, &mut a);
                        let want = as_super_reference(&sigs, start, target, &mut b);
                        assert_eq!(
                            (&got, a.used()),
                            (&want, b.used()),
                            "{start:?} -> {target:?}, limit {limit}, deep {deep}"
                        );
                        compared += 1;
                        found += usize::from(got.is_some());
                    }
                }
            }
        }
        assert!(compared > 10_000 && found > 500, "{compared} {found}");
    }

    #[test]
    fn walks_from_a_class_with_twenty_thousand_interfaces_take_linear_time() {
        // The hostile `each` shape of dexrs-decompile's tests/hostile.rs: one walk per
        // interface from a class listing 20,000 of them. Every walk expanded all of them
        // (past the default budget, so each answered `None` after 16,384 nodes): 20,000
        // walks took 9.9 s in a release build. Now the class's first step is summarised once
        // and charged in one go.
        let n = 20_000u32;
        let mut c = generic(TypeId(100), 0, Some(Type::class(TypeId(0))));
        c.interfaces = (0..n).map(|k| Type::class(TypeId(1000 + k))).collect();
        let mut classes = vec![c];
        classes.extend((0..n).map(|k| generic(TypeId(1000 + k), 0, None)));
        let sigs = set(classes);
        let from = Type::class(TypeId(100));
        let start = std::time::Instant::now();
        for k in 0..n {
            assert_eq!(sigs.as_super(&from, TypeId(1000 + k)), None);
        }
        let t = start.elapsed();
        assert!(
            t < std::time::Duration::from_secs(2),
            "{n} walks took {t:?}"
        );
        // The same answers and work as the walk that expands the class itself, sampled.
        for k in (0..n).step_by(997) {
            let (mut a, mut b) = (Growth::new(WALK_WORK), Growth::new(WALK_WORK));
            assert_eq!(
                sigs.as_super_in(&from, TypeId(1000 + k), &mut a),
                as_super_reference(&sigs, &from, TypeId(1000 + k), &mut b)
            );
            assert_eq!(a.used(), b.used());
        }
    }

    #[test]
    fn walks_from_a_generic_class_with_twenty_thousand_interfaces_take_linear_time() {
        // The same shape with `Sub<T>` generic, every other interface generic and given
        // `T`, the walks starting from `Sub<T>` as `this` sees it (the typer's interface
        // view, legalise's `super` calls). Each walk substituted `T` into all 20,000
        // interfaces again (3.4 s for 12,000 walks over 12,000 interfaces in a release
        // build); the step from the class's own variables is summarised like a raw one's.
        let n = 20_000u32;
        let sub = TypeId(100);
        let t = var(TypeVarOwner::Class(sub), 0);
        let mut c = generic(sub, 1, Some(Type::class(TypeId(0))));
        c.interfaces = (0..n)
            .map(|k| {
                if k % 2 == 0 {
                    cls(1000 + k, vec![of(t.clone())])
                } else {
                    Type::class(TypeId(1000 + k))
                }
            })
            .collect();
        let mut classes = vec![c];
        classes.extend((0..n).map(|k| generic(TypeId(1000 + k), usize::from(k % 2 == 0), None)));
        let sigs = set(classes);
        let from = sigs.this_type(sub);
        assert_eq!(from, cls(100, vec![of(t.clone())]));
        // Past the default budget, as from a raw start: every walk answers `None`.
        let start = std::time::Instant::now();
        for k in 0..n {
            assert_eq!(sigs.as_super(&from, TypeId(1000 + k)), None, "{k}");
        }
        let elapsed = start.elapsed();
        assert!(
            elapsed < std::time::Duration::from_secs(2),
            "{n} walks took {elapsed:?}"
        );
        for k in (0..n).step_by(997) {
            let (mut a, mut b) = (Growth::new(WALK_WORK), Growth::new(WALK_WORK));
            assert_eq!(
                sigs.as_super_in(&from, TypeId(1000 + k), &mut a),
                as_super_reference(&sigs, &from, TypeId(1000 + k), &mut b)
            );
            assert_eq!(a.used(), b.used());
        }
    }

    #[test]
    fn taking_units_one_at_a_time_stops_one_past_the_limit() {
        for (used, limit, n) in [
            (0, 10, 10),
            (0, 10, 11),
            (5, 10, 100),
            (10, 10, 1),
            (12, 10, 3),
            (3, 10, 0),
        ] {
            let mut a = Growth { used, limit };
            let mut b = Growth { used, limit };
            let got = a.take_units(n);
            let mut want = Some(());
            for _ in 0..n {
                if b.take(1).is_none() {
                    want = None;
                    break;
                }
            }
            assert_eq!((got, a.used), (want, b.used), "{used} {limit} {n}");
        }
    }

    #[test]
    fn static_method_signature_cannot_reference_class_type_var() {
        // JLS §8.4.3.2: a static method cannot reference its declaring class's type
        // parameters (kotlinc value-class `-impl` signatures do); an instance method can.
        let program = Program::new();
        let mut b = UnitSignatures::builder(&program);
        let cls = TypeId(10);
        b.out.classes.insert(
            cls,
            ClassGeneric {
                ty: cls,
                type_params: Box::new([TypeParam {
                    name: "T".into(),
                    bounds: Box::new([Type::class(TypeId(0))]),
                }]),
                superclass: Some(Type::class(TypeId(0))),
                interfaces: Box::default(),
                outer: None,
                from_signature: true,
            },
        );
        let sig = signature::parse_method("(Ljava/lang/Object;)TT;").unwrap();
        let static_decl = MethodDecl {
            access: AccessFlags::PUBLIC.with(AccessFlags::STATIC),
            signature: None,
            throws: Box::default(),
            parameters: None,
            annotation_default: None,
        };
        let inst_decl = MethodDecl {
            access: AccessFlags::PUBLIC,
            ..static_decl.clone()
        };
        let err = b
            .resolve_method(
                Some(MethodId(1)),
                cls,
                &sig,
                &static_decl,
                &["Ljava/lang/Object;"],
                "Ljava/lang/Object;",
            )
            .unwrap_err();
        assert_eq!(err, IgnoreReason::UnknownTypeVariable("T".into()));
        let (_, _, ret, _) = b
            .resolve_method(
                Some(MethodId(2)),
                cls,
                &sig,
                &inst_decl,
                &["Ljava/lang/Object;"],
                "Ljava/lang/Object;",
            )
            .unwrap();
        assert_eq!(ret, var(TypeVarOwner::Class(cls), 0));
    }
}
