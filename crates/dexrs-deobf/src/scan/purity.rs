//! Init-purity (`docs/DEOBF.md` §4.2): decided once per class, in `ClassId` order, memoised.
//!
//! A class's initialisation is init-pure when its superclass's initialisation is, the
//! initialisation of each superinterface that declares default methods is, and the
//! evaluator runs its own `<clinit>` (a missing one counts as pure) to normal completion
//! with no refusal, with the class being initialised and its statics in the simulation's
//! overlay, and the run's only effects are those §4.2 allows: the evaluator refuses every
//! other store and every `new-instance` of a class that is neither guaranteed nor
//! init-pure; the classes the run starts initialising must be init-pure themselves; and
//! every framework member it names must be in the API-level table at or below `min-sdk`.
//! Deciding a superclass's or another class's initialisation separately is equivalent to
//! running their `<clinit>`s in one simulation and no less sound: a read of a static of a
//! class being initialised reads the facts, under §4.6 rule 2. A framework class counts as
//! init-pure (§4.1's assumption); the decisions that rest on it are counted. A class whose
//! init-purity is being decided when another decision needs it counts as not init-pure.
//!
//! Fuel: a decision may rerun `<clinit>` once the classes a run reached are decided, and
//! all its runs together use at most [`PURITY_FUEL`] (past it the class is not init-pure).
//! The decisions draw on the budget the merge gives them; when it runs out, [`Purity::decide`]
//! says so and the merge leaves the classes not yet decided not init-pure.

use std::collections::HashMap;

use dexrs_ir::Fuel;
use dexrs_model::{InvokeKind, Program, Role, TypeId};
use dexrs_plugin::StageCx;

use super::graph::has_defaults;
use super::{ClinitOrderRefusal, PURITY_FUEL};
use crate::eval::{EvalCx, Evaluator};
use crate::facts::EvalFacts;
use crate::options::DeobfOptions;
use crate::refusal::Reason;

/// The most nested decisions one decision makes before it gives up (not init-pure).
const DEPTH_LIMIT: usize = 64;

/// The decision of one class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Being decided.
    InProgress,
    /// Init-pure; `true` when the decision rests on the framework-initialisation assumption.
    Pure(bool),
    /// Not init-pure.
    Impure,
}

/// The init-purity decisions of one merge.
pub(crate) struct Purity<'a, 'p> {
    program: &'a Program<'p>,
    cx: &'a StageCx<'a>,
    opts: &'a DeobfOptions,
    states: HashMap<TypeId, State>,
    /// The `clinit-order` refusals the decisions made.
    pub refusals: Vec<ClinitOrderRefusal>,
    object: Option<TypeId>,
}

/// The fuel ran out: the merge stops.
#[derive(Debug)]
pub(crate) struct Exhausted;

impl<'a, 'p> Purity<'a, 'p> {
    /// No decision yet.
    pub(crate) fn new(
        program: &'a Program<'p>,
        cx: &'a StageCx<'a>,
        opts: &'a DeobfOptions,
    ) -> Self {
        Self {
            program,
            cx,
            opts,
            states: HashMap::new(),
            refusals: Vec::new(),
            object: program.symbols().lookup_type("Ljava/lang/Object;"),
        }
    }

    /// The number of init-pure decisions that rest on the framework assumption.
    pub(crate) fn framework_decisions(&self) -> u64 {
        self.states
            .values()
            .filter(|s| matches!(s, State::Pure(true)))
            .count() as u64
    }

    /// Decides class `ty`, marking it init-pure in `facts` when it is. `Err` when `fuel`, the
    /// decisions' budget, runs out: the class and those whose decision it interrupted are not
    /// marked.
    pub(crate) fn decide(
        &mut self,
        ty: TypeId,
        facts: &mut EvalFacts,
        fuel: &mut Fuel,
    ) -> Result<bool, Exhausted> {
        Ok(matches!(self.state(ty, facts, fuel, 0)?, State::Pure(_)))
    }

    /// The state of `ty`, deciding it if needed. A framework class is `Pure(true)`.
    fn state(
        &mut self,
        ty: TypeId,
        facts: &mut EvalFacts,
        fuel: &mut Fuel,
        depth: usize,
    ) -> Result<State, Exhausted> {
        if let Some(&s) = self.states.get(&ty) {
            return Ok(s);
        }
        let p = self.program;
        let Some(cd) = p.class(ty) else {
            return Ok(if p.is_framework(ty) || Some(ty) == self.object {
                State::Pure(Some(ty) != self.object)
            } else {
                State::Impure
            });
        };
        if p.role(cd.dex) != Role::Primary {
            return Ok(State::Impure);
        }
        if depth > DEPTH_LIMIT {
            return Ok(State::Impure);
        }
        self.states.insert(ty, State::InProgress);
        let out = self.decide_class(ty, facts, fuel, depth)?;
        self.states.insert(ty, out);
        if matches!(out, State::Pure(_)) {
            facts.set_init_pure(ty);
        }
        Ok(out)
    }

