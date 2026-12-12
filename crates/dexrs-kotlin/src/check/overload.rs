//! Kotlin overload resolution and §5.6 binding checks (`docs/KOTLIN.md` §3.3, §5.6).
//!
//! For every method call and constructor call, determines whether kotlinc resolves the printed
//! call text — with the mapped-builtin name ([`super::names::kotlin_builtin`]) and the
//! printed argument types — to the AST's `MethodId` rather than another overload or an
//! ambiguity. Also checks the SAM-argument rule of §5.6 (`submit { .. }` picking `Runnable`
//! over `Callable`).

use std::collections::BTreeSet;
use std::rc::Rc;

use dexrs_ast::{Expr, ExprKind, JType, KArg, KClassKind, Literal};
use dexrs_model::{AccessFlags, InvokeKind, MethodId, Prim, Program, Subtype, TypeId};

use super::flow::Env;
use super::kty::{KTy, Known, Null, fits, jtype_id, of_jtype};
use super::names::{BuiltinForm, kotlin_builtin, kotlin_builtin_by_desc, proto_descriptor};
use super::typing::{Cx, FxHashMap, desc_jtype, parse_desc_jtype, parse_param_descs};

/// Maximum number of classes visited while collecting an overload set.
const MAX_CLASSES: usize = 64;

/// Per-class DEX methods indexed by printed Kotlin name (positions in `def.methods`).
#[derive(Debug, Default)]
struct ClassMethods {
    by_printed: FxHashMap<Box<str>, Vec<usize>>,
    method_count: usize,
}

type CandidateOuterKey = (TypeId, Option<TypeId>, bool, bool, TypeId, Option<MethodId>);

#[derive(Clone, Debug)]
struct CachedCandidates {
    candidates: Rc<[Candidate]>,
    steps_cost: u64,
}

#[derive(Clone, Copy, Debug)]
struct CachedSam {
    is_sam: bool,
    steps_cost: u64,
}

/// Per-unit/class cache of DEX method-name indices, overload candidate sets, and SAM interface
/// checks. Cache hits charge the recorded `steps_cost` to [`Cx`] for exact fuel parity.
#[derive(Debug, Default)]
pub(crate) struct OverloadCache {
    by_class: FxHashMap<TypeId, ClassMethods>,
    candidates: FxHashMap<CandidateOuterKey, FxHashMap<Box<str>, CachedCandidates>>,
    sam: FxHashMap<TypeId, CachedSam>,
}

impl OverloadCache {
    /// Clears unit-dependent caches (`candidates` and `sam`) while keeping the program-wide
    /// `by_class` method-name index (capped at `max_classes` to bound per-thread memory).
    pub(crate) fn reset_for_unit(&mut self, max_classes: usize) {
        self.candidates.clear();
        self.sam.clear();
        if self.by_class.len() > max_classes {
            self.by_class.clear();
        }
    }

    /// Clears all cached entries (when switching to a different `Program` or `Plan`).
    pub(crate) fn clear_all(&mut self) {
        self.by_class.clear();
        self.candidates.clear();
        self.sam.clear();
    }

    fn get_candidates(
        &self,
        outer: &CandidateOuterKey,
        target_name: &str,
    ) -> Option<(Rc<[Candidate]>, u64)> {
        let hit = self.candidates.get(outer)?.get(target_name)?;
        Some((Rc::clone(&hit.candidates), hit.steps_cost))
    }

    fn insert_candidates(
        &mut self,
        outer: CandidateOuterKey,
        target_name: Box<str>,
        entry: CachedCandidates,
    ) {
        self.candidates
            .entry(outer)
            .or_default()
            .insert(target_name, entry);
    }
}

/// Borrowed call argument list (avoids cloning `KCall::args` into a temporary `Vec<Expr>`).
#[derive(Clone, Copy)]
pub(crate) enum CallArgs<'a> {
    /// Plain positional argument slice (`Call`, `New`, `CtorCall`).
    Exprs(&'a [Expr]),
    /// Kotlin call arguments (`KCall::args`), borrowing each `KArg::value` directly.
    KArgs(&'a [KArg]),
}

impl<'a> CallArgs<'a> {
    pub(crate) const fn len(self) -> usize {
        match self {
            Self::Exprs(xs) => xs.len(),
            Self::KArgs(xs) => xs.len(),
        }
    }

    pub(crate) fn get(self, i: usize) -> Option<&'a Expr> {
        match self {
            Self::Exprs(xs) => xs.get(i),
            Self::KArgs(xs) => xs.get(i).map(|a| &a.value),
        }
    }
}

