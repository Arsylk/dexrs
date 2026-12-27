//! Lambdas (`docs/DECOMPILE.md` §8): `invoke-custom` through `LambdaMetafactory`
//! (`metafactory`, `altMetafactory`) and d8's lambda classes become lambda expressions and
//! method references.
//!
//! **Sites.** A call site whose bootstrap is `LambdaMetafactory.metafactory` or
//! `altMetafactory` (its serializable and marker flags make an intersection cast such as
//! `(Comparator<String> & Serializable)`); and `new L(captures)` of a d8 lambda class `L`:
//! synthetic, final, no `InnerClass`, extending `Object`, with instance synthetic fields
//! only, one constructor that only stores its parameters into them after `super()`, and one
//! method that, after boxing, unboxing and casts, calls one method (directly or through a
//! static synthetic forwarder of its holder) or creates one instance through one
//! constructor, with the captured fields and its parameters as operands; `L` is created at
//! exactly that one site and named by nothing outside the unit. A static synthetic method is
//! not followed as a forwarder when it is the implementation method itself (the method the
//! `LambdaMethod` annotation names, javac's `lambda$…` as a hint) or when its one call cannot
//! print as a method reference (`System.out.println(x)`: an operand is no parameter); it is
//! then inlined as the lambda's body. When `L` carries d8's
//! `com.android.tools.r8.annotations.LambdaMethod` annotation (as the skeleton translates it
//! into the class's annotations), the method its `holder`, `method` and `proto` name must be
//! that target, else `L` is left alone.
//!
//! **R8 lambda groups.** R8 merges lambda classes of one interface into one class `G` of the
//! same shape whose constructor also stores a class id (an `int`, `short`, `char` or `byte`
//! parameter, `$r8$classId` unless renamed) into a synthetic field, and whose method is one
//! `switch` on that field, every case of which (the `default` one included) returns, or
//! for a `void` method makes, one call or creation as above. Each `new G(.., k, ..)` becomes
//! the lambda or method reference of the case the constant `k` selects (as the constructor
//! stores it: a cast that would change it refuses), the captures being the other fields.
//! Every creation of `G` must lie in the unit and pass a constant id a case handles, and a
//! case whose implementation method is inlined may be chosen by one creation only (it has one
//! body to give). `G` is hidden once every creation is folded.
//!
//! **What they become.** A synthetic implementation method (javac's `lambda$…`) is inlined
//! as a lambda whose parameters are its parameters after the captured ones and whose body is
//! its body with the captured parameters replaced by the captured values (its locals join
//! the enclosing table; its nodes keep their provenance, which names the implementation
//! method). A non-synthetic target becomes a method reference: `C::m` (static, or unbound
//! on its first parameter), `expr::m` (bound on the captured receiver), `C::new`.
//!
//! **Conditions.** A synthetic implementation method has no other caller
//! (`$deserializeLambda$` does not count, and is always hidden); a method reference needs no
//! condition on its target's callers; captured values are effectively final variables,
//! literals, or `this` of the implementation's class as its receiver. A bound reference
//! `x::m` evaluates `x` and throws `NullPointerException` at the creation when it is null
//! (JLS §15.13.3), where the lambda class only stored it: it prints only when `x` is known
//! not to be null there (`this`, an enclosing instance, a creation, a literal other than
//! `null`, or a variable that `Objects.requireNonNull(x);` or `x.getClass();` right before
//! the statement checks, javac's own check, which the reference then absorbs when the
//! statement first evaluates it); over any other effectively final variable it prints as
//! the lambda making the call, `(a..) -> x.m(a..)`, its parameters typed as `m`'s, and over
//! anything else the site is left alone (a lambda would move the receiver's evaluation).
//! A variable checked on every path some other way (already dereferenced) is not
//! recognised: it gets the lambda. Where nothing gives
//! the lambda a target type (a `return`, a variable, a field, an argument or a cast of the
//! functional interface), it is cast to the interface, which must then not be generic; a
//! serializable or marker lambda is always cast to the intersection.
//!
//! **Erased interfaces.** Where the interface has no type arguments at the lambda (it is not
//! generic: R8 dropped its signature; or the slot is raw), javac gives the parameters the
//! erased types of the interface's method, `Object` for `Function1.invoke`, while the
//! implementation takes the types the lambda class or the metafactory casts to. Such a
//! parameter is a fresh variable of the erased type that the body's first statement casts,
//! `(obj) -> { Throwable th = (Throwable) obj; .. }`, and a method reference whose parameters
//! do not take the erased types prints as the lambda making the call,
//! `(obj) -> C.m((Label) obj)`: the same cast at the same place, once per call.
//!
//! **Cleaned lambda classes.** An IR stage (`docs/DEOBF.md` §6.2, §7.1) may fold or remove
//! the one call of a d8 lambda class's method when the implementation does nothing or
//! returns a constant: `execute(Runnable r) {}`, `a(int i) { return false; }`. A class of the
//! shape above whose method the stage cleaned to nothing, `return;`, or the return of a value
//! that reads no variable (no field, no `this`, no call) becomes the lambda with that body,
//! `r -> {}`, `(i) -> false`, under the same conditions on the class and its creation; its
//! implementation method, the one synthetic method of the unit that the method's original
//! code called (the program's references say so: the cleaned body no longer does) and
//! nothing else names, is hidden with it. The lambda reads none of the captured values, so
//! the creation's arguments are dropped: each must be pure (a variable, a literal, `this`,
//! or operations over those that run no code and cannot throw), else the site is left alone
//! (`new L(tick())` keeps its call, `new L(x.f)` its read, which throws when `x` is null).
//! Without a stage nothing is cleaned and nothing changes.
//!
//! **Hiding.** The implementation method (absorbed by the method that now holds the
//! lambda), the lambda class, and the forwarders once nothing printed calls them and every
//! reference lies in the unit; the `LambdaMethod` annotation class once it is in the unit,
//! every reference to it lies there, no class of the unit left printed carries it, and
//! nothing printed names it.

#![allow(
    clippy::many_single_char_names,
    reason = "short names for the class, method, field and expression of a pattern"
)]

use std::collections::BTreeMap;

use dexrs_ast::{
    Body, CaseLabel, ClassAst, Expr, ExprKind, HiddenReason, HideKind, JRefQualifier, JType,
    LambdaBody, LambdaOrigin, Literal, LocalDecl, LocalId, LocalRole, MemberAst, MemberKey,
    MethodAst, Stmt, UnitAst,
};
use dexrs_ir::{CallSiteId, Fuel, InvokeKind, InvokeTarget};
use dexrs_model::{
    AccessFlags, ClassId, FieldId, HandleTarget, MethodHandleKind, MethodId, Prim, ProgramValue,
    ProtoId, Subtype, TypeId,
};

use super::util::{self, Where, strip_repairs};
use super::{ClassPass, Log};
use crate::facts::UnitFacts;
use crate::plan::RefKey;
use crate::{hide, walk};

/// The lambdas pass.
pub(crate) struct Lambdas;

/// The registered value.
pub(crate) static LAMBDAS: Lambdas = Lambdas;

/// A value at the creation: the site's argument at this position.
type ArgPos = usize;

/// What a site becomes.
#[derive(Clone, Debug)]
enum Target {
    /// The synthetic method `imp`, inlined: its receiver (an instance method) and leading
    /// parameters take the captured values; the rest are the lambda's parameters.
    Inline {
        imp: MethodId,
        receiver: Option<ArgPos>,
        captured: Vec<ArgPos>,
    },
    /// A method reference; `kind` is how a call of `method` invokes it, for the lambda a
    /// bound reference prints as when its receiver may be null.
    Ref {
        qualifier: Qual,
        method: MethodId,
        kind: InvokeKind,
    },
    /// The lambda class's own method `sam`, whose body an IR stage cleaned to a value that
    /// reads nothing, inlined (the module's **Cleaned lambda classes**); `imp` is the
    /// implementation method its original code called, hidden with the class.
    Body {
        sam: MethodId,
        imp: Option<MethodId>,
    },
}

/// What precedes `::`.
#[derive(Clone, Copy, Debug)]
enum Qual {
    /// A class: a static or unbound method.
    Type(TypeId),
    /// The captured receiver.
    Bound(ArgPos),
    /// `C::new`.
    New(TypeId),
}

/// One lambda site's facts, proved.
#[derive(Clone, Debug)]
struct Spec {
    target: Target,
    /// The functional interface.
    iface: TypeId,
    /// The interface as the class declares it (d8's lambda classes), when known.
    iface_ty: Option<JType>,
    /// `Serializable` and marker interfaces: the lambda prints with an intersection cast.
    extra: Vec<TypeId>,
    /// The d8 lambda class, hidden afterwards.
    class: Option<ClassId>,
    /// Static synthetic forwarders the class calls through.
    forwarders: Vec<MethodId>,
    /// The erased prototype of the interface's method.
    sam: Option<ProtoId>,
    /// The type the class or the metafactory casts each parameter of that method to, where it
    /// does.
    casts: Vec<Option<TypeId>>,
}

/// The sites of a unit, by key.
#[derive(Debug, Default)]
struct Sites {
    call_sites: BTreeMap<CallSiteId, Spec>,
    /// d8 lambda classes and R8 lambda groups by type.
    classes: BTreeMap<TypeId, ClassSites>,
}

/// What the creations of a d8 lambda class or an R8 lambda group become.
#[derive(Clone, Debug)]
struct ClassSites {
    /// The constructor their creation calls (`None`: R8 removed it, and the creation calls
    /// `Object()`).
    ctor: Option<MethodId>,
    kind: ClassKind,
    /// The creations in the unit: the class is hidden once every one of them is folded.
    sites: usize,
}

/// A lambda class's shape.
#[derive(Clone, Debug)]
enum ClassKind {
    /// A d8 lambda class: one lambda, created at one site.
    Single(Spec),
    /// An R8 lambda group (R8's horizontal merging of lambda classes): a class id stored from
    /// a constructor parameter selects, through a `switch` in the method, one of the lambdas
    /// it merged, each a case of the switch.
    Group {
        /// The constructor parameter that takes the class id.
        id_param: usize,
        /// The class id field's type.
        id_prim: Prim,
        /// Each case's labels and lambda, in the switch's order.
        cases: Vec<(Vec<i64>, Spec)>,
        /// The position of the `default` case.
        default: Option<usize>,
    },
}

impl ClassSites {
    /// The position of the case a creation with arguments `args` selects in a group (the
    /// `default` case included), `None` when it passes no constant class id or selects no
    /// case; always `Some(0)` for a d8 lambda class.
    fn case_of(&self, args: &[Expr]) -> Option<usize> {
        let ClassKind::Group {
            id_param,
            id_prim,
            cases,
            default,
        } = &self.kind
        else {
            return Some(0);
        };
        // The constructor stores the argument into the field unchanged.
        let k = const_int(args.get(*id_param)?).filter(|k| fits(*k, *id_prim))?;
        cases
            .iter()
            .position(|(labels, _)| labels.contains(&k))
            .or(*default)
    }

    /// The class, as its lambdas name it.
    fn class(&self) -> Option<ClassId> {
        match &self.kind {
            ClassKind::Single(s) => s.class,
            ClassKind::Group { cases, .. } => cases.first().and_then(|(_, s)| s.class),
        }
    }

