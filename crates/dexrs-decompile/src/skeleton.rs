//! Class assembly (`docs/DECOMPILE.md` §9): the `UnitAst` of a unit from the plan, the
//! declarations view and the methods' bodies at their current tiers.
//!
//! - **Nesting.** Member classes are members of the class their `EnclosingClass` names;
//!   local and anonymous classes and the synthetic classes of rule (2) are left to the
//!   passes and to finish, which places what no pass placed.
//! - **Modifiers.** A nested class takes its `InnerClass` flags; a member class with no
//!   constructor taking its enclosing class first prints `static`. The `ACC_ENUM` flag makes
//!   an enum only of a class that extends `java.lang.Enum` (or a constant body of an enum):
//!   R8's enum unboxing leaves it on the `InnerClass` flags of a holder of `int` constants or
//!   of an ordinal switch map over `java.lang.Object`, which prints as an ordinary class.
//! - **Members.** Static fields, instance fields, the static initialiser, then constructors
//!   and methods in DEX order, then member classes.
//! - **Static values.** A static field's `static_values` entry is its initialiser when it
//!   is not the type's default or the field is final, unless `<clinit>` assigns the field
//!   (a default entry is then d8's filler, and a final field must not be assigned twice).
//!   A static final field with neither gets its type's default. What `<clinit>` assigns
//!   comes from its IR whatever its tier: a field a fallback `<clinit>` assigns stays
//!   blank (the stub keeps it definitely assigned; an interface's gets
//!   `dexrs$clinitFailed()`), never a default that javac would inline as a constant.
//!   Without an IR every static final field without a non-default entry counts as
//!   assigned.
//! - **Declarations.** Generic signatures through the unit's signatures (erased for the
//!   `erase_class` classes), `throws` from the plan, annotations of `RUNTIME` and `BUILD`
//!   visibility, `AnnotationDefault`, `MethodParameters` names and `final`,
//!   `PermittedSubclasses`. An erased annotation type keeps its elements' `default`
//!   values (no annotation) and its `@Retention`, `@Target`, `@Documented` and
//!   `@Inherited`, which other units' uses depend on.
//! - **Members not printed.** A bridge javac regenerates is hidden (`plan::bridges`), also
//!   one forwarding to a method the class inherits; one that needs the class's generic
//!   header prints when that header falls back to its erasure.
//! - **Supertypes R8 left unimplemented.** The erased form R8 kept of a method a generic
//!   supertype requires prints with the supertype's substituted types
//!   ([`crate::supertypes`]).
//! - **Classes R8 left without a constructor.** A class (not an interface, enum, enum
//!   constant body or record) without a constructor whose superclass has no accessible
//!   constructor without parameters, so that javac's default constructor would not compile,
//!   gets a synthesised constructor without parameters, among its constructors: `private`,
//!   or `protected` when a program class extends it (javac's default constructor of a
//!   subclass R8 left without one as well calls it); the stub's `super(<cast defaults>)`
//!   (`docs/DECOMPILE.md` §11) followed by `throw new AssertionError("dex-rs: no
//!   constructor in the input")`, declaring what the superclass constructor declares.
//!   Nothing runs it, since no instance of the class is ever created (it has no constructor
//!   in the input); the source map marks it and `report.json` lists its class.
//! - **Constructors R8 removed.** A class the program creates (or extends) through a
//!   constructor of a class above it gets a synthesised constructor passing its parameters
//!   to that one for each ([`stubs::passed_ctor`], [`crate::plan`]'s table), and then none of
//!   the throwing kind above.
//! - **Stubs.** A record's canonical constructor stubbed at tier 3 or 4 keeps the compact
//!   form when its `MethodParameters` mark every parameter `MANDATED` (javac's sign of a
//!   compact constructor), since its throwing body is a valid compact body. A stubbed
//!   constructor of a class the plan's inner table makes inner and that another unit
//!   creates or extends leaves out the parameters the table drops (the outer instance and
//!   the captures), as that unit's `o.new C(..)` and `o.super(..)` do (`docs/DECOMPILE.md`
//!   §8); such a class always prints non-static. One only its own unit refers to keeps
//!   them, as its creation sites do when the inner-classes pass refuses a stubbed
//!   constructor.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Body, ClassAst, ClassNesting, FieldAst, HiddenReason, HideKind, JParam, JType, JTypeParam,
    LocalDecl, LocalId, MemberAst, MemberKey, MethodAst, MethodKind, SynthMethodAst, Tier, UnitAst,
};
use dexrs_idioms::{ClassAccess, MissingName, RefKey, referring_classes, type_to_jtype};
use dexrs_ir::Op;
use dexrs_model::{AccessFlags, ClassDef, FieldId, MethodId, Prim, Program, Resolution, TypeId};
use dexrs_types::{Type, TypeParam};

