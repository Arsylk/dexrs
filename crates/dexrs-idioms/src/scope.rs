//! [`Scope`]: where an expression is typed (`docs/DECOMPILE.md` §8).

use dexrs_ast::{
    ClassAst, FieldAst, JType, LocalDecl, LocalId, MethodAst, SynthMethodAst, UnitAst,
};
use dexrs_model::{MethodId, Program, TypeId};
use dexrs_types::UnitSignatures;

use crate::facts::UnitFacts;
use crate::index::UnitIndex;
use crate::plan::KnownTypes;

/// The context of a printed expression: the unit's facts, the enclosing class and method,
/// and the local table whose entries are in scope (`java_type` reads a local's type from
/// it).
///
/// A caller that types many bodies or expressions of one unit builds a [`UnitIndex`] of it
/// once and gives it to every scope ([`with_index`](Self::with_index)): the typing rules
/// then find the unit's declarations without scanning it.
#[derive(Clone, Copy, Debug)]
pub struct Scope<'a> {
    facts: &'a UnitFacts<'a>,
    unit: Option<&'a UnitAst>,
    index: Option<&'a UnitIndex<'a>>,
    class: TypeId,
    method: Option<MethodId>,
    is_static: bool,
    ret: Option<&'a JType>,
    locals: &'a [LocalDecl],
    synth: Option<&'a SynthMethodAst>,
}

impl<'a> Scope<'a> {
    /// A scope inside class `class`, outside any method, with no locals.
    #[must_use]
    pub const fn new(facts: &'a UnitFacts<'a>, class: TypeId) -> Self {
        Self {
            facts,
            unit: None,
            index: None,
            class,
            method: None,
            is_static: false,
            ret: None,
            locals: &[],
            synth: None,
        }
    }

    /// The scope of the body of `method`, a member of `class` in `unit`.
    #[must_use]
    pub fn for_method(
        facts: &'a UnitFacts<'a>,
        unit: &'a UnitAst,
        class: &'a ClassAst,
        method: &'a MethodAst,
    ) -> Self {
        Self {
            facts,
            unit: Some(unit),
            index: None,
            class: class.ty,
            method: Some(method.id),
            is_static: method.kind.is_static(),
            ret: Some(&method.ret),
            locals: method.body.locals.as_slice(),
            synth: None,
        }
    }

    /// The scope of a synthesised method of `class` in `unit`.
    #[must_use]
    pub fn for_synth(
        facts: &'a UnitFacts<'a>,
        unit: &'a UnitAst,
        class: &'a ClassAst,
        method: &'a SynthMethodAst,
    ) -> Self {
        Self {
            facts,
            unit: Some(unit),
            index: None,
            class: class.ty,
            method: None,
            is_static: method.access.is_static(),
            ret: Some(&method.ret),
            locals: method.body.locals.as_slice(),
            synth: Some(method),
        }
    }

    /// The scope of the initialiser of `field`, a member of `class` in `unit`.
    #[must_use]
    pub fn for_field(
        facts: &'a UnitFacts<'a>,
        unit: &'a UnitAst,
        class: &'a ClassAst,
        field: &'a FieldAst,
    ) -> Self {
        Self {
            facts,
            unit: Some(unit),
            index: None,
            class: class.ty,
            method: None,
            is_static: field.access.is_static(),
            ret: None,
            locals: field.locals.as_slice(),
            synth: None,
        }
    }

    /// The same scope, with the unit's declarations available (the parameters of the unit's
    /// own methods as printed, its synthesised methods, its classes' type parameters).
    #[must_use]
    pub const fn with_unit(mut self, unit: &'a UnitAst) -> Self {
        self.unit = Some(unit);
        self
    }

    /// The same scope, with `index`'s unit as the unit and `index` to find its declarations.
    #[must_use]
    pub const fn with_index(mut self, index: &'a UnitIndex<'a>) -> Self {
        self.unit = Some(index.unit());
        self.index = Some(index);
        self
    }

    /// The same scope inside method `method`, static or not.
    #[must_use]
    pub const fn with_method(mut self, method: MethodId, is_static: bool) -> Self {
        self.method = Some(method);
        self.is_static = is_static;
        self
    }

    /// The same scope with `ret` as the type `return` statements must fit.
    #[must_use]
    pub const fn with_return(mut self, ret: &'a JType) -> Self {
        self.ret = Some(ret);
        self
    }

    /// The same scope with `locals` as the local table.
    #[must_use]
    pub const fn with_locals(mut self, locals: &'a [LocalDecl]) -> Self {
        self.locals = locals;
        self
    }

    /// The unit's facts.
    #[must_use]
    pub const fn facts(&self) -> &'a UnitFacts<'a> {
        self.facts
    }

    /// The program.
    #[must_use]
    pub const fn program(&self) -> &'a Program<'a> {
        self.facts.program
    }

    /// The unit's signatures.
    #[must_use]
    pub const fn sigs(&self) -> &'a UnitSignatures {
        self.facts.sigs
    }

    /// The types Java's rules name.
    #[must_use]
    pub fn known(&self) -> &'a KnownTypes {
        self.facts.plan.known()
    }

    /// The unit, when the scope has it.
    #[must_use]
    pub const fn unit(&self) -> Option<&'a UnitAst> {
        self.unit
    }

    /// The index of the unit, when the scope has one ([`with_index`](Self::with_index)).
    #[must_use]
    pub const fn index(&self) -> Option<&'a UnitIndex<'a>> {
        self.index
    }

    /// The enclosing class.
    #[must_use]
    pub const fn class(&self) -> TypeId {
        self.class
    }

    /// The enclosing method, `None` in a field initialiser or a synthesised method.
    #[must_use]
    pub const fn method(&self) -> Option<MethodId> {
        self.method
    }

    /// Whether the code has no `this` (a static method, the static initialiser, a static
    /// field's initialiser).
    #[must_use]
    pub const fn is_static(&self) -> bool {
        self.is_static
    }

    /// The type `return` statements must fit, `None` outside a method.
    #[must_use]
    pub const fn ret(&self) -> Option<&'a JType> {
        self.ret
    }

    /// The local table.
    #[must_use]
    pub const fn locals(&self) -> &'a [LocalDecl] {
        self.locals
    }

    /// The synthesised method whose code this is, when it is one.
    #[must_use]
    pub const fn synth(&self) -> Option<&'a SynthMethodAst> {
        self.synth
    }

    /// The declared type of local `id`.
    #[must_use]
    pub fn local_type(&self, id: LocalId) -> Option<&'a JType> {
        self.locals.get(id.index()).map(|d| &d.ty)
    }
}
