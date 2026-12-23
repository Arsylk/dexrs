//! `docs/KOTLIN.md` §4.15, row 4 (`inlined accessor`):
//!
//! Rewrites a direct read of a property's backing field from another class (where R8 inlined the
//! getter and publicised the field) back into a Kotlin property read `o.x` when the getter still
//! exists, is final, and has the default shape (`return this.f` / `return C.f`). Refuses getters
//! with custom bodies or non-final getters.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ElvisDefault, Expr, ExprKind, JType, KBlock, KInit, KLog, LambdaBody, MemberAst, PropRef,
    PropertyId, Stmt, Tier, UnitAst, WhenCond,
};
use dexrs_idioms::{IdiomTarget, Pass, UnitFacts, walk};
use dexrs_ir::{Def, Fuel, MethodIr, Op, Terminator};
use dexrs_model::{ClassDef, ClassId, FieldId, MethodId, Program, TypeId};

use crate::km::{KmClassKind, KmModality, KmProperty, KmVisibility};
use crate::metadata::KotlinMetadata;
use crate::pass::metadata::km_ast::{is_kotlin_class_in_kotlin_unit, planned_of, prop_id};
use crate::pass::properties::has_native_accessor;
use crate::plan::facts::PropertyGroup;
use crate::plan::index::MemberDeclKind;
use crate::plan::{KotlinPlanned, KotlinProgram, shape};

/// Pass name in `docs/KOTLIN.md` §4.15.
pub(crate) const PASS_NAME: &str = "inlined accessor";

/// Row 4 of `docs/KOTLIN.md` §4.15 (`inlined accessor`).
pub(crate) struct InlinedAccessorPass;

/// Static instance registered in `pass::r8::ROWS`.
pub(crate) static INLINED_ACCESSOR: InlinedAccessorPass = InlinedAccessorPass;

const MAX_DEPTH: usize = walk::WALK_DEPTH;

/// Resolution outcome for a direct cross-class field read.
#[derive(Clone, Debug)]
enum FieldReadOutcome {
    /// Not a property backing field with an existing getter (skip silently).
    NotApplicable,
    /// Matched a property whose getter exists, but failed an exactness condition.
    Refused(&'static str),
    /// Exact rewrite to `PropertyRead`.
    Rewrite {
        prop: PropRef,
        /// How to compute the receiver when the original `Field::obj` is `None` (static read).
        static_recv: StaticRecv,
        /// The property is `protected`: the rewrite is exact only through a receiver whose
        /// static type is the reading class or a subtype of it (Kotlin and JLS §6.6.2).
        protected: bool,
    },
}

/// How to build `PropertyRead::recv` for a static backing-field read.
#[derive(Clone, Copy, Debug)]
enum StaticRecv {
    /// Keep original `obj` (instance read).
    Keep,
    /// Top-level facade property: `recv = None`.
    None,
    /// Companion or `object` property: `recv = Some(ObjectRef(ty))`.
    Object(TypeId),
}

struct InlinedAccessorCx<'a, 'p> {
    program: &'p Program<'p>,
    kp: &'a KotlinProgram,
    facts: &'a UnitFacts<'p>,
    planned: &'a KotlinPlanned,
    /// Folded properties in the current unit: `(backing_field, getter) -> PropertyId`.
    local_folded: BTreeMap<(FieldId, MethodId), PropertyId>,
    /// Cache of default-getter IR checks: `getter -> the field it returns as is`
    /// (`(field, is_static)`), `None` for any other body. Keyed by the getter alone so a
    /// getter is lifted at most once per pass run.
    default_getter_cache: BTreeMap<MethodId, Option<(FieldId, bool)>>,
    /// Cache of `(current_cid, field, is_static_read)` outcomes.
    field_cache: BTreeMap<(ClassId, FieldId, bool), FieldReadOutcome>,
}

impl<'a, 'p> InlinedAccessorCx<'a, 'p> {
    fn new(unit: &UnitAst, facts: &'a UnitFacts<'p>, planned: &'a KotlinPlanned) -> Self {
        let mut local_folded = BTreeMap::new();
        for c in &unit.classes {
            if let Some(kd) = c.kotlin.as_deref() {
                for (i, p) in kd.properties.iter().enumerate() {
                    if let (Some(f), Some(g)) = (p.field, p.getter) {
                        if let Ok(idx) = u32::try_from(i) {
                            local_folded.insert((f, g), prop_id(c.id, idx));
                        }
                    }
                }
            }
        }
        Self {
            program: facts.program,
            kp: &planned.program,
            facts,
            planned,
            local_folded,
            default_getter_cache: BTreeMap::new(),
            field_cache: BTreeMap::new(),
        }
    }

    fn resolve(
        &mut self,
        current_cid: ClassId,
        field: FieldId,
        is_static_read: bool,
        fuel: &mut Fuel,
    ) -> FieldReadOutcome {
        let key = (current_cid, field, is_static_read);
        if let Some(cached) = self.field_cache.get(&key) {
            return cached.clone();
        }
        let outcome = self.resolve_uncached(current_cid, field, is_static_read, fuel);
        self.field_cache.insert(key, outcome.clone());
        outcome
    }