use crate::annotations::{self, Val};
use crate::driver::{ClassInfo, Cx, MethodState};
use crate::names::{default_value, jtype_of, method_kind};
use crate::stubs;
use crate::values;

/// Builds the unit's AST with every method at its state's tier.
pub(crate) fn build(cx: &Cx<'_, '_>, states: &[MethodState]) -> UnitAst {
    let by_id: BTreeMap<MethodId, &MethodState> = states.iter().map(|s| (s.id, s)).collect();
    let mut classes: Vec<ClassAst> = cx
        .classes
        .iter()
        .map(|info| class_ast(cx, info, &by_id))
        .collect();
    // Member classes join their enclosing class's members; a local or anonymous class the
    // alias table makes a member is left to the passes and to finish, like the others.
    let members: Vec<(TypeId, dexrs_model::ClassId)> = cx
        .classes
        .iter()
        .filter(|i| i.declared == ClassNesting::Member && !i.joined)
        .filter_map(|i| i.outer.map(|o| (o, i.def.id)))
        .collect();
    let by_type: BTreeMap<TypeId, usize> =
        classes.iter().enumerate().map(|(i, c)| (c.ty, i)).collect();
    for (outer, id) in members {
        if let Some(c) = by_type.get(&outer).and_then(|&i| classes.get_mut(i)) {
            c.members.push(MemberAst::Class(id));
        }
    }
    let mut unit = UnitAst::new(cx.top, classes);
    if cx.target == dexrs_idioms::IdiomTarget::Kotlin {
        if let Some(planned) = crate::kotlin_plan::of(cx.plan) {
            unit.kotlin = Some(crate::kotlin_plan::kotlin_unit_meta(
                &planned.program,
                &planned.units,
                cx.program,
                cx.plan.aliases(),
                cx.unit,
                cx.top,
            ));
        }
    }
    unit
}

/// Builds method `m` of the unit as [`build`] lays it out at its state's current tier: a
/// fresh body from its structured form, or its fallback stub. `None` for a method the unit
/// does not define.
pub(crate) fn method(cx: &Cx<'_, '_>, st: &MethodState) -> Option<MethodAst> {
    let info = cx.info(st.class)?;
    info.def.methods.get(st.index)?;
    Some(method_ast(
        cx,
        info,
        st.index,
        st,
        header(cx, info).is_some(),
    ))
}

/// The `MANDATED` flag of a `MethodParameters` entry (JVMS §4.7.24): javac sets it on
/// every parameter of a compact canonical constructor.
const ACC_MANDATED: u32 = 0x8000;

/// Whether the stub of method `m` (tier 3 or 4) of class `info` keeps the compact form of a
/// record's canonical constructor: it is the canonical constructor, has parameters, no
/// type parameters and no `throws` clause, and the DEX `MethodParameters` (`params`) mark
/// every parameter `MANDATED`, as javac does for a compact constructor only. The stub's
/// body only throws, which a compact constructor may do (no explicit constructor call, no
/// `return`, no component field written), so the flag survives a tier drop and the
/// recompiled constructor keeps its `MANDATED` parameters (`docs/DECOMPILE.md` §11).
fn compact_stub(
    info: &ClassInfo<'_>,
    m: &MethodAst,
    params: Option<&[dexrs_model::ParamDecl]>,
) -> bool {
    m.kind == MethodKind::Constructor
        && info
            .record
            .as_ref()
            .is_some_and(|r| r.canonical == Some(m.id))
        && m.type_params.is_empty()
        && m.throws.is_empty()
        && !m.params.is_empty()
        && params.is_some_and(|ps| {
            ps.len() == m.params.len() && ps.iter().all(|p| p.access.bits() & ACC_MANDATED != 0)
        })
}

/// The source type of a `dexrs-types` type, `None` when it holds a hole.
pub(crate) fn source_type(cx: &Cx<'_, '_>, t: &Type) -> Option<JType> {
    type_to_jtype(t, &cx.sigs)
}

fn type_params(cx: &Cx<'_, '_>, tps: &[TypeParam]) -> Option<Vec<JTypeParam>> {
    let object = cx.program.object_type();
    tps.iter()
        .map(|tp| {
            let bounds: Option<Vec<JType>> = tp
                .bounds
                .iter()
                .map(|b| source_type(cx, b))
                .filter(|b| {
                    !matches!(b, Some(JType::Class { ty, args, outer: None }) if *ty == object && args.is_empty())
                })
                .collect();
            Some(JTypeParam {
                name: tp.name.clone(),
                bounds: bounds?,
            })
        })
        .collect()
}

