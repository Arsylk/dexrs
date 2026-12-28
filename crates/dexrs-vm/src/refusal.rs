//! Why an evaluation stopped without a value (`docs/DEOBF.md` §3.1, §5, §12.3).
//!
//! No refusal is ever turned into a modelled exception: the evaluator never takes a catch
//! edge and never reads "the original throws" from an input outside a modelled grammar
//! (§3.1). A refusal leaves the code it was asked about as it is.

use std::fmt;

/// The reason an evaluation was refused. [`name`](Self::name) is the key `report.json`
/// counts it under (`docs/DEOBF.md` §12.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reason {
    /// The fuel ran out (§1.5).
    Budget,
    /// The original throws here: an index out of bounds, a `null` dereference, a failing
    /// cast, a division by zero, a negative size, an exception of a JDK member, a `throw`.
    Throws,
    /// The member or operation is not modelled: no row of the JDK table, a framework
    /// constructor §3.2 does not model, a native or abstract method, an unsupported value.
    Unmodelled,
    /// The member's home is the JVM helper (§3.4), which this run does not call.
    HelperAbsent,
    /// The JVM helper refused the request (§3.4): outside its whitelist, a work or size
    /// cap, a condition of §3.4 (regex subset, Unicode tables, algorithm tables). A
    /// deterministic refusal, the same on every run.
    HelperRefused,
    /// The JVM helper failed (a crash, a closed pipe, a malformed frame, a missed deadline,
    /// after the client's retries, §3.4). Not a refusal the report counts: the evaluator
    /// keeps the failure ([`Evaluator::jdk_failure`](crate::Evaluator::jdk_failure)) and the
    /// stage returns `StageOutcome::Fatal` with it.
    HelperFailure,
    /// A use §5.1 forbids of an opaque value.
    Opaque,
    /// A store outside what the evaluation allocated (§5.3), or a write of a read-only array.
    Store,
    /// The result or a size-driving argument exceeds §3.3's bounds or `max-table-size`.
    Size,
    /// The call depth exceeds 16 (§5.3).
    Depth,
    /// A static read the facts do not allow (§4.6, §5.2), or a class initialisation that is
    /// neither guaranteed nor init-pure (§5.2).
    ClinitOrder,
    /// A static that the facts do not record as immutable (§4.3, §4.4).
    Mutable,
    /// A locale-sensitive member without a modelled locale (§3.5).
    Locale,
    /// The result would depend on an object's identity (§3.3, §6.4).
    Identity,
    /// A framework member is not in the API-level table at or below `min-sdk` (§3.1).
    ApiLevel,
    /// The releases from `min-sdk` on may compute another result (§3.1, §3.6).
    Platform,
    /// The result depends on the bits of a computed NaN (§3.2).
    NanBits,
    /// Reflection the evaluation does not resolve (§8.1): a lookup that finds no member or
    /// several, a member or query of `Class`, `Method`, `Constructor` or `Field` the
    /// evaluator does not model, `Field.set*`, or `fold-reflective-bridges` off.
    Reflection,
    /// A value the fold cannot represent (§6.3), or that fails the value form's check.
    Unrepresentable,
    /// The method's code could not be lifted under its budget.
    Lift,
    /// A device- or clock-dependent getter (`docs/DEOBF.md` §11.1): it has no single value.
    /// A root call of one reports its range (`CallOutcome::range`) for the stage; anywhere
    /// else (an interpreted body, a simulation, a reflective call) it stops the evaluation.
    DeviceRange,
}

impl Reason {
    /// The reason's key in `report.json`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Budget => "budget",
            Self::Throws => "throws",
            Self::Unmodelled => "unmodelled",
            Self::HelperAbsent => "helper-absent",
            Self::HelperRefused => "helper-refused",
            Self::HelperFailure => "helper-failure",
            Self::Opaque => "opaque",
            Self::Store => "store",
            Self::Size => "size",
            Self::Depth => "depth",
            Self::ClinitOrder => "clinit-order",
            Self::Mutable => "mutable",
            Self::Locale => "locale",
            Self::Identity => "identity",
            Self::ApiLevel => "api-level",
            Self::Platform => "platform",
            Self::NanBits => "nan-bits",
            Self::Reflection => "reflection",
            Self::Unrepresentable => "unrepresentable",
            Self::Lift => "lift",
            Self::DeviceRange => "device-range",
        }
    }
}

/// An evaluation that stopped: the [`Reason`], a short static detail (a member, an
/// operation) and an optional handle to dynamic context (a message naming the class, member,
/// path or size involved, and the VM call stack the refusal unwound through).
///
/// The context lives in a bounded per-thread table (see [`RefusalNote`]) so `Refusal` stays
/// `Copy`; equality and hashing ignore it, so tests and report counters see the same
/// `(reason, detail)` pairs as before.
#[derive(Clone, Copy, Debug)]
pub struct Refusal {
    /// Why.
    pub reason: Reason,
    /// What, briefly: `"aget index"`, `"String.repeat"`, ...
    pub detail: &'static str,
    /// Handle into the per-thread context table (`0` = none).
    ctx: u32,
}

impl PartialEq for Refusal {
    fn eq(&self, other: &Self) -> bool {
        self.reason == other.reason && self.detail == other.detail
    }
}

impl Eq for Refusal {}