    fn resolve_uncached(
        &mut self,
        current_cid: ClassId,
        field: FieldId,
        is_static_read: bool,
        fuel: &mut Fuel,
    ) -> FieldReadOutcome {
        let Some(fsym) = self.program.symbols().get_field(field) else {
            return FieldReadOutcome::NotApplicable;
        };
        let Some(owner_cid) = self.program.class_id(fsym.class) else {
            return FieldReadOutcome::NotApplicable;
        };
        // Must be a read from another class (`docs/KOTLIN.md` §4.15).
        if owner_cid == current_cid {
            return FieldReadOutcome::NotApplicable;
        }
        let Some((owner_def, f_idx)) = self.program.field_def(field) else {
            return FieldReadOutcome::NotApplicable;
        };
        let Some(fdef) = owner_def.fields.get(f_idx) else {
            return FieldReadOutcome::NotApplicable;
        };
        if fdef.is_static != is_static_read {
            return FieldReadOutcome::NotApplicable;
        }

        // Path A: Kotlin metadata property backing field.
        if let Some(decl) = self.kp.decl_of_field(field) {
            if let MemberDeclKind::Field(prop_idx) = decl.kind {
                return self.resolve_metadata_property(
                    current_cid,
                    owner_cid,
                    field,
                    fdef.is_static,
                    decl.class,
                    prop_idx,
                    fuel,
                );
            }
        }

        // Path B: Non-metadata (or stripped-metadata) class with a public final default getter.
        if !fdef.is_static {
            return self.resolve_non_metadata_getter(owner_def, field, fsym.ty, fuel);
        }
        FieldReadOutcome::NotApplicable
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "checks all §4.15 exactness conditions on a metadata property backing field"
    )]
    fn resolve_metadata_property(
        &mut self,
        current_cid: ClassId,
        owner_cid: ClassId,
        field: FieldId,
        field_is_static: bool,
        prop_class: ClassId,
        prop_idx: u32,
        fuel: &mut Fuel,
    ) -> FieldReadOutcome {
        // Reading a companion's moved field from the companion itself is same-class access.
        if prop_class == current_cid {
            return FieldReadOutcome::NotApplicable;
        }
        let Some(km_prop) = self
            .kp
            .decl_of_field(field)
            .and_then(|d| self.kp.index().property(d))
        else {
            return FieldReadOutcome::NotApplicable;
        };
        if km_prop.receiver_parameter_type.is_some()
            || !km_prop.context_parameters.is_empty()
            || km_prop.flags.is_const()
            || km_prop.flags.is_lateinit()
            || km_prop.flags.is_delegated()
        {
            return FieldReadOutcome::NotApplicable;
        }
        let Some(group) = self
            .kp
            .facts()
            .property_groups(prop_class)
            .get(prop_idx as usize)
            .copied()
        else {
            return FieldReadOutcome::NotApplicable;
        };
        // Exactness: "where the getter still exists".
        let Some(getter_mid) = group.getter else {
            return FieldReadOutcome::NotApplicable;
        };

        // Check Kotlin visibility from `current_cid`.
        if !property_visible_from(
            self.program,
            self.facts,
            self.planned,
            prop_class,
            current_cid,
            km_prop,
        ) {
            return FieldReadOutcome::Refused("property not visible");
        }

        // Check finality: both metadata and JVM getter must be final.
        if !is_final_getter(self.program, getter_mid, km_prop) {
            return FieldReadOutcome::Refused("getter is not final");
        }

        // Check default getter shape (refuse custom getter body).
        if km_prop.getter.flags.is_not_default() {
            return FieldReadOutcome::Refused("custom getter body");
        }
        if self.default_getter_field(getter_mid, fuel) != Some((field, field_is_static)) {
            return FieldReadOutcome::Refused("custom getter body");
        }

        // Determine how the property prints in Kotlin.
        let prop_ref = if self.facts.in_unit(prop_class) {
            let Some(&pid) = self.local_folded.get(&(field, getter_mid)) else {
                return FieldReadOutcome::Refused("property not folded");
            };
            PropRef::Kotlin(pid)
        } else if is_kotlin_class_in_kotlin_unit(self.facts, self.planned, prop_class) {
            if !cross_unit_kotlin_property_folds(
                self.program,
                self.kp,
                prop_class,
                km_prop,
                &group,
                fuel,
            ) {
                return FieldReadOutcome::Refused("property not folded");
            }
            PropRef::Kotlin(prop_id(prop_class, prop_idx))
        } else if is_kotlin_class_in_kotlin_unit(self.facts, self.planned, owner_cid) {
            // Java synthetic property syntax (`o.count`) never applies to a class printed as
            // Kotlin source.
            return FieldReadOutcome::Refused("property not folded");
        } else if !field_is_static {
            // Owning class is a Java unit (or won't fold as Kotlin): use Java property syntax
            // only if the getter has a valid `getX`/`isX` name not shadowed by a field.
            let gname = shape::name(self.program, getter_mid);
            let is_bool = self
                .program
                .symbols()
                .get_field(field)
                .is_some_and(|f| self.program.symbols().type_desc(f.ty) == "Z");
            if let Some(pname) = java_prop_name(gname, is_bool) {
                if owner_has_field_named(self.program, owner_cid, &pname) {
                    return FieldReadOutcome::Refused("field shadows Java property");
                }
                PropRef::JavaGetter {
                    get: getter_mid,
                    set: None,
                }
            } else {
                return FieldReadOutcome::Refused("getter not a property name");
            }
        } else {
            return FieldReadOutcome::Refused("property not folded");
        };

        let static_recv = if !field_is_static {
            StaticRecv::Keep
        } else if matches!(
            self.kp.metadata(prop_class).map(|m| &m.metadata),
            Some(KotlinMetadata::FileFacade(_) | KotlinMetadata::MultiFileClassPart { .. })
        ) {
            StaticRecv::None
        } else if let Some(&comp_outer) = self.kp.facts().companions().get(&prop_class) {
            self.program
                .get_class_by_id(comp_outer)
                .map_or(StaticRecv::None, |d| StaticRecv::Object(d.ty))
        } else {
            self.program
                .get_class_by_id(prop_class)
                .map_or(StaticRecv::None, |d| StaticRecv::Object(d.ty))
        };

        FieldReadOutcome::Rewrite {
            prop: prop_ref,
            static_recv,
            protected: km_prop.flags.visibility() == Some(KmVisibility::Protected),
        }
    }