fn class_ast(
    cx: &Cx<'_, '_>,
    info: &ClassInfo<'_>,
    states: &BTreeMap<MethodId, &MethodState>,
) -> ClassAst {
    let p = cx.program;
    let s = p.symbols();
    let def = info.def;
    let mut access = info.decl.as_ref().map_or(def.access, |d| d.access);
    if def.access.is_abstract() && !access.is_interface() && !access.is_enum() {
        // R8 makes a class abstract without telling its `InnerClass` flags.
        access = access
            .with(AccessFlags::ABSTRACT)
            .without(AccessFlags::FINAL);
    }
    if access.is_enum() && !extends_an_enum(cx, def) {
        // R8's enum unboxing leaves the holder of an ordinal switch map (or the unboxed
        // enum's int constants) with the `InnerClass` enum flag and `java.lang.Object` as
        // superclass: an ordinary class, not an enum without constants.
        access = access.without(AccessFlags::ENUM);
    }
    if info.joined {
        access = access
            .without(AccessFlags::PRIVATE)
            .without(AccessFlags::PROTECTED)
            .with(AccessFlags::STATIC);
    } else if info.declared == ClassNesting::Member
        && !access.is_static()
        && !takes_outer_first(cx, info)
        && !inner_elsewhere(cx, info)
    {
        access = access.with(AccessFlags::STATIC);
    }
    match cx.plan.class_access(def.id) {
        None => {}
        Some(ClassAccess::Package) => access = access.without(AccessFlags::PRIVATE),
        Some(ClassAccess::Public) => {
            access = access
                .without(AccessFlags::PRIVATE)
                .without(AccessFlags::PROTECTED)
                .with(AccessFlags::PUBLIC);
        }
    }
    let mut c = ClassAst::new(def.id, def.ty, access);
    let erased = info.erased;
    let generic = header(cx, info);
    let header_done = generic.is_some();
    if let Some((tps, sup, ifs)) = generic {
        c.type_params = tps;
        c.superclass = sup;
        c.interfaces = ifs;
    }
    if !header_done {
        c.superclass = def.superclass.map(|t| jtype_of(s, t));
        c.interfaces = def.interfaces.iter().map(|&t| jtype_of(s, t)).collect();
    }
    if erased {
        if access.is_annotation() {
            c.annotations = annotations::printable(p, &info.anns.class, def.ty)
                .into_iter()
                .filter(|a| META_ANNOTATIONS.contains(&s.type_desc(a.ty)))
                .collect();
        }
    } else {
        c.annotations = annotations::printable(p, &info.anns.class, def.ty);
        c.permits = permitted(s, &info.anns.class)
            .into_iter()
            .map(|t| jtype_of(s, t))
            .collect();
        c.non_sealed = c.permits.is_empty() && !access.is_final() && extends_sealed(cx, def);
    }
    let clinit_stores = clinit_stores(cx, def);
    let ctor_stores = ctor_stores(cx, def, states);
    // Fields: static ones first, then instance ones, each in class-data order.
    let mut seen_fields: BTreeSet<FieldId> = BTreeSet::new();
    let mut statics = Vec::new();
    let mut instance = Vec::new();
    for f in &def.fields {
        if !seen_fields.insert(f.id) {
            continue;
        }
        let field = field_ast(cx, info, f.id, f.access, &clinit_stores, &ctor_stores);
        if f.access.is_static() {
            statics.push(MemberAst::Field(field));
        } else {
            instance.push(MemberAst::Field(field));
        }
    }
    c.members.extend(statics);
    c.members.extend(instance);
    // Methods: <clinit> first, then the rest in class-data order.
    let mut seen: BTreeSet<MethodId> = BTreeSet::new();
    let mut methods = Vec::new();
    let mut clinit = Vec::new();
    for (i, m) in def.methods.iter().enumerate() {
        if !seen.insert(m.id) {
            continue;
        }
        let Some(st) = states.get(&m.id) else {
            continue;
        };
        let ast = method_ast(cx, info, i, st, header_done);
        if ast.kind == MethodKind::StaticInit {
            clinit.push(MemberAst::Method(ast));
        } else {
            methods.push(MemberAst::Method(ast));
        }
    }
    c.members.extend(clinit);
    if let Some(ctor) = synthesised_ctor(cx, info, header_done) {
        c.members.push(MemberAst::Synth(ctor));
    }
    for passed in cx.plan.passed_ctors(def.id) {
        c.members.push(MemberAst::Synth(stubs::passed_ctor(
            cx,
            info,
            passed,
            header_done,
        )));
    }
    c.members.extend(methods);
    c.members
        .extend(missing_methods(cx, def).into_iter().map(MemberAst::Synth));
    c
}