/// What overload resolution found for a call.
#[derive(Clone, Debug)]
pub(crate) enum CallResolution {
    /// The printed call resolves unambiguously to the AST's method (or could not be
    /// contradicted).
    Ok,
    /// One or more bare SAM-lambda arguments are ambiguous with another overload accepting a
    /// lambda at the same position (`docs/KOTLIN.md` §5.6): pairs `(arg_index, sam_interface)`.
    SamAmbiguous(Vec<(usize, TypeId)>),
    /// Another overload is applicable and the AST's method is not strictly more specific.
    /// Carries the AST method's raw JVM parameter types so legalise can insert casts.
    Ambiguous {
        /// The AST method's erased parameter types (in argument order).
        raw_params: Vec<Option<JType>>,
        /// The AST method's Kotlin parameter types (in argument order).
        k_params: Vec<Option<KTy>>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LambdaArg {
    None,
    Bare,
    SamCtor(TypeId),
}

struct ArgInfo {
    ty: KTy,
    is_null: bool,
    is_spread: bool,
    lambda: LambdaArg,
}

#[derive(Clone, Debug)]
struct Candidate {
    params: Vec<Option<KTy>>,
    raw_params: Vec<Option<JType>>,
    vararg_param: Option<usize>,
    key: Box<str>,
}

/// Checks whether a call to `m` (with `kind`, optional receiver Kotlin type `recv_ty`, and
/// printed arguments `args`) resolves unambiguously to `m` under Kotlin's rules.
pub(crate) fn check_call(
    cx: &Cx<'_, '_>,
    m: MethodId,
    kind: InvokeKind,
    recv_ty: Option<&KTy>,
    args: CallArgs<'_>,
    env: &Env,
) -> CallResolution {
    if !cx.step() {
        return CallResolution::Ok;
    }
    let program = cx.program();
    let s = program.symbols();
    let Some(sym) = s.get_method(m) else {
        return CallResolution::Ok;
    };

    // Mapped builtins printed as properties (e.g. `s.length`, `c.size`) are not calls.
    if let Some(b) = kotlin_builtin(program, m) {
        if matches!(b.form, BuiltinForm::Property) {
            return CallResolution::Ok;
        }
    }

    let Some(own_name) = printed_name(cx, m) else {
        return CallResolution::Ok;
    };
    let Some(own_key) = param_key_of_method(program, m) else {
        return CallResolution::Ok;
    };
    let is_ctor = s.get_string(sym.name) == Some("<init>");
    let is_static = kind == InvokeKind::Static;
    let searched = if is_ctor || is_static {
        None
    } else {
        recv_ty.and_then(|r| match &r.ty {
            JType::Class { ty, .. } => Some(*ty),
            _ => None,
        })
    };

    let candidates = collect_candidates(cx, m, sym.class, searched, own_name, is_ctor, is_static);
    if cx.exhausted() {
        return CallResolution::Ok;
    }
    let Some(own) = candidates.iter().find(|c| &*c.key == own_key.as_str()) else {
        return CallResolution::Ok;
    };
    if own.params.len() != args.len() {
        // Arity differs from descriptor (e.g. default/suspend/composable call): leave alone.
        return CallResolution::Ok;
    }

    let mut arg_infos = Vec::with_capacity(args.len());
    for i in 0..args.len() {
        let Some(a) = args.get(i) else {
            return CallResolution::Ok;
        };
        arg_infos.push(arg_info(cx, a, env));
        if cx.exhausted() {
            return CallResolution::Ok;
        }
    }
    let rivals: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| &*c.key != own_key.as_str())
        .collect();
    if rivals.is_empty() {
        return CallResolution::Ok;
    }

    // §5.6 SAM arguments rule: a bare lambda for a SAM parameter is forbidden whenever another
    // same-arity overload accepts a lambda (SAM or FunctionN) at that position.
    let mut sam_conflicts = Vec::new();
    for (i, info) in arg_infos.iter().enumerate() {
        if !cx.step() {
            return CallResolution::Ok;
        }
        if info.lambda != LambdaArg::Bare {
            continue;
        }
        let Some(Some(JType::Class { ty: own_iface, .. })) = own.raw_params.get(i) else {
            continue;
        };
        if !is_sam_interface(cx, *own_iface) {
            if cx.exhausted() {
                return CallResolution::Ok;
            }
            continue;
        }
        let mut has_rival_lambda = false;
        for r in &rivals {
            if !cx.step() {
                return CallResolution::Ok;
            }
            if r.params.len() == args.len()
                && r.raw_params
                    .get(i)
                    .and_then(|p| p.as_ref())
                    .is_some_and(|t| match t {
                        JType::Class { ty, .. } => is_lambda_target(cx, *ty),
                        _ => false,
                    })
                && other_args_compatible(cx, r, &arg_infos, i)
            {
                has_rival_lambda = true;
                break;
            }
            if cx.exhausted() {
                return CallResolution::Ok;
            }
        }
        if has_rival_lambda {
            sam_conflicts.push((i, *own_iface));
        }
    }
    if !sam_conflicts.is_empty() {
        return CallResolution::SamAmbiguous(sam_conflicts);
    }

    // Check general applicability and specificity against every rival.
    let own_ok = candidate_applicable(cx, own, &arg_infos, false);
    for rival in &rivals {
        if !cx.step() {
            return CallResolution::Ok;
        }
        if !candidate_applicable(cx, rival, &arg_infos, true) {
            continue;
        }
        if cx.exhausted() {
            return CallResolution::Ok;
        }
        if !own_ok || !strictly_more_specific(cx, own, rival, &arg_infos) {
            return CallResolution::Ambiguous {
                raw_params: own.raw_params.clone(),
                k_params: own.params.clone(),
            };
        }
    }

    CallResolution::Ok
}

/// Checks whether a constructor invocation `ctor(args)` resolves unambiguously to `ctor`.
pub(crate) fn check_ctor(
    cx: &Cx<'_, '_>,
    ctor: MethodId,
    args: CallArgs<'_>,
    env: &Env,
) -> CallResolution {
    check_call(cx, ctor, InvokeKind::Direct, None, args, env)
}

fn arg_info(cx: &Cx<'_, '_>, a: &Expr, env: &Env) -> ArgInfo {
    let lambda = match &a.kind {
        ExprKind::Lambda { .. } => LambdaArg::Bare,
        ExprKind::KLambda(kl) => match kl.sam_ctor {
            Some(iface) => LambdaArg::SamCtor(iface),
            None => LambdaArg::Bare,
        },
        _ => LambdaArg::None,
    };
    ArgInfo {
        ty: cx.ty(a, env),
        is_null: matches!(a.kind, ExprKind::Lit(Literal::Null)),
        is_spread: matches!(a.kind, ExprKind::Spread(_)),
        lambda,
    }
}

/// The Kotlin printed name of method `m` (mapped builtin name when applicable, else alias or
/// DEX name), borrowed without allocating.
fn printed_name<'a>(cx: &'a Cx<'_, 'a>, m: MethodId) -> Option<&'a str> {
    let program = cx.program();
    if let Some(b) = kotlin_builtin(program, m) {
        return Some(b.name);
    }
    let name = cx
        .scope
        .facts()
        .plan
        .aliases()
        .method_name(program.symbols(), m);
    if !name.is_empty() {
        return Some(name);
    }
    let s = program.symbols();
    s.get_string(s.get_method(m)?.name)
}

