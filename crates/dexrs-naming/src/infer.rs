//! Type and call based names (`TypeNameInference.java` of `jadx-smart-var-naming` 1.1.2),
//! over the dexrs program model and IR.

use std::collections::BTreeSet;

use dexrs_ast::JType;
use dexrs_ir::{Def, InvokeKind, InvokeTarget, MethodIr, Op, ValueId};
use dexrs_model::{ClassId, Program, ProgramValue, Resolution, TypeId};
use dexrs_plugin::NameView;

use crate::known::{
    capitalize_first, is_meaningful_short_name, known_type_name, name_from_checked_class,
};
use crate::text::{
    key_mode, keyed_name, member_to_var_base, reflection_suffix, system_service_name, with_suffix,
};

/// How many classes the walk up a class's superclass chain for its class name visits
/// (`HIERARCHY_WALK_LIMIT`).
pub(crate) const HIERARCHY_WALK_LIMIT: usize = 20;

/// The descriptor of `ty`, `None` for an id the program does not hold.
pub(crate) fn descriptor<'p>(program: &'p Program<'_>, ty: TypeId) -> Option<&'p str> {
    let s = program.symbols();
    s.get_type_string(ty).and_then(|t| s.get_string(t))
}

/// The dotted binary name of class type `ty` (`java.util.Map$Entry`), `None` when `ty` is
/// no class type.
pub(crate) fn dotted(program: &Program<'_>, ty: TypeId) -> Option<String> {
    let d = descriptor(program, ty)?;
    let inner = d.strip_prefix('L')?.strip_suffix(';')?;
    Some(inner.replace('/', "."))
}

/// Whether `ty` is `java.lang.Object`.
fn is_object(program: &Program<'_>, ty: TypeId) -> bool {
    descriptor(program, ty) == Some("Ljava/lang/Object;")
}

/// The base name of a variable of type `ty` (`TypeNameInference.varNameForType`): none for
/// a primitive, a type variable or a type Java cannot write; `<element>Arr` for an array,
/// from its innermost element type; for a class type the known-types table, else, when
/// `impl_naming` is on and the printed simple name is not meaningful, the class's hierarchy
/// ([`name_from_hierarchy`]), else the printed simple name decapitalised.
pub(crate) fn name_for_type(
    program: &Program<'_>,
    names: &dyn NameView,
    ty: &JType,
    impl_naming: bool,
) -> Option<String> {
    match ty {
        JType::Array(inner) => {
            let mut element: &JType = inner;
            while let JType::Array(next) = element {
                element = next;
            }
            let base = name_for_type(program, names, element, impl_naming)?;
            Some(format!("{base}Arr"))
        }
        JType::Class { ty, .. } => name_for_class(program, names, *ty, impl_naming),
        JType::Prim(_)
        | JType::TypeVar { .. }
        | JType::Wildcard(_)
        | JType::Null
        | JType::Intersection(_) => None,
    }
}

/// [`name_for_type`] of a field or other value whose type is descriptor type `ty`.
pub(crate) fn name_for_descriptor_type(
    program: &Program<'_>,
    names: &dyn NameView,
    ty: TypeId,
    impl_naming: bool,
) -> Option<String> {
    let s = program.symbols();
    let d = descriptor(program, ty)?;
    if d.starts_with('[') {
        let element = s.element_type(ty)?;
        if !descriptor(program, element)?.starts_with('L') {
            return None;
        }
        let base = name_for_class(program, names, element, impl_naming)?;
        return Some(format!("{base}Arr"));
    }
    if !d.starts_with('L') {
        return None;
    }
    name_for_class(program, names, ty, impl_naming)
}