/// The implementations of the abstract methods class `def` lacks (`docs/DECOMPILE.md` §9:
/// R8 removes one it proves uncalled): each throws `new AbstractMethodError()`, as calling it
/// on the original does.
fn missing_methods(cx: &Cx<'_, '_>, def: &ClassDef) -> Vec<SynthMethodAst> {
    let s = cx.program.symbols();
    let missing = cx
        .plan
        .hierarchy()
        .and_then(|h| h.missing.get(&def.id))
        .map_or(&[][..], Vec::as_slice);
    missing
        .iter()
        .filter_map(|m| {
            let name = match &m.name {
                MissingName::Method(id) => cx.plan.aliases().method_name(s, *id).into(),
                MissingName::Framework(name) => name.clone(),
            };
            let ret = match m.ret {
                Type::Prim(Prim::Void) => JType::VOID,
                ref t => source_type(cx, t)?,
            };
            let mut out = SynthMethodAst::new(name, MemberKey::Class(def.id), m.access, ret);
            for t in &m.params {
                let local = out.body.add_local(LocalDecl::param(source_type(cx, t)?))?;
                out.params.push(JParam {
                    local,
                    annotations: Vec::new(),
                });
            }
            out.body.stmts = vec![stubs::abstract_method_throw(cx)];
            out.comments = vec!["not implemented in the input".into()];
            Some(out)
        })
        .collect()
}

/// The constructor synthesised for class `info` when the input has none
/// (`docs/DECOMPILE.md` §9: R8 removes every constructor of a class it proves never
/// instantiated) and javac's default constructor would not compile, the superclass having
/// no accessible constructor without parameters, or only one declaring a checked exception
/// (a default constructor declares none), the one this rule synthesises for a superclass
/// R8 left without a constructor included: `private C() throws .. { super(<cast
/// defaults>); throw new AssertionError("dex-rs: no constructor in the input"); }`
/// ([`stubs::synthesised_ctor`]), caused by the class; `protected` when a program class
/// extends the class, so that javac's default constructor of a subclass R8 left without
/// one as well can call it. An interface, an enum, an enum constant's body (which cannot
/// declare one) and a record (whose canonical constructor Java declares implicitly) get
/// none, and so does a class that prints a constructor for a superclass constructor the
/// program runs on it ([`stubs::passed_ctor`]). `generic` says whether the class prints its generic header (the `super(..)`
/// defaults are cast through it only then). The plan decides which classes get one
/// (`stubs::synthesised_table`), the same conditions read once for the whole program.
fn synthesised_ctor(
    cx: &Cx<'_, '_>,
    info: &ClassInfo<'_>,
    generic: bool,
) -> Option<SynthMethodAst> {
    let def = info.def;
    if def.access.is_interface()
        || info.record.is_some()
        || extends_an_enum(cx, def)
        || stubs::has_ctor(cx.program, def)
        || !cx.plan.passed_ctors(def.id).is_empty()
    {
        return None;
    }
    let (stmts, throws) =
        stubs::synthesised_ctor(cx, info, stubs::no_constructor_throw(cx), generic)?;
    let access = if cx.program.subclasses(def.ty).is_empty() {
        AccessFlags::PRIVATE
    } else {
        AccessFlags::PROTECTED
    };
    let mut ctor = SynthMethodAst::constructor(MemberKey::Class(def.id), access);
    ctor.body.stmts = stmts;
    ctor.throws = throws.into_iter().map(JType::class).collect();
    Some(ctor)
}

/// The generic header of class `info` (type parameters, superclass, interfaces) from its
/// signature, when the class is not erased and every part of it is printable.
#[allow(clippy::type_complexity, reason = "the three parts of one header")]
pub(crate) fn header(
    cx: &Cx<'_, '_>,
    info: &ClassInfo<'_>,
) -> Option<(Vec<JTypeParam>, Option<JType>, Vec<JType>)> {
    if info.erased {
        return None;
    }
    let g = cx.sigs.class(info.def.ty).filter(|g| g.from_signature)?;
    let tps = type_params(cx, &g.type_params)?;
    let sup = match &g.superclass {
        Some(t) => Some(source_type(cx, t)?),
        None => None,
    };
    let ifs: Vec<JType> = g
        .interfaces
        .iter()
        .map(|t| source_type(cx, t))
        .collect::<Option<_>>()?;
    Some((tps, sup, ifs))
}

/// Whether class `def` extends `java.lang.Enum` (an enum) or an `ACC_ENUM` class (a
/// constant body): only those take the `ACC_ENUM` flag of their `class_def` or `InnerClass`
/// annotation as an enum declaration.
pub(crate) fn extends_an_enum(cx: &Cx<'_, '_>, def: &ClassDef) -> bool {
    extends_an_enum_of(cx.program, cx.known.enum_, def)
}