    /// The lambda a creation with arguments `args` makes.
    fn spec(&self, args: &[Expr]) -> Option<&Spec> {
        match &self.kind {
            ClassKind::Single(s) => Some(s),
            ClassKind::Group { cases, .. } => cases.get(self.case_of(args)?).map(|(_, s)| s),
        }
    }
}

/// What the rewrite did, applied after the walk.
#[derive(Debug, Default)]
struct Done {
    /// Implementation methods inlined, with the method now holding them.
    inlined: Vec<(MethodId, Option<MethodId>)>,
    /// Lambda classes folded, with the method holding the lambda.
    classes: Vec<(ClassId, Option<MethodId>)>,
    forwarders: Vec<MethodId>,
    /// Classes placed inside an inlined body, whose captured entries name the implementation
    /// method's table: the class and the renumbering into the new table.
    remap: Vec<(ClassId, BTreeMap<LocalId, LocalId>)>,
    sites: usize,
}

impl ClassPass for Lambdas {
    const NAME: &'static str = "lambdas";

    fn apply(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        log: &mut Log,
    ) -> bool {
        let mut changed = hide_deserialize(unit, facts, log);
        let sites = find(unit, facts, log);
        if sites.call_sites.is_empty() && sites.classes.is_empty() {
            return changed;
        }
        let n = sites.call_sites.len() + sites.classes.len();
        if fuel.consume(u64::try_from(n).unwrap_or(u64::MAX)).is_err() {
            return changed;
        }
        let impls: BTreeMap<MethodId, MethodAst> = {
            let w = Where::new(unit);
            let mut out = BTreeMap::new();
            for s in sites
                .call_sites
                .values()
                .chain(sites.classes.values().flat_map(|c| {
                    let all: Vec<&Spec> = match &c.kind {
                        ClassKind::Single(s) => vec![s],
                        ClassKind::Group { cases, .. } => cases.iter().map(|(_, s)| s).collect(),
                    };
                    all
                }))
            {
                let (Target::Inline { imp, .. } | Target::Body { sam: imp, .. }) = s.target else {
                    continue;
                };
                if let Some(m) = w.method(imp).and_then(|p| util::method_at(unit, p)) {
                    out.insert(imp, m.clone());
                }
            }
            out
        };
        let mut done = Done::default();
        let mut scratch = log.scratch();
        let guard = util::guarded(unit, facts, fuel, |unit, exclude, _| {
            done = Done::default();
            scratch = log.scratch();
            for c in &mut unit.classes {
                let cty = c.ty;
                for m in &mut c.members {
                    let MemberAst::Method(m) = m else {
                        continue;
                    };
                    if !util::has_code(m) || exclude.contains(&MemberKey::Method(m.id)) {
                        continue;
                    }
                    let mut cx = Cx {
                        facts,
                        sites: &sites,
                        impls: &impls,
                        class: cty,
                        owner: Some(m.id),
                        is_static: m.kind.is_static(),
                        ret: m.ret.clone(),
                        done: &mut done,
                        log: &mut scratch,
                        finals: final_locals(&m.body),
                        next_label: util::next_label(&m.body.stmts),
                        checked: None,
                        absorb: false,
                    };
                    let mut stmts = std::mem::take(&mut m.body.stmts);
                    cx.stmts(&mut stmts, &mut m.body.locals, 0);
                    if cx.absorb {
                        absorb_ref_checks(&mut stmts, facts);
                    }
                    m.body.stmts = stmts;
                }
            }
            done.sites > 0
        });
        // What a run the guard undid recorded describes code that is gone.
        if guard.gave_up {
            done = Done::default();
        } else {
            log.append(scratch);
        }
        for k in &guard.left {
            log.skipped(Self::NAME, *k, "rewritten code fails the type check");
        }
        changed |= guard.changed;
        let expected: BTreeMap<ClassId, usize> = sites
            .classes
            .values()
            .filter_map(|c| Some((c.class()?, c.sites)))
            .collect();
        changed |= apply_done(unit, facts, &done, &expected, log);
        changed |= hide_lambda_method_class(unit, facts, log);
        changed
    }
}

/// Hides every `$deserializeLambda$` of the unit (private static synthetic, taking a
/// `SerializedLambda`).
fn hide_deserialize(unit: &mut UnitAst, facts: &UnitFacts<'_>, log: &mut Log) -> bool {
    let mut ids = Vec::new();
    for c in &unit.classes {
        for m in c.methods() {
            if m.hidden.is_none()
                && m.access.is_static()
                && m.access.is_synthetic()
                && is_deserialize(facts, m.id)
            {
                ids.push(m.id);
            }
        }
    }
    let mut changed = false;
    for id in ids {
        if hide::hide(
            unit,
            MemberKey::Method(id),
            HiddenReason::new(HideKind::DeserializeLambda),
        ) {
            changed = true;
            log.fired(
                Lambdas::NAME,
                MemberKey::Method(id),
                "$deserializeLambda$ hidden",
            );
        }
    }
    changed
}

/// Whether `m` is a `$deserializeLambda$(SerializedLambda)` method.
fn is_deserialize(facts: &UnitFacts<'_>, m: MethodId) -> bool {
    util::method_name(facts, m) == Some("$deserializeLambda$")
        && facts.symbols().get_method(m).is_some_and(|s| {
            facts.symbols().proto_descriptor(s.proto)
                == "(Ljava/lang/invoke/SerializedLambda;)Ljava/lang/Object;"
        })
}

/// The effectively final locals of `body`, by id.
fn final_locals(body: &Body) -> Vec<bool> {
    let (uses, w) = walk::local_uses(body);
    if w.truncated {
        return vec![false; body.locals.len()];
    }
    body.locals
        .iter()
        .zip(uses)
        .map(|(d, u)| match d.role {
            LocalRole::Param | LocalRole::Captured(_) => u.writes == 0,
            LocalRole::Var => u.writes <= 1,
        })
        .collect()
}

// ---------------------------------------------------------------------------------------
// Finding the sites

fn find(unit: &UnitAst, facts: &UnitFacts<'_>, log: &mut Log) -> Sites {
    let mut sites = Sites::default();
    let w = Where::new(unit);
    // Call sites.
    let mut seen: Vec<(CallSiteId, Option<MethodId>)> = Vec::new();
    util::for_each_unit_expr(unit, &mut |_, _, e| {
        let (ExprKind::CallSite { site, .. }
        | ExprKind::Call {
            target: InvokeTarget::CallSite(site),
            ..
        }) = &e.kind
        else {
            return;
        };
        let site = *site;
        if !seen.iter().any(|(s, _)| *s == site) {
            seen.push((site, e.prov.map(|p| p.method)));
        }
    });
    for (site, origin) in seen {
        match call_site_spec(unit, facts, &w, site, origin) {
            Ok(Some(s)) => {
                sites.call_sites.insert(site, s);
            }
            Ok(None) => {}
            Err(why) => {
                if let Some(m) = origin {
                    log.skipped(Lambdas::NAME, MemberKey::Method(m), why);
                }
            }
        }
    }
    // d8 lambda classes: check if any unhidden class even has the cheap d8-lambda shape
    // before running two full-unit walks (`TypeUses::new` and `news_by_type`).
    let obj_ty = facts.program.object_type();
    let has_lambda_class = unit.classes.iter().any(|c| {
        if c.hidden.is_some() || c.interfaces.is_empty() {
            return false;
        }
        let Some(def) = facts.program.class(c.ty) else {
            return false;
        };
        def.access.is_synthetic()
            && def.access.is_final()
            && !def.access.is_interface()
            && def.superclass == Some(obj_ty)
            && !facts.program.class_decl(c.ty).is_some_and(|d| d.nested)
    });
    if has_lambda_class {
        let uses = util::TypeUses::new(unit, facts);
        let (news, complete) = util::news_by_type(unit);
        for c in &unit.classes {
            if c.hidden.is_some() {
                continue;
            }
            let r = if complete && uses.complete {
                class_spec(unit, facts, &w, c, &uses, &news)
            } else {
                Err("code too deep to search")
            };
            match r {
                Ok(Some(s)) => {
                    sites.classes.insert(c.ty, s);
                }
                Ok(None) => {}
                Err(why) => log.skipped(Lambdas::NAME, MemberKey::Class(c.id), why),
            }
        }
    }
    sites
}

/// The spec of call site `site` (from code of method `origin`), `Ok(None)` when it is no
/// `LambdaMetafactory` site.
fn call_site_spec(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    w: &Where,
    site: CallSiteId,
    origin: Option<MethodId>,
) -> Result<Option<Spec>, &'static str> {
    let Ok(sym) = facts.program.call_site(site) else {
        return Ok(None);
    };
    let Ok(boot) = facts.program.method_handle(sym.bootstrap) else {
        return Ok(None);
    };
    let HandleTarget::Method(b) = boot.target else {
        return Ok(None);
    };
    let alt = if util::is_method(
        facts,
        b,
        "Ljava/lang/invoke/LambdaMetafactory;",
        "metafactory",
        "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;",
    ) {
        false
    } else if util::method_class(facts, b).map(|t| util::desc(facts, t))
        == Some("Ljava/lang/invoke/LambdaMetafactory;")
        && util::method_name(facts, b) == Some("altMetafactory")
    {
        true
    } else {
        return Ok(None);
    };
    let iface = facts
        .symbols()
        .get_proto(sym.proto)
        .map(|p| p.ret)
        .ok_or("call site without a type")?;
    let captures = facts
        .symbols()
        .get_proto(sym.proto)
        .map_or(0, |p| p.params.len());
    let Some(ProgramValue::MethodHandle(h)) = sym.args.get(1) else {
        return Err("lambda call site without an implementation handle");
    };
    let handle = facts
        .program
        .method_handle(*h)
        .map_err(|_| "implementation handle unreadable")?;
    let HandleTarget::Method(t) = handle.target else {
        return Err("implementation handle on a field");
    };
    // altMetafactory flags: serializable, markers.
    let mut extra = Vec::new();
    if alt {
        let flags = match sym.args.get(3) {
            Some(ProgramValue::Int(f)) => *f,
            _ => return Err("altMetafactory without flags"),
        };
        if flags & 1 != 0 {
            extra.push(
                util::lookup_type(facts, "Ljava/io/Serializable;").ok_or("no Serializable type")?,
            );
        }
        if flags & 2 != 0 {
            let Some(ProgramValue::Int(n)) = sym.args.get(4) else {
                return Err("altMetafactory markers");
            };
            let n = usize::try_from(*n).map_err(|_| "altMetafactory markers")?;
            for i in 0..n {
                match sym.args.get(5 + i) {
                    Some(ProgramValue::Type(m)) => extra.push(*m),
                    _ => return Err("altMetafactory markers"),
                }
            }
        }
    }
    let synthetic = util::method_access(facts, t).is_some_and(AccessFlags::is_synthetic);
    let target = if synthetic {
        let imp = w
            .method(t)
            .and_then(|p| util::method_at(unit, p))
            .ok_or("implementation method outside the unit")?;
        if !util::has_code(imp) || imp.hidden.is_some() {
            return Err("implementation method not structured");
        }
        let (receiver, captured) = match handle.kind {
            MethodHandleKind::InvokeStatic => (None, (0..captures).collect::<Vec<_>>()),
            MethodHandleKind::InvokeInstance | MethodHandleKind::InvokeDirect
                if captures >= 1 && !imp.access.is_static() =>
            {
                (Some(0), (1..captures).collect())
            }
            _ => return Err("implementation handle kind"),
        };
        if captured.len() > imp.params.len() {
            return Err("more captures than parameters");
        }
        sole_caller(facts, t, origin, &[])?;
        Target::Inline {
            imp: t,
            receiver,
            captured,
        }
    } else {
        let class = util::method_class(facts, t).ok_or("no target class")?;
        let qualifier = match (handle.kind, captures) {
            (
                MethodHandleKind::InvokeStatic
                | MethodHandleKind::InvokeInstance
                | MethodHandleKind::InvokeInterface
                | MethodHandleKind::InvokeDirect,
                0,
            ) => Qual::Type(class),
            (
                MethodHandleKind::InvokeInstance
                | MethodHandleKind::InvokeInterface
                | MethodHandleKind::InvokeDirect,
                1,
            ) => Qual::Bound(0),
            (MethodHandleKind::InvokeConstructor, 0) => Qual::New(class),
            _ => return Err("method reference shape"),
        };
        let kind = match handle.kind {
            MethodHandleKind::InvokeStatic => InvokeKind::Static,
            MethodHandleKind::InvokeInterface => InvokeKind::Interface,
            MethodHandleKind::InvokeDirect | MethodHandleKind::InvokeConstructor => {
                InvokeKind::Direct
            }
            _ => InvokeKind::Virtual,
        };
        Target::Ref {
            qualifier,
            method: t,
            kind,
        }
    };
    Ok(Some(Spec {
        target,
        iface,
        iface_ty: None,
        extra,
        class: None,
        forwarders: Vec::new(),
        sam: match sym.args.first() {
            Some(ProgramValue::MethodType(p)) => Some(*p),
            _ => None,
        },
        casts: match sym.args.get(2) {
            Some(ProgramValue::MethodType(p)) => facts
                .symbols()
                .get_proto(*p)
                .map(|p| p.params.iter().map(|t| Some(*t)).collect())
                .unwrap_or_default(),
            _ => Vec::new(),
        },
    }))
}