    fn resolve_non_metadata_getter(
        &mut self,
        owner_def: &ClassDef,
        field: FieldId,
        field_ty: TypeId,
        fuel: &mut Fuel,
    ) -> FieldReadOutcome {
        // Java synthetic property syntax (`o.count`) never applies to a class printed as
        // Kotlin source, metadata or not.
        if is_kotlin_class_in_kotlin_unit(self.facts, self.planned, owner_def.id) {
            return FieldReadOutcome::NotApplicable;
        }
        let s = self.program.symbols();
        let is_bool = s.type_desc(field_ty) == "Z";
        let fname = s
            .get_field(field)
            .and_then(|f| s.get_string(f.name))
            .unwrap_or("");

        // The methods reading `field`, collected once (one fuel per read site).
        let mut readers: BTreeSet<MethodId> = BTreeSet::new();
        for site in self.program.field_reads(field) {
            if fuel.consume(1).is_err() {
                return FieldReadOutcome::NotApplicable;
            }
            readers.insert(site.method);
        }

        // Find candidate instance getter methods on `owner_def` with 0 args returning `field_ty`
        // whose name is a Java getter (`getX` / `isX`).
        let mut default_matches: Vec<MethodId> = Vec::new();
        let mut non_final_match = false;
        let mut custom_body_match = false;

        for md in &owner_def.methods {
            if fuel.consume(1).is_err() {
                return FieldReadOutcome::NotApplicable;
            }
            if md.access.is_static() || !md.access.is_public() || md.code.is_none() {
                continue;
            }
            let Some(msym) = s.get_method(md.id) else {
                continue;
            };
            let Some(proto) = s.get_proto(msym.proto) else {
                continue;
            };
            if !proto.params.is_empty() || proto.ret != field_ty {
                continue;
            }
            let mname = s.get_string(msym.name).unwrap_or("");
            let Some(pname) = java_prop_name(mname, is_bool) else {
                continue;
            };
            // Only consider a getter whose derived property name is NOT shadowed by a visible
            // field of the same name (otherwise `o.x` binds directly to the field anyway).
            let reads_field = readers.contains(&md.id);
            let name_matches_field = pname == fname;
            if !reads_field && !name_matches_field {
                continue;
            }

            let getter_is_final = md.access.is_final() || owner_def.access.is_final();
            let is_default = self.default_getter_field(md.id, fuel) == Some((field, false));
            if !is_default {
                custom_body_match = true;
                continue;
            }
            if !getter_is_final {
                non_final_match = true;
                continue;
            }
            if !owner_has_field_named(self.program, owner_def.id, &pname) {
                default_matches.push(md.id);
            }
        }
        if fuel.is_exhausted() {
            return FieldReadOutcome::NotApplicable;
        }

        if let [only] = default_matches.as_slice() {
            FieldReadOutcome::Rewrite {
                prop: PropRef::JavaGetter {
                    get: *only,
                    set: None,
                },
                static_recv: StaticRecv::Keep,
                protected: false,
            }
        } else if default_matches.len() > 1 {
            FieldReadOutcome::Refused("ambiguous getters")
        } else if non_final_match {
            FieldReadOutcome::Refused("getter is not final")
        } else if custom_body_match {
            FieldReadOutcome::Refused("custom getter body")
        } else {
            FieldReadOutcome::NotApplicable
        }
    }

    /// The field `getter` returns as is (`return this.f` / `return C.f`), lifted at most once
    /// per getter and only when its DEX code is small enough to be a default getter.
    fn default_getter_field(
        &mut self,
        getter: MethodId,
        fuel: &mut Fuel,
    ) -> Option<(FieldId, bool)> {
        if let Some(&cached) = self.default_getter_cache.get(&getter) {
            return cached;
        }
        if fuel.is_exhausted() {
            return None;
        }
        // A default getter is `iget`/`sget` + `return` (a few code units); skip lifting
        // anything larger.
        let small = self.program.method_def(getter).is_some_and(|(cd, idx)| {
            cd.methods
                .get(idx)
                .and_then(|md| shape::code_units(self.program, md, cd))
                .is_some_and(|n| n <= MAX_DEFAULT_GETTER_CODE_UNITS)
        });
        let found = if small {
            self.facts
                .ir(getter)
                .and_then(|ir| ir_default_getter_field(&ir, fuel))
        } else {
            None
        };
        // An exhausted check proves nothing: do not cache it.
        if !fuel.is_exhausted() {
            self.default_getter_cache.insert(getter, found);
        }
        found
    }
}