/// The Kotlin printed name of a framework method `(owner_desc, owner_ty, name, desc)`.
fn printed_fw_name<'a>(
    program: &Program<'_>,
    owner_desc: &str,
    owner_ty: Option<TypeId>,
    name: &'a str,
    desc: &str,
) -> &'a str {
    if let Some(b) = kotlin_builtin_by_desc(program, owner_desc, owner_ty, name, desc) {
        return b.name;
    }
    name
}

/// The parameter-descriptor key `(..)`: concatenation of parameter descriptors of `m`.
fn param_key_of_method(program: &Program<'_>, m: MethodId) -> Option<String> {
    let s = program.symbols();
    let proto = s.get_proto(s.get_method(m)?.proto)?;
    let mut out = String::new();
    for &p in &proto.params {
        out.push_str(s.type_desc(p));
    }
    Some(out)
}

/// Looks up the positions in `def.methods` of methods in DEX class `ty` whose printed Kotlin name
/// equals `target_name`, indexing `ty` once in [`OverloadCache::by_class`]. Returns
/// `(total_method_count, matching_indices)`.
fn dex_methods_named(
    cx: &Cx<'_, '_>,
    ty: TypeId,
    def: &dexrs_model::ClassDef,
    target_name: &str,
) -> (usize, Vec<usize>) {
    let mut cache = cx.overload_cache().borrow_mut();
    let entry = cache.by_class.entry(ty).or_insert_with(|| {
        let mut by_printed: FxHashMap<Box<str>, Vec<usize>> = FxHashMap::default();
        for (i, md) in def.methods.iter().enumerate() {
            if let Some(name) = printed_name(cx, md.id) {
                by_printed.entry(Box::from(name)).or_default().push(i);
            }
        }
        ClassMethods {
            by_printed,
            method_count: def.methods.len(),
        }
    });
    let indices = entry
        .by_printed
        .get(target_name)
        .cloned()
        .unwrap_or_default();
    (entry.method_count, indices)
}

