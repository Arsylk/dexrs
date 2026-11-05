//! What the passes of one unit read besides its AST: the program, the plan, the unit's
//! generic signatures and the per-method facts (`docs/DECOMPILE.md` §8).

use std::borrow::Cow;

use dexrs_ast::Tier;
use dexrs_ir::MethodIr;
use dexrs_model::{ClassId, MethodId, Program, Symbols, TypeId};
use dexrs_types::{TypeTable, UnitSignatures};

use crate::plan::{Plan, RefKey, UnitId, UnitPlan};
use crate::refs::referring_classes;

/// What the pipeline knows about one method of the unit, besides its AST.
#[derive(Clone, Debug)]
pub struct MethodFacts {
    /// The method.
    pub method: MethodId,
    /// Its lifted IR; `None` when lifting failed or the method has no code.
    pub ir: Option<MethodIr>,
    /// Its type table; `None` without an IR.
    pub types: Option<TypeTable>,
    /// The tier its body was built at.
    pub tier: Tier,
}

/// What every pass of a unit reads: the finished program, the plan, the unit's signatures,
/// the facts of the unit's methods and a way to lift a method outside the unit.
///
/// `methods` is kept sorted by method id by whoever builds the facts
/// ([`MethodFacts::sort`] does it); [`method`](Self::method) relies on it.
#[derive(Clone, Copy)]
pub struct UnitFacts<'p> {
    /// The program, finished, with its reverse-reference index built.
    pub program: &'p Program<'p>,
    /// The plan.
    pub plan: &'p Plan,
    /// The generic declarations of the unit (`docs/DECOMPILE.md` §5).
    pub sigs: &'p UnitSignatures,
    /// The facts of the unit's methods, sorted by method id.
    pub methods: &'p [MethodFacts],
    /// Lifts a method outside the unit (an enum's `<clinit>` for an enum switch); not
    /// cached, so a pass calls it once per method it needs.
    pub lift_other: &'p (dyn Fn(MethodId) -> Option<MethodIr> + Sync),
    /// The unit the passes run on.
    pub unit: UnitId,
}

impl std::fmt::Debug for UnitFacts<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UnitFacts")
            .field("unit", &self.unit)
            .field("methods", &self.methods.len())
            .finish_non_exhaustive()
    }
}

impl MethodFacts {
    /// Sorts `facts` by method id, as [`UnitFacts::methods`] requires.
    pub fn sort(facts: &mut [Self]) {
        facts.sort_by_key(|m| m.method);
    }
}

impl<'p> UnitFacts<'p> {
    /// The program's symbols.
    #[must_use]
    pub fn symbols(&self) -> &'p Symbols {
        self.program.symbols()
    }

    /// The facts of method `m` of the unit.
    #[must_use]
    pub fn method(&self, m: MethodId) -> Option<&'p MethodFacts> {
        let methods: &'p [MethodFacts] = self.methods;
        methods
            .binary_search_by_key(&m, |f| f.method)
            .ok()
            .and_then(|i| methods.get(i))
    }

    /// The IR of method `m`: the unit's own when `m` is one of its methods, otherwise
    /// lifted through [`lift_other`](Self::lift_other) (not cached).
    #[must_use]
    pub fn ir(&self, m: MethodId) -> Option<Cow<'p, MethodIr>> {
        if let Some(f) = self.method(m) {
            return f.ir.as_ref().map(Cow::Borrowed);
        }
        (self.lift_other)(m).map(Cow::Owned)
    }

    /// The unit's plan entry.
    #[must_use]
    pub fn unit_plan(&self) -> Option<&'p UnitPlan> {
        self.plan.unit(self.unit)
    }

    /// Whether `class` belongs to the unit.
    #[must_use]
    pub fn in_unit(&self, class: ClassId) -> bool {
        self.plan.unit_of(class) == Some(self.unit)
    }

    /// Whether the class that `ty` names is defined and belongs to the unit.
    #[must_use]
    pub fn type_in_unit(&self, ty: TypeId) -> bool {
        self.program.class_id(ty).is_some_and(|c| self.in_unit(c))
    }

    /// Whether every reference to `key` in the program lies in the unit: every class whose
    /// code or declarations refer to it ([`referring_classes`]) belongs to the unit. A pass
    /// may fold or hide a class or member only then (`docs/DECOMPILE.md` §2).
    #[must_use]
    pub fn all_refs_in_unit(&self, key: RefKey) -> bool {
        referring_classes(self.program, self.plan.decl_refs(), key)
            .into_iter()
            .all(|c| self.in_unit(c))
    }
}