/// Checks that every reference to implementation method `imp` lies in `origin` (the code
/// that holds the site), in `allowed`, or in a `$deserializeLambda$`, and that exactly one
/// lies outside the latter.
fn sole_caller(
    facts: &UnitFacts<'_>,
    imp: MethodId,
    origin: Option<MethodId>,
    allowed: &[MethodId],
) -> Result<(), &'static str> {
    let mut outside = 0usize;
    for s in facts
        .program
        .xrefs_to_method(imp)
        .iter()
        .chain(facts.program.handle_refs_to_method(imp))
    {
        if is_deserialize(facts, s.method) {
            continue;
        }
        if Some(s.method) != origin && !allowed.contains(&s.method) {
            return Err("implementation method has other callers");
        }
        outside += 1;
    }
    if outside == 1 {
        Ok(())
    } else {
        Err("implementation method has other callers")
    }
}

/// Whether `stmts`, a lambda class's method body an IR stage cleaned, is nothing,
/// `return;`, or the return of a value that reads no variable, field or `this` and makes no
/// call or creation (the folded value of the call the stage removed).
fn is_constant_body(stmts: &[&Stmt]) -> bool {
    match stmts {
        [] | [Stmt::Return(None)] => true,
        [Stmt::Return(Some(v))] => {
            let mut ok = true;
            let w = walk::for_each_expr_in(v, &mut |x| {
                ok &= !matches!(
                    x.kind,
                    ExprKind::Local(_)
                        | ExprKind::This
                        | ExprKind::OuterThis(_)
                        | ExprKind::Field { obj: Some(_), .. }
                        | ExprKind::Lambda { .. }
                        | ExprKind::Call { .. }
                        | ExprKind::New { .. }
                ) && x.kind.raw_name().is_none();
            });
            ok && !w.truncated
        }
        _ => false,
    }
}

/// The implementation method a cleaned lambda class's method `sam` called in its original
/// code: the one synthetic method of the unit (other than `sam`) that the program's
/// references show `sam` calling, which nothing but `sam` calls or names through a method
/// handle. `None` when there is no such method, or more than one.
fn cleaned_impl(unit: &UnitAst, facts: &UnitFacts<'_>, sam: MethodId) -> Option<MethodId> {
    let mut found = None;
    for c in &unit.classes {
        for m in c.methods() {
            if m.id == sam
                || !m.access.is_synthetic()
                || m.hidden.is_some()
                || !facts
                    .program
                    .xrefs_to_method(m.id)
                    .iter()
                    .any(|s| s.method == sam)
            {
                continue;
            }
            if sole_caller(facts, m.id, None, &[sam]).is_err() || found.replace(m.id).is_some() {
                return None;
            }
        }
    }
    found
}

/// An operand of the call a lambda class's method makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operand {
    /// A captured field, given by the constructor parameter at this position.
    Cap(usize),
    /// The method's parameter at this position.
    Param(usize),
}

/// The spec of class `c` when it is a d8 lambda class or an R8 lambda group: its
/// constructor, and what each creation becomes.
fn class_spec(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    w: &Where,
    c: &ClassAst,
    uses: &util::TypeUses,
    news: &util::News,
) -> Result<Option<ClassSites>, &'static str> {
    let Some(def) = facts.program.class(c.ty) else {
        return Ok(None);
    };
    if !def.access.is_synthetic()
        || !def.access.is_final()
        || def.access.is_interface()
        || def.superclass != Some(facts.program.object_type())
        || facts.program.class_decl(c.ty).is_some_and(|d| d.nested)
    {
        return Ok(None);
    }
    let Some((iface_ty, extra_ty)) = c.interfaces.split_first() else {
        return Ok(None);
    };
    let iface = iface_ty.class_id().ok_or("interface is no class")?;
    let extra: Vec<TypeId> = extra_ty.iter().filter_map(JType::class_id).collect();
    if c.fields()
        .any(|f| f.access.is_static() || !f.access.is_synthetic())
    {
        return Err("fields other than captures");
    }
    let ctors: Vec<&MethodAst> = util::ctors(c).collect();
    let ctor: Option<&MethodAst> = match ctors.as_slice() {
        [] => None,
        [x] => Some(*x),
        _ => return Err("not one constructor"),
    };
    let others: Vec<&MethodAst> = c
        .methods()
        .filter(|m| m.kind != dexrs_ast::MethodKind::Constructor)
        .collect();
    let [sam] = others.as_slice() else {
        return Err("not one method besides the constructor");
    };
    if sam.access.is_static() || !util::has_code(sam) || ctor.is_some_and(|x| !util::has_code(x)) {
        return Err("method not structured");
    }
    // The constructor: super() and each field stored from a distinct parameter, in any order
    // (R8 stores before the call).
    let mut field_param: BTreeMap<FieldId, usize> = BTreeMap::new();
    let mut supers = 0usize;
    for s in ctor
        .map_or(&[][..], |x| x.body.stmts.as_slice())
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_) | Stmt::Return(None)))
    {
        if let Stmt::CtorCall {
            kind: dexrs_ast::CtorKind::Super,
            args,
            outer: None,
            ..
        } = s
        {
            if !args.is_empty() {
                return Err("constructor passes arguments to Object()");
            }
            supers += 1;
            continue;
        }
        let x = ctor.ok_or("no constructor")?;
        let (t, v) = walk::as_assignment(s).ok_or("constructor does more than store")?;
        let f = util::this_field(t).ok_or("constructor does more than store")?;
        let p = walk::as_local(v)
            .and_then(|l| util::param_index(x, l))
            .ok_or("constructor stores no parameter")?;
        if field_param.values().any(|y| *y == p) || field_param.insert(f, p).is_some() {
            return Err("constructor stores twice");
        }
    }
    if ctor.is_some() && supers != 1 {
        return Err("constructor does not call super() once");
    }
    let nctor = ctor.map_or(0, |x| x.params.len());
    if field_param.len() != c.fields().count() || field_param.len() != nctor {
        return Err("constructor does not store every parameter");
    }
    let mut casts: Vec<Option<TypeId>> = vec![None; sam.params.len()];
    walk::for_each_expr(&sam.body.stmts, &mut |x| {
        if let ExprKind::Cast {
            ty: JType::Class { ty, .. },
            e: v,
        } = &x.kind
        {
            let at = walk::as_local(v).and_then(|l| util::param_index(sam, l));
            if let Some(c) = at.and_then(|i| casts.get_mut(i)) {
                *c = Some(*ty);
            }
        }
    });
    let spec = |(target, forwarders): (Target, Vec<MethodId>)| Spec {
        target,
        iface,
        iface_ty: Some(iface_ty.clone()),
        extra: extra.clone(),
        class: Some(c.id),
        forwarders,
        sam: facts.symbols().get_method(sam.id).map(|m| m.proto),
        casts: casts.clone(),
    };
    // The method: one call or creation over captures and parameters (a d8 lambda class), or
    // a switch on the class id whose every case is one (an R8 lambda group).
    let stmts: Vec<&Stmt> = sam
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    let cleaned = facts.plan.stage().is_some_and(|s| s.cleaned(sam.id));
    let kind = if cleaned && is_constant_body(&stmts) {
        // The stage folded the call (module docs, **Cleaned lambda classes**).
        let imp = cleaned_impl(unit, facts, sam.id);
        match (lambda_method(c, facts), imp) {
            (None, _) => {}
            (Some(Named::Target(named)), Some(imp)) if named.is(facts, imp) => {}
            (Some(_), _) => return Err("LambdaMethod names another target"),
        }
        ClassKind::Single(spec((Target::Body { sam: sam.id, imp }, Vec::new())))
    } else {
        match stmts.as_slice() {
            [Stmt::Return(Some(e)) | Stmt::Expr(e)] | [Stmt::Expr(e), Stmt::Return(None)] => {
                // d8's `LambdaMethod` annotation, when present, names the target.
                let named = lambda_method(c, facts);
                let named_target = match &named {
                    Some(Named::Target(n)) => Some(n),
                    _ => None,
                };
                let (target, forwarders, called) =
                    body_target(unit, facts, w, sam, e, &field_param, named_target)?;
                match named {
                    None => {}
                    Some(Named::Target(named)) if named.is(facts, called) => {}
                    Some(_) => return Err("LambdaMethod names another target"),
                }
                ClassKind::Single(spec((target, forwarders)))
            }
            [Stmt::Switch { subject, cases }]
            | [Stmt::Switch { subject, cases }, Stmt::Return(None)] => {
                if lambda_method(c, facts).is_some() {
                    return Err("LambdaMethod on a lambda group");
                }
                let id = util::this_field(strip_repairs(subject)).ok_or("switch on no field")?;
                let id_param = *field_param
                    .get(&id)
                    .ok_or("switch on no constructor parameter")?;
                let id_prim = match c.field(id).map(|f| &f.ty) {
                    Some(JType::Prim(p @ (Prim::Byte | Prim::Short | Prim::Char | Prim::Int))) => {
                        *p
                    }
                    _ => return Err("class id is no int"),
                };
                // The class id is no capture: an operand reading it is refused.
                let mut caps = field_param.clone();
                caps.remove(&id);
                let void = sam.ret.is_void();
                let last = cases.len().saturating_sub(1);
                let mut out: Vec<(Vec<i64>, Spec)> = Vec::new();
                let mut default: Option<usize> = None;
                for (i, case) in cases.iter().enumerate() {
                    let body: Vec<&Stmt> = case
                        .body
                        .iter()
                        .filter(|s| !matches!(s, Stmt::Comment(_)))
                        .collect();
                    // Each case ends the method: no case falls through into the next.
                    let e = match body.as_slice() {
                        [Stmt::Return(Some(e))] if !void => e,
                        [Stmt::Expr(e), Stmt::Return(None) | Stmt::Break(None)] if void => e,
                        [Stmt::Expr(e)] if void && i == last => e,
                        _ => return Err("a case of the group is not one call"),
                    };
                    let mut labels = Vec::new();
                    for l in &case.labels {
                        let CaseLabel::Lit(lit) = l else {
                            return Err("a case label is no constant");
                        };
                        labels.push(int_literal(lit).ok_or("a case label is no constant")?);
                    }
                    let s = spec(
                        body_target(unit, facts, w, sam, e, &caps, None).map(|(t, f, _)| (t, f))?,
                    );
                    if case.is_default {
                        default = Some(i);
                    }
                    out.push((labels, s));
                }
                ClassKind::Group {
                    id_param,
                    id_prim,
                    cases: out,
                    default,
                }
            }
            _ => return Err("method body is not one expression"),
        }
    };
    if !facts.all_refs_in_unit(RefKey::Class(c.ty)) {
        return Err("named by another unit");
    }
    let ci = unit
        .classes
        .iter()
        .position(|k| k.id == c.id)
        .ok_or("class not in the unit")?;
    if uses.named_by_declarations(unit, facts, ci, c.ty) {
        return Err("a declaration has its type");
    }
    // The creation sites in the unit, and no other expression naming the class.
    let sites = news
        .get(&c.ty)
        .map_or(0, |v| v.iter().filter(|(oc, _, _)| *oc != ci).count());
    let named = uses.exprs(c.ty).iter().filter(|(oc, _)| *oc != ci).count();
    if named > sites {
        return Err("named by an expression other than its creation");
    }
    let new_instances = facts
        .program
        .xrefs_to_type(c.ty)
        .iter()
        .filter(|s| s.op.name() == "new-instance")
        .count();
    let out = ClassSites {
        ctor: ctor.map(|x| x.id),
        kind,
        sites,
    };
    match &out.kind {
        ClassKind::Single(_) if sites != 1 || new_instances != 1 => {
            return Err("not created at one site");
        }
        ClassKind::Single(_) => {}
        ClassKind::Group { .. } => {
            if sites == 0 || new_instances != sites {
                return Err("not every creation is in the code");
            }
            group_sites(unit, c, ci, &out)?;
        }
    }
    Ok(Some(out))
}

