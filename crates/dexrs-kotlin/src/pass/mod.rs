//! The `KOTLIN` pass registry of `docs/KOTLIN.md` §3.2 and §4: every row of §4's tables as a
//! [`dexrs_idioms::Pass`] under its final name, with its scope and its place in the list.
//!
//! `dexrs-decompile`'s pass sets read [`passes`]: the rows placed
//! [`BeforeAnonymousClasses`](RowPlace::BeforeAnonymousClasses) run before `COMMON`'s
//! "anonymous classes" row in each round (§4.3's class-lambda row, then §4.2's suspend-lambda
//! row), the others after `COMMON` and the plugin passes, in the order of §4's sections.
//! `Body`-scoped rows join the incremental round's body passes, `Class`-scoped ones its class
//! passes (`docs/DECOMPILE.md` §10).
//!
//! Each section's rows live in the module that the stage owning the section fills
//! (`docs/ROADMAP.md` Phase 4); this module only concatenates them, so no later stage edits
//! it. In K1 every row is a [`NoOpRow`]: it changes nothing.

use std::sync::OnceLock;

use dexrs_ast::UnitAst;
use dexrs_idioms::{IdiomTarget, Pass, UnitFacts};
use dexrs_ir::Fuel;

/// Declares a section's rows as [`NoOpRow`]s and its `ROWS` list, in table order:
/// `place scope IDENT "name";` per row, `place` being `late` or `early`.
macro_rules! no_op_rows {
    ($section:literal: $($place:ident $scope:ident $id:ident $name:literal;)*) => {
        $(static $id: $crate::pass::NoOpRow = $crate::pass::NoOpRow::new($name);)*
        /// This section's rows, in the order of its table.
        pub(crate) static ROWS: &[$crate::pass::KotlinRow] = &[
            $($crate::pass::KotlinRow::$place(&$id, $crate::pass::RowScope::$scope, $section),)*
        ];
    };
}
pub(crate) use no_op_rows;

pub(crate) mod compose;
pub(crate) mod data;
pub(crate) mod defaults;
pub(crate) mod delegated;
pub(crate) mod exprs;
pub(crate) mod intrinsics;
pub(crate) mod lambdas;
pub(crate) mod metadata;
pub(crate) mod nullsafe;
pub(crate) mod objects;
pub(crate) mod properties;
pub(crate) mod r8;
pub(crate) mod templates;
pub(crate) mod when_;

/// Where a row's pass runs in a round: its scope in the incremental rounds of
/// `docs/DECOMPILE.md` §10. The meaning of `dexrs_plugin::PassScope`, which this crate cannot
/// name (it sits below `dexrs-plugin`); `dexrs-decompile` maps one to the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RowScope {
    /// The pass rewrites inside method bodies only: it joins the incremental round's body
    /// passes.
    Body,
    /// The pass changes declarations (hides members, folds classes, builds properties): it
    /// joins the incremental round's class passes.
    Class,
}

/// Where a row runs in the whole-unit list of a round (`docs/KOTLIN.md` §3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RowPlace {
    /// Before `COMMON`'s "anonymous classes" row, which would otherwise fold a Kotlin lambda
    /// class into an object expression.
    BeforeAnonymousClasses,
    /// After `COMMON` and the plugin passes, in the order of `docs/KOTLIN.md` §4's sections.
    AfterCommon,
}

/// One row of the registry: a pass with its scope, its place and the section of
/// `docs/KOTLIN.md` §4 whose table holds it.
#[derive(Clone, Copy)]
pub struct KotlinRow {
    /// The pass; its name is the row's `pass` column without backticks.
    pub pass: &'static dyn Pass,
    /// Its scope in the incremental rounds.
    pub scope: RowScope,
    /// Its place in the whole-unit list.
    pub place: RowPlace,
    /// The section of `docs/KOTLIN.md` §4 (`"4.3"`).
    pub section: &'static str,
}

impl KotlinRow {
    /// A row placed after `COMMON`.
    #[must_use]
    pub const fn late(pass: &'static dyn Pass, scope: RowScope, section: &'static str) -> Self {
        Self {
            pass,
            scope,
            place: RowPlace::AfterCommon,
            section,
        }
    }

    /// A row placed before `COMMON`'s "anonymous classes" row.
    #[must_use]
    pub const fn early(pass: &'static dyn Pass, scope: RowScope, section: &'static str) -> Self {
        Self {
            pass,
            scope,
            place: RowPlace::BeforeAnonymousClasses,
            section,
        }
    }