/// [`name_for_type`] of class type `ty`.
fn name_for_class(
    program: &Program<'_>,
    names: &dyn NameView,
    ty: TypeId,
    impl_naming: bool,
) -> Option<String> {
    let fqn = dotted(program, ty)?;
    if let Some(known) = known_type_name(&fqn) {
        return Some(known.to_owned());
    }
    let short = names.class_simple_name(ty);
    if impl_naming && !is_meaningful_short_name(short) {
        if let Some(h) = name_from_hierarchy(program, names, ty) {
            return Some(h);
        }
    }
    Some(name_from_checked_class(short))
}

/// The name of a variable of class `ty` whose own name says nothing
/// (`TypeNameInference.varNameFromHierarchy`): for a class the program defines, its
/// superclass's name when the superclass is not `java.lang.Object` and is known or
/// meaningful, else the first known or meaningful interface's name and `Impl`.
fn name_from_hierarchy(program: &Program<'_>, names: &dyn NameView, ty: TypeId) -> Option<String> {
    let def = program.class(ty)?;
    if let Some(sup) = def.superclass.filter(|&s| !is_object(program, s)) {
        if let Some(n) = known_or_meaningful(program, names, sup) {
            return Some(n);
        }
    }
    def.interfaces
        .iter()
        .find_map(|&i| known_or_meaningful(program, names, i))
        .map(|n| format!("{n}Impl"))
}

/// The known name of class `ty`, else its printed simple name decapitalised when that is
/// meaningful (`TypeNameInference.varNameForKnownOrMeaningful`).
fn known_or_meaningful(program: &Program<'_>, names: &dyn NameView, ty: TypeId) -> Option<String> {
    let fqn = dotted(program, ty)?;
    if let Some(known) = known_type_name(&fqn) {
        return Some(known.to_owned());
    }
    let short = names.class_simple_name(ty);
    is_meaningful_short_name(short).then(|| name_from_checked_class(short))
}

/// The base of a class name from the hierarchy of class `ty`
/// (`TypeNameInference.classBaseFromHierarchy`, which the caller completes with `Impl`):
/// walking from the class up its superclass chain through the classes the program defines
/// (at most [`HIERARCHY_WALK_LIMIT`]), at each class first its interfaces, then its
/// superclass, the first known supertype with a meaningful simple name gives that name
/// capitalised. A type is known when the known-types table lists it or the framework class
/// set defines it (`docs/PLUGINS.md` §6.3: the plugin's package-prefix test is replaced).
pub(crate) fn class_base_from_hierarchy(program: &Program<'_>, ty: TypeId) -> Option<String> {
    let mut current = program.class(ty);
    let mut walked = 0;
    while let Some(def) = current {
        if walked >= HIERARCHY_WALK_LIMIT {
            break;
        }
        walked += 1;
        if let Some(n) = def
            .interfaces
            .iter()
            .find_map(|&i| known_supertype_name(program, i))
        {
            return Some(n);
        }
        let sup = def.superclass.filter(|&s| !is_object(program, s))?;
        if let Some(n) = known_supertype_name(program, sup) {
            return Some(n);
        }
        current = program.class(sup);
    }
    None
}

/// The capitalised simple name of supertype `ty` when it is known and meaningful
/// (`TypeNameInference.knownSupertypeShortName`). The simple name is the binary name's part
/// after its last `.` or `$`.
fn known_supertype_name(program: &Program<'_>, ty: TypeId) -> Option<String> {
    let fqn = dotted(program, ty)?;
    if known_type_name(&fqn).is_none() && !program.is_framework(ty) {
        return None;
    }
    let short = fqn.rsplit(['.', '$']).next().unwrap_or(&fqn);
    is_meaningful_short_name(short).then(|| capitalize_first(short))
}