impl std::hash::Hash for Refusal {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.reason.hash(state);
        self.detail.hash(state);
    }
}

/// Dynamic context attached to a [`Refusal`]: what exactly was refused, and where.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RefusalNote {
    /// Messages naming the class / member / path / size involved (innermost first).
    pub messages: Vec<String>,
    /// VM frames the refusal unwound through (innermost first), `Lcls;->m(desc) @pc 0x..`.
    pub frames: Vec<String>,
}

/// How many refusal contexts one thread keeps (a ring: older handles resolve to `None`).
const NOTE_RING: usize = 4096;
/// Most frames recorded per refusal.
const MAX_NOTE_FRAMES: usize = 64;
/// Most messages recorded per refusal.
const MAX_NOTE_MESSAGES: usize = 8;

thread_local! {
    static NOTES: std::cell::RefCell<(u32, Vec<(u32, RefusalNote)>)> =
        const { std::cell::RefCell::new((0, Vec::new())) };
}

fn with_note<R>(id: u32, f: impl FnOnce(&mut RefusalNote) -> R) -> Option<R> {
    if id == 0 {
        return None;
    }
    NOTES.with(|n| {
        let mut n = n.borrow_mut();
        let slot = (id as usize - 1) % NOTE_RING;
        match n.1.get_mut(slot) {
            Some((sid, note)) if *sid == id => Some(f(note)),
            _ => None,
        }
    })
}

fn alloc_note() -> u32 {
    NOTES.with(|n| {
        let mut n = n.borrow_mut();
        n.0 = n.0.wrapping_add(1).max(1);
        let id = n.0;
        let slot = (id as usize - 1) % NOTE_RING;
        if let Some(entry) = n.1.get_mut(slot) {
            *entry = (id, RefusalNote::default());
        } else {
            n.1.push((id, RefusalNote::default()));
        }
        id
    })
}

const COOP_TRAMPOLINE_DETAIL: &str = "\0coop_trampoline";

impl Refusal {
    /// Internal trampoline signal used by the sandbox M:1 cooperative scheduler to bounce from
    /// `interpret` / blocking framework calls back to the flat frame stepper without Rust
    /// recursion.
    #[must_use]
    pub(crate) const fn coop_trampoline() -> Self {
        Self::new(Reason::Unmodelled, COOP_TRAMPOLINE_DETAIL)
    }

    /// Whether this refusal is the internal cooperative trampoline sentinel.
    #[must_use]
    pub(crate) fn is_coop_trampoline(&self) -> bool {
        self.reason == Reason::Unmodelled && self.detail == COOP_TRAMPOLINE_DETAIL
    }

    /// A refusal for `reason` at `detail`.
    #[must_use]
    pub const fn new(reason: Reason, detail: &'static str) -> Self {
        Self {
            reason,
            detail,
            ctx: 0,
        }
    }

    /// The fuel ran out.
    #[must_use]
    pub const fn budget() -> Self {
        Self::new(Reason::Budget, "fuel")
    }

    fn ensure_ctx(mut self) -> Self {
        if with_note(self.ctx, |_| ()).is_none() {
            self.ctx = alloc_note();
        }
        self
    }

    /// Attaches a dynamic message (the class, member, path, size... involved).
    #[must_use]
    pub fn with_message(self, msg: impl Into<String>) -> Self {
        let r = self.ensure_ctx();
        let msg = msg.into();
        with_note(r.ctx, |n| {
            if n.messages.len() < MAX_NOTE_MESSAGES && !n.messages.contains(&msg) {
                n.messages.push(msg);
            }
        });
        r
    }

    /// Records one VM frame the refusal unwound through (innermost first).
    #[must_use]
    pub fn with_frame(self, frame: impl FnOnce() -> String) -> Self {
        // Budget exhaustion unwinds through every frame of a deep run; only record frames
        // for refusals that are about a specific site.
        let r = self.ensure_ctx();
        with_note(r.ctx, |n| {
            if n.frames.len() < MAX_NOTE_FRAMES {
                n.frames.push(frame());
            }
        });
        r
    }

    /// The dynamic context, when it is still held by this thread.
    #[must_use]
    pub fn note(&self) -> Option<RefusalNote> {
        with_note(self.ctx, |n| n.clone())
    }

    /// `reason (detail): message; message` — the one-line form with dynamic context.
    #[must_use]
    pub fn describe(&self) -> String {
        let mut s = format!("{} ({})", self.reason.name(), self.detail);
        if let Some(note) = self.note() {
            if !note.messages.is_empty() {
                s.push_str(": ");
                s.push_str(&note.messages.join("; "));
            }
            if let Some(top) = note.frames.first() {
                s.push_str(" at ");
                s.push_str(top);
            }
        }
        s
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.reason.name(), self.detail)
    }
}

impl std::error::Error for Refusal {}

impl From<dexrs_ir::FuelExhausted> for Refusal {
    fn from(_: dexrs_ir::FuelExhausted) -> Self {
        Self::budget()
    }
}

/// What an evaluation step returns.
pub type EvalResult<T> = Result<T, Refusal>;

/// Shorthand for `Err(Refusal::new(reason, detail))`.
pub const fn refuse<T>(reason: Reason, detail: &'static str) -> EvalResult<T> {
    Err(Refusal::new(reason, detail))
}