/// [`extends_an_enum`] outside a unit, `enum_` being `java.lang.Enum` when interned.
pub(crate) fn extends_an_enum_of(
    program: &Program<'_>,
    enum_: Option<TypeId>,
    def: &ClassDef,
) -> bool {
    def.superclass.is_some_and(|sup| {
        Some(sup) == enum_ || program.class_decl(sup).is_some_and(|d| d.access.is_enum())
    })
}

/// Whether some constructor of the class takes its enclosing class as its first parameter.
fn takes_outer_first(cx: &Cx<'_, '_>, info: &ClassInfo<'_>) -> bool {
    let s = cx.program.symbols();
    let Some(outer) = info.outer else {
        return false;
    };
    info.def.methods.iter().any(|m| {
        s.get_method(m.id).is_some_and(|sym| {
            s.get_string(sym.name) == Some("<init>")
                && s.get_proto(sym.proto)
                    .and_then(|p| p.params.first().copied())
                    == Some(outer)
        })
    })
}

/// Whether the plan's inner table makes class `info` inner and some constructor of it is
/// referred to outside the unit (another unit creates or extends it): the units that do
/// apply the table's decision unconditionally (`o.new C(..)`, `o.super(..)`, `docs/DECOMPILE.md`
/// §8), so the class must print inner, and a constructor stubbed at tier 3 or 4 must take the
/// parameters they pass. This is the inner-classes pass's own test for applying the table
/// whatever its other conditions say.
fn inner_elsewhere(cx: &Cx<'_, '_>, info: &ClassInfo<'_>) -> bool {
    if cx.plan.inner(info.def.id).is_none() {
        return false;
    }
    let s = cx.program.symbols();
    info.def
        .methods
        .iter()
        .filter(|m| s.get_method(m.id).and_then(|x| s.get_string(x.name)) == Some("<init>"))
        .any(|m| {
            referring_classes(cx.program, cx.plan.decl_refs(), RefKey::Method(m.id))
                .into_iter()
                .any(|c| cx.plan.unit_of(c) != Some(cx.unit))
        })
}

/// The parameter positions (`this` not counted) that the tier 3 or 4 stub of constructor
/// `m` of class `info` leaves out: the outer instance and the captures the plan's inner
/// table drops for it ([`dexrs_idioms::InnerDecision::dropped`]), when other units create or
/// extend the class ([`inner_elsewhere`]) and so call it without them. A class referred to
/// only in its own unit keeps them: that unit decides it alone, and the inner-classes pass
/// leaves the creation sites of a class with a stubbed constructor passing them. The stub's
/// body reads no parameter, and the class's synthetic fields stay as the passes left them.
fn stub_dropped(cx: &Cx<'_, '_>, info: &ClassInfo<'_>, m: MethodId) -> BTreeSet<usize> {
    let Some(dropped) = cx
        .plan
        .inner(info.def.id)
        .and_then(|d| d.dropped.get(&m))
        .filter(|d| !d.is_empty())
    else {
        return BTreeSet::new();
    };
    if !inner_elsewhere(cx, info) {
        return BTreeSet::new();
    }
    dropped.iter().map(|&(i, _)| i).collect()
}

/// The classes a `PermittedSubclasses` annotation lists.
fn permitted(s: &dexrs_model::Symbols, anns: &[annotations::Ann]) -> Vec<TypeId> {
    anns.iter()
        .filter(|a| s.type_desc(a.ty) == "Ldalvik/annotation/PermittedSubclasses;")
        .flat_map(|a| a.elements.iter())
        .flat_map(|(_, v)| match v {
            Val::Array(items) => items.clone(),
            other => vec![other.clone()],
        })
        .filter_map(|v| match v {
            Val::Type(t) => Some(t),
            _ => None,
        })
        .collect()
}

/// Whether a direct supertype of `def` is sealed (has a `PermittedSubclasses` annotation).
fn extends_sealed(cx: &Cx<'_, '_>, def: &ClassDef) -> bool {
    def.superclass
        .into_iter()
        .chain(def.interfaces.iter().copied())
        .filter_map(|t| cx.program.class(t))
        .any(|sup| {
            !permitted(
                cx.program.symbols(),
                &annotations::read(cx.program, sup).class,
            )
            .is_empty()
        })
}

/// The meta-annotations an erased annotation type keeps: the uses of the type depend on
/// them, and they name no class of the program.
const META_ANNOTATIONS: [&str; 4] = [
    "Ljava/lang/annotation/Retention;",
    "Ljava/lang/annotation/Target;",
    "Ljava/lang/annotation/Documented;",
    "Ljava/lang/annotation/Inherited;",
];