    /// Combines a dependency's state into the decision.
    fn need(
        &mut self,
        dep: TypeId,
        framework: &mut bool,
        facts: &mut EvalFacts,
        fuel: &mut Fuel,
        depth: usize,
        ty: TypeId,
    ) -> Result<bool, Exhausted> {
        match self.state(dep, facts, fuel, depth + 1)? {
            State::Pure(fw) => {
                *framework |= fw;
                Ok(true)
            }
            State::InProgress => {
                self.refusals.push(ClinitOrderRefusal {
                    class: ty,
                    field: None,
                    site: None,
                    detail: "circular initialisation",
                });
                Ok(false)
            }
            State::Impure => Ok(false),
        }
    }

    fn decide_class(
        &mut self,
        ty: TypeId,
        facts: &mut EvalFacts,
        fuel: &mut Fuel,
        depth: usize,
    ) -> Result<State, Exhausted> {
        let p = self.program;
        let Some(cd) = p.class(ty) else {
            return Ok(State::Impure);
        };
        let mut framework = false;
        fuel.consume(1).map_err(|_| Exhausted)?;
        if !cd.is_interface() {
            // The superclass, and the superinterfaces with default methods.
            let mut chain = p.superclass_chain(ty);
            let first = chain.next();
            if chain.by_ref().take(4096).count() >= 4096 {
                return Ok(State::Impure);
            }
            if chain.end() != Some(dexrs_model::ChainEnd::Root) {
                return Ok(State::Impure);
            }
            if let Some(s) = first.or(cd.superclass) {
                if !self.need(s, &mut framework, facts, fuel, depth, ty)? {
                    return Ok(State::Impure);
                }
            }
            let mut stack: Vec<TypeId> = cd.interfaces.iter().rev().copied().collect();
            let mut seen = std::collections::HashSet::new();
            while let Some(i) = stack.pop() {
                fuel.consume(1).map_err(|_| Exhausted)?;
                if !seen.insert(i) || seen.len() > 4096 {
                    continue;
                }
                match p.class(i) {
                    Some(id) => {
                        if has_defaults(id)
                            && !self.need(i, &mut framework, facts, fuel, depth, ty)?
                        {
                            return Ok(State::Impure);
                        }
                        stack.extend(id.interfaces.iter().rev().copied());
                    }
                    // A framework superinterface's initialisation: the assumption.
                    None => framework |= p.is_framework(i),
                }
            }
        }
        let Some(clinit) = super::sim::clinit_of(p, cd) else {
            return Ok(State::Pure(framework));
        };
        // The run of <clinit>; rerun once the classes it reached are decided, all the runs
        // within one allowance.
        let seeds = super::sim::scalar_seeds(p, cd);
        let mut allowance = Fuel::new(fuel.remaining().min(PURITY_FUEL));
        for _ in 0..8 {
            if allowance.is_exhausted() {
                return Ok(State::Impure);
            }
            let (result, effects) = {
                let ecx = EvalCx {
                    program: p,
                    facts,
                    opts: self.opts,
                    lift: self.cx.lift,
                };
                let mut ev = Evaluator::new(ecx);
                ev.begin_simulation(&[ty], &seeds);
                let budget = allowance.remaining().min(fuel.remaining());
                let mut run_fuel = Fuel::new(budget);
                let r = ev.invoke(clinit, InvokeKind::Static, clinit, &[], &mut run_fuel);
                let used = budget - run_fuel.remaining();
                allowance.consume(used).map_err(|_| Exhausted)?;
                fuel.consume(used).map_err(|_| Exhausted)?;
                (r, ev.effects().clone())
            };
            // Decide the classes the run started initialising.
            let mut undecided = false;
            let mut all_pure = true;
            for &c in &effects.inits {
                if c == ty {
                    continue;
                }
                let before = self.states.get(&c).copied();
                if !self.need(c, &mut framework, facts, fuel, depth, ty)? {
                    all_pure = false;
                }
                if before.is_none() && p.class(c).is_some() {
                    undecided = true;
                }
            }
            match result {
                Err(r) if r.reason == Reason::Budget => return Ok(State::Impure),
                Err(r) if !(undecided && all_pure) => {
                    if r.reason == Reason::ClinitOrder {
                        self.refusals.push(ClinitOrderRefusal {
                            class: ty,
                            field: None,
                            site: None,
                            detail: r.detail,
                        });
                    }
                    return Ok(State::Impure);
                }
                Ok(_) => {
                    let api_ok =
                        !effects.api_unknown && u32::from(effects.max_api) <= self.opts.min_sdk;
                    if !all_pure || !api_ok || effects.stores {
                        return Ok(State::Impure);
                    }
                    return Ok(State::Pure(framework));
                }
                // Refused before the classes it reached were decided: run again.
                Err(_) => {}
            }
        }
        Ok(State::Impure)
    }
}
