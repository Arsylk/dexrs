//! Static field storage abstraction (`docs/VM.md` §2).
//!
//! [`StaticStore::ImmutableFacts`] serves strict [`EvalMode::PureFold`](crate::EvalMode::PureFold)
//! evaluations from pre-scanned whole-program [`EvalFacts`]. [`StaticStore::LazyMutable`]
//! supports isolated per-run static mutations and lazy `<clinit>` initialization for
//! [`EvalMode::Sandbox`](crate::EvalMode::Sandbox) evaluations.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_model::{FieldId, TypeId};

use crate::facts::EvalFacts;
use crate::value::EvalValue;

/// Initialization state of a class's `<clinit>` inside a mutable sandbox store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClinitState {
    /// `<clinit>` is currently executing on the active call stack (re-entrant reads see the
    /// in-progress values per JVMS §5.5).
    Initializing,
    /// `<clinit>` completed normally.
    Initialized,
    /// `<clinit>` failed or was refused; subsequent accesses fail deterministically.
    Failed,
}

/// Static field backing store for the VM (`docs/VM.md` §2).
#[derive(Debug)]
pub enum StaticStore<'a> {
    /// Read-only whole-program facts used in [`EvalMode::PureFold`](crate::EvalMode::PureFold).
    ImmutableFacts(&'a EvalFacts),
    /// Isolated per-run mutable static storage with lazy `<clinit>` tracking for
    /// [`EvalMode::Sandbox`](crate::EvalMode::Sandbox).
    LazyMutable {
        /// Current values of static fields written or seeded in this sandbox run.
        values: BTreeMap<FieldId, EvalValue>,
        /// Fields explicitly mutated during this sandbox run (for reporting).
        mutated: BTreeSet<FieldId>,
        /// Per-class `<clinit>` initialization status.
        clinit: BTreeMap<TypeId, ClinitState>,
    },
}

impl<'a> StaticStore<'a> {
    /// Creates a read-only store backed by pre-scanned `facts`.
    #[must_use]
    pub const fn immutable(facts: &'a EvalFacts) -> Self {
        Self::ImmutableFacts(facts)
    }

    /// Creates an empty isolated mutable store for a sandbox run.
    #[must_use]
    pub fn lazy_mutable() -> Self {
        Self::LazyMutable {
            values: BTreeMap::new(),
            mutated: BTreeSet::new(),
            clinit: BTreeMap::new(),
        }
    }

    /// Reads a static field value from a mutable sandbox store, if present.
    #[must_use]
    pub fn get_mutable(&self, field: FieldId) -> Option<&EvalValue> {
        match self {
            Self::ImmutableFacts(_) => None,
            Self::LazyMutable { values, .. } => values.get(&field),
        }
    }

    /// Seeds `value` into `field` in a mutable sandbox store without marking the field as
    /// mutated (used for DEX encoded static initial values and defaults before `<clinit>`).
    pub fn seed_mutable(&mut self, field: FieldId, value: EvalValue) -> bool {
        match self {
            Self::ImmutableFacts(_) => false,
            Self::LazyMutable { values, .. } => {
                values.entry(field).or_insert(value);
                true
            }
        }
    }

    /// Writes `value` to `field` in a mutable sandbox store; returns `false` when the store is
    /// immutable.
    pub fn put_mutable(&mut self, field: FieldId, value: EvalValue) -> bool {
        match self {
            Self::ImmutableFacts(_) => false,
            Self::LazyMutable {
                values, mutated, ..
            } => {
                values.insert(field, value);
                mutated.insert(field);
                true
            }
        }
    }

    /// Returns the `<clinit>` state of `class` in a mutable store, if tracked.
    #[must_use]
    pub fn clinit_state(&self, class: TypeId) -> Option<ClinitState> {
        match self {
            Self::ImmutableFacts(_) => None,
            Self::LazyMutable { clinit, .. } => clinit.get(&class).copied(),
        }
    }

    /// Sets the `<clinit>` state of `class` in a mutable store; returns `false` when immutable.
    pub fn set_clinit_state(&mut self, class: TypeId, state: ClinitState) -> bool {
        match self {
            Self::ImmutableFacts(_) => false,
            Self::LazyMutable { clinit, .. } => {
                clinit.insert(class, state);
                true
            }
        }
    }

    /// Iterates over the static fields mutated during a sandbox run.
    pub fn mutated_fields(&self) -> impl Iterator<Item = (FieldId, &EvalValue)> {
        let (values, mutated) = match self {
            Self::ImmutableFacts(_) => (None, None),
            Self::LazyMutable {
                values, mutated, ..
            } => (Some(values), Some(mutated)),
        };
        mutated
            .into_iter()
            .flatten()
            .filter_map(move |field| values.and_then(|m| m.get(field)).map(|v| (*field, v)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn immutable_and_mutable_stores_behave_as_expected() {
        let facts = EvalFacts::new();
        let mut imm = StaticStore::immutable(&facts);
        assert!(!imm.put_mutable(FieldId(1), EvalValue::I32(7)));
        assert_eq!(imm.get_mutable(FieldId(1)), None);
        assert_eq!(imm.mutated_fields().count(), 0);

        let mut mut_store = StaticStore::lazy_mutable();
        assert!(mut_store.seed_mutable(FieldId(9), EvalValue::I32(123)));
        assert_eq!(
            mut_store.get_mutable(FieldId(9)),
            Some(&EvalValue::I32(123))
        );
        assert_eq!(mut_store.mutated_fields().count(), 0);
        assert!(mut_store.put_mutable(FieldId(1), EvalValue::I32(99)));
        assert_eq!(mut_store.get_mutable(FieldId(1)), Some(&EvalValue::I32(99)));
        assert!(mut_store.set_clinit_state(TypeId(2), ClinitState::Initialized));
        assert_eq!(
            mut_store.clinit_state(TypeId(2)),
            Some(ClinitState::Initialized)
        );
        let changes: Vec<_> = mut_store.mutated_fields().collect();
        assert_eq!(changes, vec![(FieldId(1), &EvalValue::I32(99))]);
    }
}