/// The static fields of `def` that its `<clinit>` assigns, from the IR whatever the tier
/// it prints at: a fallback `<clinit>` still assigns them (its stub keeps a blank final
/// definitely assigned). Without an IR (a forced method, a failed lift) every static field
/// that is final, or of an interface, and has no non-default `static_values` entry counts
/// as assigned: a default entry may be d8's filler for a field `<clinit>` assigns.
pub(crate) fn clinit_stores(cx: &Cx<'_, '_>, def: &ClassDef) -> BTreeSet<FieldId> {
    let p = cx.program;
    let s = p.symbols();
    let mut out = BTreeSet::new();
    let interface = def.access.is_interface();
    for m in &def.methods {
        if s.get_method(m.id).and_then(|x| s.get_string(x.name)) != Some("<clinit>") {
            continue;
        }
        if m.code.is_none() {
            continue;
        }
        if let Some(ir) = cx.facts_ir(m.id) {
            for inst in &ir.insts {
                if let Op::StaticPut { field, .. } = inst.op {
                    out.insert(declared_field(cx, field));
                }
            }
            continue;
        }
        for f in &def.fields {
            let access = p.field_decl(f.id).map_or(f.access, |d| d.access);
            if !access.is_static() || !(access.is_final() || interface) {
                continue;
            }
            let entry = p.field_decl(f.id).and_then(|d| d.constant);
            if entry.is_none_or(|v| values::is_default(&v)) {
                out.insert(f.id);
            }
        }
    }
    out
}

/// The instance fields of `def` that some constructor's code assigns.
fn ctor_stores(
    cx: &Cx<'_, '_>,
    def: &ClassDef,
    _states: &BTreeMap<MethodId, &MethodState>,
) -> BTreeSet<FieldId> {
    let s = cx.program.symbols();
    let mut out = BTreeSet::new();
    for m in &def.methods {
        if s.get_method(m.id).and_then(|x| s.get_string(x.name)) != Some("<init>") {
            continue;
        }
        if let Some(ir) = cx.facts_ir(m.id) {
            for inst in &ir.insts {
                if let Op::InstancePut { field, .. } = inst.op {
                    out.insert(declared_field(cx, field));
                }
            }
        }
    }
    out
}

/// The declaration a field reference resolves to (the reference itself when it does not).
fn declared_field(cx: &Cx<'_, '_>, f: FieldId) -> FieldId {
    match cx.program.resolve_field(f) {
        Resolution::Defined { class, def }
        | Resolution::DefinedInSuper {
            found: class, def, ..
        } => cx
            .program
            .get_class_by_id(class)
            .and_then(|c| c.fields.get(def))
            .map_or(f, |d| d.id),
        _ => f,
    }
}

fn field_ast(
    cx: &Cx<'_, '_>,
    info: &ClassInfo<'_>,
    id: FieldId,
    def_access: AccessFlags,
    clinit_stores: &BTreeSet<FieldId>,
    ctor_stores: &BTreeSet<FieldId>,
) -> FieldAst {
    let p = cx.program;
    let s = p.symbols();
    let decl = p.field_decl(id);
    let mut access = decl.as_ref().map_or(def_access, |d| d.access);
    let erased_ty = s.get_field(id).map_or(JType::Null, |f| jtype_of(s, f.ty));
    let ty = if info.erased {
        erased_ty
    } else {
        cx.sigs
            .field(id)
            .filter(|g| g.from_signature)
            .and_then(|g| source_type(cx, &g.ty))
            .unwrap_or(erased_ty)
    };
    let in_interface = info.def.access.is_interface();
    if !access.is_static() && access.is_final() && !ctor_stores.contains(&id) {
        // A final field no constructor assigns (R8 drops stores of default values) would
        // not be definitely assigned.
        access = access.without(AccessFlags::FINAL);
    }
    let mut f = FieldAst::new(id, access, ty.clone());
    if !info.erased {
        f.annotations = annotations::printable(
            p,
            info.anns.fields.get(&id).map_or(&[], Vec::as_slice),
            info.def.ty,
        );
    }
    if access.is_static() {
        let stored = clinit_stores.contains(&id);
        let entry = decl.and_then(|d| d.constant);
        f.init = match entry {
            Some(v) if stored && (access.is_final() || values::is_default(&v)) => None,
            Some(v) if !values::is_default(&v) || access.is_final() || in_interface => {
                values::constant_expr(p, &v, &ty)
            }
            None if (access.is_final() || in_interface) && !stored => Some(default_value(&ty)),
            Some(_) | None => None,
        };
    }
    f
}