/// Checks the creations of R8 lambda group `c` (at class position `ci`) in `unit`: each
/// passes a constant class id, and a case whose method body is inlined is chosen by one
/// creation at most (it has one body to give).
fn group_sites(
    unit: &UnitAst,
    c: &ClassAst,
    ci: usize,
    g: &ClassSites,
) -> Result<(), &'static str> {
    let mut chosen: BTreeMap<usize, usize> = BTreeMap::new();
    let mut bad = false;
    let complete = util::for_each_unit_expr(unit, &mut |oc, _, e| {
        if oc == ci {
            return;
        }
        let ExprKind::New {
            ty,
            args,
            body: None,
            outer: None,
            ..
        } = &e.kind
        else {
            return;
        };
        if ty.class_id() != Some(c.ty) {
            return;
        }
        match g.case_of(args) {
            Some(k) => *chosen.entry(k).or_default() += 1,
            None => bad = true,
        }
    });
    if !complete {
        return Err("code too deep to search");
    }
    if bad {
        return Err("a creation passes no class id the group handles");
    }
    if let ClassKind::Group { cases, .. } = &g.kind {
        for (k, n) in chosen {
            let inlined = cases
                .get(k)
                .is_some_and(|(_, s)| matches!(s.target, Target::Inline { .. }));
            if inlined && n > 1 {
                return Err("an inlined case of the group is created twice");
            }
        }
    }
    Ok(())
}

/// The value of an integral literal.
fn int_literal(l: &Literal) -> Option<i64> {
    match l {
        Literal::Byte(v) => Some(i64::from(*v)),
        Literal::Short(v) => Some(i64::from(*v)),
        Literal::Char(v) => Some(i64::from(*v)),
        Literal::Int(v) => Some(i64::from(*v)),
        _ => None,
    }
}

/// Whether `v` is a value of integral type `p`.
fn fits(v: i64, p: Prim) -> bool {
    match p {
        Prim::Byte => i8::try_from(v).is_ok(),
        Prim::Short => i16::try_from(v).is_ok(),
        Prim::Char => u16::try_from(v).is_ok(),
        Prim::Int => i32::try_from(v).is_ok(),
        _ => false,
    }
}

/// The constant value of `e`, an integral literal behind casts to integral types that keep
/// its value (a cast that would change it gives `None`).
fn const_int(e: &Expr) -> Option<i64> {
    let mut casts = Vec::new();
    let mut cur = e;
    for _ in 0..8 {
        match &cur.kind {
            ExprKind::Cast { ty, e: x } => {
                let JType::Prim(p) = ty else {
                    return None;
                };
                casts.push(*p);
                cur = x;
            }
            ExprKind::Lit(l) => {
                let v = int_literal(l)?;
                return casts.iter().all(|p| fits(v, *p)).then_some(v);
            }
            _ => return None,
        }
    }
    None
}

/// What the call or creation `e`, the body of method `sam` of a lambda class, becomes, with
/// the static synthetic forwarders it goes through and the method it finally calls; `caps`
/// maps each captured field to the constructor parameter that stores it, and `named` is the
/// target the class's `LambdaMethod` annotation names.
///
/// A static synthetic method of the unit whose body is one call is followed as a forwarder
/// unless it is the implementation method itself: the method `named` names, or javac's
/// `lambda$…` (a hint: both forms print the same behaviour, the lambda is the source's), or
/// a method whose one call cannot print as a method reference (an operand that is no
/// parameter, such as `System.out` in `() -> System.out.println(x)`). Such a method is
/// inlined as the lambda's body.
fn body_target(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    w: &Where,
    sam: &MethodAst,
    e: &Expr,
    caps: &BTreeMap<FieldId, usize>,
    named: Option<&NamedTarget>,
) -> Result<(Target, Vec<MethodId>, MethodId), &'static str> {
    let operand = |x: &Expr| -> Option<Operand> {
        let x = unwrap(x, facts);
        if let Some(f) = util::this_field(x) {
            return caps.get(&f).map(|p| Operand::Cap(*p));
        }
        walk::as_local(x)
            .and_then(|l| util::param_index(sam, l))
            .map(Operand::Param)
    };
    let mut forwarders = Vec::new();
    let (target, is_new, ops, kind) = call_operands(unwrap(e, facts), &operand)?;
    // A static synthetic forwarder of the unit: compose with its one call.
    let follow = !is_new
        && util::method_access(facts, target).is_some_and(|a| a.is_static() && a.is_synthetic())
        && !is_impl_like(w, unit, target)
        && !named.is_some_and(|n| n.is(facts, target))
        && !util::method_name(facts, target).is_some_and(|n| n.starts_with("lambda$"));
    let composed = if follow {
        forward(unit, facts, w, target, &ops)?
    } else {
        None
    };
    let (target, is_new, ops, kind) = match composed {
        Some(x) => {
            forwarders.push(target);
            x
        }
        None => (target, is_new, ops, kind),
    };
    let nparams = sam.params.len();
    let params_in_order = |ops: &[Operand]| {
        ops.iter().enumerate().all(|(i, o)| *o == Operand::Param(i)) && ops.len() == nparams
    };
    let synthetic = util::method_access(facts, target).is_some_and(AccessFlags::is_synthetic);
    let class = util::method_class(facts, target).ok_or("no target class")?;
    let t = if synthetic && !is_new {
        let imp = w
            .method(target)
            .and_then(|p| util::method_at(unit, p))
            .ok_or("implementation method outside the unit")?;
        if !util::has_code(imp) || imp.hidden.is_some() {
            return Err("implementation method not structured");
        }
        let (receiver, rest) = if imp.access.is_static() {
            (None, ops.as_slice())
        } else {
            match ops.split_first() {
                Some((Operand::Cap(p), rest)) => (Some(*p), rest),
                _ => return Err("receiver is not captured"),
            }
        };
        let captured: Vec<usize> = rest
            .iter()
            .take_while(|o| matches!(o, Operand::Cap(_)))
            .filter_map(|o| match o {
                Operand::Cap(p) => Some(*p),
                Operand::Param(_) => None,
            })
            .collect();
        let tail = rest.get(captured.len()..).unwrap_or(&[]);
        if !params_in_order(tail) {
            return Err("parameters not passed in order");
        }
        let mut allowed = forwarders.clone();
        allowed.push(sam.id);
        // Forwarders the accessors pass already folded into the method.
        allowed.extend(hidden_accessors(unit));
        sole_caller(facts, target, None, &allowed)?;
        Target::Inline {
            imp: target,
            receiver,
            captured,
        }
    } else if is_new {
        if !params_in_order(&ops) {
            return Err("constructor reference arguments");
        }
        Target::Ref {
            qualifier: Qual::New(class),
            method: target,
            kind,
        }
    } else if util::method_access(facts, target).is_some_and(AccessFlags::is_static) {
        if !params_in_order(&ops) {
            return Err("static reference arguments");
        }
        Target::Ref {
            qualifier: Qual::Type(class),
            method: target,
            kind,
        }
    } else {
        match ops.split_first() {
            Some((Operand::Cap(p), rest)) if params_in_order(rest) => Target::Ref {
                qualifier: Qual::Bound(*p),
                method: target,
                kind,
            },
            Some((Operand::Param(0), rest))
                if rest
                    .iter()
                    .enumerate()
                    .all(|(i, o)| *o == Operand::Param(i + 1))
                    && rest.len() + 1 == nparams =>
            {
                Target::Ref {
                    qualifier: Qual::Type(class),
                    method: target,
                    kind,
                }
            }
            _ => return Err("method reference shape"),
        }
    };
    Ok((t, forwarders, target))
}

/// A call or creation's target, whether it is a creation, its operands, and how it is
/// invoked (`Direct` for a creation).
type CallShape = (MethodId, bool, Vec<Operand>, InvokeKind);

/// The one call of static synthetic forwarder `fw` of the unit, its operands mapped through
/// `ops` (the operands the lambda class passes it): `Ok(None)` when its call cannot print as
/// a method reference over them, so that `fw` is the implementation method.
fn forward(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    w: &Where,
    fw: MethodId,
    ops: &[Operand],
) -> Result<Option<CallShape>, &'static str> {
    let fw = w
        .method(fw)
        .and_then(|p| util::method_at(unit, p))
        .ok_or("forwarder outside the unit")?;
    let [Stmt::Return(Some(inner)) | Stmt::Expr(inner)] = fw.body.stmts.as_slice() else {
        return Ok(None);
    };
    let fw_param = |x: &Expr| -> Option<Operand> {
        let l = walk::as_local(unwrap(x, facts))?;
        let i = util::param_index(fw, l)?;
        ops.get(i).copied()
    };
    Ok(call_operands(unwrap(inner, facts), &fw_param).ok())
}

