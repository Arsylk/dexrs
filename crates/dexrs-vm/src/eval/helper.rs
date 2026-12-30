//! The evaluator's JVM-helper calls (`docs/DEOBF.md` §3.4): the members whose home is the
//! helper, and the members of the JDK objects it holds as descriptions.
//!
//! A call goes to the helper ([`StageCx::jdk`](dexrs_plugin::StageCx), set on the evaluator
//! with [`Evaluator::set_jdk`]) when its row's home is the helper, when its receiver is a JDK
//! object of the helper ([`Obj::Recipe`]: a `Cipher`, `Mac`, `MessageDigest` of a non-SHA-2
//! algorithm, key or parameter spec, `BigInteger`, `BigDecimal`, `RoundingMode`), or when the
//! row's Rust emulation refuses with [`Reason::HelperAbsent`] (non-ASCII parsing and case
//! conversion, a regex `split`, a non-SHA-2 digest): what Rust evaluates never reaches the
//! helper, so with the helper absent every answer Rust gives is unchanged, and with it present
//! the same.
//!
//! A request carries the member, the receiver and the arguments in the value form; a JDK object
//! crosses as its recipe (the steps that built it, each of which the helper answered). The
//! reply decides:
//!
//! - a value is imported into the heap (a JDK object again as its recipe);
//! - `void` on a JDK object appends the step to the object's recipe in place, so that every
//!   alias sees it (`cipher.init(..)`); a value-producing call that resets the object's input
//!   (`Mac.doFinal`, `MessageDigest.digest`) drops its `update` steps;
//! - a refusal is [`Reason::HelperRefused`], the member's exception [`Reason::Throws`] (never
//!   read as "the original throws", §3.1);
//! - an infrastructure failure ([`JdkFailure`]) is kept on the evaluator
//!   ([`Evaluator::jdk_failure`]) and refuses with [`Reason::HelperFailure`]: the stage then
//!   returns `StageOutcome::Fatal` with it.
//!
//! A constructor of a helper class (`new SecretKeySpec(key, "AES")`) is a request without a
//! receiver whose reply, the object's canonical recipe, replaces the `new-instance` object in
//! place.
//!
//! Fuel (§1.5, §3.3): every call charges [`JdkRequest::fuel`] of its request and reply, the
//! request's part before it is sent and the reply's after; the helper's per-run reply cache
//! changes no charge, a hit costing what the miss cost. That charge counts a recipe's steps
//! and their arguments, so a call on an object built by many scalar steps (`update(B)V` in a
//! loop) costs what sending and replaying them costs. A request holds at most
//! [`JdkRequest::MAX_RECIPE_STEPS`] steps, and an object's recipe never grows past it; each
//! appended step counts against the heap's bound.
//!
//! `java.lang.Math`'s transcendental methods may differ from `StrictMath` by one ulp on the
//! host JVM and, if §3.6 P15 holds, on ART: they fold only once P15 is confirmed
//! ([`P15_CONFIRMED`]), and then only when the evaluation they feed gives the same result for
//! `StrictMath`'s value s and for `Math.nextDown(s)` and `Math.nextUp(s)` (three evaluations
//! of the root call, [`Evaluator::call`]); until then they refuse with [`Reason::Platform`].
//! A sandbox run is no proof of what ART computes: it takes `StrictMath`'s value
//! ([`Evaluator::session_member`]).

use std::rc::Rc;

use dexrs_plugin::{BuildStep, JdkFailure, JdkOracle, JdkReply, JdkRequest, MemberRef, WireValue};

use super::Evaluator;
use crate::jdk::{self, Home, JdkMember};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{EvalValue, Obj, ObjId, is_reference};

/// Whether §3.6 P15 is confirmed: every release from `min-sdk` on returns, for each
/// `java.lang.Math` transcendental method, `StrictMath`'s result or one of its two
/// neighbours. Not confirmed (the row's fallback): such a call is refused.
pub const P15_CONFIRMED: bool = false;