/// Largest DEX code size (in code units) of a method considered as a default getter.
const MAX_DEFAULT_GETTER_CODE_UNITS: usize = 16;

/// The field `ir` returns as is when it is strictly a default getter: straight-line with no
/// handlers, no side effects, reading only `this.f` (or static `f`) once and returning that
/// value. Returns `(f, is_static)`.
fn ir_default_getter_field(ir: &MethodIr, fuel: &mut Fuel) -> Option<(FieldId, bool)> {
    if fuel.consume((ir.insts.len() as u64).max(1)).is_err() {
        return None;
    }
    // Walk straight-line Goto chain from entry; forbid any branches, loops, or handlers.
    let mut visited = BTreeSet::new();
    let mut cur = ir.entry;
    let mut read: Option<(dexrs_ir::ValueId, FieldId, bool)> = None;
    let ret_val;

    loop {
        if !visited.insert(cur) || visited.len() > 8 {
            return None;
        }
        let blk = ir.block(cur)?;
        if !blk.catches.is_empty() {
            return None;
        }
        for &inst_id in &blk.insts {
            let inst = ir.inst(inst_id)?;
            match inst.op {
                Op::InstanceGet {
                    dst, obj, field: f, ..
                } => {
                    // Must read `this.field` (param 0) once.
                    let is_this = ir.value(obj).is_some_and(|v| v.def == Def::Param(0));
                    if !is_this || read.is_some() {
                        return None;
                    }
                    read = Some((dst, f, false));
                }
                Op::StaticGet { dst, field: f, .. } => {
                    let f = f.field()?;
                    if read.is_some() {
                        return None;
                    }
                    read = Some((dst, f, true));
                }
                // Anything else (calls, throws, stores, arithmetic, null checks, monitors)
                // means a custom getter body!
                _ => return None,
            }
        }
        match blk.term {
            Terminator::Goto(target) => cur = target,
            Terminator::Return(value) => {
                ret_val = value;
                break;
            }
            _ => return None,
        }
    }

    let (dst, f, is_static) = read?;
    (ret_val == Some(dst)).then_some((f, is_static))
}

fn is_final_getter(program: &Program<'_>, getter: MethodId, km_prop: &KmProperty) -> bool {
    let Some((cd, idx)) = program.method_def(getter) else {
        return false;
    };
    let Some(md) = cd.methods.get(idx) else {
        return false;
    };
    if md.code.is_none() || md.access.is_abstract() || md.access.is_native() {
        return false;
    }
    if md.access.is_static() {
        return true;
    }
    let meta_final = km_prop.flags.modality() == KmModality::Final
        && km_prop.getter.flags.modality() == KmModality::Final;
    let jvm_final = md.access.is_final() || cd.access.is_final();
    meta_final && jvm_final
}

fn property_visible_from(
    program: &Program<'_>,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    prop_class: ClassId,
    current_cid: ClassId,
    km_prop: &KmProperty,
) -> bool {
    match km_prop.flags.visibility() {
        Some(KmVisibility::Public | KmVisibility::Internal) | None => true,
        Some(KmVisibility::Protected) => {
            let Some(cur_def) = program.get_class_by_id(current_cid) else {
                return false;
            };
            let Some(prop_def) = program.get_class_by_id(prop_class) else {
                return false;
            };
            program.is_subtype(cur_def.ty, prop_def.ty) == dexrs_model::Subtype::Yes
        }
        Some(KmVisibility::Private | KmVisibility::PrivateToThis | KmVisibility::Local) => {
            // Private top-level facade property is visible inside the same Kotlin file group.
            let is_facade = matches!(
                planned.program.metadata(prop_class).map(|m| &m.metadata),
                Some(KotlinMetadata::FileFacade(_) | KotlinMetadata::MultiFileClassPart { .. })
            );
            if is_facade {
                if let (Some(u1), Some(u2)) = (
                    facts.plan.unit_of(prop_class),
                    facts.plan.unit_of(current_cid),
                ) {
                    return planned.units.group_of(u1) == planned.units.group_of(u2);
                }
            }
            // Private class property is visible to classes lexically nested inside `prop_class`.
            let Some(cur_def) = program.get_class_by_id(current_cid) else {
                return false;
            };
            let Some(prop_def) = program.get_class_by_id(prop_class) else {
                return false;
            };
            let cur_desc = program.symbols().type_desc(cur_def.ty);
            let prop_desc = program.symbols().type_desc(prop_def.ty);
            if let Some(stem) = prop_desc.strip_suffix(';') {
                return cur_desc
                    .strip_prefix(stem)
                    .is_some_and(|rest| rest.starts_with('$'));
            }
            false
        }
    }
}