/// The descriptor of d8's annotation naming a lambda class's target.
const LAMBDA_METHOD: &str = "Lcom/android/tools/r8/annotations/LambdaMethod;";

/// The method a `LambdaMethod` annotation names: holder descriptor, name and prototype.
#[derive(Debug)]
struct NamedTarget {
    holder: String,
    method: String,
    proto: String,
}

impl NamedTarget {
    /// Whether method reference `m` is the one named.
    fn is(&self, facts: &UnitFacts<'_>, m: MethodId) -> bool {
        util::is_method(facts, m, &self.holder, &self.method, &self.proto)
    }
}

/// What a `LambdaMethod` annotation says.
#[derive(Debug)]
enum Named {
    /// The target it names.
    Target(NamedTarget),
    /// Its `holder`, `method` and `proto` strings cannot be read.
    Unreadable,
}

/// What class `c`'s `LambdaMethod` annotation says, `None` without one.
fn lambda_method(c: &ClassAst, facts: &UnitFacts<'_>) -> Option<Named> {
    let a = c
        .annotations
        .iter()
        .find(|a| util::desc(facts, a.ty) == LAMBDA_METHOD)?;
    let text = |name: &str| -> Option<String> {
        let e = a.elements.iter().find(|e| &*e.name == name)?;
        match &e.value {
            dexrs_ast::JElementValue::Lit(dexrs_ast::Literal::Str(s)) => Some(s.to_string_lossy()),
            _ => None,
        }
    };
    Some(match (text("holder"), text("method"), text("proto")) {
        (Some(holder), Some(method), Some(proto)) => Named::Target(NamedTarget {
            holder,
            method,
            proto,
        }),
        _ => Named::Unreadable,
    })
}

/// Hides d8's `LambdaMethod` annotation class when the unit holds it, it is a synthetic
/// annotation type, every reference to it lies in the unit and nothing printed names it any
/// more (the lambda classes it annotates were folded). Returns whether it hid it.
fn hide_lambda_method_class(unit: &mut UnitAst, facts: &UnitFacts<'_>, log: &mut Log) -> bool {
    let Some(ty) = util::lookup_type(facts, LAMBDA_METHOD) else {
        return false;
    };
    let Some(id) = facts.program.class_id(ty) else {
        return false;
    };
    let Some(c) = unit.class(id) else {
        return false;
    };
    let annotation = facts
        .program
        .class(ty)
        .is_some_and(|d| d.access.is_synthetic() && d.access.is_annotation());
    if c.hidden.is_some() || !annotation || !facts.all_refs_in_unit(RefKey::Class(ty)) {
        return false;
    }
    // A class of the unit not hidden prints somewhere (finish prints the classes no pass
    // placed), annotation included.
    let annotates = unit
        .classes
        .iter()
        .any(|k| k.hidden.is_none() && k.annotations.iter().any(|a| a.ty == ty));
    if annotates {
        return false;
    }
    let key = MemberKey::Class(id);
    let hidden = hide::hide_if_unreferenced(
        unit,
        facts.symbols(),
        key,
        HiddenReason::new(HideKind::Lambda),
    );
    if hidden {
        log.fired(Lambdas::NAME, key, "LambdaMethod annotation class hidden");
    }
    hidden
}

/// The methods of the unit hidden as accessors (folded forwarders).
fn hidden_accessors(unit: &UnitAst) -> Vec<MethodId> {
    let mut out = Vec::new();
    for c in &unit.classes {
        for m in c.methods() {
            if m.hidden
                .as_ref()
                .is_some_and(|h| h.why == HideKind::Accessor)
            {
                out.push(m.id);
            }
        }
    }
    out
}

/// Whether `m` is a synthetic method javac would inline as a lambda body rather than a
/// forwarder: a method of the unit whose body is more than one call.
fn is_impl_like(w: &Where, unit: &UnitAst, m: MethodId) -> bool {
    let Some(x) = w.method(m).and_then(|p| util::method_at(unit, p)) else {
        return false;
    };
    let one_call = match x.body.stmts.as_slice() {
        [Stmt::Return(Some(e)) | Stmt::Expr(e)] => matches!(
            walk::strip_casts(e).kind,
            ExprKind::Call { .. } | ExprKind::New { .. }
        ),
        _ => false,
    };
    !one_call
}

/// The target and operands of the call or creation `e`, each through `operand`, and how
/// it is invoked.
fn call_operands(
    e: &Expr,
    operand: &dyn Fn(&Expr) -> Option<Operand>,
) -> Result<CallShape, &'static str> {
    match &e.kind {
        ExprKind::Call {
            recv,
            target: InvokeTarget::Method(t),
            args,
            kind,
            ..
        } if *kind != InvokeKind::Super && *kind != InvokeKind::Custom => {
            let mut ops = Vec::new();
            if let Some(r) = recv {
                ops.push(operand(r).ok_or("receiver is no capture or parameter")?);
            }
            for a in args {
                ops.push(operand(a).ok_or("argument is no capture or parameter")?);
            }
            Ok((*t, false, ops, *kind))
        }
        ExprKind::New {
            ctor: Some(t),
            args,
            outer: None,
            body: None,
            ..
        } => {
            let mut ops = Vec::new();
            for a in args {
                ops.push(operand(a).ok_or("argument is no capture or parameter")?);
            }
            Ok((*t, true, ops, InvokeKind::Direct))
        }
        _ => Err("method does not call one method"),
    }
}

/// `e` without casts, boxing (`Integer.valueOf(x)`) and unboxing (`x.intValue()`).
fn unwrap<'a>(e: &'a Expr, facts: &UnitFacts<'_>) -> &'a Expr {
    let known = facts.plan.known();
    let mut cur = e;
    for _ in 0..8 {
        cur = walk::strip_casts(cur);
        match &cur.kind {
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(m),
                args,
                ..
            } if args.len() == 1
                && util::method_name(facts, *m) == Some("valueOf")
                && util::method_class(facts, *m).is_some_and(|c| known.unbox(c).is_some()) =>
            {
                if let Some(a) = args.first() {
                    cur = a;
                }
            }
            ExprKind::Call {
                recv: Some(r),
                target: InvokeTarget::Method(m),
                args,
                ..
            } if args.is_empty()
                && util::method_class(facts, *m).is_some_and(|c| known.unbox(c).is_some())
                && util::method_name(facts, *m).is_some_and(|n| n.ends_with("Value")) =>
            {
                cur = r;
            }
            _ => return cur,
        }
    }
    cur
}

// ---------------------------------------------------------------------------------------
// Rewriting

/// The rewrite of one method body.
struct Cx<'a, 'p> {
    facts: &'a UnitFacts<'p>,
    sites: &'a Sites,
    impls: &'a BTreeMap<MethodId, MethodAst>,
    class: TypeId,
    owner: Option<MethodId>,
    is_static: bool,
    ret: JType,
    done: &'a mut Done,
    log: &'a mut Log,
    finals: Vec<bool>,
    /// The next label number free in the method: an inlined body's labels start there.
    next_label: u32,
    /// The variable the statement before the one being rewritten checks for null
    /// (`Objects.requireNonNull(x);`, `x.getClass();`), when the statement being rewritten
    /// keeps its value: it is not null there.
    checked: Option<LocalId>,
    /// Whether a bound method reference over such a checked variable was built: the check
    /// right before a statement that first evaluates it is then absorbed.
    absorb: bool,
}

impl Cx<'_, '_> {
    fn stmts(&mut self, stmts: &mut [Stmt], locals: &mut Vec<LocalDecl>, depth: usize) {
        if depth > walk::WALK_DEPTH {
            return;
        }
        // A nested list sees only the checks of its own statements.
        let saved = self.checked.take();
        let mut prev: Option<LocalId> = None;
        for s in stmts.iter_mut() {
            self.checked = prev.filter(|x| {
                self.finals.get(x.index()).copied().unwrap_or(false) || !writes_local(s, *x)
            });
            prev = super::inner::null_check_of(s, self.facts);
            self.stmt(s, locals, depth + 1);
        }
        self.checked = saved;
    }

    fn stmt(&mut self, s: &mut Stmt, locals: &mut Vec<LocalDecl>, depth: usize) {
        if depth > walk::WALK_DEPTH {
            return;
        }
        match s {
            Stmt::Return(Some(e)) => {
                let ret = Slot::declared(self.ret.clone());
                self.expr(e, Some(&ret), locals, depth + 1);
            }
            Stmt::Declare {
                local,
                init: Some(e),
            } => {
                let t = locals
                    .get(local.index())
                    .map(|d| Slot::declared(d.ty.clone()));
                self.expr(e, t.as_ref(), locals, depth + 1);
            }
            Stmt::CtorCall {
                ctor, args, outer, ..
            } => {
                if let Some(o) = outer {
                    self.expr(o, None, locals, depth + 1);
                }
                let slots = ctor
                    .map(|c| self.argument_slots(c, None, args))
                    .unwrap_or_default();
                for (i, a) in args.iter_mut().enumerate() {
                    self.expr(a, slots.get(i), locals, depth + 1);
                }
            }
            _ => {
                walk::stmt_parts_mut(s, &mut |p| match p {
                    walk::PartMut::Expr(e) => self.expr(e, None, locals, depth + 1),
                    walk::PartMut::Stmts(list) => self.stmts(list, locals, depth + 1),
                    walk::PartMut::Stmt(inner) => self.stmt(inner, locals, depth + 1),
                });
            }
        }
    }

    /// The parameter types of `m`'s descriptor, as slots for its arguments.
    fn param_slots(&self, m: MethodId) -> Vec<JType> {
        let symbols = self.facts.symbols();
        util::param_types(self.facts, m)
            .iter()
            .map(|t| {
                dexrs_types::Type::of_descriptor(symbols, *t)
                    .and_then(|x| crate::type_to_jtype(&x, self.facts.sigs))
                    .unwrap_or(JType::Null)
            })
            .collect()
    }

    /// The slots of the arguments `args` of a call of `m` on `recv`: the descriptor's types,
    /// and whether javac sees each with type arguments ([`Slot::generic`]).
    fn argument_slots(&self, m: MethodId, recv: Option<&Expr>, args: &[Expr]) -> Vec<Slot> {
        let sig = self.facts.sigs.method(m).filter(|g| g.from_signature);
        // Whether `t` sees class `declaring` with type arguments.
        let sees = |t: &JType, declaring: TypeId| {
            crate::jtype_to_type(t)
                .and_then(|t| self.facts.sigs.as_super(&t, declaring))
                .is_some()
        };
        self.param_slots(m)
            .into_iter()
            .enumerate()
            .map(|(i, ty)| {
                let param = sig.and_then(|g| Some((g, g.params.get(i)?)));
                let generic = param.is_some_and(|(g, p)| {
                    if !has_args(p) {
                        return false;
                    }
                    // Through a raw receiver every parameter is erased (JLS §4.8).
                    if let Some(r) = recv {
                        let class_generic = self
                            .facts
                            .sigs
                            .class(g.declaring)
                            .is_some_and(|c| !c.type_params.is_empty());
                        if class_generic
                            && !matches!(r.kind, ExprKind::This | ExprKind::Super)
                            && !sees(&r.ty, g.declaring)
                        {
                            return false;
                        }
                    }
                    // A variable of the method that only raw arguments could bind is its bound.
                    let own = dexrs_types::TypeVarOwner::Method(m);
                    if !mentions(p, own) {
                        return true;
                    }
                    let mut raw = false;
                    let mut typed = false;
                    for (j, (q, a)) in g.params.iter().zip(args).enumerate() {
                        let dexrs_types::Type::Class { ty, args: qa } = q else {
                            typed |= j != i && mentions(q, own);
                            continue;
                        };
                        if j == i || qa.is_empty() || !mentions(q, own) {
                            continue;
                        }
                        if sees(&a.ty, *ty) || self.site_spec(a).is_some() {
                            typed = true;
                        } else {
                            raw = true;
                        }
                    }
                    typed || !raw
                });
                Slot { ty, generic }
            })
            .collect()
    }