/// The `java.lang.Math` methods §3.4 calls transcendental, with the `StrictMath` method of the
/// same name and descriptor that gives the reference value.
pub const MATH_TRANSCENDENTALS: [(&str, &str); 18] = [
    ("sin", "(D)D"),
    ("cos", "(D)D"),
    ("tan", "(D)D"),
    ("asin", "(D)D"),
    ("acos", "(D)D"),
    ("atan", "(D)D"),
    ("atan2", "(DD)D"),
    ("exp", "(D)D"),
    ("log", "(D)D"),
    ("log10", "(D)D"),
    ("cbrt", "(D)D"),
    ("sinh", "(D)D"),
    ("cosh", "(D)D"),
    ("tanh", "(D)D"),
    ("expm1", "(D)D"),
    ("log1p", "(D)D"),
    ("hypot", "(DD)D"),
    // `pow` with arguments whose exact result Rust does not represent (§3.2).
    ("pow", "(DD)D"),
];

/// The classes whose objects the evaluator holds as recipes and whose constructors the helper
/// answers (`new-instance` of them makes an uninitialised object only with a helper).
pub const HELPER_CONSTRUCTED: [&str; 5] = [
    "Ljavax/crypto/spec/SecretKeySpec;",
    "Ljavax/crypto/spec/IvParameterSpec;",
    "Ljavax/crypto/spec/GCMParameterSpec;",
    "Ljava/math/BigInteger;",
    "Ljava/math/BigDecimal;",
];

/// How a `java.lang.Math` transcendental result is perturbed in one of the three evaluations
/// of §3.4.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Ulp {
    /// `StrictMath`'s value s itself.
    #[default]
    Exact,
    /// `Math.nextDown(s)`.
    Down,
    /// `Math.nextUp(s)`.
    Up,
}

/// The helper state of an evaluator.
#[derive(Default)]
pub(crate) struct HelperState<'a> {
    /// The helper, when the run has one.
    pub jdk: Option<&'a dyn JdkOracle>,
    /// The first infrastructure failure a call met.
    pub failure: Option<JdkFailure>,
    /// Whether `java.lang.Math` transcendentals fold (P15); a test switch over
    /// [`P15_CONFIRMED`].
    pub p15: bool,
    /// The perturbation of the current evaluation.
    pub ulp: Ulp,
    /// The `java.lang.Math` transcendental results the current evaluation used.
    pub transcendentals: u32,
    /// The §3.6 rows a test assumes to hold (`Evaluator::assume_platform`).
    pub assumed: Vec<&'static str>,
    /// The §3.6 rows a test assumes not to hold (`Evaluator::deny_platform`), to check their
    /// fallbacks whatever `platform::ROWS` records.
    pub denied: Vec<&'static str>,
    /// Whether the current evaluation is one of [`Evaluator::call`]'s, which evaluates a
    /// call that used a transcendental result three times; elsewhere (single instructions,
    /// replays, simulations) such a result is refused.
    pub in_root: bool,
}

impl std::fmt::Debug for HelperState<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HelperState")
            .field("jdk", &self.jdk.map(|j| j.identity().to_string()))
            .field("failure", &self.failure)
            .field("p15", &self.p15)
            .finish_non_exhaustive()
    }
}

/// The steps of `Mac` and `MessageDigest` a value-producing call discards from the object's
/// state (its input since the last `init`).
fn resets_input(class: &str, name: &str) -> bool {
    matches!(
        (class, name),
        ("Ljavax/crypto/Mac;", "doFinal") | ("Ljava/security/MessageDigest;", "digest")
    )
}

/// The `Locale` constant field naming a modelled locale tag (§3.5), for its recipe.
fn locale_field(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "" => "ROOT",
        "en" => "ENGLISH",
        "en_US" => "US",
        "en_GB" => "UK",
        "en_CA" => "CANADA",
        _ => return None,
    })
}

/// The recipe of the modelled `Locale` with tag `tag`: a constant, or the constructor with
/// language and country. `None` for the languages whose old and new codes the constructor
/// exchanges differently by Java version.
pub(crate) fn locale_recipe(tag: &str) -> Option<WireValue> {
    const LOCALE: &str = "Ljava/util/Locale;";
    let step = if let Some(field) = locale_field(tag) {
        BuildStep {
            member: MemberRef::new(LOCALE, field, LOCALE),
            args: Vec::new(),
        }
    } else {
        let (language, country) = tag.split_once('_').unwrap_or((tag, ""));
        if !matches!(language.len(), 2 | 3)
            || !language.bytes().all(|b| b.is_ascii_lowercase())
            || !country.bytes().all(|b| b.is_ascii_alphanumeric())
            || matches!(language, "he" | "iw" | "id" | "in" | "yi" | "ji")
        {
            return None;
        }
        let desc = "(Ljava/lang/String;Ljava/lang/String;)V";
        BuildStep {
            member: MemberRef::new(LOCALE, "<init>", desc),
            args: vec![WireValue::string(language), WireValue::string(country)],
        }
    };
    Some(WireValue::Object {
        ty: LOCALE.into(),
        build: vec![step],
    })
}