/// The name the defining calls of `values` give (`TypeNameInference.varNameForKnownCallResult`):
/// of the values a call defines, those whose call names its result must all give one name,
/// and at least one must; values defined otherwise are ignored.
pub(crate) fn name_for_known_calls(
    program: &Program<'_>,
    ir: &MethodIr,
    values: &[ValueId],
) -> Option<String> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    for &v in values {
        let Some(Def::Inst(i)) = ir.value(v).map(|x| x.def) else {
            continue;
        };
        let Some(Op::Invoke {
            dst: Some(dst),
            kind,
            target,
            args,
        }) = ir.inst(i).map(|x| x.op)
        else {
            continue;
        };
        if dst != v {
            continue;
        }
        if let Some(n) = name_for_call(program, ir, kind, target, ir.operands_of(args)) {
            names.insert(n);
            if names.len() > 1 {
                return None;
            }
        }
    }
    names.pop_first()
}

/// The callee of a call: its class (dotted), name and return descriptor.
fn callee(
    program: &Program<'_>,
    ir: &MethodIr,
    target: InvokeTarget,
) -> Option<(String, String, String)> {
    let s = program.symbols();
    match target {
        InvokeTarget::Method(m) => {
            let sym = s.get_method(m)?;
            let class = dotted(program, sym.class)?;
            let name = s.get_string(sym.name)?.to_owned();
            let ret = descriptor(program, s.get_proto(sym.proto)?.ret)?.to_owned();
            Some((class, name, ret))
        }
        InvokeTarget::Extern(e) => {
            let ext = ir.extern_method(e)?;
            let class = dotted(program, ext.class)?;
            let (_, ret) = ext.descriptor_parts()?;
            Some((class, ext.name.to_string(), ret.to_owned()))
        }
        InvokeTarget::Polymorphic { .. } | InvokeTarget::CallSite(_) => None,
    }
}

/// The name one call gives its result: a reflective member lookup, `getSystemService`
/// (whatever its class: dexrs decides nothing from a package name) or a keyed lookup, each
/// with a constant string as its first declared argument.
fn name_for_call(
    program: &Program<'_>,
    ir: &MethodIr,
    kind: InvokeKind,
    target: InvokeTarget,
    args: &[ValueId],
) -> Option<String> {
    let (class, name, ret) = callee(program, ir, target)?;
    let first = usize::from(kind != InvokeKind::Static);
    let key = constant_string(program, ir, *args.get(first)?)?;
    if let Some(suffix) = reflection_suffix(&class, &name, &ret) {
        return member_to_var_base(&key, suffix);
    }
    if name == "getSystemService" {
        return system_service_name(&key);
    }
    let mode = key_mode(&class, &name)?;
    keyed_name(mode, &key)
}

/// The constant string `v` holds (`InsnUtils.getConstValueByArg`): a string constant of
/// the IR (a pool string or a `Text` the deobfuscation stage folded, read through
/// `MethodIr::const_string`), or a static read of a `static final` field the program
/// defines whose static value is a string. Lone surrogates read as U+FFFD (the symbol
/// table's lossy text for a pool string), which no name keeps.
fn constant_string(program: &Program<'_>, ir: &MethodIr, v: ValueId) -> Option<String> {
    let s = program.symbols();
    if let Some(units) = ir.const_string(s, v) {
        return Some(String::from_utf16_lossy(&units));
    }
    let Def::Inst(i) = ir.value(v)?.def else {
        return None;
    };
    let Op::StaticGet {
        dst,
        field: dexrs_ir::FieldTarget::Field(field),
        ..
    } = ir.inst(i)?.op
    else {
        return None;
    };
    if dst != v {
        return None;
    }
    let (class, def): (ClassId, usize) = match program.resolve_field(field) {
        Resolution::Defined { class, def }
        | Resolution::DefinedInSuper {
            found: class, def, ..
        } => (class, def),
        _ => return None,
    };
    let fd = program.get_class_by_id(class)?.fields.get(def)?;
    if !(fd.access.is_static() && fd.access.is_final()) {
        return None;
    }
    match program.field_decl(fd.id)?.constant? {
        ProgramValue::String(text) => s.get_string(text).map(str::to_owned),
        _ => None,
    }
}

/// `with_suffix`, re-exported for the providers.
pub(crate) fn impl_name(base: &str) -> Option<String> {
    with_suffix(base, "Impl")
}
