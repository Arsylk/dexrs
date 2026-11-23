//! `lift_other` under the plan's fuel, for the recognisers of the first call.

use std::collections::HashMap;
use std::sync::Arc;

use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::MethodId;

use super::LiftOther;

/// Lifts methods through `lift_other`, charging each new lift its instructions plus its
/// blocks, and keeps what it lifted so that a method read twice is charged once.
pub(crate) struct Lifter<'a> {
    lift_other: LiftOther<'a>,
    fuel: Fuel,
    exhausted: bool,
    cache: HashMap<MethodId, Option<Arc<MethodIr>>>,
}

/// The most methods the cache keeps; beyond it a method is lifted (and charged) again.
const MAX_CACHED: usize = 1 << 16;

impl<'a> Lifter<'a> {
    pub(crate) fn new(lift_other: LiftOther<'a>, fuel: Fuel) -> Self {
        Self {
            lift_other,
            fuel,
            exhausted: fuel.is_exhausted(),
            cache: HashMap::new(),
        }
    }

    /// `ir_of(m)`, `None` without code, when it cannot be lifted, or once the fuel is out.
    pub(crate) fn lift(&mut self, m: MethodId) -> Option<Arc<MethodIr>> {
        if self.exhausted {
            return None;
        }
        if let Some(hit) = self.cache.get(&m).cloned() {
            if !self.charge(1) {
                return None;
            }
            return hit;
        }
        let ir = (self.lift_other)(m).map(Arc::new);
        let cost = match &ir {
            Some(ir) => (ir.insts.len() as u64)
                .saturating_add(ir.blocks.len() as u64)
                .max(1),
            // Charge a non-zero cost even when lifting fails (e.g. per-method lift fuel
            // exhausted) so repeated unliftable methods cannot run at zero plan fuel.
            None => 16,
        };
        if !self.charge(cost) {
            return None;
        }
        if self.cache.len() < MAX_CACHED {
            self.cache.insert(m, ir.clone());
        }
        ir
    }

    /// Charges `units` of plan work; returns `false` (and marks exhausted) if out of fuel.
    pub(crate) fn charge(&mut self, units: u64) -> bool {
        if self.exhausted {
            return false;
        }
        if self.fuel.consume(units).is_err() {
            self.exhausted = true;
            return false;
        }
        true
    }

    pub(crate) fn exhausted(&self) -> bool {
        self.exhausted
    }

    pub(crate) fn fuel(&self) -> Fuel {
        self.fuel
    }
}