    fn expr(
        &mut self,
        e: &mut Expr,
        slot: Option<&Slot>,
        locals: &mut Vec<LocalDecl>,
        depth: usize,
    ) {
        if depth > walk::WALK_DEPTH {
            return;
        }
        if let Some(spec) = self.site_spec(e) {
            if let Some(new) = self.build(e, &spec, slot, locals) {
                walk::replace_expr(e, new);
                self.done.sites += 1;
                // The new lambda's body may hold further sites.
                self.expr_children(e, locals, depth + 1);
                return;
            }
        }
        self.expr_children(e, locals, depth);
    }

    fn expr_children(&mut self, e: &mut Expr, locals: &mut Vec<LocalDecl>, depth: usize) {
        let call_slots = match &e.kind {
            ExprKind::Call {
                target: InvokeTarget::Method(m),
                recv,
                args,
                ..
            } => self.argument_slots(*m, recv.as_deref(), args),
            ExprKind::New {
                ctor: Some(m),
                args,
                ..
            } => self.argument_slots(*m, None, args),
            _ => Vec::new(),
        };
        match &mut e.kind {
            ExprKind::Call { recv, args, .. } => {
                if let Some(r) = recv {
                    self.expr(r, None, locals, depth + 1);
                }
                for (i, a) in args.iter_mut().enumerate() {
                    self.expr(a, call_slots.get(i), locals, depth + 1);
                }
            }
            ExprKind::New { outer, args, .. } => {
                if let Some(o) = outer {
                    self.expr(o, None, locals, depth + 1);
                }
                for (i, a) in args.iter_mut().enumerate() {
                    self.expr(a, call_slots.get(i), locals, depth + 1);
                }
            }
            ExprKind::Assign { target, value, .. } => {
                let mut t = Slot::declared(target.ty.clone());
                if let ExprKind::Field { field, .. } = &target.kind {
                    t.generic |= self
                        .facts
                        .sigs
                        .field(*field)
                        .is_some_and(|f| has_args(&f.ty));
                }
                self.expr(target, None, locals, depth + 1);
                self.expr(value, Some(&t), locals, depth + 1);
            }
            ExprKind::Cast { ty, e: x } => {
                let t = Slot::declared(ty.clone());
                self.expr(x, Some(&t), locals, depth + 1);
            }
            ExprKind::Lambda { body, .. } => match body {
                LambdaBody::Expr(x) => self.expr(x, None, locals, depth + 1),
                LambdaBody::Block(stmts) => {
                    // A return inside a lambda has no known slot.
                    let saved = std::mem::replace(&mut self.ret, JType::Null);
                    self.stmts(stmts, locals, depth + 1);
                    self.ret = saved;
                }
            },
            _ => {
                walk::expr_parts_mut(e, &mut |p| match p {
                    walk::PartMut::Expr(x) => self.expr(x, None, locals, depth + 1),
                    walk::PartMut::Stmts(list) => self.stmts(list, locals, depth + 1),
                    walk::PartMut::Stmt(s) => self.stmt(s, locals, depth + 1),
                });
            }
        }
    }

    /// The spec of the site `e` is (through casts to the interface or its markers), with
    /// the site itself.
    fn site_spec(&self, e: &Expr) -> Option<Spec> {
        let inner = walk::strip_casts(e);
        let spec = match &inner.kind {
            ExprKind::CallSite { site, .. }
            | ExprKind::Call {
                target: InvokeTarget::CallSite(site),
                ..
            } => self.sites.call_sites.get(site)?,
            ExprKind::New {
                ctor: Some(c),
                body: None,
                outer: None,
                ty,
                args,
            } => {
                let cs = self.sites.classes.get(&ty.class_id()?)?;
                let object_ctor = cs.ctor.is_none()
                    && util::method_class(self.facts, *c) == Some(self.facts.program.object_type());
                if cs.ctor != Some(*c) && !object_ctor {
                    return None;
                }
                cs.spec(args)?
            }
            _ => return None,
        };
        // Casts around the site must be to the interface or a marker.
        let mut cur = e;
        while let ExprKind::Cast { ty, e: x } = &cur.kind {
            let ok = ty
                .class_id()
                .is_some_and(|t| t == spec.iface || spec.extra.contains(&t))
                || matches!(ty, JType::Intersection(_));
            if !ok {
                return None;
            }
            cur = x;
        }
        Some(spec.clone())
    }

    /// The lambda or method reference for site `e`, or `None` (logged) when a condition
    /// fails at the site.
    fn build(
        &mut self,
        e: &Expr,
        spec: &Spec,
        slot: Option<&Slot>,
        locals: &mut Vec<LocalDecl>,
    ) -> Option<Expr> {
        let inner = walk::strip_casts(e);
        let args: &[Expr] = match &inner.kind {
            ExprKind::CallSite { args, .. }
            | ExprKind::Call { args, .. }
            | ExprKind::New { args, .. } => args,
            _ => return None,
        };
        let origin = lambda_origin(inner, spec);
        let subject = self
            .owner
            .map_or(MemberKey::Class(ClassId(0)), MemberKey::Method);
        // The type the lambda gets, and whether it needs a cast.
        let slot_ok = slot.is_some_and(|s| s.ty.class_id() == Some(spec.iface));
        // Whether javac sees the interface without type arguments there.
        let erased_slot = !(slot_ok && slot.is_some_and(|s| s.generic));
        let iface_ty = match (slot, &spec.iface_ty) {
            (Some(s), _) if slot_ok => s.ty.clone(),
            _ if inner.ty.class_id() == Some(spec.iface) => inner.ty.clone(),
            (_, Some(t)) => t.clone(),
            _ => JType::class(spec.iface),
        };
        let generic = self
            .facts
            .sigs
            .class(spec.iface)
            .is_some_and(|g| !g.type_params.is_empty())
            || self
                .facts
                .program
                .class_decl(spec.iface)
                .is_some_and(|d| d.signature.is_some());
        let raw = matches!(&iface_ty, JType::Class { args, .. } if args.is_empty());
        if !slot_ok && spec.extra.is_empty() && generic && raw {
            self.log.skipped(
                Lambdas::NAME,
                subject,
                "no target type for a generic interface",
            );
            return None;
        }
        // The parameter types javac gives the lambda, where they are the erased ones.
        let erased: Option<Vec<JType>> = spec
            .sam
            .filter(|_| raw && erased_slot && !self.kotlin_unit())
            .and_then(|p| self.erased_params(p));
        let erased = erased.as_deref();
        let value = |p: usize| -> Option<&Expr> { args.get(p) };
        let captured_ok = |e: &Expr, finals: &[bool]| -> bool {
            match &e.kind {
                ExprKind::Local(l) => finals.get(l.index()).copied().unwrap_or(true),
                ExprKind::Lit(_) => true,
                _ => false,
            }
        };
        let mut what = match spec.target {
            Target::Inline { .. } | Target::Body { .. } => "lambda",
            Target::Ref { .. } => "method reference",
        };
        let new = match &spec.target {
            Target::Ref {
                qualifier: Qual::Bound(p),
                method,
                kind,
            } => {
                // `x::m` evaluates `x` and throws NullPointerException at the creation when
                // it is null (JLS §15.13.3), where the lambda class only stored it: the
                // reference prints only over a receiver known not to be null, and the
                // lambda making the call over any other effectively final variable.
                let v = value(*p)?;
                let narrow = erased.is_some_and(|ps| self.narrows(&self.param_slots(*method), ps));
                match self.receiver(v) {
                    Receiver::NonNull if !narrow || !matches!(v.kind, ExprKind::This) => {
                        method_ref(JRefQualifier::Expr(Box::new(v.clone())), *method, &iface_ty)
                    }
                    // A variable assigned again later is no capture of a lambda.
                    Receiver::Checked if !narrow || !captured_ok(v, &self.finals) => {
                        self.absorb = true;
                        method_ref(JRefQualifier::Expr(Box::new(v.clone())), *method, &iface_ty)
                    }
                    Receiver::NonNull | Receiver::Checked | Receiver::Final => {
                        let Some(l) = self.call_lambda(
                            Callee::Bound(v),
                            *method,
                            *kind,
                            &iface_ty,
                            origin,
                            erased,
                            &spec.casts,
                            locals,
                        ) else {
                            self.log.skipped(
                                Lambdas::NAME,
                                subject,
                                "a type of the referenced method is unknown",
                            );
                            return None;
                        };
                        what = if narrow {
                            "lambda (the interface's method is erased)"
                        } else {
                            "lambda (the bound receiver may be null)"
                        };
                        l
                    }
                    Receiver::Other => {
                        self.log.skipped(
                            Lambdas::NAME,
                            subject,
                            "bound receiver may be null and is no final variable",
                        );
                        return None;
                    }
                }
            }
            Target::Ref {
                qualifier: qualifier @ (Qual::Type(t) | Qual::New(t)),
                method,
                kind,
            } => {
                let callee = match qualifier {
                    Qual::New(_) => Callee::New(*t),
                    _ if util::method_access(self.facts, *method)
                        .map_or(*kind == InvokeKind::Static, AccessFlags::is_static) =>
                    {
                        Callee::Static
                    }
                    _ => Callee::Unbound(*t),
                };
                let mut slots = self.param_slots(*method);
                if let Callee::Unbound(t) = callee {
                    slots.insert(0, JType::class(t));
                }
                let lambda = if erased.is_some_and(|ps| self.narrows(&slots, ps)) {
                    self.call_lambda(
                        callee,
                        *method,
                        *kind,
                        &iface_ty,
                        origin,
                        erased,
                        &spec.casts,
                        locals,
                    )
                } else {
                    None
                };
                match lambda {
                    Some(l) => {
                        what = "lambda (the interface's method is erased)";
                        l
                    }
                    None => method_ref(JRefQualifier::Type(JType::class(*t)), *method, &iface_ty),
                }
            }
            Target::Inline {
                imp,
                receiver,
                captured,
            } => {
                let m = self.impls.get(imp)?;
                if let Some(r) = receiver {
                    let ok = matches!(value(*r).map(|x| &x.kind), Some(ExprKind::This))
                        && !self.is_static
                        && util::method_class(self.facts, *imp) == Some(self.class);
                    if !ok {
                        self.log
                            .skipped(Lambdas::NAME, subject, "receiver is not this");
                        return None;
                    }
                }
                let mut vals = Vec::new();
                for p in captured {
                    let v = value(*p)?;
                    if !captured_ok(v, &self.finals) {
                        self.log.skipped(
                            Lambdas::NAME,
                            subject,
                            "captured value is not a final variable",
                        );
                        return None;
                    }
                    vals.push(v.clone());
                }
                let (mut params, mut body, remap, labels) =
                    import(m, &vals, locals, self.next_label)?;
                if let Some(ps) = erased {
                    self.cast_params(&mut params, &mut body, ps, m.ret.is_void(), locals);
                }
                self.next_label = self.next_label.saturating_add(labels);
                for (cid, map) in remap {
                    self.done.remap.push((cid, map));
                }
                self.done.inlined.push((*imp, self.owner));
                Expr::synth(
                    ExprKind::Lambda {
                        params,
                        typed_params: false,
                        body,
                        origin,
                    },
                    iface_ty.clone(),
                )
            }
            Target::Body { sam, imp } => {
                // The cleaned body reads no capture: the creation's arguments are dropped,
                // which only a pure value allows.
                if !args
                    .iter()
                    .all(|a| util::is_pure_value(self.facts.plan.known(), a))
                {
                    self.log.skipped(
                        Lambdas::NAME,
                        subject,
                        "a captured value the cleaned lambda drops has effects",
                    );
                    return None;
                }
                let m = self.impls.get(sam)?;
                let (params, body, remap, labels) = import(m, &[], locals, self.next_label)?;
                self.next_label = self.next_label.saturating_add(labels);
                for (cid, map) in remap {
                    self.done.remap.push((cid, map));
                }
                if let Some(imp) = imp {
                    self.done.inlined.push((*imp, self.owner));
                }
                what = "lambda (a cleaned lambda class)";
                Expr::synth(
                    ExprKind::Lambda {
                        params,
                        typed_params: false,
                        body,
                        origin,
                    },
                    iface_ty.clone(),
                )
            }
        };
        if let Some(c) = spec.class {
            self.done.classes.push((c, self.owner));
            self.done.forwarders.extend(spec.forwarders.iter().copied());
        }
        self.log.fired(Lambdas::NAME, subject, what);
        // The cast the context needs.
        let cast_ty = if spec.extra.is_empty() {
            (!slot_ok).then(|| iface_ty.clone())
        } else {
            let mut parts = vec![iface_ty.clone()];
            parts.extend(spec.extra.iter().map(|t| JType::class(*t)));
            Some(JType::Intersection(parts))
        };
        Some(match cast_ty {
            Some(t) => Expr::synth(
                ExprKind::Cast {
                    ty: t.clone(),
                    e: Box::new(new),
                },
                t,
            ),
            None => new,
        })
    }
}