/// Collects candidate methods with printed Kotlin name `target_name` reachable from `owner`
/// (and `searched` for instance calls), reusing [`OverloadCache`] with full fuel parity.
fn collect_candidates(
    cx: &Cx<'_, '_>,
    target_method: MethodId,
    owner: TypeId,
    searched: Option<TypeId>,
    target_name: &str,
    is_ctor: bool,
    is_static: bool,
) -> Rc<[Candidate]> {
    let program = cx.program();
    let s = program.symbols();
    let caller_class = cx.scope.class();
    let target_is_private = program
        .method_def(target_method)
        .and_then(|(c, i)| c.methods.get(i))
        .is_some_and(|d| d.access.is_private());
    let private_target = (target_is_private && owner != caller_class).then_some(target_method);
    let outer_key: CandidateOuterKey = (
        owner,
        searched,
        is_ctor,
        is_static,
        caller_class,
        private_target,
    );

    if let Some((cands, cost)) = cx
        .overload_cache()
        .borrow()
        .get_candidates(&outer_key, target_name)
    {
        let _ = cx.charge(cost);
        return cands;
    }

    let budget_before = cx.budget_remaining();
    let mut queue: Vec<(&str, Option<TypeId>)> = Vec::with_capacity(4);
    if let Some(t) = searched {
        if t != owner && !is_ctor && !is_static {
            queue.push((s.type_desc(t), Some(t)));
        }
    }
    queue.push((s.type_desc(owner), Some(owner)));

    let mut out: Vec<Candidate> = Vec::new();
    let mut seen: BTreeSet<Box<str>> = BTreeSet::new();
    let mut visited: BTreeSet<&str> = BTreeSet::new();

    while let Some((desc, opt_ty)) = queue.pop() {
        if visited.len() >= MAX_CLASSES || !visited.insert(desc) {
            continue;
        }
        if !cx.step() {
            break;
        }
        let ty = opt_ty.or_else(|| s.lookup_type(desc));
        let in_caller_class = ty == Some(caller_class);
        let mut bridges: Vec<Box<str>> = Vec::new();

        if let Some((t, def)) = ty.and_then(|t| program.class(t).map(|d| (t, d))) {
            let (method_count, matching) = dex_methods_named(cx, t, def, target_name);
            if !cx.charge(u64::try_from(method_count).unwrap_or(u64::MAX)) {
                return Rc::from(out);
            }
            for idx in matching {
                let Some(md) = def.methods.get(idx) else {
                    continue;
                };
                if md.access.is_static() != is_static {
                    continue;
                }
                if md.access.is_bridge() {
                    if let Some(k) = param_key_of_method(program, md.id) {
                        bridges.push(k.into());
                    }
                    continue;
                }
                if !usable(md.access, in_caller_class || md.id == target_method) {
                    continue;
                }
                let Some(key_str) = param_key_of_method(program, md.id) else {
                    continue;
                };
                let key: Box<str> = key_str.into();
                if !seen.insert(key.clone()) {
                    continue;
                }
                let (raw_params, params) = dex_method_params(cx, md.id, is_static);
                let vararg_param = cx.call_vararg_param(md.id).or_else(|| {
                    md.access
                        .is_varargs()
                        .then(|| params.len().checked_sub(1))
                        .flatten()
                });
                out.push(Candidate {
                    params,
                    raw_params,
                    vararg_param,
                    key,
                });
            }
            if !is_ctor && !is_static {
                if let Some(sup) = def.superclass {
                    queue.push((s.type_desc(sup), Some(sup)));
                }
                for &iface in def.interfaces.iter() {
                    queue.push((s.type_desc(iface), Some(iface)));
                }
            }
        } else if let Some(fw) = program.framework() {
            if let Some(c) = fw.find(desc) {
                for fm in c.methods() {
                    if !cx.step() {
                        return Rc::from(out);
                    }
                    let access = AccessFlags(fm.access());
                    if access.is_static() != is_static {
                        continue;
                    }
                    let pname = printed_fw_name(program, desc, ty, fm.name(), fm.descriptor());
                    if pname != target_name {
                        continue;
                    }
                    let Some(descs) = parse_param_descs(fm.descriptor()) else {
                        continue;
                    };
                    if access.is_bridge() {
                        bridges.push(descs.concat().into());
                        continue;
                    }
                    if !usable(access, in_caller_class) {
                        continue;
                    }
                    let key: Box<str> = descs.concat().into();
                    if !seen.insert(key.clone()) {
                        continue;
                    }
                    let raw_params: Vec<Option<JType>> =
                        descs.iter().map(|d| parse_desc_jtype(program, d)).collect();
                    let params: Vec<Option<KTy>> = raw_params
                        .iter()
                        .map(|opt| opt.as_ref().map(|t| of_jtype(&cx.known, t, Null::Platform)))
                        .collect();
                    let vararg_param = access
                        .is_varargs()
                        .then(|| params.len().checked_sub(1))
                        .flatten();
                    out.push(Candidate {
                        params,
                        raw_params,
                        vararg_param,
                        key,
                    });
                }
                if !is_ctor && !is_static {
                    if let Some(sup) = c.superclass() {
                        queue.push((sup, s.lookup_type(sup)));
                    }
                    for iface in c.interfaces() {
                        queue.push((iface, s.lookup_type(iface)));
                    }
                }
            }
        }
        for b in bridges {
            seen.insert(b);
        }
    }

    let rc: Rc<[Candidate]> = Rc::from(out);
    if !cx.exhausted() {
        let steps_cost = budget_before.saturating_sub(cx.budget_remaining());
        cx.overload_cache().borrow_mut().insert_candidates(
            outer_key,
            Box::from(target_name),
            CachedCandidates {
                candidates: Rc::clone(&rc),
                steps_cost,
            },
        );
    }
    rc
}