/// The parameter types of method `m`: the aligned generic ones when its class is not
/// erased and they are printable, else the descriptor's.
pub(crate) fn param_types(cx: &Cx<'_, '_>, info: &ClassInfo<'_>, m: MethodId) -> Vec<JType> {
    let s = cx.program.symbols();
    let erased: Vec<JType> = s
        .get_method(m)
        .and_then(|sym| s.get_proto(sym.proto))
        .map(|p| p.params.iter().map(|&t| jtype_of(s, t)).collect())
        .unwrap_or_default();
    if info.erased {
        return erased;
    }
    let Some(g) = cx.sigs.method(m).filter(|g| g.from_signature) else {
        return erased;
    };
    if g.params.len() != erased.len() {
        return erased;
    }
    g.params
        .iter()
        .zip(erased)
        .map(|(t, e)| source_type(cx, t).unwrap_or(e))
        .collect()
}

fn method_ast(
    cx: &Cx<'_, '_>,
    info: &ClassInfo<'_>,
    index: usize,
    st: &MethodState,
    generic_header: bool,
) -> MethodAst {
    let p = cx.program;
    let s = p.symbols();
    let def = info.def;
    let Some(mdef) = def.methods.get(index) else {
        return MethodAst::new(st.id, st.kind, AccessFlags::NONE, JType::VOID);
    };
    let decl = p.method_decl(st.id);
    let mut access = decl.as_ref().map_or(mdef.access, |d| d.access);
    if let Some(&wider) = cx.plan.hierarchy().and_then(|h| h.access.get(&st.id)) {
        access = access
            .without(AccessFlags::PRIVATE)
            .without(AccessFlags::PROTECTED)
            .with(wider);
    }
    let erased_ret = s
        .get_method(st.id)
        .and_then(|sym| s.get_proto(sym.proto))
        .map_or(JType::VOID, |pr| jtype_of(s, pr.ret));
    let generic = if info.erased {
        None
    } else {
        cx.sigs.method(st.id).filter(|g| g.from_signature)
    };
    // The erased form R8 left of a method a generic supertype requires prints with the
    // supertype's substituted types (`docs/DECOMPILE.md` §9).
    let substituted = match cx.plan.hierarchy() {
        Some(h) => h
            .narrowed
            .get(&st.id)
            .filter(|_| generic_header || !header_dropped(cx, info))
            .and_then(|n| {
                Some(crate::supertypes::Substituted {
                    params: n
                        .params
                        .iter()
                        .map(|t| source_type(cx, t))
                        .collect::<Option<_>>()?,
                    ret: match &n.ret {
                        Some(t) => Some(source_type(cx, t)?),
                        None => None,
                    },
                })
            }),
        None => crate::supertypes::substituted(
            p,
            &cx.sigs,
            def,
            mdef,
            generic_header,
            &cx.opts.erase_class,
        ),
    };
    let ret = substituted
        .as_ref()
        .and_then(|x| x.ret.clone())
        .or_else(|| generic.and_then(|g| source_type(cx, &g.ret)))
        .unwrap_or_else(|| erased_ret.clone());
    let kind = method_kind(p, st.id, access);
    let mut m = MethodAst::new(st.id, kind, access, ret);
    if let Some(g) = generic {
        if let Some(tps) = type_params(cx, &g.type_params) {
            m.type_params = tps;
        }
    }
    m.throws = cx
        .plan
        .throws(st.id)
        .map(|t| t.printed.iter().map(|&x| JType::class(x)).collect())
        .unwrap_or_default();
    // A generic signature's thrown types (`^TE;`) stand for the `Throws` list they erase to.
    if let Some(g) = generic.filter(|g| !g.throws.is_empty()) {
        let annotated = cx
            .plan
            .throws(st.id)
            .is_some_and(|t| t.from_annotation && t.printed.len() == g.throws.len());
        let generic_throws: Option<Vec<JType>> =
            g.throws.iter().map(|t| source_type(cx, t)).collect();
        if let (true, Some(t)) = (annotated, generic_throws) {
            m.throws = t;
        }
    }
    if !info.erased {
        m.annotations = annotations::printable(
            p,
            info.anns.methods.get(&st.id).map_or(&[], Vec::as_slice),
            def.ty,
        );
    }
    // `AnnotationDefault` is no annotation: an erased annotation type keeps its defaults,
    // which the uses of the type rely on.
    m.default_value = decl
        .as_ref()
        .and_then(|d| d.annotation_default.as_ref())
        .map(|v| values::element_value(p, v));
    let narrowed_ret = substituted.as_ref().and_then(|x| x.ret.clone());
    let types = substituted.map_or_else(|| param_types(cx, info, st.id), |x| x.params);
    let params_decl = decl.as_ref().and_then(|d| d.parameters.clone());
    m.tier = st.tier;
    // The descriptor position of each printed parameter, and the descriptor's arity: a
    // stubbed constructor of an inner class leaves out what the plan's table drops.
    let mut positions: Vec<usize> = Vec::new();
    let mut arity = types.len();
    match (&st.structured, st.tier) {
        (Some(sb), Tier::Expression | Tier::Statement) if !m.has_no_body() => {
            m.body = sb.body.clone();
            // The IR stage's comment lines of a method printed from its cleaned IR
            // (`docs/DEOBF.md` §12.2), and of no other.
            if let Some(stage) = cx.plan.stage().filter(|_| st.stage_ir) {
                m.notes = stage.notes(st.id).to_vec();
            }
            if let Some(r) = &narrowed_ret {
                crate::supertypes::cast_returns(p, &mut m.body.stmts, r);
            }
            m.params = (0..sb.params)
                .filter_map(LocalId::from_index)
                .map(|local| JParam {
                    local,
                    annotations: Vec::new(),
                })
                .collect();
            // The parameters take their declared types: the generic ones of the signature
            // (a body typed without debug info has their erasures), or the erasures for an
            // erased class.
            for (j, t) in types.iter().enumerate() {
                if let Some(l) = LocalId::from_index(j).and_then(|id| m.body.local_mut(id)) {
                    l.ty = t.clone();
                }
            }
            positions = (0..m.params.len()).collect();
            arity = m.params.len();
        }
        _ => {
            let mut body = Body::new();
            let dropped = if m.kind == MethodKind::Constructor && !m.has_no_body() {
                stub_dropped(cx, info, st.id)
            } else {
                BTreeSet::new()
            };
            for (j, t) in types.iter().enumerate() {
                if dropped.contains(&j) {
                    continue;
                }
                if let Some(local) = body.add_local(LocalDecl::param(t.clone())) {
                    m.params.push(JParam {
                        local,
                        annotations: Vec::new(),
                    });
                    positions.push(j);
                }
            }
            if m.has_no_body() {
                m.tier = Tier::Expression;
            } else {
                let shape = stubs::shape_of(cx, info, &m);
                stubs::fill(cx, info, &mut m, &mut body, shape, st, generic_header);
                m.compact = compact_stub(info, &m, params_decl.as_deref());
            }
            m.body = body;
        }
    }
    // MethodParameters names and `final`, where the body has none of its own, aligned with
    // the descriptor's parameters at the end.
    if let Some(params) = params_decl {
        let offset = params.len().saturating_sub(arity);
        for (j, jp) in m.params.iter().enumerate() {
            let Some(pd) = positions.get(j).and_then(|&p| params.get(p + offset)) else {
                continue;
            };
            if let Some(l) = m.body.local_mut(jp.local) {
                if l.name_hint.is_none() {
                    l.name_hint = pd
                        .name
                        .as_deref()
                        .and_then(|n| s.lookup_string(n))
                        .map(dexrs_ast::NameHint::Dex);
                }
                if pd.access.is_final() {
                    l.is_final = true;
                }
            }
        }
    }
    if !info.erased {
        if let Some(lists) = info.anns.params.get(&st.id) {
            let offset = arity.saturating_sub(lists.len());
            for (j, jp) in m.params.iter_mut().enumerate() {
                let list = positions
                    .get(j)
                    .and_then(|p| p.checked_sub(offset))
                    .and_then(|k| lists.get(k));
                if let Some(list) = list {
                    jp.annotations = annotations::printable(p, list, def.ty);
                }
            }
        }
    }
    // A bridge javac regenerates only through the generic header prints when the header fell
    // back to its erasure.
    let hidden = match cx.plan.hierarchy() {
        Some(h) => h
            .hidden
            .get(&st.id)
            .filter(|b| {
                generic_header || !header_dropped(cx, info) || same_params(p, st.id, b.target)
            })
            .map(|b| (b.target, b.inherited)),
        None => crate::plan::bridges::regenerated(p, def, mdef, &cx.opts.erase_class)
            .filter(|r| generic_header || !r.needs_generic_header)
            .map(|r| (r.target, r.inherited)),
    };
    if let Some((target, inherited)) = hidden {
        // javac writes it beside its target, or, for a target the class inherits, in the
        // class itself.
        let by = if inherited {
            MemberKey::Class(def.id)
        } else {
            MemberKey::Method(target)
        };
        m.hidden = Some(HiddenReason::absorbed(HideKind::Bridge, by));
    }
    m
}

/// Whether class `info` has a generic header that could not print, so that its erased
/// supertypes print instead of those the plan judged its methods against.
fn header_dropped(cx: &Cx<'_, '_>, info: &ClassInfo<'_>) -> bool {
    !info.erased
        && cx.sigs.class(info.def.ty).is_some_and(|g| g.from_signature)
        && header(cx, info).is_none()
}

/// Whether methods `a` and `b` have the same parameter types.
pub(crate) fn same_params(p: &Program<'_>, a: MethodId, b: MethodId) -> bool {
    let s = p.symbols();
    let params = |m: MethodId| s.get_proto(s.get_method(m)?.proto).map(|x| &x.params);
    params(a) == params(b)
}
