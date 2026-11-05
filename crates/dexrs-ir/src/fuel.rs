//! The work budget every stage of a method runs under.

use core::fmt;

/// A deterministic work budget, counted in work units rather than time.
///
/// Every stage that takes a method through the pipeline (lifting, type inference,
/// structuring, the idiom passes) takes `&mut Fuel` and charges it in proportion to the
/// work it does: instructions decoded, values read, phi operands examined, constraints
/// solved. A stage that cannot [`consume`](Self::consume) what it needs stops with a
/// budget failure, so hostile input cannot make it run for minutes, and the same input
/// with the same budget always stops at the same place, whatever the machine, its load
/// or the thread count.
///
/// Fuel is a plain counter: [`Copy`], no interior mutability, no clock. A caller gives
/// each method its own budget, or threads one budget through the stages of a method so
/// that they share it.
///
/// ```
/// use dexrs_ir::Fuel;
///
/// let mut fuel = Fuel::new(10);
/// fuel.consume(4)?;
/// assert_eq!(fuel.remaining(), 6);
/// assert!(fuel.consume(7).is_err());
/// assert!(fuel.is_exhausted());
/// # Ok::<(), dexrs_ir::FuelExhausted>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fuel {
    remaining: u64,
}

impl Fuel {
    /// A budget of `units` work units.
    #[must_use]
    pub const fn new(units: u64) -> Self {
        Self { remaining: units }
    }

    /// A budget that never runs out in practice: `u64::MAX` units. For tools and tests
    /// that bound nothing; the decompiler gives every method a finite budget.
    #[must_use]
    pub const fn unlimited() -> Self {
        Self::new(u64::MAX)
    }

    /// Spends `units` work units.
    ///
    /// # Errors
    ///
    /// [`FuelExhausted`] when fewer than `units` remain. The budget is then empty, so
    /// every later charge fails too: a stage that stopped for lack of fuel leaves none
    /// for the stages after it.
    pub fn consume(&mut self, units: u64) -> Result<(), FuelExhausted> {
        if let Some(rest) = self.remaining.checked_sub(units) {
            self.remaining = rest;
            Ok(())
        } else {
            self.remaining = 0;
            Err(FuelExhausted)
        }
    }

    /// The work units left.
    #[must_use]
    pub const fn remaining(&self) -> u64 {
        self.remaining
    }

    /// Whether no work unit is left.
    #[must_use]
    pub const fn is_exhausted(&self) -> bool {
        self.remaining == 0
    }
}

/// A [`Fuel`] budget ran out: the stage that charged it stopped before finishing.
///
/// The pipeline reports it as the reason `budget` (`docs/DECOMPILE.md` §11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FuelExhausted;

impl fmt::Display for FuelExhausted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the work budget ran out")
    }
}

impl std::error::Error for FuelExhausted {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consuming_counts_down_and_stops_at_the_budget() {
        let mut fuel = Fuel::new(5);
        assert_eq!(fuel.remaining(), 5);
        assert!(!fuel.is_exhausted());
        assert_eq!(fuel.consume(0), Ok(()));
        assert_eq!(fuel.consume(5), Ok(()));
        assert_eq!(fuel.remaining(), 0);
        assert!(fuel.is_exhausted());
        assert_eq!(fuel.consume(0), Ok(()), "nothing costs nothing");
        assert_eq!(fuel.consume(1), Err(FuelExhausted));
    }

    #[test]
    fn a_failed_charge_empties_the_budget() {
        let mut fuel = Fuel::new(5);
        assert_eq!(fuel.consume(6), Err(FuelExhausted));
        assert_eq!(fuel.remaining(), 0);
        assert_eq!(fuel.consume(1), Err(FuelExhausted));
        assert_eq!(FuelExhausted.to_string(), "the work budget ran out");
    }

    #[test]
    fn an_unlimited_budget_takes_any_charge() {
        let mut fuel = Fuel::unlimited();
        assert_eq!(fuel.consume(u64::MAX - 1), Ok(()));
        assert_eq!(fuel.remaining(), 1);
    }
}