fn usable(access: AccessFlags, allow_private: bool) -> bool {
    !access.is_synthetic() && !access.is_bridge() && (allow_private || !access.is_private())
}

fn dex_method_params(
    cx: &Cx<'_, '_>,
    m: MethodId,
    is_static: bool,
) -> (Vec<Option<JType>>, Vec<Option<KTy>>) {
    let program = cx.program();
    let s = program.symbols();
    let Some(proto) = s.get_method(m).and_then(|sym| s.get_proto(sym.proto)) else {
        return (Vec::new(), Vec::new());
    };
    let decl = cx.scope.sigs().kotlin_method(m);
    let offset = usize::from(!is_static);
    let mut raw = Vec::with_capacity(proto.params.len());
    let mut ktys = Vec::with_capacity(proto.params.len());
    for (i, &p) in proto.params.iter().enumerate() {
        let jty = desc_jtype(program, p);
        let null = decl
            .and_then(|d| d.params.get(i + offset))
            .map_or(Null::Platform, Null::of_slot);
        let kty = jty.as_ref().map(|t| of_jtype(&cx.known, t, null));
        raw.push(jty);
        ktys.push(kty);
    }
    (raw, ktys)
}

fn other_args_compatible(cx: &Cx<'_, '_>, cand: &Candidate, args: &[ArgInfo], skip: usize) -> bool {
    for (i, arg) in args.iter().enumerate() {
        if i == skip {
            continue;
        }
        let Some(p) = cand.params.get(i).and_then(|x| x.as_ref()) else {
            return false;
        };
        let raw = cand.raw_params.get(i).and_then(|x| x.as_ref());
        if !arg_fits_param(cx, arg, p, raw, true) {
            return false;
        }
    }
    true
}

