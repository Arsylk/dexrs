//! Naming hooks (`docs/PLUGINS.md` §4.3): providers propose base names, and the plan's alias
//! table and the printer's namer decide every printed name.

use dexrs_ast::LocalDecl;
use dexrs_ir::MethodIr;
use dexrs_model::{FieldId, MethodId, Program, TypeId};

/// The printed names decided so far, as a provider may read them: the plan's alias table.
pub trait NameView {
    /// The printed simple name of class `ty`.
    fn class_simple_name(&self, ty: TypeId) -> &str;
}

/// A trivial accessor a [`NameProvider`] recognised (`docs/PLUGINS.md` §6.4): it reads or
/// writes `field`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Accessor {
    /// The field the method reads or writes.
    pub field: FieldId,
    /// Whether the method writes the field (`set<Field>`) rather than reading it
    /// (`get<Field>`).
    pub setter: bool,
}

/// Proposes base names for classes and fields, and recognises accessors, where the alias
/// table would otherwise print a derived name (`C<id>`, `f<id>`, `m<id>`). A proposal is only
/// a candidate: the table refuses one that is not a Java identifier, is a keyword or a
/// restricted identifier, or that a rule of `docs/DECOMPILE.md` §2 would rename, and resolves
/// collisions by its own scheme. Every answer is a pure function of the arguments.
pub trait NameProvider: Send + Sync {
    /// A base name for class `ty`, `None` for none.
    fn class_base(&self, program: &Program<'_>, ty: TypeId) -> Option<Box<str>>;

    /// A base name for field `f`; `names` gives the printed class names, every class alias
    /// being decided before any field is asked about.
    fn field_base(
        &self,
        program: &Program<'_>,
        names: &dyn NameView,
        f: FieldId,
    ) -> Option<Box<str>>;

    /// The accessor method `m` is, judged from `ir` (its `ir_of`), `None` when it is none.
    fn accessor(&self, program: &Program<'_>, m: MethodId, ir: &MethodIr) -> Option<Accessor>;

    /// Whether [`accessor`](Self::accessor) can answer anything but `None`. The plan reads
    /// the IR of the methods it would ask about only when it can, so a provider that never
    /// recognises accessors costs no lift. The default is `true`.
    fn infers_accessors(&self) -> bool {
        true
    }
}

/// Proposes base names for locals and parameters. Finish asks it immediately before every
/// print of a round, for every local and parameter other than `this` whose hint the printer
/// would not take, with the plan's alias table as `names` and the IR of the method that
/// defines the local's values. Asking again gives the same answer; the printer's namer then
/// applies uniqueness, field shadowing and the avoidance of type and root-package names.
pub trait LocalNameProvider: Send + Sync {
    /// A base name for `decl`, `None` for none.
    fn propose(
        &self,
        program: &Program<'_>,
        names: &dyn NameView,
        ir: &MethodIr,
        decl: &LocalDecl,
    ) -> Option<Box<str>>;
}