/// The value of `BigInteger`'s and `BigDecimal`'s constant `name`.
fn number_constant(name: &str) -> Option<i64> {
    match name {
        "ZERO" => Some(0),
        "ONE" => Some(1),
        "TEN" => Some(10),
        _ => None,
    }
}

impl<'a> Evaluator<'a, '_> {
    /// Sets the JVM helper the evaluation calls (`StageCx::jdk`, `docs/DEOBF.md` §3.4);
    /// `None` (the default) refuses every helper call with [`Reason::HelperAbsent`].
    ///
    /// The memo of root calls holds outcomes the previous helper (or its absence) gave: it is
    /// forgotten when the helper changes.
    pub fn set_jdk(&mut self, jdk: Option<&'a dyn JdkOracle>) {
        let same = match (self.helper.jdk, jdk) {
            (None, None) => true,
            (Some(a), Some(b)) => std::ptr::addr_eq(std::ptr::from_ref(a), std::ptr::from_ref(b)),
            _ => false,
        };
        self.helper.jdk = jdk;
        if !same {
            self.clear_memo();
        }
    }

    /// The evaluator with `jdk` as its JVM helper ([`set_jdk`](Self::set_jdk)).
    #[must_use]
    pub fn with_jdk(mut self, jdk: Option<&'a dyn JdkOracle>) -> Self {
        self.set_jdk(jdk);
        self
    }

    /// The JVM helper the evaluation calls, if any.
    #[must_use]
    pub fn jdk(&self) -> Option<&'a dyn JdkOracle> {
        self.helper.jdk
    }

    /// The first infrastructure failure a helper call met (`docs/DEOBF.md` §3.4); the
    /// evaluation that met it refused with [`Reason::HelperFailure`], and the stage returns
    /// `StageOutcome::Fatal` with it. It stays set for the evaluator's life.
    #[must_use]
    pub fn jdk_failure(&self) -> Option<&JdkFailure> {
        self.helper.failure.as_ref()
    }

    /// Whether `v` is a JDK object of the helper.
    pub(crate) fn is_recipe(&self, v: &EvalValue) -> bool {
        matches!(v, EvalValue::Ref(id) if matches!(self.heap.get(*id), Some(Obj::Recipe { .. })))
    }

    /// Runs JDK row `row` over `args` (the receiver first for an instance member): in the
    /// helper (or sandbox Protocol v2 session) when its home is the helper or its receiver is
    /// a helper/remote object, else in Rust, falling back to the helper/session when Rust
    /// refuses with [`Reason::HelperAbsent`].
    pub(crate) fn run_jdk_row(
        &mut self,
        row: &'static JdkMember,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        let instance = row
            .signature()
            .is_some_and(|(params, _)| args.len() == params.len() + 1);
        if row.home == Home::Reflection {
            return self.reflect_row(row, args);
        }
        // The class of a helper object is the one it is held with: neither protocol has a row
        // for `getClass`.
        if row.class == "Ljava/lang/Object;" && row.name == "getClass" {
            return jdk::call(self, row, args);
        }
        let remote_receiver = instance
            && args.first().is_some_and(|a| {
                matches!(a, EvalValue::Ref(id) if matches!(self.heap.get(*id), Some(Obj::Remote { .. })))
            });
        if remote_receiver {
            return self.session_member(row.class, row.name, row.descriptor, args);
        }
        let recipe_receiver = instance && args.first().is_some_and(|a| self.is_recipe(a));
        if row.home == Home::Helper || recipe_receiver {
            if self.has_sandbox_session() && !recipe_receiver {
                return self.session_member(row.class, row.name, row.descriptor, args);
            }
            return self.helper_member(row.class, row.name, row.descriptor, args);
        }
        if matches!(row.home, Home::None(_)) && self.is_sandbox() {
            if let Some(out) = jdk::floats::decimal_member(self, row, args) {
                return out;
            }
        }
        if matches!(row.home, Home::None(_)) && self.has_sandbox_session() {
            return self.session_member(row.class, row.name, row.descriptor, args);
        }
        match jdk::call(self, row, args) {
            Err(r) if r.reason == Reason::HelperAbsent => {
                if self.has_sandbox_session() {
                    self.session_member(row.class, row.name, row.descriptor, args)
                } else if self.helper.jdk.is_some() {
                    self.helper_member(row.class, row.name, row.descriptor, args)
                } else {
                    Err(r.with_message(format!(
                        "{}->{}{} runs in the JDK helper, which this run does not start \
                         (drop --no-jdk-helper)",
                        row.class, row.name, row.descriptor
                    )))
                }
            }
            out => out,
        }
    }

    /// Calls member `name` with `desc` of `class` in the helper over `args` (the receiver
    /// first for an instance member; for a constructor, the `new-instance` object, which the
    /// reply replaces in place).
    pub(crate) fn helper_member(
        &mut self,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        let Some(jdk) = self.helper.jdk else {
            return Err(
                Refusal::new(Reason::HelperAbsent, "helper member").with_message(format!(
                    "{class}->{name}{desc} runs in the JDK helper, which this run does not start \
                 (drop --no-jdk-helper)"
                )),
            );
        };
        if class == "Ljava/lang/Math;" && MATH_TRANSCENDENTALS.contains(&(name, desc)) {
            return self.math_transcendental(name, desc, args);
        }
        let (params, ret) = dexrs_ir::split_method_descriptor(desc)
            .ok_or(Refusal::new(Reason::Unmodelled, "member descriptor"))?;
        if args.iter().any(|a| matches!(a, EvalValue::Par(_))) {
            return refuse(Reason::Opaque, "parity value as a JDK argument");
        }
        let ctor = name == "<init>";
        let instance = args.len() == params.len() + 1;
        if !instance && args.len() != params.len() {
            return refuse(Reason::Unmodelled, "argument count");
        }
        let (receiver, rest) = if instance {
            let (r, rest) = args
                .split_first()
                .ok_or(Refusal::new(Reason::Unmodelled, "receiver"))?;
            (Some(r), rest)
        } else {
            (None, args)
        };
        if let Some(r) = receiver {
            if r.is_null() {
                return refuse(Reason::Throws, "null receiver");
            }
        }
        let mut wire_args = Vec::with_capacity(rest.len());
        for (a, p) in rest.iter().zip(&params) {
            wire_args.push(self.to_wire(a, p)?);
        }
        // The class a request names: the receiver's recipe class for an instance member of a
        // helper object reached through a supertype (`Number.intValue` of a `BigInteger`).
        let member_class: Rc<str> = match receiver {
            Some(EvalValue::Ref(id)) if !ctor => match self.heap.get(*id) {
                Some(Obj::Recipe { ty, .. }) => Rc::clone(ty),
                _ => Rc::from(class),
            },
            _ => Rc::from(class),
        };
        let wire_receiver = match receiver {
            Some(r) if !ctor => Some(self.to_wire(r, &member_class)?),
            _ => None,
        };
        let req = JdkRequest {
            member: MemberRef::new(&member_class, name, desc),
            receiver: wire_receiver,
            args: wire_args,
        };
        if req.check().is_err() {
            return refuse(Reason::Unrepresentable, "helper request");
        }
        if req.recipe_steps() > JdkRequest::MAX_RECIPE_STEPS {
            return refuse(Reason::Size, "helper request: recipe steps");
        }
        // The request's part of the charge before it is sent, the reply's after (§3.3).
        let ask = req.fuel(&JdkReply::Void);
        self.charge(ask)?;
        let reply = match jdk.call(&req) {
            Ok(reply) => reply,
            Err(failure) => {
                if self.helper.failure.is_none() {
                    self.helper.failure = Some(failure);
                }
                return refuse(Reason::HelperFailure, "helper infrastructure failure");
            }
        };
        self.charge(req.fuel(&reply).saturating_sub(ask))?;
        match reply {
            JdkReply::Refused { reason } => {
                if let Some(sb) = &mut self.sandbox {
                    sb.refusal_detail = Some(reason);
                }
                refuse(Reason::HelperRefused, "helper refused")
            }
            JdkReply::Threw { .. } => refuse(Reason::Throws, "helper: the member threw"),
            JdkReply::Void if ctor => refuse(Reason::Unmodelled, "constructor reply"),
            JdkReply::Void => {
                if ret != "V" {
                    return refuse(Reason::Unmodelled, "void reply of a value member");
                }
                // A step on a helper object: appended to its recipe in place, within the
                // step bound, its arguments' elements (and the step) against the heap's.
                if let Some(EvalValue::Ref(id)) = receiver {
                    let steps = match self.heap.get(*id) {
                        Some(Obj::Recipe { build, .. }) => Some(build.len()),
                        _ => None,
                    };
                    if let Some(steps) = steps {
                        if steps >= JdkRequest::MAX_RECIPE_STEPS {
                            return refuse(Reason::Size, "recipe steps");
                        }
                        let step = BuildStep {
                            member: req.member.clone(),
                            args: req.args.clone(),
                        };
                        self.heap.charge(
                            crate::value::recipe_units(std::slice::from_ref(&step))
                                .saturating_add(1),
                        )?;
                        if let Some(Obj::Recipe { build, .. }) = self.heap.get_mut(*id) {
                            build.push(step);
                        }
                    }
                }
                Ok(None)
            }
            JdkReply::Value(w) => {
                if ctor {
                    return self.constructed(receiver, &member_class, w);
                }
                if ret == "V" {
                    return refuse(Reason::Unmodelled, "value reply of a void member");
                }
                if !reply_fits(&w, ret) {
                    return refuse(Reason::Unrepresentable, "helper reply type");
                }
                let v = self.heap.import(&w)?;
                jdk::check_len(self, jdk::elements(&self.heap, &v))?;
                if resets_input(&member_class, name) {
                    if let Some(EvalValue::Ref(id)) = receiver {
                        if let Some(Obj::Recipe { build, .. }) = self.heap.get_mut(*id) {
                            // The first step creates the object; `init` steps stay.
                            let mut first = true;
                            build.retain(|s| {
                                std::mem::replace(&mut first, false) || &*s.member.name != "update"
                            });
                        }
                    }
                }
                Ok(Some(v))
            }
        }
    }

    /// A constructor's reply: the object's recipe replaces the `new-instance` object.
    fn constructed(
        &mut self,
        receiver: Option<&EvalValue>,
        class: &str,
        w: WireValue,
    ) -> EvalResult<Option<EvalValue>> {
        let Some(EvalValue::Ref(id)) = receiver else {
            return refuse(Reason::Unmodelled, "constructor receiver");
        };
        let WireValue::Object { ty, build } = w else {
            return refuse(Reason::Unrepresentable, "constructor reply");
        };
        if &*ty != class || build.is_empty() {
            return refuse(Reason::Unrepresentable, "constructor reply");
        }
        // Its steps and their elements, as an allocated recipe counts against the heap.
        let units = crate::value::recipe_units(&build).saturating_add(build.len());
        match self.heap.get(*id) {
            Some(Obj::Uninit(c)) if **c == *class => {}
            _ => return refuse(Reason::Unmodelled, "constructor on a built object"),
        }
        self.heap.charge(units)?;
        if let Some(obj) = self.heap.get_mut(*id) {
            *obj = Obj::Recipe {
                ty: Rc::from(&*ty),
                build,
            };
        }
        Ok(None)
    }

    /// The value of a static field of a helper class (`RoundingMode.HALF_UP`,
    /// `BigInteger.ONE`): a helper object by the recipe that builds it, in the sandbox one of
    /// its session. Without a helper, an opaque value, as any unmodelled framework static
    /// (§5.2).
    pub(crate) fn helper_field(&mut self, row: &JdkMember) -> EvalResult<EvalValue> {
        if self.has_sandbox_session() {
            return self.session_field(row);
        }
        if self.helper.jdk.is_none() {
            return Ok(self.opaque(row.descriptor, None));
        }
        let step = match (row.class, row.name) {
            ("Ljava/math/RoundingMode;", _) => BuildStep {
                member: MemberRef::new(row.class, row.name, row.descriptor),
                args: Vec::new(),
            },
            ("Ljava/math/BigInteger;" | "Ljava/math/BigDecimal;", n) => {
                let Some(v) = number_constant(n) else {
                    return Ok(self.opaque(row.descriptor, None));
                };
                let desc = format!("(J){}", row.class);
                BuildStep {
                    member: MemberRef::new(row.class, "valueOf", &desc),
                    args: vec![WireValue::Long(v)],
                }
            }
            _ => return Ok(self.opaque(row.descriptor, None)),
        };
        let id = self.heap.alloc(Obj::Recipe {
            ty: Rc::from(row.class),
            build: vec![step],
        })?;
        Ok(EvalValue::Ref(id))
    }

    /// [`helper_field`](Self::helper_field) in the sandbox: the same object at each read. A
    /// session that does not answer leaves the value opaque.
    fn session_field(&mut self, row: &JdkMember) -> EvalResult<EvalValue> {
        let number = matches!(
            row.class,
            "Ljava/math/BigInteger;" | "Ljava/math/BigDecimal;"
        );
        let Some(v) = number_constant(row.name).filter(|_| number) else {
            return Ok(self.opaque(row.descriptor, None));
        };
        let made = self.singleton(&format!("{}{}", row.class, row.name), |ev| {
            let desc = format!("(J){}", row.class);
            ev.session_member(row.class, "valueOf", &desc, &[EvalValue::I64(v)])?
                .ok_or(Refusal::new(Reason::Unmodelled, "helper constant"))
        });
        match made {
            Err(r) if matches!(r.reason, Reason::HelperRefused | Reason::HelperFailure) => {
                Ok(self.opaque(row.descriptor, None))
            }
            made => made,
        }
    }

    /// `v` in the value form where type `desc` is declared, for a helper request: primitives
    /// by the declared type, strings, arrays, helper objects and the modelled `Locale`s by
    /// their recipes, `null`. Opaque and parity-only values never cross (§5.1).
    fn to_wire(&self, v: &EvalValue, desc: &str) -> EvalResult<WireValue> {
        let prim32 = |x: i32| -> EvalResult<WireValue> {
            Ok(match desc {
                "I" => WireValue::Int(x),
                "Z" => WireValue::Boolean(x != 0),
                "B" => WireValue::Byte(x as i8),
                "C" => WireValue::Char(x as u16),
                "S" => WireValue::Short(x as i16),
                "F" => WireValue::Float(x as u32),
                _ => return refuse(Reason::Unmodelled, "argument kind"),
            })
        };
        match v {
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque JDK argument"),
            EvalValue::Par(_) => refuse(Reason::Opaque, "parity value as a JDK argument"),
            v if v.is_null() && is_reference(desc) => Ok(WireValue::Null(desc.into())),
            EvalValue::I32(x) => prim32(*x),
            EvalValue::I64(x) => match desc {
                "J" => Ok(WireValue::Long(*x)),
                "D" => Ok(WireValue::Double(*x as u64)),
                _ => refuse(Reason::Unmodelled, "argument kind"),
            },
            EvalValue::Ref(id) => self.object_to_wire(*id),
            _ => refuse(Reason::Unrepresentable, "argument for the helper"),
        }
    }

    fn object_to_wire(&self, id: ObjId) -> EvalResult<WireValue> {
        match self.heap.get(id) {
            Some(Obj::Str(s)) => Ok(WireValue::String(Box::from(&s[..]))),
            Some(Obj::Array(a)) => {
                let ty = Rc::clone(&a.ty);
                self.heap
                    .export(&EvalValue::Ref(id), &ty)
                    .ok_or(Refusal::new(
                        Reason::Unrepresentable,
                        "array for the helper",
                    ))
            }
            Some(Obj::Recipe { ty, build }) => Ok(WireValue::Object {
                ty: Box::from(&**ty),
                build: build.clone(),
            }),
            Some(Obj::Locale(tag)) => {
                locale_recipe(tag).ok_or(Refusal::new(Reason::Unmodelled, "Locale for the helper"))
            }
            Some(Obj::Boxed(k, bits)) => Ok(crate::value::box_value(*k, *bits)),
            _ => refuse(Reason::Unrepresentable, "object for the helper"),
        }
    }

    /// `java.lang.Math`'s transcendental method `name`: refused while §3.6 P15 is not
    /// confirmed; once it is, `StrictMath`'s value from the helper, moved to a neighbour in
    /// the second and third of the three evaluations [`Evaluator::call`] makes.
    fn math_transcendental(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        if !self.helper.p15 {
            return refuse(
                Reason::Platform,
                "java.lang.Math transcendental (DEOBF §3.6 P15)",
            );
        }
        if !self.helper.in_root {
            return refuse(
                Reason::Platform,
                "java.lang.Math transcendental outside a root call's three evaluations",
            );
        }
        let s = self.helper_member("Ljava/lang/StrictMath;", name, desc, args)?;
        let Some(EvalValue::I64(bits)) = s else {
            return refuse(Reason::Unmodelled, "StrictMath result");
        };
        self.helper.transcendentals = self.helper.transcendentals.saturating_add(1);
        let x = f64::from_bits(bits as u64);
        let y = match self.helper.ulp {
            Ulp::Exact => x,
            Ulp::Down => next_down(x),
            Ulp::Up => next_up(x),
        };
        Ok(Some(EvalValue::I64(y.to_bits() as i64)))
    }

    /// Switches the folding of `java.lang.Math` transcendentals (§3.6 P15) for tests; the
    /// default is [`P15_CONFIRMED`].
    #[cfg(test)]
    pub(crate) fn set_p15(&mut self, on: bool) {
        self.helper.p15 = on;
    }
}