/// Whether `cand` is applicable to `args` under Kotlin's rules (exact arity or varargs).
/// When `for_rival` is `true`, undecided argument types (`Fit::Unknown` / unparsed params)
/// do not make the rival applicable (so undecided types never trigger false `Overload` errors).
fn candidate_applicable(
    cx: &Cx<'_, '_>,
    cand: &Candidate,
    args: &[ArgInfo],
    for_rival: bool,
) -> bool {
    let n = cand.params.len();
    if n == args.len() {
        for (i, arg) in args.iter().enumerate() {
            let Some(p) = cand.params.get(i).and_then(|x| x.as_ref()) else {
                if for_rival {
                    return false;
                }
                continue;
            };
            let raw = cand.raw_params.get(i).and_then(|x| x.as_ref());
            if cand.vararg_param == Some(i) {
                if arg.is_spread {
                    // `*arr` spreads a non-null array directly (covariantly as `Array<out T>`)
                    // into the `vararg` parameter `p`.
                    if arg.is_null || arg.ty.null == Null::Nullable {
                        return false;
                    }
                    let cov_p = p.clone().with_null(Null::Platform);
                    if !arg_fits_param(cx, arg, &cov_p, raw, for_rival) {
                        return false;
                    }
                    continue;
                }
                // For a varargs parameter `vararg xs: T`, passing a bare `T` fits (single
                // element); passing an `Array<T>` without `*` does NOT fit in Kotlin!
                if let JType::Array(elem) = &p.ty {
                    let elem_k = of_jtype(&cx.known, elem, Null::Platform);
                    if arg_fits_param(cx, arg, &elem_k, Some(elem), for_rival) {
                        continue;
                    }
                    return false;
                }
            } else if arg.is_spread {
                // `*arr` is only applicable to a `vararg` parameter position.
                return false;
            }
            if !arg_fits_param(cx, arg, p, raw, for_rival) {
                return false;
            }
        }
        return true;
    }
    let trailing_varargs = n > 0 && cand.vararg_param == Some(n - 1);
    if trailing_varargs && args.len() >= n - 1 {
        let fixed = n - 1;
        for (i, arg) in args.iter().take(fixed).enumerate() {
            if arg.is_spread {
                return false;
            }
            let Some(p) = cand.params.get(i).and_then(|x| x.as_ref()) else {
                if for_rival {
                    return false;
                }
                continue;
            };
            let raw = cand.raw_params.get(i).and_then(|x| x.as_ref());
            if !arg_fits_param(cx, arg, p, raw, for_rival) {
                return false;
            }
        }
        if let Some(Some(p)) = cand.params.last() {
            let raw = cand.raw_params.last().and_then(|x| x.as_ref());
            if let JType::Array(elem) = &p.ty {
                let elem_k = of_jtype(&cx.known, elem, Null::Platform);
                let cov_p = p.clone().with_null(Null::Platform);
                for arg in args.iter().skip(fixed) {
                    if arg.is_spread {
                        if arg.is_null || arg.ty.null == Null::Nullable {
                            return false;
                        }
                        if !arg_fits_param(cx, arg, &cov_p, raw, for_rival) {
                            return false;
                        }
                    } else if !arg_fits_param(cx, arg, &elem_k, Some(elem), for_rival) {
                        return false;
                    }
                }
                return true;
            }
        }
    }
    false
}

fn arg_fits_param(
    cx: &Cx<'_, '_>,
    arg: &ArgInfo,
    param: &KTy,
    raw_param: Option<&JType>,
    for_rival: bool,
) -> bool {
    match arg.lambda {
        LambdaArg::Bare => {
            if let Some(JType::Class { ty, .. }) = raw_param {
                is_lambda_target(cx, *ty)
            } else {
                false
            }
        }
        LambdaArg::SamCtor(iface) => {
            if let Some(JType::Class { ty, .. }) = raw_param {
                let sub = cx.program().is_subtype(iface, *ty);
                if for_rival {
                    sub == Subtype::Yes
                } else {
                    sub != Subtype::No
                }
            } else {
                false
            }
        }
        LambdaArg::None => {
            if arg.is_null {
                return param.null != Null::NotNull;
            }
            let fit = fits(cx.program(), &cx.known, &arg.ty, param);
            if for_rival {
                fit == super::kty::Fit::Yes
            } else {
                !fit.fails()
            }
        }
    }
}