/// The place a lambda is created for.
#[derive(Clone, Debug)]
struct Slot {
    /// Its type (a parameter's is its erasure).
    ty: JType,
    /// Whether javac sees the type with type arguments there, which give the lambda's
    /// parameters their types.
    generic: bool,
}

impl Slot {
    /// The slot of a declaration that prints type `ty`.
    fn declared(ty: JType) -> Self {
        let generic = matches!(&ty, JType::Class { args, .. } if !args.is_empty());
        Self { ty, generic }
    }
}

/// Whether `t` is a class type with type arguments.
fn has_args(t: &dexrs_types::Type) -> bool {
    matches!(t, dexrs_types::Type::Class { args, .. } if !args.is_empty())
}

/// Whether `t` names a type variable of `owner`.
fn mentions(t: &dexrs_types::Type, owner: dexrs_types::TypeVarOwner) -> bool {
    use dexrs_types::{Type, TypeArg};
    match t {
        Type::TypeVar(v) => v.owner == owner,
        Type::Array(c) => mentions(c, owner),
        Type::Class { args, .. } => args.iter().any(|a| match a {
            TypeArg::Type(x) | TypeArg::Wildcard(Some((_, x))) => mentions(x, owner),
            TypeArg::Wildcard(None) => false,
        }),
        _ => false,
    }
}

/// What the receiver of a bound method reference is at the creation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Receiver {
    /// Never `null`: `this`, an enclosing instance, a creation, a literal other than `null`.
    NonNull,
    /// A variable the statement right before checks for null (javac's
    /// `Objects.requireNonNull(x)` before `x::m`).
    Checked,
    /// Another effectively final variable: the lambda making the call reads it.
    Final,
    /// Anything else: reading it in a lambda would move its evaluation.
    Other,
}

impl Cx<'_, '_> {
    /// What the bound receiver `v`, the creation's argument, is.
    fn receiver(&self, v: &Expr) -> Receiver {
        // A cast keeps `null`, and throws where the reference would evaluate it.
        match &walk::strip_casts(v).kind {
            ExprKind::This
            | ExprKind::OuterThis(_)
            | ExprKind::New { .. }
            | ExprKind::NewArray { .. }
            | ExprKind::ArrayLit(_)
            | ExprKind::ClassLit(_)
            | ExprKind::Lambda { .. }
            | ExprKind::MethodRef { .. } => Receiver::NonNull,
            ExprKind::Lit(l) if *l != Literal::Null => Receiver::NonNull,
            ExprKind::Local(l) if self.checked == Some(*l) => Receiver::Checked,
            _ => match &v.kind {
                ExprKind::Local(l) if self.finals.get(l.index()).copied().unwrap_or(true) => {
                    Receiver::Final
                }
                _ => Receiver::Other,
            },
        }
    }

    /// Whether the unit prints as Kotlin, where a lambda's parameters have the types the
    /// Kotlin passes give them.
    fn kotlin_unit(&self) -> bool {
        self.facts
            .plan
            .kotlin()
            .is_some_and(|k| k.is_kotlin_unit(self.facts.unit))
    }

    /// The parameter types of prototype `p`; `None` when one is unknown.
    fn erased_params(&self, p: ProtoId) -> Option<Vec<JType>> {
        let symbols = self.facts.symbols();
        symbols
            .get_proto(p)?
            .params
            .iter()
            .map(|t| {
                dexrs_types::Type::of_descriptor(symbols, *t)
                    .and_then(|x| crate::type_to_jtype(&x, self.facts.sigs))
            })
            .collect()
    }

    /// The type a value of type `from` (an erased parameter of the interface's method) must be
    /// cast to for a slot of type `to`: `None` when it converts by itself.
    fn narrowing(&self, from: &JType, to: &JType) -> Option<JType> {
        if !from.is_reference() || matches!(to, JType::Null) {
            return None;
        }
        let object = self.facts.program.object_type();
        match to {
            // The class or the metafactory casts to the box and unboxes it, as `(int) obj`
            // does (JLS §5.5).
            JType::Prim(p) => {
                let b = JType::class(self.facts.plan.known().box_of(*p)?);
                (*from != b).then(|| to.clone())
            }
            JType::Class { ty, .. } if *ty == object => None,
            _ if from.raw() == to.raw() => None,
            JType::Class { ty, .. }
                if from
                    .class_id()
                    .is_some_and(|f| self.facts.program.is_subtype(f, *ty) == Subtype::Yes) =>
            {
                None
            }
            _ => Some(to.clone()),
        }
    }

    /// Whether some slot of `slots` does not take the interface's parameter `erased` gives it.
    fn narrows(&self, slots: &[JType], erased: &[JType]) -> bool {
        slots.len() == erased.len()
            && slots
                .iter()
                .zip(erased)
                .any(|(to, from)| self.narrowing(from, to).is_some())
    }

    /// Gives each parameter of an inlined lambda the type javac gives it, `erased`, where that
    /// is wider than the type its body uses: a fresh parameter, which the body's first
    /// statements cast into the variable the body reads. A parameter the body does not read
    /// keeps its declaration, which nothing prints.
    fn cast_params(
        &self,
        params: &mut [LocalId],
        body: &mut LambdaBody,
        erased: &[JType],
        void: bool,
        locals: &mut Vec<LocalDecl>,
    ) {
        if params.len() != erased.len() {
            return;
        }
        let mut casts: Vec<Stmt> = Vec::new();
        for (p, from) in params.iter_mut().zip(erased) {
            let Some(to) = locals.get(p.index()).map(|d| d.ty.clone()) else {
                continue;
            };
            let Some(cast) = self.narrowing(from, &to) else {
                continue;
            };
            let old = *p;
            let mut read = false;
            let mut look = |e: &Expr| read |= walk::as_local(e) == Some(old);
            match &*body {
                LambdaBody::Expr(e) => walk::for_each_expr_in(e, &mut look),
                LambdaBody::Block(s) => walk::for_each_expr(s, &mut look),
            };
            let Some(new) = LocalId::from_index(locals.len()).filter(|_| read) else {
                continue;
            };
            locals.push(LocalDecl::var(from.clone()));
            *p = new;
            casts.push(Stmt::Declare {
                local: old,
                init: Some(Expr::synth(
                    ExprKind::Cast {
                        ty: cast.clone(),
                        e: Box::new(Expr::local(new, from.clone())),
                    },
                    cast,
                )),
            });
        }
        if casts.is_empty() {
            return;
        }
        match std::mem::replace(body, LambdaBody::Block(Vec::new())) {
            LambdaBody::Expr(e) if void => casts.push(Stmt::Expr(*e)),
            LambdaBody::Expr(e) => casts.push(Stmt::Return(Some(*e))),
            LambdaBody::Block(s) => casts.extend(s),
        }
        *body = LambdaBody::Block(casts);
    }

    /// The lambda making the call `callee` and `method` name (`method` invoked as `kind`),
    /// `(a..) -> v.method(a..)`: its parameters are typed as `method`'s, or as `erased` says
    /// with a cast where `method` takes less or `casts`, what the lambda class or the
    /// metafactory checks, names a type, and added to `locals`; `None` when a type is unknown.
    #[allow(
        clippy::too_many_arguments,
        reason = "the parts of a method reference, known apart at its one use"
    )]
    fn call_lambda(
        &self,
        callee: Callee<'_>,
        method: MethodId,
        kind: InvokeKind,
        iface_ty: &JType,
        origin: LambdaOrigin,
        erased: Option<&[JType]>,
        casts: &[Option<TypeId>],
        locals: &mut Vec<LocalDecl>,
    ) -> Option<Expr> {
        let mut types = self.param_slots(method);
        if types.iter().any(|t| matches!(t, JType::Null)) {
            return None;
        }
        if let Callee::Unbound(t) = callee {
            types.insert(0, JType::class(t));
        }
        let erased = erased.filter(|e| e.len() == types.len());
        let symbols = self.facts.symbols();
        let ret_id = util::return_type(self.facts, method)?;
        let ret = if symbols.prim(ret_id) == Some(Prim::Void) {
            JType::VOID
        } else {
            dexrs_types::Type::of_descriptor(symbols, ret_id)
                .and_then(|t| crate::type_to_jtype(&t, self.facts.sigs))?
        };
        let mut params = Vec::with_capacity(types.len());
        let mut args = Vec::with_capacity(types.len());
        for (i, to) in types.into_iter().enumerate() {
            let from = erased.and_then(|e| e.get(i)).unwrap_or(&to).clone();
            let id = LocalId::from_index(locals.len())?;
            locals.push(LocalDecl::var(from.clone()));
            params.push(id);
            let read = Expr::local(id, from.clone());
            let checked = || {
                let c = erased.and(casts.get(i).copied().flatten())?;
                let c = dexrs_types::Type::of_descriptor(symbols, c)
                    .and_then(|t| crate::type_to_jtype(&t, self.facts.sigs))?;
                self.narrowing(&from, &c).filter(|_| to.is_reference())
            };
            args.push(match self.narrowing(&from, &to).or_else(checked) {
                Some(t) => Expr::synth(
                    ExprKind::Cast {
                        ty: t.clone(),
                        e: Box::new(read),
                    },
                    t,
                ),
                None => read,
            });
        }
        let (kind, ty) = match callee {
            Callee::New(t) => (
                ExprKind::New {
                    outer: None,
                    ty: JType::class(t),
                    ctor: Some(method),
                    args,
                    body: None,
                },
                JType::class(t),
            ),
            Callee::Static | Callee::Bound(_) | Callee::Unbound(_) => {
                let recv = match callee {
                    Callee::Bound(v) => Some(Box::new(v.clone())),
                    Callee::Unbound(_) => Some(Box::new(args.remove(0))),
                    _ => None,
                };
                (
                    ExprKind::Call {
                        recv,
                        target: InvokeTarget::Method(method),
                        kind,
                        type_args: Vec::new(),
                        args,
                    },
                    ret,
                )
            }
        };
        Some(Expr::synth(
            ExprKind::Lambda {
                params,
                typed_params: false,
                body: LambdaBody::Expr(Box::new(Expr::synth(kind, ty))),
                origin,
            },
            iface_ty.clone(),
        ))
    }
}