/// Whether a property of `cid` (a Kotlin class of another Kotlin unit) folds into a Kotlin
/// property there. A conservative subset of `pass::properties`'s `cross_unit_property_will_fold`
/// (private to that module): every case that function refuses is refused here too
/// (`@JvmName`-style accessors that force plain functions, custom setters, foreign writes),
/// and a few it accepts are refused as well.
fn cross_unit_kotlin_property_folds(
    program: &Program<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    km_prop: &KmProperty,
    group: &PropertyGroup,
    fuel: &mut Fuel,
) -> bool {
    if km_prop.receiver_parameter_type.is_some()
        || !km_prop.context_parameters.is_empty()
        || km_prop.flags.is_lateinit()
        || km_prop.flags.is_const()
        || km_prop.flags.is_delegated()
    {
        return false;
    }
    if let Some(KotlinMetadata::Class(kc)) = kp.metadata(cid).map(|m| &m.metadata) {
        if kc.flags.is_value() || kc.flags.kind() == Some(KmClassKind::AnnotationClass) {
            return false;
        }
    }
    if group
        .getter
        .is_some_and(|gm| shape::name(program, gm).is_empty())
    {
        return false;
    }
    if accessor_requires_plain_fn(program, kp, cid, km_prop, group) {
        return false;
    }
    // A custom getter or setter: `PropertyPass` folds it only when it leaves the backing
    // field alone; refuse both outright.
    if km_prop.getter.flags.is_not_default()
        || km_prop
            .setter
            .as_ref()
            .is_some_and(|s| s.flags.is_not_default())
    {
        return false;
    }
    // Same check as `PropertyPass` for a final property: no writes outside `<init>`,
    // `<clinit>`, `access$set*` or (for a `var`) the owner.
    if let Some(fid) = group.field {
        let is_var = km_prop.flags.is_var();
        let comp_outer = kp.facts().companions().get(&cid).copied();
        for site in program.field_writes(fid) {
            if fuel.consume(1).is_err() {
                return false;
            }
            let ok = Some(site.method) == group.setter
                || program.method_def(site.method).is_some_and(|(cd, _)| {
                    let in_owner = cd.id == cid || Some(cd.id) == comp_outer;
                    if !in_owner {
                        return false;
                    }
                    let mname = shape::name(program, site.method);
                    mname == "<init>"
                        || mname == "<clinit>"
                        || mname.starts_with("access$set")
                        || is_var
                });
            if !ok {
                return false;
            }
        }
    }
    true
}

/// Mirror of `pass::properties::property_accessor_requires_plain_fn`: an accessor whose JVM
/// name (or visibility/modality) makes `PropertyPass` keep the property as plain functions.
fn accessor_requires_plain_fn(
    program: &Program<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    km_prop: &KmProperty,
    group: &PropertyGroup,
) -> bool {
    if has_native_accessor(program, km_prop, group) {
        return true;
    }
    let Some(def) = program.get_class_by_id(cid) else {
        return true;
    };
    let unit_mod = match kp.metadata(cid).map(|m| &m.metadata) {
        Some(KotlinMetadata::Class(kc)) if !kc.module_name.is_empty() => kc.module_name.as_str(),
        _ => crate::DEFAULT_MODULE_NAME,
    };
    if let Some(gm) = group.getter {
        let vis = km_prop
            .getter
            .flags
            .visibility()
            .or_else(|| km_prop.flags.visibility());
        if crate::plan::languages::accessor_jvm_name_requires_plain_fn(
            program,
            def,
            gm,
            &km_prop.name,
            false,
            vis,
            km_prop.getter.flags.modality(),
            unit_mod,
        ) {
            return true;
        }
    }
    if let Some(sm) = group.setter {
        let vis = km_prop
            .setter
            .as_ref()
            .and_then(|s| s.flags.visibility())
            .or_else(|| km_prop.flags.visibility());
        let mo = km_prop
            .setter
            .as_ref()
            .map_or_else(|| km_prop.flags.modality(), |s| s.flags.modality());
        if crate::plan::languages::accessor_jvm_name_requires_plain_fn(
            program,
            def,
            sm,
            &km_prop.name,
            true,
            vis,
            mo,
            unit_mod,
        ) {
            return true;
        }
    }
    false
}

fn owner_has_field_named(program: &Program<'_>, owner_cid: ClassId, name: &str) -> bool {
    let s = program.symbols();
    let Some(def) = program.get_class_by_id(owner_cid) else {
        return false;
    };
    def.fields.iter().any(|f| {
        s.get_field(f.id)
            .and_then(|fs| s.get_string(fs.name))
            .is_some_and(|n| n == name)
    })
}

/// Kotlin's Java synthetic property name derivation (`getFoo` -> `foo`, `getURL` -> `url`,
/// `isActive` -> `isActive`).
fn java_prop_name(getter: &str, is_bool: bool) -> Option<String> {
    if is_bool {
        if let Some(rest) = getter.strip_prefix("is") {
            let mut chars = rest.chars();
            if chars.next().is_some_and(|c| !c.is_lowercase()) {
                return Some(getter.to_owned());
            }
        }
    }
    let rest = getter.strip_prefix("get")?;
    let mut chars = rest.chars();
    let first = chars.next()?;
    if !first.is_uppercase() {
        return None;
    }
    // Lowercase leading acronym (`URL` -> `url`, `URLPath` -> `urlPath`, `Name` -> `name`).
    let mut out = String::with_capacity(rest.len());
    let rest_chars: Vec<char> = rest.chars().collect();
    let mut i = 0;
    while let Some(&c) = rest_chars.get(i) {
        let next_is_upper = rest_chars.get(i + 1).is_some_and(|n| n.is_uppercase());
        if i == 0 || (c.is_uppercase() && (next_is_upper || i + 1 == rest_chars.len())) {
            for lc in c.to_lowercase() {
                out.push(lc);
            }
            i += 1;
        } else {
            break;
        }
    }
    for &c in rest_chars.get(i..).unwrap_or(&[]) {
        out.push(c);
    }
    (!out.is_empty()).then_some(out)
}