/// Whether `own` is strictly more specific than `rival` in Kotlin.
fn strictly_more_specific(
    cx: &Cx<'_, '_>,
    own: &Candidate,
    rival: &Candidate,
    args: &[ArgInfo],
) -> bool {
    let own_varargs = own.vararg_param.is_some();
    let rival_varargs = rival.vararg_param.is_some();
    if own.params.len() != rival.params.len() {
        // Non-varargs beats varargs of different arity.
        return !own_varargs && rival_varargs;
    }
    let mut strictly_better = !own_varargs && rival_varargs;
    for i in 0..own.params.len() {
        let (Some(a), Some(b)) = (
            own.params.get(i).and_then(|x| x.as_ref()),
            rival.params.get(i).and_then(|x| x.as_ref()),
        ) else {
            return false;
        };
        let a_raw = own.raw_params.get(i).and_then(|x| x.as_ref());
        let b_raw = rival.raw_params.get(i).and_then(|x| x.as_ref());
        let arg_is_int_lit = args.get(i).is_some_and(|ai| ai.ty.lit.is_some());
        let (a_le_b, b_le_a) =
            param_specificity(cx.program(), &cx.known, a, a_raw, b, b_raw, arg_is_int_lit);
        if !a_le_b {
            return false;
        }
        if !b_le_a {
            strictly_better = true;
        }
    }
    strictly_better
}

/// Compares parameter specificity: returns `(a <= b, b <= a)`, where `a <= b` means `a` is
/// at least as specific as `b`.
fn param_specificity(
    program: &Program<'_>,
    known: &Known,
    a: &KTy,
    a_raw: Option<&JType>,
    b: &KTy,
    b_raw: Option<&JType>,
    arg_is_int_lit: bool,
) -> (bool, bool) {
    if let (Some(pa), Some(pb)) = (a.prim_kind(), b.prim_kind()) {
        // Same primitive kind: non-null primitive (`int`) is strictly more specific than boxed
        // (`Integer`, platform or nullable) — matches kotlinc's `h(I)` over `h(Integer)`.
        if pa == pb {
            let a_prim = matches!(a_raw, Some(JType::Prim(_))) || a.null == Null::NotNull;
            let b_prim = matches!(b_raw, Some(JType::Prim(_))) || b.null == Null::NotNull;
            if a_prim != b_prim {
                return (a_prim, b_prim);
            }
            return (
                null_rank(a.null) <= null_rank(b.null),
                null_rank(b.null) <= null_rank(a.null),
            );
        }
        // Integer literal `1` prefers `Int` over `Long`/`Short`/`Byte` in kotlinc.
        if arg_is_int_lit {
            if pa == Prim::Int && matches!(pb, Prim::Long | Prim::Short | Prim::Byte) {
                return (true, false);
            }
            if pb == Prim::Int && matches!(pa, Prim::Long | Prim::Short | Prim::Byte) {
                return (false, true);
            }
        }
    }
    let a_to_b = spec_subtype(program, known, a, b);
    let b_to_a = spec_subtype(program, known, b, a);
    if a_to_b && b_to_a {
        // Same erased class: NotNull < Platform < Nullable.
        return (
            null_rank(a.null) <= null_rank(b.null),
            null_rank(b.null) <= null_rank(a.null),
        );
    }
    (a_to_b, b_to_a)
}

const fn null_rank(n: Null) -> u8 {
    match n {
        Null::NotNull => 0,
        Null::Platform => 1,
        Null::Nullable => 2,
    }
}

fn spec_subtype(program: &Program<'_>, known: &Known, sub: &KTy, sup: &KTy) -> bool {
    if !sub.sure || !sup.sure {
        return false;
    }
    if null_rank(sub.null) > null_rank(sup.null) {
        return false;
    }
    if sub.ty == sup.ty {
        return true;
    }
    if matches!(sub.ty, JType::Prim(_)) && matches!(sup.ty, JType::Prim(_)) {
        return false;
    }
    if let (Some(a), Some(b)) = (
        jtype_id(program, known, &sub.ty, true),
        jtype_id(program, known, &sup.ty, true),
    ) {
        return program.is_subtype(a, b) == Subtype::Yes;
    }
    false
}

/// Whether `ty` accepts a Kotlin lambda literal: a `kotlin.jvm.functions.FunctionN` type, or
/// a SAM interface (`is_sam_interface`).
pub(crate) fn is_lambda_target(cx: &Cx<'_, '_>, ty: TypeId) -> bool {
    let desc = cx.program().symbols().type_desc(ty);
    if desc.starts_with("Lkotlin/jvm/functions/Function") && desc.ends_with(';') {
        return true;
    }
    is_sam_interface(cx, ty)
}

