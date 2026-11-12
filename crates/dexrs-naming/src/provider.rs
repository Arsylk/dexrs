//! The plugin's hooks: the name provider the plan asks for class, field and accessor names,
//! and the local name provider finish asks before every print (`docs/PLUGINS.md` §4.3).

use dexrs_ast::LocalDecl;
use dexrs_ir::{Def, MethodIr};
use dexrs_model::{FieldId, MethodId, Program, TypeId};
use dexrs_plugin::{Accessor, LocalNameProvider, NameProvider, NameView};

use crate::infer::{
    class_base_from_hierarchy, impl_name, name_for_descriptor_type, name_for_known_calls,
    name_for_type,
};
use crate::text::is_valid_and_printable;

/// The plugin's [`NameProvider`] (`SmartAliasProvider` and `SmartMethodNamingPass`): class
/// names from supertypes (`XImpl`, with `impl-naming`), field names from their types, and
/// verified trivial accessors (with `infer-method-names`). The plugin offers it with
/// `deobf-naming` on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SmartNames {
    /// Whether classes are named after their supertypes, and values of meaningless types
    /// after their type's hierarchy (`impl-naming`).
    pub impl_naming: bool,
    /// Whether accessors are recognised (`infer-method-names`).
    pub infer_method_names: bool,
}

/// One instance per option combination, for the hooks the plugin offers.
static NAMES: [SmartNames; 4] = [
    SmartNames::new(false, false),
    SmartNames::new(false, true),
    SmartNames::new(true, false),
    SmartNames::new(true, true),
];

impl SmartNames {
    /// The provider with these options.
    #[must_use]
    pub const fn new(impl_naming: bool, infer_method_names: bool) -> Self {
        Self {
            impl_naming,
            infer_method_names,
        }
    }

    /// The program-lifetime instance with these options.
    #[must_use]
    pub fn of(impl_naming: bool, infer_method_names: bool) -> &'static Self {
        match (impl_naming, infer_method_names) {
            (false, false) => &NAMES[0],
            (false, true) => &NAMES[1],
            (true, false) => &NAMES[2],
            (true, true) => &NAMES[3],
        }
    }
}

impl NameProvider for SmartNames {
    /// `<SimpleName>Impl` from the class's hierarchy (`docs/PLUGINS.md` §6.3), with
    /// `impl-naming`.
    fn class_base(&self, program: &Program<'_>, ty: TypeId) -> Option<Box<str>> {
        if !self.impl_naming {
            return None;
        }
        let base = class_base_from_hierarchy(program, ty)?;
        impl_name(&base).map(Into::into)
    }

    /// The variable name of the field's type, read through `names` (`docs/PLUGINS.md`
    /// §6.3). A field whose generic signature declares it of a type variable (`T x;`, or
    /// an array of one) gets none, as the plugin read jadx's generic field type.
    fn field_base(
        &self,
        program: &Program<'_>,
        names: &dyn NameView,
        f: FieldId,
    ) -> Option<Box<str>> {
        let sym = program.symbols().get_field(f)?;
        let generic_variable = program
            .field_decl(f)
            .and_then(|d| d.signature)
            .is_some_and(|sig| sig.trim_start_matches('[').starts_with('T'));
        if generic_variable {
            return None;
        }
        let name = name_for_descriptor_type(program, names, sym.ty, self.impl_naming)?;
        is_valid_and_printable(&name).then(|| name.into())
    }

    /// The accessor `ir` shows, with `infer-method-names` (`docs/PLUGINS.md` §6.4).
    fn accessor(&self, program: &Program<'_>, m: MethodId, ir: &MethodIr) -> Option<Accessor> {
        if !self.infer_method_names {
            return None;
        }
        crate::accessor::detect(program, m, ir)
    }

    fn infers_accessors(&self) -> bool {
        self.infer_method_names
    }
}

/// The plugin's [`LocalNameProvider`] (`SmartVarNamingPass`): a local's defining call, else
/// its type (`docs/PLUGINS.md` §6.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SmartLocals {
    /// Whether values of meaningless types are named after their type's hierarchy
    /// (`impl-naming`).
    pub impl_naming: bool,
}

/// One instance per option value, for the hooks the plugin offers.
static LOCALS: [SmartLocals; 2] = [SmartLocals::new(false), SmartLocals::new(true)];

impl SmartLocals {
    /// The provider with this option.
    #[must_use]
    pub const fn new(impl_naming: bool) -> Self {
        Self { impl_naming }
    }

    /// The program-lifetime instance with this option.
    #[must_use]
    pub fn of(impl_naming: bool) -> &'static Self {
        if impl_naming { &LOCALS[1] } else { &LOCALS[0] }
    }
}

impl LocalNameProvider for SmartLocals {
    /// The name the defining calls of the local's values give, else the name of its type.
    /// A catch parameter (a local holding a handler's caught exception) gets none: jadx
    /// names it `e` (`ModVisitor.processMoveException`) before the plugin's pass, which then
    /// keeps a name it finds (`SmartVarNamingPass.shouldName`), so the printer's own `e`
    /// stands.
    fn propose(
        &self,
        program: &Program<'_>,
        names: &dyn NameView,
        ir: &MethodIr,
        decl: &LocalDecl,
    ) -> Option<Box<str>> {
        let caught = decl
            .values
            .iter()
            .any(|&v| matches!(ir.value(v).map(|x| x.def), Some(Def::Exception(_))));
        if caught {
            return None;
        }
        let base = name_for_known_calls(program, ir, &decl.values)
            .or_else(|| name_for_type(program, names, &decl.ty, self.impl_naming))?;
        is_valid_and_printable(&base).then(|| base.into())
    }
}