/// `Math.nextUp(x)`.
fn next_up(x: f64) -> f64 {
    if x.is_nan() || x == f64::INFINITY {
        return x;
    }
    if x == 0.0 {
        return f64::from_bits(1);
    }
    let b = x.to_bits();
    f64::from_bits(if x > 0.0 { b + 1 } else { b - 1 })
}

/// `Math.nextDown(x)`.
fn next_down(x: f64) -> f64 {
    -next_up(-x)
}

/// Whether reply value `w` fits return type `ret`: a primitive or string of that kind, a
/// `null`, array or object of a reference type.
fn reply_fits(w: &WireValue, ret: &str) -> bool {
    match w {
        WireValue::Null(_) | WireValue::Object { .. } => is_reference(ret),
        WireValue::Array(a) => *a.descriptor() == *ret,
        WireValue::Unknown { .. } => false,
        other => *other.type_descriptor() == *ret,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_are_the_next_doubles() {
        let bits = |x: f64| x.to_bits();
        assert_eq!(bits(next_up(1.0)), bits(1.0 + f64::EPSILON));
        assert_eq!(bits(next_down(1.0)), bits(1.0 - f64::EPSILON / 2.0));
        assert_eq!(bits(next_up(0.0)), 1);
        assert_eq!(bits(next_down(0.0)), bits(-f64::from_bits(1)));
        assert_eq!(bits(next_up(-0.0)), 1);
        assert_eq!(bits(next_up(f64::MAX)), bits(f64::INFINITY));
        assert_eq!(bits(next_down(f64::INFINITY)), bits(f64::MAX));
        assert!(next_up(f64::NAN).is_nan());
        assert_eq!(bits(next_down(f64::NEG_INFINITY)), bits(f64::NEG_INFINITY));
        // Below a power of two the neighbour is half an ulp away (§3.4: not s - ulp(s)).
        assert_eq!(bits(next_down(2.0)), bits(2.0 - f64::EPSILON));
    }

    #[test]
    fn replies_fit_their_return_types() {
        assert!(reply_fits(&WireValue::Int(1), "I"));
        assert!(!reply_fits(&WireValue::Int(1), "J"));
        assert!(reply_fits(&WireValue::string("x"), "Ljava/lang/String;"));
        assert!(reply_fits(
            &WireValue::Array(dexrs_plugin::WireArray::Byte(vec![1])),
            "[B"
        ));
        assert!(!reply_fits(
            &WireValue::Array(dexrs_plugin::WireArray::Byte(vec![1])),
            "[C"
        ));
        assert!(reply_fits(
            &WireValue::Null("Ljava/lang/String;".into()),
            "Ljava/math/BigInteger;"
        ));
        assert!(!reply_fits(
            &WireValue::Null("Ljava/lang/String;".into()),
            "I"
        ));
        assert!(resets_input("Ljavax/crypto/Mac;", "doFinal"));
        assert!(!resets_input("Ljavax/crypto/Cipher;", "doFinal"));
        assert_eq!(locale_field("en_US"), Some("US"));
        assert_eq!(locale_field("tr"), None);
        let Some(WireValue::Object { build, .. }) = locale_recipe("pl_PL") else {
            panic!("no recipe");
        };
        let parts = [WireValue::string("pl"), WireValue::string("PL")];
        assert_eq!(build.first().map(|s| &s.args[..]), Some(&parts[..]));
        assert!(locale_recipe("he_IL").is_none());
    }
}