fn clear_refusals(log: &mut Vec<(&'static str, KLog)>) {
    log.retain(|(p, k)| !(*p == PASS_NAME && matches!(k, KLog::Refused(_))));
}

fn rewrite_stmts(
    stmts: &mut [Stmt],
    current_cid: ClassId,
    cx: &mut InlinedAccessorCx<'_, '_>,
    log: &mut Vec<(&'static str, KLog)>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for stmt in stmts {
        if fuel.consume(1).is_err() {
            return changed;
        }
        changed |= rewrite_stmt(stmt, current_cid, cx, log, fuel, depth + 1);
    }
    changed
}

fn rewrite_stmt(
    stmt: &mut Stmt,
    current_cid: ClassId,
    cx: &mut InlinedAccessorCx<'_, '_>,
    log: &mut Vec<(&'static str, KLog)>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    match stmt {
        Stmt::Expr(e) | Stmt::Throw(e) | Stmt::Monitor { obj: e, .. } => {
            changed |= rewrite_expr(e, false, current_cid, cx, log, fuel, depth + 1);
        }
        Stmt::Declare { init, .. } | Stmt::Return(init) => {
            if let Some(e) = init {
                changed |= rewrite_expr(e, false, current_cid, cx, log, fuel, depth + 1);
            }
        }
        Stmt::Assert { cond, message } => {
            changed |= rewrite_expr(cond, false, current_cid, cx, log, fuel, depth + 1);
            if let Some(m) = message {
                changed |= rewrite_expr(m, false, current_cid, cx, log, fuel, depth + 1);
            }
        }
        Stmt::If { cond, then, else_ } => {
            changed |= rewrite_expr(cond, false, current_cid, cx, log, fuel, depth + 1);
            changed |= rewrite_stmts(then, current_cid, cx, log, fuel, depth + 1);
            changed |= rewrite_stmts(else_, current_cid, cx, log, fuel, depth + 1);
        }
        Stmt::While { cond, body, .. } | Stmt::DoWhile { body, cond, .. } => {
            changed |= rewrite_expr(cond, false, current_cid, cx, log, fuel, depth + 1);
            changed |= rewrite_stmts(body, current_cid, cx, log, fuel, depth + 1);
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
            ..
        } => {
            changed |= rewrite_stmts(init, current_cid, cx, log, fuel, depth + 1);
            if let Some(c) = cond {
                changed |= rewrite_expr(c, false, current_cid, cx, log, fuel, depth + 1);
            }
            for u in update {
                changed |= rewrite_expr(u, false, current_cid, cx, log, fuel, depth + 1);
            }
            changed |= rewrite_stmts(body, current_cid, cx, log, fuel, depth + 1);
        }
        Stmt::ForEach { iter, body, .. } => {
            changed |= rewrite_expr(iter, false, current_cid, cx, log, fuel, depth + 1);
            changed |= rewrite_stmts(body, current_cid, cx, log, fuel, depth + 1);
        }
        Stmt::ForIn { range, body, .. } => {
            changed |= rewrite_expr(range, false, current_cid, cx, log, fuel, depth + 1);
            changed |= rewrite_stmts(body, current_cid, cx, log, fuel, depth + 1);
        }
        Stmt::Switch { subject, cases } => {
            changed |= rewrite_expr(subject, false, current_cid, cx, log, fuel, depth + 1);
            for c in cases {
                changed |= rewrite_stmts(&mut c.body, current_cid, cx, log, fuel, depth + 1);
            }
        }
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
        } => {
            for r in resources {
                if let Some(init) = &mut r.init {
                    changed |= rewrite_expr(init, false, current_cid, cx, log, fuel, depth + 1);
                }
            }
            changed |= rewrite_stmts(body, current_cid, cx, log, fuel, depth + 1);
            for c in catches {
                changed |= rewrite_stmts(&mut c.body, current_cid, cx, log, fuel, depth + 1);
            }
            if let Some(f) = finally {
                changed |= rewrite_stmts(f, current_cid, cx, log, fuel, depth + 1);
            }
        }
        Stmt::Synchronized { lock, body } => {
            changed |= rewrite_expr(lock, false, current_cid, cx, log, fuel, depth + 1);
            changed |= rewrite_stmts(body, current_cid, cx, log, fuel, depth + 1);
        }
        Stmt::CtorCall { outer, args, .. } => {
            if let Some(o) = outer {
                changed |= rewrite_expr(o, false, current_cid, cx, log, fuel, depth + 1);
            }
            for a in args {
                changed |= rewrite_expr(a, false, current_cid, cx, log, fuel, depth + 1);
            }
        }
        Stmt::Labeled { stmt: inner, .. } => {
            changed |= rewrite_stmt(inner, current_cid, cx, log, fuel, depth + 1);
        }
        Stmt::Nested(body) => {
            changed |= rewrite_stmts(body, current_cid, cx, log, fuel, depth + 1);
        }
        Stmt::ComposeKey { keys, body } => {
            for k in keys {
                changed |= rewrite_expr(k, false, current_cid, cx, log, fuel, depth + 1);
            }
            changed |= rewrite_stmts(body, current_cid, cx, log, fuel, depth + 1);
        }
        Stmt::LocalClass(_) | Stmt::Break(_) | Stmt::Continue(_) | Stmt::Comment(_) => {}
    }
    changed
}