/// Whether `ty` is a SAM interface: a Kotlin `fun interface` in the unit, or a Java
/// interface with exactly one abstract non-`Object` method.
pub(crate) fn is_sam_interface(cx: &Cx<'_, '_>, ty: TypeId) -> bool {
    if let Some(hit) = cx.overload_cache().borrow().sam.get(&ty).copied() {
        return cx.charge(hit.steps_cost) && hit.is_sam;
    }
    let budget_before = cx.budget_remaining();
    let is_sam = compute_is_sam_interface(cx, ty);
    if !cx.exhausted() {
        let steps_cost = budget_before.saturating_sub(cx.budget_remaining());
        cx.overload_cache()
            .borrow_mut()
            .sam
            .insert(ty, CachedSam { is_sam, steps_cost });
    }
    is_sam
}

fn compute_is_sam_interface(cx: &Cx<'_, '_>, ty: TypeId) -> bool {
    if !cx.step() {
        return false;
    }
    let program = cx.program();
    let s = program.symbols();
    let desc = s.type_desc(ty);
    if desc.starts_with("Lkotlin/jvm/functions/Function") && desc.ends_with(';') {
        return false;
    }
    // Check unit AST for Kotlin `fun interface` (indexed when available).
    let unit_cls = cx.scope.index().and_then(|idx| idx.class(ty)).or_else(|| {
        cx.scope
            .unit()
            .and_then(|unit| unit.classes.iter().find(|c| c.ty == ty))
    });
    if let Some(cls) = unit_cls {
        if let Some(kcls) = cls.kotlin.as_deref() {
            return matches!(kcls.kind, KClassKind::FunInterface);
        }
    }
    // Check DEX or framework interface for exactly 1 abstract non-Object method.
    let mut visited: BTreeSet<&str> = BTreeSet::new();
    let mut queue: Vec<(&str, Option<TypeId>)> = vec![(desc, Some(ty))];
    let mut abstract_sigs: BTreeSet<String> = BTreeSet::new();
    let mut is_iface = false;

    while let Some((cur_desc, opt_ty)) = queue.pop() {
        if visited.len() >= MAX_CLASSES || !visited.insert(cur_desc) {
            continue;
        }
        if !cx.step() {
            return false;
        }
        let cur_ty = opt_ty.or_else(|| s.lookup_type(cur_desc));
        let is_root = cur_desc == desc;
        if let Some(def) = cur_ty.and_then(|t| program.class(t)) {
            if is_root {
                if !def.is_interface() || def.access.is_annotation() {
                    return false;
                }
                is_iface = true;
            }
            for md in &def.methods {
                if !cx.step() {
                    return false;
                }
                if !md.access.is_abstract()
                    || md.access.is_static()
                    || md.access.is_synthetic()
                    || md.access.is_bridge()
                {
                    continue;
                }
                let Some(sym) = s.get_method(md.id) else {
                    continue;
                };
                let Some(name) = s.get_string(sym.name) else {
                    continue;
                };
                let Some(pdesc) = proto_descriptor(s, sym.proto) else {
                    continue;
                };
                if !is_object_method(name, &pdesc) {
                    abstract_sigs.insert(format!("{name}{pdesc}"));
                    if abstract_sigs.len() > 1 {
                        return false;
                    }
                }
            }
            for &iface in def.interfaces.iter() {
                queue.push((s.type_desc(iface), Some(iface)));
            }
        } else if let Some(fw) = program.framework() {
            let Some(c) = fw.find(cur_desc) else {
                return false;
            };
            let acc = AccessFlags(c.access());
            if is_root {
                if !acc.is_interface() || acc.is_annotation() {
                    return false;
                }
                is_iface = true;
            }
            for fm in c.methods() {
                if !cx.step() {
                    return false;
                }
                let macc = AccessFlags(fm.access());
                if !macc.is_abstract()
                    || macc.is_static()
                    || macc.is_synthetic()
                    || macc.is_bridge()
                {
                    continue;
                }
                if !is_object_method(fm.name(), fm.descriptor()) {
                    abstract_sigs.insert(format!("{}{}", fm.name(), fm.descriptor()));
                    if abstract_sigs.len() > 1 {
                        return false;
                    }
                }
            }
            for iface in c.interfaces() {
                queue.push((iface, s.lookup_type(iface)));
            }
        } else if is_root {
            return false;
        }
    }
    is_iface && abstract_sigs.len() == 1
}

fn is_object_method(name: &str, desc: &str) -> bool {
    matches!(
        (name, desc),
        ("equals", "(Ljava/lang/Object;)Z")
            | ("hashCode", "()I")
            | ("toString", "()Ljava/lang/String;")
    )
}