/// What a method reference printed as a lambda calls its method on.
#[derive(Clone, Copy, Debug)]
enum Callee<'e> {
    /// Nothing: a static method.
    Static,
    /// The captured receiver.
    Bound(&'e Expr),
    /// The lambda's first parameter, of this class.
    Unbound(TypeId),
    /// A constructor of this class.
    New(TypeId),
}

/// The fold record of a lambda built for the creation `site` (`docs/KOTLIN.md` §8, read by
/// the verifier and the Kotlin passes; Java output does not read it): the `invokedynamic`
/// call site, else the d8 lambda class with the forwarder its creation goes through, else
/// the implementation method.
fn lambda_origin(site: &Expr, spec: &Spec) -> LambdaOrigin {
    if let ExprKind::CallSite { site, .. } = &site.kind {
        return LambdaOrigin::InvokeCustom(*site);
    }
    if let Some(class) = spec.class {
        return LambdaOrigin::D8Class {
            class,
            forwarder: spec.forwarders.first().copied(),
        };
    }
    match spec.target {
        Target::Inline { imp, .. }
        | Target::Body { imp: Some(imp), .. }
        | Target::Ref { method: imp, .. } => LambdaOrigin::Impl(imp),
        Target::Body { sam, imp: None } => LambdaOrigin::Impl(sam),
    }
}

/// The method reference `q::method`, of type `iface_ty`.
fn method_ref(q: JRefQualifier, method: MethodId, iface_ty: &JType) -> Expr {
    Expr::synth(
        ExprKind::MethodRef {
            qualifier: q,
            method: Some(method),
            type_args: Vec::new(),
        },
        iface_ty.clone(),
    )
}

/// Whether statement `s` declares or assigns `x` (a walk too deep counts as writing).
fn writes_local(s: &Stmt, x: LocalId) -> bool {
    let mut declared = false;
    let mut assigned = false;
    let w = walk::for_each_node(
        std::slice::from_ref(s),
        &mut |st| {
            if let Stmt::Declare { local, .. } = st {
                declared |= *local == x;
            }
        },
        &mut |e| {
            let target = match &e.kind {
                ExprKind::Assign { target, .. } => Some(target),
                ExprKind::Unary { op, e: t } if op.is_increment() => Some(t),
                _ => None,
            };
            assigned |= target.and_then(|t| walk::as_local(t)) == Some(x);
        },
    );
    declared || assigned || w.truncated
}

/// Removes `Objects.requireNonNull(x);` (or `x.getClass();`) where it stands right before a
/// statement whose first evaluation is the method reference `x::m`, which checks `x` at the
/// same point (JLS §15.13.3), in one walk.
fn absorb_ref_checks(stmts: &mut Vec<Stmt>, facts: &UnitFacts<'_>) {
    walk::rewrite_stmt_lists(stmts, |list| {
        let drop: Vec<bool> = (0..list.len())
            .map(|i| {
                list.get(i)
                    .and_then(|s| super::inner::null_check_of(s, facts))
                    .is_some_and(|x| list.get(i + 1).is_some_and(|s| starts_with_ref(s, x)))
            })
            .collect();
        if !drop.contains(&true) {
            return false;
        }
        let mut k = 0;
        list.retain(|_| {
            let keep = !drop.get(k).copied().unwrap_or(false);
            k += 1;
            keep
        });
        true
    });
}

/// Whether the first thing statement `s` evaluates is the method reference `x::m`.
pub(crate) fn starts_with_ref(s: &Stmt, x: LocalId) -> bool {
    let (Stmt::Return(Some(e)) | Stmt::Expr(e) | Stmt::Declare { init: Some(e), .. }) = s else {
        return false;
    };
    let e = match &e.kind {
        ExprKind::Assign {
            target,
            value,
            op: None,
        } if walk::as_local(target).is_some() => value,
        _ => e,
    };
    matches!(
        &walk::strip_casts(e).kind,
        ExprKind::MethodRef { qualifier: JRefQualifier::Expr(q), .. } if walk::as_local(q) == Some(x)
    )
}

/// Imports implementation method `m` into a table: its locals other than the leading
/// captured parameters are appended (parameters become variables), its body is renumbered,
/// and the captured parameters read `vals`. Returns the lambda's parameters, its body, and
/// for each class placed inside the body the renumbering of its captured entries.
#[allow(clippy::type_complexity, reason = "the results of one import")]
fn import(
    m: &MethodAst,
    vals: &[Expr],
    locals: &mut Vec<LocalDecl>,
    label_base: u32,
) -> Option<(
    Vec<LocalId>,
    LambdaBody,
    Vec<(ClassId, BTreeMap<LocalId, LocalId>)>,
    u32,
)> {
    let params: Vec<LocalId> = util::param_locals(m);
    let (cap_params, lambda_params) = params.split_at(vals.len().min(params.len()));
    if cap_params.len() != vals.len() {
        return None;
    }
    // Placeholders for the captured parameters, beyond any real id.
    let mut map: BTreeMap<LocalId, LocalId> = BTreeMap::new();
    let mut placeholders: BTreeMap<LocalId, Expr> = BTreeMap::new();
    for (i, (p, v)) in cap_params.iter().zip(vals).enumerate() {
        let ph = LocalId(u32::MAX - u32::try_from(i).ok()?);
        map.insert(*p, ph);
        placeholders.insert(ph, v.clone());
    }
    for (j, d) in m.body.locals.iter().enumerate() {
        let id = LocalId::from_index(j)?;
        if map.contains_key(&id) {
            continue;
        }
        let new = LocalId::from_index(locals.len())?;
        let mut d = d.clone();
        if d.role == LocalRole::Param {
            d.role = LocalRole::Var;
        }
        // Its values index the implementation method's IR (`docs/PLUGINS.md` §4.3), unless
        // an earlier import brought it into that method from another one.
        if d.origin.is_none() {
            d.origin = Some(m.id);
        }
        locals.push(d);
        map.insert(id, new);
    }
    let mut stmts = m.body.stmts.clone();
    // The body's labels move past the enclosing method's.
    let labels = util::next_label(&stmts);
    if !util::renumber(&mut stmts, &map, label_base)
        || !util::subst_locals(&mut stmts, &placeholders)
    {
        return None;
    }
    let new_params: Vec<LocalId> = lambda_params
        .iter()
        .filter_map(|p| map.get(p).copied())
        .collect();
    // Classes placed inside: their captured entries follow the renumbering.
    let mut placed = Vec::new();
    walk::for_each_stmt(&stmts, &mut |s| {
        if let Stmt::LocalClass(c) = s {
            placed.push(*c);
        }
    });
    walk::for_each_expr(&stmts, &mut |e| {
        if let ExprKind::New { body: Some(c), .. } = &e.kind {
            placed.push(*c);
        }
    });
    let mut remap = Vec::new();
    for c in placed {
        let mut cmap: BTreeMap<LocalId, LocalId> = BTreeMap::new();
        for (old, new) in &map {
            if new.0 < u32::MAX - 1024 {
                cmap.insert(*old, *new);
            } else if let Some(ExprKind::Local(l)) = placeholders.get(new).map(|e| &e.kind) {
                cmap.insert(*old, *l);
            }
        }
        remap.push((c, cmap));
    }
    let body = util::lambda_body_of(stmts, m.ret.is_void());
    Some((new_params, body, remap, labels))
}

/// Hides what the rewrite folded and renumbers the captures of moved classes; returns
/// whether it hid something. A lambda class is hidden once every one of its `expected`
/// creations was folded.
fn apply_done(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    done: &Done,
    expected: &BTreeMap<ClassId, usize>,
    log: &mut Log,
) -> bool {
    let mut changed = false;
    for (c, map) in &done.remap {
        if let Some(k) = unit.class_mut(*c) {
            for m in &mut k.members {
                if let MemberAst::Method(x) = m {
                    for d in &mut x.body.locals {
                        if let LocalRole::Captured(l) = &mut d.role {
                            if let Some(n) = map.get(l) {
                                *l = *n;
                            }
                        }
                    }
                }
            }
        }
    }
    for (imp, by) in &done.inlined {
        let reason = match by {
            Some(m) => HiddenReason::absorbed(HideKind::Lambda, MemberKey::Method(*m)),
            None => HiddenReason::new(HideKind::Lambda),
        };
        if hide::hide(unit, MemberKey::Method(*imp), reason) {
            changed = true;
            log.fired(
                Lambdas::NAME,
                MemberKey::Method(*imp),
                "implementation method hidden",
            );
        }
    }
    let mut folded: BTreeMap<ClassId, usize> = BTreeMap::new();
    for (c, _) in &done.classes {
        *folded.entry(*c).or_default() += 1;
    }
    for (c, by) in &done.classes {
        if folded.get(c) < expected.get(c) {
            continue;
        }
        let reason = match by {
            Some(m) => HiddenReason::absorbed(HideKind::Lambda, MemberKey::Method(*m)),
            None => HiddenReason::new(HideKind::Lambda),
        };
        if hide::hide(unit, MemberKey::Class(*c), reason) {
            changed = true;
            log.fired(Lambdas::NAME, MemberKey::Class(*c), "lambda class hidden");
        }
    }
    if done.forwarders.is_empty() {
        return changed;
    }
    let refs = crate::printed_refs(unit, facts.symbols());
    if refs.truncated {
        return changed;
    }
    for f in &done.forwarders {
        let key = MemberKey::Method(*f);
        if refs.methods.contains(f) || !facts.all_refs_in_unit(RefKey::Method(*f)) {
            continue;
        }
        if hide::hide(unit, key, HiddenReason::new(HideKind::Lambda)) {
            changed = true;
            log.fired(Lambdas::NAME, key, "forwarder hidden");
        }
    }
    changed
}