fn rewrite_kblock(
    block: &mut KBlock,
    current_cid: ClassId,
    cx: &mut InlinedAccessorCx<'_, '_>,
    log: &mut Vec<(&'static str, KLog)>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH || fuel.is_exhausted() {
        return false;
    }
    let mut changed = rewrite_stmts(&mut block.stmts, current_cid, cx, log, fuel, depth + 1);
    if let Some(v) = &mut block.value {
        changed |= rewrite_expr(v, false, current_cid, cx, log, fuel, depth + 1);
    }
    changed
}

fn rewrite_expr(
    e: &mut Expr,
    is_write_target: bool,
    current_cid: ClassId,
    cx: &mut InlinedAccessorCx<'_, '_>,
    log: &mut Vec<(&'static str, KLog)>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH || fuel.is_exhausted() || fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;

    // First recurse into children (respecting write targets so field writes are never rewritten).
    match &mut e.kind {
        ExprKind::Assign { target, value, .. } => {
            changed |= rewrite_expr(target, true, current_cid, cx, log, fuel, depth + 1);
            changed |= rewrite_expr(value, false, current_cid, cx, log, fuel, depth + 1);
            return changed;
        }
        ExprKind::Unary { op, e: inner } => {
            let child_is_write = op.is_increment();
            changed |= rewrite_expr(inner, child_is_write, current_cid, cx, log, fuel, depth + 1);
            return changed;
        }
        ExprKind::Field { obj, .. } => {
            if let Some(o) = obj {
                changed |= rewrite_expr(o, false, current_cid, cx, log, fuel, depth + 1);
            }
        }
        ExprKind::Lambda { body, .. } => match body {
            LambdaBody::Expr(inner) => {
                changed |= rewrite_expr(inner, false, current_cid, cx, log, fuel, depth + 1);
            }
            LambdaBody::Block(stmts) => {
                changed |= rewrite_stmts(stmts, current_cid, cx, log, fuel, depth + 1);
            }
        },
        ExprKind::KLambda(kl) => {
            changed |= rewrite_kblock(&mut kl.body, current_cid, cx, log, fuel, depth + 1);
        }
        ExprKind::When(w) => {
            if let Some(s) = &mut w.subject {
                changed |= rewrite_expr(&mut s.e, false, current_cid, cx, log, fuel, depth + 1);
            }
            for arm in &mut w.arms {
                for cond in &mut arm.conds {
                    match cond {
                        WhenCond::Value(v) | WhenCond::In { range: v, .. } => {
                            changed |=
                                rewrite_expr(v, false, current_cid, cx, log, fuel, depth + 1);
                        }
                        WhenCond::Null | WhenCond::Is { .. } => {}
                    }
                }
                changed |= rewrite_kblock(&mut arm.body, current_cid, cx, log, fuel, depth + 1);
            }
            if let Some(el) = &mut w.else_ {
                changed |= rewrite_kblock(el, current_cid, cx, log, fuel, depth + 1);
            }
        }
        ExprKind::IfExpr { cond, then, else_ } => {
            changed |= rewrite_expr(cond, false, current_cid, cx, log, fuel, depth + 1);
            changed |= rewrite_kblock(then, current_cid, cx, log, fuel, depth + 1);
            changed |= rewrite_kblock(else_, current_cid, cx, log, fuel, depth + 1);
        }
        ExprKind::TryExpr {
            body,
            catches,
            finally,
        } => {
            changed |= rewrite_kblock(body, current_cid, cx, log, fuel, depth + 1);
            for c in catches {
                changed |= rewrite_kblock(&mut c.body, current_cid, cx, log, fuel, depth + 1);
            }
            if let Some(f) = finally {
                changed |= rewrite_stmts(f, current_cid, cx, log, fuel, depth + 1);
            }
        }
        ExprKind::Run(b) => {
            changed |= rewrite_kblock(b, current_cid, cx, log, fuel, depth + 1);
        }
        ExprKind::Remember { keys, calc } => {
            for k in keys {
                changed |= rewrite_expr(k, false, current_cid, cx, log, fuel, depth + 1);
            }
            changed |= rewrite_kblock(calc, current_cid, cx, log, fuel, depth + 1);
        }
        ExprKind::Elvis { value, default } => {
            changed |= rewrite_expr(value, false, current_cid, cx, log, fuel, depth + 1);
            match &mut **default {
                ElvisDefault::Expr(d) | ElvisDefault::Throw(d) | ElvisDefault::Return(Some(d)) => {
                    changed |= rewrite_expr(d, false, current_cid, cx, log, fuel, depth + 1);
                }
                ElvisDefault::Return(None) | ElvisDefault::Break(_) | ElvisDefault::Continue(_) => {
                }
            }
        }
        _ => {
            e.for_each_child_mut(|child| {
                changed |= rewrite_expr(child, false, current_cid, cx, log, fuel, depth + 1);
            });
        }
    }

    // Now check if `e` itself is a direct cross-class read of a property backing field.
    if is_write_target {
        return changed;
    }
    let ExprKind::Field { obj, field } = &mut e.kind else {
        return changed;
    };
    let field = *field;
    let is_static_read = obj.is_none();
    match cx.resolve(current_cid, field, is_static_read, fuel) {
        FieldReadOutcome::NotApplicable => changed,
        FieldReadOutcome::Refused(why) => {
            log.push((PASS_NAME, KLog::Refused(why.into())));
            changed
        }
        FieldReadOutcome::Rewrite {
            prop,
            static_recv,
            protected,
        } => {
            if protected && !protected_receiver_ok(cx.program, obj.as_deref(), current_cid) {
                log.push((
                    PASS_NAME,
                    KLog::Refused("protected property through a foreign receiver".into()),
                ));
                return changed;
            }
            let new_recv = match static_recv {
                StaticRecv::Keep => obj.take(),
                StaticRecv::None => None,
                StaticRecv::Object(ty) => Some(Box::new(Expr {
                    kind: ExprKind::ObjectRef(ty),
                    ty: JType::class(ty),
                    prov: e.prov,
                })),
            };
            e.kind = ExprKind::PropertyRead {
                recv: new_recv,
                prop,
            };
            log.push((PASS_NAME, KLog::Rewrite));
            true
        }
    }
}

/// Whether a `protected` property may be read through `obj` from `current_cid`: the receiver
/// is `this`, or its static type is `current_cid`'s type or a subtype of it. A static read
/// (companion or object property) is refused.
fn protected_receiver_ok(program: &Program<'_>, obj: Option<&Expr>, current_cid: ClassId) -> bool {
    let Some(obj) = obj else {
        return false;
    };
    if matches!(obj.kind, ExprKind::This) {
        return true;
    }
    let (Some(recv_ty), Some(cur)) = (obj.ty.class_id(), program.get_class_by_id(current_cid))
    else {
        return false;
    };
    program.is_subtype(recv_ty, cur.ty) == dexrs_model::Subtype::Yes
}

impl Pass for InlinedAccessorPass {
    fn name(&self) -> &'static str {
        PASS_NAME
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        if fuel.is_exhausted() {
            return false;
        }
        let mut cx = InlinedAccessorCx::new(unit, facts, planned);
        let mut changed = false;

        for class in &mut unit.classes {
            if class.hidden.is_some() {
                continue;
            }
            if fuel.consume(1).is_err() {
                return changed;
            }
            let cid = class.id;
            clear_refusals(&mut class.kotlin_log);

            for mem in &mut class.members {
                if let MemberAst::Method(m) = mem {
                    if m.hidden.is_none() && m.tier < Tier::Listing && !m.has_no_body() {
                        clear_refusals(&mut m.kotlin_log);
                        changed |= rewrite_stmts(
                            &mut m.body.stmts,
                            cid,
                            &mut cx,
                            &mut m.kotlin_log,
                            fuel,
                            0,
                        );
                    }
                }
            }

            if let Some(kd) = class.kotlin.as_deref_mut() {
                if let Some(primary) = &mut kd.primary {
                    for p in &mut primary.params {
                        if let Some(def) = &mut p.default {
                            changed |= rewrite_expr(
                                def,
                                false,
                                cid,
                                &mut cx,
                                &mut class.kotlin_log,
                                fuel,
                                0,
                            );
                        }
                    }
                    if let Some(deleg) = &mut primary.delegation {
                        for arg in deleg {
                            changed |= rewrite_expr(
                                arg,
                                false,
                                cid,
                                &mut cx,
                                &mut class.kotlin_log,
                                fuel,
                                0,
                            );
                        }
                    }
                }
                for prop in &mut kd.properties {
                    if let Some(init) = &mut prop.init {
                        changed |=
                            rewrite_expr(init, false, cid, &mut cx, &mut class.kotlin_log, fuel, 0);
                    }
                    if let Some(del) = &mut prop.delegate {
                        changed |=
                            rewrite_expr(del, false, cid, &mut cx, &mut class.kotlin_log, fuel, 0);
                    }
                    if let Some(gb) = &mut prop.get_body {
                        changed |= rewrite_stmts(
                            &mut gb.stmts,
                            cid,
                            &mut cx,
                            &mut class.kotlin_log,
                            fuel,
                            0,
                        );
                    }
                    if let Some(sb) = &mut prop.set_body {
                        changed |= rewrite_stmts(
                            &mut sb.stmts,
                            cid,
                            &mut cx,
                            &mut class.kotlin_log,
                            fuel,
                            0,
                        );
                    }
                }
                for item in &mut kd.init_order {
                    if let KInit::Block(ss) = item {
                        changed |= rewrite_stmts(ss, cid, &mut cx, &mut class.kotlin_log, fuel, 0);
                    }
                }
            }
        }

        changed
    }
}

#[cfg(test)]
mod tests {
    use super::java_prop_name;

    #[test]
    fn java_prop_name_derivation_handles_acronyms_and_booleans() {
        assert_eq!(java_prop_name("getValue", false).as_deref(), Some("value"));
        assert_eq!(java_prop_name("getURL", false).as_deref(), Some("url"));
        assert_eq!(
            java_prop_name("getURLPath", false).as_deref(),
            Some("urlPath")
        );
        assert_eq!(
            java_prop_name("isActive", true).as_deref(),
            Some("isActive")
        );
        assert_eq!(java_prop_name("island", true), None);
        assert_eq!(java_prop_name("get", false), None);
        assert_eq!(java_prop_name("getfoo", false), None);
    }
}