    /// The pass.
    #[must_use]
    pub fn pass(&self) -> &'static dyn Pass {
        self.pass
    }

    /// The pass's name.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.pass.name()
    }

    /// Its scope in the incremental rounds.
    #[must_use]
    pub const fn scope(&self) -> RowScope {
        self.scope
    }

    /// Whether it runs before `COMMON`'s "anonymous classes" row.
    #[must_use]
    pub fn is_early(&self) -> bool {
        self.place == RowPlace::BeforeAnonymousClasses
    }
}

impl std::fmt::Debug for KotlinRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KotlinRow")
            .field("pass", &self.pass.name())
            .field("scope", &self.scope)
            .field("place", &self.place)
            .field("section", &self.section)
            .finish()
    }
}

/// A row that changes nothing, under its final name: the K1 form of every row, which the
/// stage owning its section replaces.
#[derive(Clone, Copy, Debug)]
pub struct NoOpRow {
    name: &'static str,
}

impl NoOpRow {
    /// A no-op row named `name`.
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self { name }
    }
}

impl Pass for NoOpRow {
    fn name(&self) -> &'static str {
        self.name
    }

    fn run(&self, _unit: &mut UnitAst, _facts: &UnitFacts<'_>, _fuel: &mut Fuel) -> bool {
        false
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }
}

/// Every `KOTLIN` row in registry order: §4.1 to §4.15, each section's rows in the order of
/// its table. The two early rows are listed in their sections; [`early`] gives them in the
/// order they run.
#[must_use]
pub fn passes() -> &'static [KotlinRow] {
    static ROWS: OnceLock<Vec<KotlinRow>> = OnceLock::new();
    ROWS.get_or_init(|| {
        let sections: [&[KotlinRow]; 15] = [
            metadata::ROWS,
            crate::coroutines::ROWS,
            lambdas::ROWS,
            compose::ROWS,
            defaults::ROWS,
            when_::ROWS,
            templates::ROWS,
            intrinsics::ROWS,
            properties::ROWS,
            objects::ROWS,
            data::ROWS,
            delegated::ROWS,
            nullsafe::ROWS,
            exprs::ROWS,
            r8::ROWS,
        ];
        sections.iter().flat_map(|s| s.iter().copied()).collect()
    })
}

/// The rows that run before `COMMON`'s "anonymous classes" row, in the order they run:
/// §4.3's class-lambda row, then §4.2's suspend-lambda row (`docs/KOTLIN.md` §3.2).
#[must_use]
pub fn early() -> &'static [KotlinRow] {
    static ROWS: OnceLock<Vec<KotlinRow>> = OnceLock::new();
    ROWS.get_or_init(|| {
        let mut rows: Vec<KotlinRow> = passes()
            .iter()
            .copied()
            .filter(KotlinRow::is_early)
            .collect();
        // §3.2 orders them class lambda first; sections would give §4.2 first.
        rows.sort_by_key(|r| u8::from(r.section != "4.3"));
        rows
    })
}

/// The rows that run after `COMMON`, in registry order.
pub fn late() -> impl Iterator<Item = &'static KotlinRow> {
    passes().iter().filter(|r| !r.is_early())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn names_are_unique_and_disjoint_from_common() {
        let mut seen = BTreeSet::new();
        for r in passes() {
            assert!(seen.insert(r.name()), "duplicate row {}", r.name());
            assert!(
                !dexrs_idioms::COMMON_ORDER.contains(&r.name()),
                "{}",
                r.name()
            );
            assert!(!r.name().contains('`'), "{}", r.name());
            assert_eq!(r.pass.targets(), &[IdiomTarget::Kotlin]);
        }
        assert_eq!(seen.len(), 88);
    }

    #[test]
    fn early_rows_are_class_lambda_then_suspend_lambda() {
        let names: Vec<_> = early().iter().map(KotlinRow::name).collect();
        assert_eq!(names, ["class lambda", "suspend lambda"]);
        assert!(early().iter().all(|r| r.scope == RowScope::Class));
        assert_eq!(late().count() + 2, passes().len());
    }

    #[test]
    fn sections_are_in_order() {
        let order: Vec<u32> = passes()
            .iter()
            .map(|r| r.section.trim_start_matches("4.").parse::<u32>().unwrap())
            .collect();
        assert!(order.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(order.first(), Some(&1));
        assert_eq!(order.last(), Some(&15));
    }
}
