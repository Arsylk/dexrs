//! Program-wide pass facts (`docs/KOTLIN.md` §2.1): sealed hierarchies, `$WhenMappings`
//! classes, coroutine state-machine classes, lambda-shaped classes, `$default` stubs and
//! constructors, companions and objects, property groups, Compose singleton holders,
//! composables and R8 coroutine-error outlines.
//!
//! Computed once in [`crate::plan()`] from the metadata index, the runtime map, `xrefs` and
//! bounded lifts of mapping-class and singleton-holder `<clinit>`s, in `ClassId`/`MethodId`
//! order so the result does not depend on the number of threads.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use dexrs_ir::{FieldTarget, InvokeKind, InvokeTarget, MethodIr, Op, Terminator, ValueId};
use dexrs_model::{ClassDef, ClassId, FieldId, MethodId, Program, ProtoId, StringId, TypeId};
use rayon::prelude::*;

use super::index::{MemberDeclKind, MetadataIndex, properties};
use super::lift::Lifter;
use super::runtime::{RuntimeMap, RuntimeRole};
use super::shape;
use crate::km::{KmClassKind, KmModality};
use crate::metadata::KotlinMetadata;

/// What kind of coroutine state machine a class is (`docs/KOTLIN.md` §4.2, §6.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MachineKind {
    /// A `ContinuationImpl` subclass: the continuation of a named `suspend` function.
    Continuation,
    /// A `SuspendLambda` subclass: a suspend lambda.
    SuspendLambda,
    /// A `RestrictedContinuationImpl` subclass.
    RestrictedContinuation,
    /// A `RestrictedSuspendLambda` subclass (`sequence { }`, `iterator { }`).
    RestrictedSuspendLambda,
}

impl MachineKind {
    /// Whether this machine is a suspend lambda (restricted or not).
    #[must_use]
    pub const fn is_suspend_lambda(self) -> bool {
        matches!(self, Self::SuspendLambda | Self::RestrictedSuspendLambda)
    }

    /// Whether this machine is a named-function continuation (restricted or not).
    #[must_use]
    pub const fn is_continuation(self) -> bool {
        matches!(self, Self::Continuation | Self::RestrictedContinuation)
    }
}

/// One coroutine state-machine class in the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineClass {
    /// The state-machine class.
    pub class: ClassId,
    /// Its kind.
    pub kind: MachineKind,
    /// The nearest runtime base on its superclass chain.
    pub base: TypeId,
    /// For a continuation class, the named `suspend` function its `invokeSuspend` calls back
    /// into, when uniquely identifiable without lifting.
    pub owner_function: Option<MethodId>,
}

/// One `$WhenMappings`-shaped class (`docs/KOTLIN.md` §4.6, §6.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingClass {
    /// The mapping class.
    pub class: ClassId,
    /// Its static `int[]` mapping fields, in class order.
    pub fields: Vec<FieldId>,
    /// Whether the class carries decoded `kotlin.Metadata` (`when_mapping` census row).
    pub has_metadata: bool,
}

/// Whether a `$default` stub belongs to a function or a constructor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DefaultStubKind {
    /// A `static synthetic` `$default` function stub.
    Function,
    /// A `synthetic` `<init>` constructor stub ending in `DefaultConstructorMarker`.
    Constructor,
}

/// One `$default` stub and the target method or constructor it forwards to (`docs/KOTLIN.md`
/// §4.5, §6.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefaultStub {
    /// The stub method.
    pub stub: MethodId,
    /// The target method or constructor of the same class.
    pub target: MethodId,
    /// Function or constructor.
    pub kind: DefaultStubKind,
    /// Number of `int` mask parameters (`m >= 1`).
    pub mask_count: u32,
}

/// The resolved JVM members of one `KmProperty` (`docs/KOTLIN.md` §4.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PropertyGroup {
    /// The class or facade whose metadata declares the property.
    pub class: ClassId,
    /// Its index in that metadata's `properties` list.
    pub index: u32,
    /// Backing field, if resolved.
    pub field: Option<FieldId>,
    /// Getter method, if resolved.
    pub getter: Option<MethodId>,
    /// Setter method, if resolved.
    pub setter: Option<MethodId>,
    /// Synthetic `$annotations` holder method, if resolved.
    pub annotations: Option<MethodId>,
    /// Synthetic `$delegate` method, if resolved.
    pub delegate: Option<MethodId>,
}

/// One getter of a Compose singleton holder (`docs/KOTLIN.md` §4.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SingletonGetter {
    /// The getter method on the holder.
    pub getter: MethodId,
    /// The static field the getter returns.
    pub field: FieldId,
    /// The capturing-nothing lambda block class wrapped in `composableLambdaInstance`.
    pub block_class: ClassId,
}

/// A `ComposableSingletons$<File>Kt`-shaped holder class (`docs/KOTLIN.md` §4.4, §6.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SingletonHolder {
    /// The holder class.
    pub class: ClassId,
    /// Its `INSTANCE` static field, if present.
    pub instance_field: Option<FieldId>,
    /// Its getters, in method order.
    pub getters: Vec<SingletonGetter>,
}

/// The program-wide pass facts of `docs/KOTLIN.md` §2.1.
#[derive(Clone, Debug, Default)]
pub struct ProgramFacts {
    sealed_subclasses: BTreeMap<ClassId, Vec<ClassId>>,
    mapping_classes: BTreeMap<ClassId, MappingClass>,
    machines: BTreeMap<ClassId, MachineClass>,
    d8_lambdas: BTreeSet<ClassId>,
    object_class_lambdas: BTreeSet<ClassId>,
    kotlin_class_lambdas: BTreeSet<ClassId>,
    function_references: BTreeSet<ClassId>,
    default_stubs: BTreeMap<MethodId, DefaultStub>,
    objects: BTreeSet<ClassId>,
    companions: BTreeMap<ClassId, ClassId>,
    r8_companions: BTreeMap<ClassId, ClassId>,
    structural_companions: BTreeMap<ClassId, ClassId>,
    structural_facades: BTreeSet<ClassId>,
    property_groups: BTreeMap<ClassId, Vec<PropertyGroup>>,
    singleton_holders: BTreeMap<ClassId, SingletonHolder>,
    singleton_getters: BTreeMap<MethodId, ClassId>,
    composables: BTreeSet<MethodId>,
    composable_classes: BTreeSet<ClassId>,
    composable_callers: BTreeSet<MethodId>,
    resume_before_invoke_outlines: BTreeSet<MethodId>,
}

impl ProgramFacts {
    /// Direct sealed subclasses of sealed class/interface `class`.
    #[must_use]
    pub fn sealed_subclasses(&self, class: ClassId) -> &[ClassId] {
        self.sealed_subclasses
            .get(&class)
            .map_or(&[], Vec::as_slice)
    }

    /// All `$WhenMappings`-shaped classes, by id.
    #[must_use]
    pub fn mapping_classes(&self) -> &BTreeMap<ClassId, MappingClass> {
        &self.mapping_classes
    }

    /// Whether `class` is a `$WhenMappings`-shaped class.
    #[must_use]
    pub fn is_mapping_class(&self, class: ClassId) -> bool {
        self.mapping_classes.contains_key(&class)
    }

    /// All coroutine state-machine classes, by id.
    #[must_use]
    pub fn machines(&self) -> &BTreeMap<ClassId, MachineClass> {
        &self.machines
    }

    /// The state-machine record for `class`, if it is one.
    #[must_use]
    pub fn machine(&self, class: ClassId) -> Option<&MachineClass> {
        self.machines.get(&class)
    }

    /// All d8/R8 synthetic lambda-shaped classes (the `lambda.d8` census shape).
    #[must_use]
    pub fn d8_lambdas(&self) -> &BTreeSet<ClassId> {
        &self.d8_lambdas
    }

    /// All kotlinc 2.x `Object`-extending class lambdas / SAM lambdas (kept disjoint from
    /// [`Self::d8_lambdas`] so the fixed K1 census stays identical).
    #[must_use]
    pub fn object_class_lambdas(&self) -> &BTreeSet<ClassId> {
        &self.object_class_lambdas
    }

    /// All concrete subclasses of the `Lambda` role (`lambda.kotlin_class`).
    #[must_use]
    pub fn kotlin_class_lambdas(&self) -> &BTreeSet<ClassId> {
        &self.kotlin_class_lambdas
    }

    /// All concrete subclasses of a `FunctionReferenceImpl`-role base (`function_reference`).
    #[must_use]
    pub fn function_references(&self) -> &BTreeSet<ClassId> {
        &self.function_references
    }

    /// Whether `class` is any kind of lambda-shaped class (d8/R8, kotlinc 2.x `Object` class
    /// lambda, `Lambda`, or function reference).
    #[must_use]
    pub fn is_lambda_class(&self, class: ClassId) -> bool {
        self.d8_lambdas.contains(&class)
            || self.object_class_lambdas.contains(&class)
            || self.kotlin_class_lambdas.contains(&class)
            || self.function_references.contains(&class)
    }

    /// All `$default` function and constructor stubs, by stub method id.
    #[must_use]
    pub fn default_stubs(&self) -> &BTreeMap<MethodId, DefaultStub> {
        &self.default_stubs
    }

    /// The `$default` stub record for `m`, if it is one.
    #[must_use]
    pub fn default_stub(&self, m: MethodId) -> Option<DefaultStub> {
        self.default_stubs.get(&m).copied()
    }

    /// All `object` / `data object` classes (by metadata or shape).
    #[must_use]
    pub fn objects(&self) -> &BTreeSet<ClassId> {
        &self.objects
    }

    /// Companion object classes mapped to their enclosing outer class.
    #[must_use]
    pub fn companions(&self) -> &BTreeMap<ClassId, ClassId> {
        &self.companions
    }

    /// R8-renamed / metadata-stripped companion object classes mapped to their enclosing outer
    /// class (also present in [`Self::companions`] so downstream passes and verification resolve
    /// them uniformly).
    #[must_use]
    pub fn r8_companions(&self) -> &BTreeMap<ClassId, ClassId> {
        &self.r8_companions
    }

    /// The enclosing outer class of companion `class`, if it is a companion object (metadata or
    /// R8-renamed).
    #[must_use]
    pub fn companion_outer(&self, class: ClassId) -> Option<ClassId> {
        self.companions
            .get(&class)
            .or_else(|| self.r8_companions.get(&class))
            .copied()
    }

    /// Metadata-less companion object classes mapped to their enclosing metadata-less outer class
    /// (kept separate from [`Self::companions`] so K01 census and `StrippedKotlinMode::Off` stay
    /// unchanged).
    #[must_use]
    pub fn structural_companions(&self) -> &BTreeMap<ClassId, ClassId> {
        &self.structural_companions
    }

    /// Metadata-less pure-static top-level facade classes (for `--kotlin-stripped`).
    #[must_use]
    pub fn structural_facades(&self) -> &BTreeSet<ClassId> {
        &self.structural_facades
    }

    /// Whether `class` is a metadata-less pure-static top-level facade class.
    #[must_use]
    pub fn is_structural_facade(&self, class: ClassId) -> bool {
        self.structural_facades.contains(&class)
    }

    /// The property groups declared by `class`'s metadata.
    #[must_use]
    pub fn property_groups(&self, class: ClassId) -> &[PropertyGroup] {
        self.property_groups.get(&class).map_or(&[], Vec::as_slice)
    }

    /// All Compose singleton holders, by class id.
    #[must_use]
    pub fn singleton_holders(&self) -> &BTreeMap<ClassId, SingletonHolder> {
        &self.singleton_holders
    }

    /// The holder class that defines singleton getter `m`, if any.
    #[must_use]
    pub fn holder_of_getter(&self, m: MethodId) -> Option<ClassId> {
        self.singleton_getters.get(&m).copied()
    }

    /// Whether `class` is a Compose singleton holder.
    #[must_use]
    pub fn is_singleton_holder(&self, class: ClassId) -> bool {
        self.singleton_holders.contains_key(&class)
    }

    /// All program methods recognised as composables (or composable lambda block methods).
    #[must_use]
    pub fn composables(&self) -> &BTreeSet<MethodId> {
        &self.composables
    }

    /// Whether `m` is a program composable (or composable lambda block method).
    #[must_use]
    pub fn is_composable(&self, m: MethodId) -> bool {
        self.composables.contains(&m)
    }

    /// Whether `class` defines any recognised composable method (or composable lambda block).
    #[must_use]
    pub fn is_composable_class(&self, class: ClassId) -> bool {
        self.composable_classes.contains(&class)
    }

    /// All program methods that call a composable or a composable-lambda factory.
    #[must_use]
    pub fn composable_callers(&self) -> &BTreeSet<MethodId> {
        &self.composable_callers
    }

    /// Static methods holding `"call to 'resume' before 'invoke' with coroutine"` (R8's
    /// outlined throw helpers, `docs/KOTLIN.md` §4.2, §6.3).
    #[must_use]
    pub fn resume_before_invoke_outlines(&self) -> &BTreeSet<MethodId> {
        &self.resume_before_invoke_outlines
    }

    /// Whether `class` is hidden by a fold along with its `<clinit>` (`docs/KOTLIN.md` §6.2:
    /// mapping class, lambda class, continuation/state-machine class, Compose singleton
    /// holder).
    #[must_use]
    pub fn is_fold_hidden_class(&self, class: ClassId) -> bool {
        self.is_mapping_class(class)
            || self.is_lambda_class(class)
            || self.machines.contains_key(&class)
            || self.is_singleton_holder(class)
    }
}

/// The string of a coroutine dispatch default throw (`docs/KOTLIN.md` §4.2, §6.3).
pub(crate) const RESUME_BEFORE_INVOKE: &str = "call to 'resume' before 'invoke' with coroutine";

/// Common symbol IDs looked up once per [`compute`] call to avoid per-method string
/// comparisons and descriptor formatting in parallel class passes.
#[derive(Clone, Copy)]
struct FactSyms {
    init_str: Option<StringId>,
    clinit_str: Option<StringId>,
    ordinal_str: Option<StringId>,
    void_proto: Option<ProtoId>,
    int_zero_proto: Option<ProtoId>,
    parcelable_creator_ty: Option<TypeId>,
}

impl FactSyms {
    fn of(program: &Program<'_>) -> Self {
        let s = program.symbols();
        Self {
            init_str: s.lookup_string("<init>"),
            clinit_str: s.lookup_string("<clinit>"),
            ordinal_str: s.lookup_string("ordinal"),
            void_proto: s.lookup_proto_desc("()V"),
            int_zero_proto: s.lookup_proto_desc("()I"),
            parcelable_creator_ty: s.lookup_type("Landroid/os/Parcelable$Creator;"),
        }
    }
}

/// Chunk-local accumulator for the parallel steps 1-7 discovery pass in [`compute`].
#[derive(Default)]
struct MainChunkFacts {
    sealed_subclasses: Vec<(ClassId, Vec<ClassId>)>,
    objects: Vec<ClassId>,
    /// `(companion_id, outer_id, overwrite)` in `ClassId` order.
    companion_ops: Vec<(ClassId, ClassId, bool)>,
    property_groups: Vec<(ClassId, Vec<PropertyGroup>)>,
    machines: Vec<(ClassId, MachineClass)>,
    kotlin_class_lambdas: Vec<ClassId>,
    function_references: Vec<ClassId>,
    d8_lambdas: Vec<ClassId>,
    object_class_lambdas: Vec<ClassId>,
    mapping_classes: Vec<(ClassId, MappingClass)>,
    default_stubs: Vec<(MethodId, DefaultStub)>,
    composables: Vec<MethodId>,
    composable_classes: Vec<ClassId>,
}

/// Computes all program-wide pass facts in deterministic id order.
pub(crate) fn compute(
    program: &Program<'_>,
    index: &MetadataIndex,
    runtime: &RuntimeMap,
    lifter: &mut Lifter<'_>,
) -> ProgramFacts {
    let mut facts = ProgramFacts::default();

    let lambda_bases: BTreeSet<TypeId> = runtime.types(RuntimeRole::Lambda).into_iter().collect();
    let ref_bases: BTreeSet<TypeId> = runtime
        .types(RuntimeRole::FunctionReferenceImpl)
        .into_iter()
        .collect();
    let family: BTreeSet<TypeId> = runtime
        .types(RuntimeRole::FunctionFamily)
        .into_iter()
        .collect();
    let composers: BTreeSet<TypeId> = runtime.types(RuntimeRole::Composer).into_iter().collect();
    let marker_types: BTreeSet<TypeId> = runtime
        .types(RuntimeRole::DefaultConstructorMarker)
        .into_iter()
        .collect();
    let cont_types: BTreeSet<TypeId> = runtime
        .types(RuntimeRole::Continuation)
        .into_iter()
        .collect();
    let machine_bases = runtime.machine_bases();
    let int_array = program.symbols().lookup_type("[I");
    let int_ty = program.symbols().lookup_type("I");
    let obj_ty = program.object_type();
    let fsyms = FactSyms::of(program);

    // Precompute concrete subclasses of machine_bases, lambda_bases, and ref_bases via
    // downward BFS from the base sets (`program.subclasses`) in O(subclasses) time instead of
    // walking `superclass_chain` upward per class.
    let machine_subclasses = collect_nearest_base_subclasses(program, machine_bases, lifter);
    let lambda_subclasses = collect_strict_subclasses(program, &lambda_bases, lifter);
    let ref_subclasses = collect_strict_subclasses(program, &ref_bases, lifter);

    // Classes in ClassId order.
    let mut classes: Vec<&ClassDef> = program.classes().collect();
    classes.sort_by_key(|c| c.id);
    let max_cid = classes.last().map_or(0, |c| c.id.index() + 1);

    // Convert BFS subclass sets to dense `ClassId`-indexed arrays for O(1) parallel lookup.
    let mut machine_base_by_cid: Vec<Option<TypeId>> = vec![None; max_cid];
    for (cid, base) in machine_subclasses {
        if let Some(slot) = machine_base_by_cid.get_mut(cid.index()) {
            *slot = Some(base);
        }
    }
    let mut is_lambda_sub: Vec<bool> = vec![false; max_cid];
    for cid in lambda_subclasses {
        if let Some(slot) = is_lambda_sub.get_mut(cid.index()) {
            *slot = true;
        }
    }
    let mut is_ref_sub: Vec<bool> = vec![false; max_cid];
    for cid in ref_subclasses {
        if let Some(slot) = is_ref_sub.get_mut(cid.index()) {
            *slot = true;
        }
    }

    // Parallel steps 1-7 over chunks of classes (pure read-only, zero lifting), merged in
    // exact `ClassId` order.
    let main_chunks: Vec<MainChunkFacts> = classes
        .par_chunks(256)
        .map(|chunk| {
            let mut local = MainChunkFacts::default();
            let mut fw_sam_cache: HashMap<TypeId, bool> = HashMap::new();
            for &def in chunk {
                let cid = def.id;

                // 1. Metadata-driven facts: sealed subclasses, objects, companions, property groups.
                if let Some(meta) = index.metadata(cid) {
                    if let KotlinMetadata::Class(k) = &meta.metadata {
                        if k.flags.modality() == KmModality::Sealed {
                            let subs = sealed_subs(program, def, &k.sealed_subclasses);
                            local.sealed_subclasses.push((cid, subs));
                        }
                        match k.flags.kind() {
                            Some(KmClassKind::Object) => {
                                local.objects.push(cid);
                            }
                            Some(KmClassKind::CompanionObject) => {
                                if let Some(outer) = outer_from_desc(program, def.ty) {
                                    local.companion_ops.push((cid, outer, false));
                                }
                            }
                            _ => {}
                        }
                        if let Some(comp_name) = &k.companion_object {
                            if let Some(comp_id) = nested_class(program, def.ty, comp_name) {
                                local.companion_ops.push((comp_id, cid, true));
                            }
                        }
                    }

                    let props = properties(&meta.metadata);
                    if !props.is_empty() {
                        let mut groups: Vec<PropertyGroup> = (0..props.len())
                            .map(|i| PropertyGroup {
                                class: cid,
                                index: u32::try_from(i).unwrap_or(u32::MAX),
                                field: None,
                                getter: None,
                                setter: None,
                                annotations: None,
                                delegate: None,
                            })
                            .collect();
                        for m in &def.methods {
                            if let Some(d) = index.method(m.id) {
                                if d.class == cid {
                                    attach_method_to_group(&mut groups, d.kind, m.id);
                                }
                            }
                        }
                        for f in &def.fields {
                            if let Some(d) = index.field(f.id) {
                                if d.class == cid {
                                    if let MemberDeclKind::Field(i) = d.kind {
                                        if let Some(g) = groups.get_mut(i as usize) {
                                            g.field = Some(f.id);
                                        }
                                    }
                                }
                            }
                        }
                        local.property_groups.push((cid, groups));
                    }
                } else if is_object_shape(program, def, fsyms) {
                    // Shape-based object detection when metadata is absent.
                    local.objects.push(cid);
                }

                // 2. State-machine classes.
                if !def.access.is_abstract() && !def.access.is_interface() {
                    if let Some(base) = machine_base_by_cid.get(cid.index()).copied().flatten() {
                        let kind = classify_machine(runtime, def, base, &family);
                        let owner_function = if kind.is_continuation() {
                            find_continuation_owner(program, index, def, &cont_types)
                        } else {
                            None
                        };
                        local.machines.push((
                            cid,
                            MachineClass {
                                class: cid,
                                kind,
                                base,
                                owner_function,
                            },
                        ));
                    }
                }

                // 3. Lambda subclasses and function references (concrete classes).
                if !def.access.is_abstract() && !def.access.is_interface() {
                    if is_lambda_sub.get(cid.index()).copied().unwrap_or(false) {
                        local.kotlin_class_lambdas.push(cid);
                    }
                    if is_ref_sub.get(cid.index()).copied().unwrap_or(false) {
                        local.function_references.push(cid);
                    }
                }

                // 4. d8 / R8 synthetic lambda classes (KOTLIN §6.3 `lambda.d8`) and kotlinc 2.x
                //    `Object`-extending class lambdas (kept separate from `d8_lambdas` so the fixed
                //    `lambda.d8` census count remains identical to K1).
                if is_d8_lambda_shape(program, index, def, obj_ty, fsyms) {
                    local.d8_lambdas.push(cid);
                } else if is_object_class_lambda_shape(
                    program,
                    index,
                    def,
                    obj_ty,
                    &family,
                    fsyms,
                    &mut fw_sam_cache,
                ) {
                    local.object_class_lambdas.push(cid);
                }

                // 5. `$WhenMappings` classes.
                if let Some(mc) = detect_mapping_class(program, index, def, int_array, fsyms) {
                    local.mapping_classes.push((cid, mc));
                }

                // 6. `$default` function stubs and `$default` constructors.
                if let Some(int_ty) = int_ty {
                    collect_default_stubs_vec(
                        program,
                        def,
                        int_ty,
                        obj_ty,
                        &marker_types,
                        fsyms,
                        &mut local.default_stubs,
                    );
                }

                // 7. Composables on this class.
                if !composers.is_empty() {
                    if let Some(int_ty) = int_ty {
                        let before = local.composables.len();
                        collect_composables_vec(
                            program,
                            index,
                            def,
                            &composers,
                            int_ty,
                            &mut local.composables,
                        );
                        if local.composables.len() > before {
                            local.composable_classes.push(cid);
                        }
                    }
                }
            }
            local
        })
        .collect();

    for ch in main_chunks {
        for (cid, subs) in ch.sealed_subclasses {
            facts.sealed_subclasses.insert(cid, subs);
        }
        facts.objects.extend(ch.objects);
        for (comp_id, outer_id, overwrite) in ch.companion_ops {
            if overwrite {
                facts.companions.insert(comp_id, outer_id);
            } else {
                facts.companions.entry(comp_id).or_insert(outer_id);
            }
        }
        for (cid, groups) in ch.property_groups {
            facts.property_groups.insert(cid, groups);
        }
        for (cid, mc) in ch.machines {
            facts.machines.insert(cid, mc);
        }
        facts.kotlin_class_lambdas.extend(ch.kotlin_class_lambdas);
        facts.function_references.extend(ch.function_references);
        facts.d8_lambdas.extend(ch.d8_lambdas);
        facts.object_class_lambdas.extend(ch.object_class_lambdas);
        for (cid, mc) in ch.mapping_classes {
            facts.mapping_classes.insert(cid, mc);
        }
        for (m, stub) in ch.default_stubs {
            facts.default_stubs.insert(m, stub);
        }
        facts.composables.extend(ch.composables);
        facts.composable_classes.extend(ch.composable_classes);
    }

    // 7b. R8-renamed / metadata-stripped companion objects: run discovery in parallel against
    // the frozen steps 1-7 `facts`, then commit in `ClassId` order (re-running on the rare
    // case where an earlier class in 7b already claimed the same companion).
    let r8_comp_hits: Vec<(ClassId, &ClassDef, &str, ClassId)> = classes
        .par_chunks(256)
        .flat_map_iter(|chunk| {
            let mut local = Vec::new();
            for &def in chunk {
                let cid = def.id;
                let Some(meta) = index.metadata(cid) else {
                    continue;
                };
                let KotlinMetadata::Class(k) = &meta.metadata else {
                    continue;
                };
                let Some(comp_name) = k.companion_object.as_deref() else {
                    continue;
                };
                if nested_class(program, def.ty, comp_name).is_some() {
                    continue;
                }
                if let Some(comp_id) = find_r8_companion(
                    program,
                    index,
                    &facts,
                    def,
                    comp_name,
                    obj_ty,
                    &marker_types,
                    fsyms,
                ) {
                    local.push((cid, def, comp_name, comp_id));
                }
            }
            local
        })
        .collect();
    for (cid, def, comp_name, comp_id) in r8_comp_hits {
        let resolved = if facts.companions.contains_key(&comp_id) {
            find_r8_companion(
                program,
                index,
                &facts,
                def,
                comp_name,
                obj_ty,
                &marker_types,
                fsyms,
            )
        } else {
            Some(comp_id)
        };
        if let Some(comp_id) = resolved {
            facts.objects.remove(&comp_id);
            facts.r8_companions.insert(comp_id, cid);
            facts.companions.insert(comp_id, cid);
        }
    }

    // 8. Companion backing fields moved to outer classes: fill PropertyGroup::field for companions.
    let comp_pairs: Vec<(ClassId, ClassId)> = facts
        .companions
        .iter()
        .map(|(&comp, &outer)| (comp, outer))
        .collect();
    for (comp, outer) in comp_pairs {
        if let Some(outer_def) = program.get_class_by_id(outer) {
            if let Some(groups) = facts.property_groups.get_mut(&comp) {
                for f in &outer_def.fields {
                    if let Some(d) = index.field(f.id) {
                        if d.class == comp {
                            if let MemberDeclKind::Field(i) = d.kind {
                                if let Some(g) = groups.get_mut(i as usize) {
                                    g.field = Some(f.id);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 9. Compose singleton holders.
    collect_singleton_holders(program, runtime, lifter, &mut facts);

    // 9b. Structural companions (metadata-less outer class + nested companion class, kept
    // separate from `facts.companions` so K01 census and `StrippedKotlinMode::Off` stay
    // unchanged). Discover in parallel against frozen `facts`, commit in `ClassId` order.
    let struct_comp_hits: Vec<(ClassId, &ClassDef, ClassId)> = classes
        .par_chunks(256)
        .flat_map_iter(|chunk| {
            let mut local = Vec::new();
            for &def in chunk {
                let cid = def.id;
                if index.metadata(cid).is_some()
                    || index.error(cid).is_some()
                    || def.access.is_annotation()
                    || !def
                        .fields
                        .iter()
                        .any(|f| f.is_static && f.access.is_final())
                    || facts.objects.contains(&cid)
                    || facts.companions.contains_key(&cid)
                    || facts.machines.contains_key(&cid)
                    || facts.is_lambda_class(cid)
                    || facts.is_mapping_class(cid)
                    || facts.is_singleton_holder(cid)
                {
                    continue;
                }
                if let Some(comp_id) = find_structural_companion(
                    program,
                    index,
                    &facts,
                    def,
                    obj_ty,
                    &marker_types,
                    fsyms,
                ) {
                    local.push((cid, def, comp_id));
                }
            }
            local
        })
        .collect();
    for (cid, def, comp_id) in struct_comp_hits {
        if facts.structural_companions.contains_key(&cid) {
            continue;
        }
        let resolved = if facts.structural_companions.contains_key(&comp_id) {
            find_structural_companion(program, index, &facts, def, obj_ty, &marker_types, fsyms)
        } else {
            Some(comp_id)
        };
        if let Some(comp_id) = resolved {
            facts.structural_companions.insert(comp_id, cid);
        }
    }

    // 9c. Structural pure-static top-level facades (metadata-less `FileFacade` shape).
    let struct_facades: Vec<ClassId> = classes
        .par_chunks(256)
        .flat_map_iter(|chunk| {
            let mut local = Vec::new();
            for &def in chunk {
                if is_structural_facade_shape(program, index, &facts, def, obj_ty, fsyms) {
                    local.push(def.id);
                }
            }
            local
        })
        .collect();
    facts.structural_facades.extend(struct_facades);

    // 10. Composable callers (callers of composables or composable-lambda factories).
    if !composers.is_empty() {
        for &m in &facts.composables {
            for site in program.xrefs_to_method(m) {
                facts.composable_callers.insert(site.method);
            }
        }
        for role in [
            RuntimeRole::RememberComposableLambda,
            RuntimeRole::ComposableLambda,
            RuntimeRole::ComposableLambdaInstance,
        ] {
            for m in runtime.methods(role) {
                for site in program.xrefs_to_method(m) {
                    facts.composable_callers.insert(site.method);
                }
            }
        }
        for &getter in facts.singleton_getters.keys() {
            for site in program.xrefs_to_method(getter) {
                facts.composable_callers.insert(site.method);
            }
        }
    }

    // 11. R8's outlined resume-before-invoke helpers (`docs/KOTLIN.md` §4.2, §6.3):
    // tiny throw-only (or exception-factory) static helpers that are not themselves suspend
    // functions.
    if let Some(s) = program.symbols().lookup_string(RESUME_BEFORE_INVOKE) {
        let cont_types: BTreeSet<TypeId> = runtime
            .types(RuntimeRole::Continuation)
            .into_iter()
            .collect();
        let ise_ty = program
            .symbols()
            .lookup_type("Ljava/lang/IllegalStateException;");
        let mut methods: BTreeSet<MethodId> = BTreeSet::new();
        for site in program.xrefs_to_string(s) {
            methods.insert(site.method);
        }
        for m in methods {
            if is_resume_before_invoke_outline(
                program,
                index,
                &facts,
                &cont_types,
                ise_ty,
                s,
                m,
                lifter,
            ) {
                facts.resume_before_invoke_outlines.insert(m);
            }
        }
    }

    facts
}

/// Downward BFS from `bases`, recording for every non-base subclass its nearest ancestor in
/// `bases`. Each class is visited at most once in O(subclasses) time, charged to `lifter`.
fn collect_nearest_base_subclasses(
    program: &Program<'_>,
    bases: &BTreeSet<TypeId>,
    lifter: &mut Lifter<'_>,
) -> BTreeMap<ClassId, TypeId> {
    let mut out: BTreeMap<ClassId, TypeId> = BTreeMap::new();
    if bases.is_empty() {
        return out;
    }
    let mut visited: BTreeSet<TypeId> = bases.iter().copied().collect();
    let mut queue: VecDeque<(TypeId, TypeId)> = bases.iter().map(|&b| (b, b)).collect();
    while let Some((ty, nearest_base)) = queue.pop_front() {
        if !lifter.charge(1) {
            break;
        }
        for &sub_cid in program.subclasses(ty) {
            let Some(sub_def) = program.get_class_by_id(sub_cid) else {
                continue;
            };
            if bases.contains(&sub_def.ty) || !visited.insert(sub_def.ty) {
                continue;
            }
            out.insert(sub_cid, nearest_base);
            queue.push_back((sub_def.ty, nearest_base));
        }
    }
    out
}

/// Downward BFS from `bases`, returning all strict subclasses (excluding the bases themselves).
fn collect_strict_subclasses(
    program: &Program<'_>,
    bases: &BTreeSet<TypeId>,
    lifter: &mut Lifter<'_>,
) -> BTreeSet<ClassId> {
    let mut out: BTreeSet<ClassId> = BTreeSet::new();
    if bases.is_empty() {
        return out;
    }
    let mut visited: BTreeSet<TypeId> = bases.iter().copied().collect();
    let mut queue: VecDeque<TypeId> = bases.iter().copied().collect();
    while let Some(ty) = queue.pop_front() {
        if !lifter.charge(1) {
            break;
        }
        for &sub_cid in program.subclasses(ty) {
            let Some(sub_def) = program.get_class_by_id(sub_cid) else {
                continue;
            };
            if !visited.insert(sub_def.ty) {
                continue;
            }
            out.insert(sub_cid);
            queue.push_back(sub_def.ty);
        }
    }
    out
}

/// Maximum code units of an R8 `resume_before_invoke` outlined throw helper.
const MAX_RBI_OUTLINE_CODE_UNITS: usize = 16;

#[allow(clippy::too_many_arguments)]
fn is_resume_before_invoke_outline(
    program: &Program<'_>,
    index: &MetadataIndex,
    facts: &ProgramFacts,
    cont_types: &BTreeSet<TypeId>,
    ise_ty: Option<TypeId>,
    rbi_str: StringId,
    m: MethodId,
    lifter: &mut Lifter<'_>,
) -> bool {
    let Some((class, def)) = shape::method_def(program, m) else {
        return false;
    };
    if !def.access.is_static() || facts.machines.contains_key(&class.id) {
        return false;
    }
    // Exclude suspend functions (top-level `suspend fun`, `@JvmStatic suspend fun`, `$suspendImpl`).
    if index
        .method(m)
        .and_then(|d| index.function(d))
        .is_some_and(|f| f.flags.is_suspend())
    {
        return false;
    }
    if let Some((params, _)) = shape::signature(program, m) {
        if !cont_types.is_empty() && params.last().is_some_and(|t| cont_types.contains(t)) {
            return false;
        }
    }
    if shape::code_units(program, def, class).is_none_or(|n| n > MAX_RBI_OUTLINE_CODE_UNITS) {
        return false;
    }
    let Some(ise_ty) = ise_ty else {
        return false;
    };
    let Some(ir) = lifter.lift(m) else {
        return false;
    };
    // No dispatch or branching inside a pure throw/exception-factory outline.
    if ir
        .blocks
        .iter()
        .any(|b| matches!(b.term, Terminator::Switch { .. } | Terminator::If { .. }))
    {
        return false;
    }
    let has_str = shape::strings(&ir).any(|s| s == rbi_str);
    let creates_ise = shape::new_types(&ir).any(|t| t == ise_ty);
    if !has_str || !creates_ise {
        return false;
    }
    // Only call allowed is `IllegalStateException.<init>(Ljava/lang/String;)V`.
    let mut saw_ise_init = false;
    for (kind, callee, _, _) in shape::calls(&ir) {
        if kind == InvokeKind::Direct
            && program.symbols().method(callee).class == ise_ty
            && shape::name(program, callee) == "<init>"
            && shape::proto_desc(program, callee) == "(Ljava/lang/String;)V"
        {
            saw_ise_init = true;
        } else {
            return false;
        }
    }
    if !saw_ise_init {
        return false;
    }
    // Either throws the ISE directly, or returns the constructed ISE.
    if shape::throws(&ir) && !shape::returns(&ir) {
        return true;
    }
    if shape::returns(&ir) && !shape::throws(&ir) {
        return shape::returned(&ir).all(
            |v| matches!(shape::def_op(&ir, v), Some(Op::NewInstance { ty, .. }) if *ty == ise_ty),
        );
    }
    false
}

fn attach_method_to_group(groups: &mut [PropertyGroup], kind: MemberDeclKind, m: MethodId) {
    match kind {
        MemberDeclKind::Getter(i) => {
            if let Some(g) = groups.get_mut(i as usize) {
                g.getter = Some(m);
            }
        }
        MemberDeclKind::Setter(i) => {
            if let Some(g) = groups.get_mut(i as usize) {
                g.setter = Some(m);
            }
        }
        MemberDeclKind::Annotations(i) => {
            if let Some(g) = groups.get_mut(i as usize) {
                g.annotations = Some(m);
            }
        }
        MemberDeclKind::Delegate(i) => {
            if let Some(g) = groups.get_mut(i as usize) {
                g.delegate = Some(m);
            }
        }
        MemberDeclKind::Function(_) | MemberDeclKind::Constructor(_) | MemberDeclKind::Field(_) => {
        }
    }
}

fn sealed_subs(program: &Program<'_>, def: &ClassDef, names: &[String]) -> Vec<ClassId> {
    let mut subs = Vec::new();
    if names.is_empty() {
        if def.access.is_interface() {
            subs.extend(program.implementers(def.ty).iter().copied());
        } else {
            subs.extend(program.subclasses(def.ty).iter().copied());
        }
    } else {
        for n in names {
            let desc = crate::class_descriptor(n);
            if let Some(cid) = program
                .symbols()
                .lookup_type(&desc)
                .and_then(|t| program.class_id(t))
            {
                subs.push(cid);
            }
        }
    }
    subs.sort_unstable();
    subs.dedup();
    subs
}

fn nested_class(program: &Program<'_>, outer: TypeId, name: &str) -> Option<ClassId> {
    let desc = program.symbols().type_desc(outer);
    let stem = desc.strip_suffix(';')?;
    let nested = format!("{stem}${name};");
    let ty = program.symbols().lookup_type(&nested)?;
    program.class_id(ty)
}

fn outer_from_desc(program: &Program<'_>, ty: TypeId) -> Option<ClassId> {
    let desc = program.symbols().type_desc(ty);
    let stem = desc.strip_suffix(';')?;
    let idx = stem.rfind('$')?;
    let outer = format!("{};", &stem[..idx]);
    let outer_ty = program.symbols().lookup_type(&outer)?;
    program.class_id(outer_ty)
}

/// Checks whether `ty` is `DefaultConstructorMarker` either via `RuntimeMap` or by its exact
/// structural shape when `RuntimeRole::DefaultConstructorMarker` is ambiguous/unresolved (e.g.
/// R8 builds with multiple empty final marker classes): final concrete class extending
/// `java.lang.Object` with no interfaces, no fields, and no non-constructor methods.
fn is_default_ctor_marker_type(
    program: &Program<'_>,
    marker_types: &BTreeSet<TypeId>,
    obj_ty: TypeId,
    ty: TypeId,
) -> bool {
    if marker_types.contains(&ty) {
        return true;
    }
    let Some(cd) = program.class(ty) else {
        return false;
    };
    if cd.access.is_interface()
        || cd.access.is_enum()
        || cd.superclass != Some(obj_ty)
        || !cd.interfaces.is_empty()
        || !cd.fields.is_empty()
    {
        return false;
    }
    if cd.access.is_final() {
        return cd.methods.iter().all(|m| {
            !m.access.is_static() && shape::name(program, m.id) == "<init>" && m.access.is_private()
        });
    }
    if cd.access.is_abstract() {
        return cd.methods.is_empty() && program.subclasses(ty).is_empty();
    }
    false
}

/// Locates an R8-renamed, metadata-stripped companion class of `def` when `def`'s metadata names
/// `companion_object = Some(comp_name)` but `nested_class(program, def.ty, comp_name)` is `None`.
#[allow(clippy::too_many_arguments)]
fn find_r8_companion(
    program: &Program<'_>,
    index: &MetadataIndex,
    facts: &ProgramFacts,
    def: &ClassDef,
    comp_name: &str,
    obj_ty: TypeId,
    marker_types: &BTreeSet<TypeId>,
    fsyms: FactSyms,
) -> Option<ClassId> {
    if !def
        .fields
        .iter()
        .any(|f| f.is_static && f.access.is_final())
    {
        return None;
    }
    let s = program.symbols();
    let outer_desc = s.type_desc(def.ty);
    let outer_prefix = outer_desc.strip_suffix(';').map(|stem| format!("{stem}$"));
    let parcelable_creator_ty = fsyms.parcelable_creator_ty;
    let def_clinit = def
        .methods
        .iter()
        .find(|m| m.access.is_static() && fsyms.clinit_str == Some(s.method(m.id).name))
        .map(|m| m.id);

    // Best candidate ordered by `(name_match, has_marker_ctor, is_nested)`.
    let mut best: Option<((bool, bool, bool), ClassId)> = None;

    for f in &def.fields {
        if !f.is_static || !f.access.is_final() {
            continue;
        }
        let fsym = s.field(f.id);
        let Some(comp_id) = program.class_id(fsym.ty) else {
            continue;
        };
        if comp_id == def.id
            || facts.companions.contains_key(&comp_id)
            || facts.machines.contains_key(&comp_id)
            || facts.is_lambda_class(comp_id)
            || facts.is_mapping_class(comp_id)
        {
            continue;
        }
        // `comp_def` must have no `Class` metadata (if it did, step 1 already handled it).
        if matches!(
            index.metadata(comp_id).map(|m| &m.metadata),
            Some(
                KotlinMetadata::Class(_)
                    | KotlinMetadata::FileFacade(_)
                    | KotlinMetadata::MultiFileClassPart { .. }
                    | KotlinMetadata::MultiFileClassFacade(_)
            )
        ) {
            continue;
        }
        let Some(comp_def) = program.get_class_by_id(comp_id) else {
            continue;
        };
        if !comp_def.access.is_final()
            || comp_def.access.is_interface()
            || comp_def.access.is_enum()
        {
            continue;
        }
        let fname = s.get_string(fsym.name).unwrap_or("");
        let name_match = fname == comp_name || fname == "Companion";
        let comp_desc = s.type_desc(comp_def.ty);
        let is_nested = outer_prefix
            .as_deref()
            .is_some_and(|p| comp_desc.starts_with(p))
            || program
                .class_decl(comp_def.ty)
                .is_some_and(|d| d.enclosing == dexrs_model::Enclosing::Class(def.ty));
        if !name_match && !is_nested {
            continue;
        }
        if comp_def.superclass != Some(obj_ty) && !(name_match && is_nested) {
            continue;
        }
        // Never mistake a `Parcelable.Creator` nested class for a companion when not named
        // `Companion`/`comp_name`.
        if !name_match
            && parcelable_creator_ty.is_some_and(|pct| {
                comp_def.interfaces.contains(&pct)
                    || program.is_subtype(comp_def.ty, pct) == dexrs_model::Subtype::Yes
            })
        {
            continue;
        }
        // Static fields on `comp_def`: none for class companions; interface companions may carry
        // their single self-typed `static final` `$$INSTANCE` field.
        // When `!name_match`, also require zero instance fields on `comp_def` and at most one
        // `static final` field of type `comp_def.ty` on `def`.
        if !name_match {
            if comp_def.fields.iter().any(|cf| !cf.is_static) {
                continue;
            }
            let same_type_static_finals = def
                .fields
                .iter()
                .filter(|df| {
                    df.is_static && df.access.is_final() && s.field(df.id).ty == comp_def.ty
                })
                .count();
            if same_type_static_finals > 1 {
                continue;
            }
        }
        let static_fields: Vec<&dexrs_model::FieldDef> =
            comp_def.fields.iter().filter(|cf| cf.is_static).collect();
        let statics_ok = if def.access.is_interface() {
            static_fields.is_empty()
                || (static_fields.len() == 1
                    && static_fields
                        .first()
                        .is_some_and(|sf| sf.access.is_final() && s.field(sf.id).ty == comp_def.ty))
        } else {
            static_fields.is_empty()
        };
        if !statics_ok {
            continue;
        }
        // Companion constructor shape: 1 or 2 constructors, each either `()V` or
        // `(DefaultConstructorMarker)V`, either `private ()V` + optional `synthetic (Marker)V`
        // or called exclusively from `def.<clinit>` / `comp_def.<clinit>` / `comp_def`'s ctors.
        let ctors: Vec<&dexrs_model::MethodDef> = comp_def
            .methods
            .iter()
            .filter(|m| !m.access.is_static() && fsyms.init_str == Some(s.method(m.id).name))
            .collect();
        if ctors.is_empty() || ctors.len() > 2 {
            continue;
        }
        let comp_clinit = comp_def
            .methods
            .iter()
            .find(|m| m.access.is_static() && fsyms.clinit_str == Some(s.method(m.id).name))
            .map(|m| m.id);
        let is_zero = |m: &dexrs_model::MethodDef| fsyms.void_proto == Some(s.method(m.id).proto);
        let is_marker = |m: &dexrs_model::MethodDef| {
            shape::signature(program, m.id).is_some_and(|(ps, _)| {
                ps.len() == 1
                    && ps.first().is_some_and(|&t| {
                        is_default_ctor_marker_type(program, marker_types, obj_ty, t)
                    })
            })
        };
        if !ctors.iter().all(|m| is_zero(m) || is_marker(m)) {
            continue;
        }
        let has_marker_ctor = ctors.iter().any(|m| is_marker(m));
        let has_private_zero = ctors.iter().any(|m| is_zero(m) && m.access.is_private());
        let standard_ctor_shape = has_private_zero
            && ctors.iter().all(|m| {
                (is_zero(m) && m.access.is_private()) || (is_marker(m) && m.access.is_synthetic())
            });
        let clinit_only_ctors = !standard_ctor_shape && {
            let mut saw_clinit_call = false;
            let all_ok = ctors.iter().all(|m| {
                program.xrefs_to_method(m.id).iter().all(|site| {
                    if Some(site.method) == def_clinit || Some(site.method) == comp_clinit {
                        saw_clinit_call = true;
                        true
                    } else {
                        ctors.iter().any(|c| c.id == site.method)
                    }
                })
            });
            all_ok && saw_clinit_call
        };
        if !standard_ctor_shape && !clinit_only_ctors {
            continue;
        }
        // When `!name_match`, require `comp_def`'s constructors to be called at most once total
        // across `def.<clinit>` / `comp_def.<clinit>` (and never outside `def.<clinit>`,
        // `comp_def.<clinit>`, or `comp_def`'s own constructors), even under `standard_ctor_shape`.
        if !name_match {
            let mut clinit_calls = 0usize;
            let mut external_call = false;
            for m in &ctors {
                for site in program.xrefs_to_method(m.id) {
                    if Some(site.method) == def_clinit || Some(site.method) == comp_clinit {
                        clinit_calls += 1;
                    } else if !ctors.iter().any(|c| c.id == site.method) {
                        external_call = true;
                    }
                }
            }
            if clinit_calls > 1 || external_call {
                continue;
            }
        }
        // `f` on `def` must not be written outside `def.<clinit>`.
        if let Some(cl) = def_clinit {
            if program.field_writes(f.id).any(|w| w.method != cl) {
                continue;
            }
        } else if program.field_writes(f.id).next().is_some() {
            continue;
        }

        let score = (name_match, has_marker_ctor, is_nested);
        if best.is_none_or(|(bs, _)| score > bs) {
            best = Some((score, comp_id));
        }
    }
    best.map(|(_, cid)| cid)
}

fn is_object_shape(program: &Program<'_>, def: &ClassDef, fsyms: FactSyms) -> bool {
    if !def.access.is_final() || def.access.is_interface() || def.access.is_enum() {
        return false;
    }
    let s = program.symbols();
    let mut self_sf_count = 0usize;
    let mut first_sf: Option<&dexrs_model::FieldDef> = None;
    for f in &def.fields {
        if f.is_static && f.access.is_final() && s.field(f.id).ty == def.ty {
            if self_sf_count == 0 {
                first_sf = Some(f);
            }
            self_sf_count += 1;
        }
    }
    if self_sf_count == 0 {
        return false;
    }
    let mut ctor_count = 0usize;
    let mut first_ctor: Option<&dexrs_model::MethodDef> = None;
    let mut has_private_zero_ctor = false;
    let mut all_ctors_private = true;
    let mut clinit_id: Option<MethodId> = None;
    for m in &def.methods {
        let msym = s.method(m.id);
        if fsyms.init_str == Some(msym.name) {
            if ctor_count == 0 {
                first_ctor = Some(m);
            }
            ctor_count += 1;
            if m.access.is_private() {
                if fsyms.void_proto == Some(msym.proto) {
                    has_private_zero_ctor = true;
                }
            } else {
                all_ctors_private = false;
            }
        } else if clinit_id.is_none() && m.access.is_static() && fsyms.clinit_str == Some(msym.name)
        {
            clinit_id = Some(m.id);
        }
    }
    if has_private_zero_ctor && all_ctors_private {
        return true;
    }
    // R8 `-allowaccessmodification` can widen an `object`'s private `()V` constructor to
    // package-private or public. Admit that only when `def` is non-synthetic, has a single
    // `static final Self` field, a single `()V` constructor called at a single site inside its
    // own `<clinit>`, and its `INSTANCE` field is written exclusively from `<clinit>`.
    if self_sf_count != 1 || def.access.is_synthetic() || ctor_count != 1 {
        return false;
    }
    let (Some(inst), Some(only_ctor), Some(clinit)) = (first_sf, first_ctor, clinit_id) else {
        return false;
    };
    if fsyms.void_proto != Some(s.method(only_ctor.id).proto) {
        return false;
    }
    let ctor_sites = program.xrefs_to_method(only_ctor.id);
    if ctor_sites.len() != 1 || ctor_sites.first().is_none_or(|site| site.method != clinit) {
        return false;
    }
    let mut saw_write = false;
    for w in program.field_writes(inst.id) {
        if w.method != clinit {
            return false;
        }
        saw_write = true;
    }
    saw_write
}

fn classify_machine(
    runtime: &RuntimeMap,
    def: &ClassDef,
    base: TypeId,
    family: &BTreeSet<TypeId>,
) -> MachineKind {
    match runtime.role_of_type(base) {
        Some(RuntimeRole::SuspendLambda) => MachineKind::SuspendLambda,
        Some(RuntimeRole::ContinuationImpl) => MachineKind::Continuation,
        Some(RuntimeRole::RestrictedSuspendLambda) => MachineKind::RestrictedSuspendLambda,
        Some(RuntimeRole::RestrictedContinuationImpl) => MachineKind::RestrictedContinuation,
        _ => {
            if def.interfaces.iter().any(|i| family.contains(i)) {
                MachineKind::SuspendLambda
            } else {
                MachineKind::Continuation
            }
        }
    }
}

fn find_continuation_owner(
    program: &Program<'_>,
    index: &MetadataIndex,
    def: &ClassDef,
    cont_types: &BTreeSet<TypeId>,
) -> Option<MethodId> {
    let obj = program.object_type();
    let invoke_suspend = def.methods.iter().find(|m| {
        !m.access.is_static()
            && !m.access.is_abstract()
            && m.code.is_some()
            && shape::signature(program, m.id).is_some_and(|(ps, r)| ps == [obj] && r == obj)
    })?;
    let mut candidates = Vec::new();
    for (_, callee, _) in program.callees(invoke_suspend.id) {
        if let Some((ps, r)) = shape::signature(program, callee) {
            if r == obj
                && ps
                    .last()
                    .is_some_and(|t| cont_types.contains(t) || *t == def.ty)
            {
                candidates.push(callee);
            }
        }
    }
    candidates.sort_unstable();
    candidates.dedup();
    let [only] = candidates.as_slice() else {
        return None;
    };
    let owner = *only;
    // If `invokeSuspend` calls through a `k = 4` `MultiFileClassFacade` forwarder (e.g.
    // `FlowKt.first` -> `FlowKt__ReduceKt.first`), resolve directly to the `k = 5` part method
    // that actually owns the state machine.
    if let Some((c_def, m_def)) = shape::method_def(program, owner) {
        if m_def.access.is_static() {
            if let Some(KotlinMetadata::MultiFileClassFacade(part_names)) =
                index.metadata(c_def.id).map(|meta| &meta.metadata)
            {
                let f_proto = program.symbols().method(owner).proto;
                let mut forwarded: Vec<MethodId> = program
                    .callees(owner)
                    .map(|(_, c, _)| c)
                    .filter(|&c| c != owner)
                    .collect();
                forwarded.sort_unstable();
                forwarded.dedup();
                if let [target] = forwarded.as_slice() {
                    if program.symbols().method(*target).proto == f_proto {
                        if let Some((t_def, t_mdef)) = shape::method_def(program, *target) {
                            let t_desc = program.symbols().type_desc(t_def.ty);
                            let t_internal = t_desc
                                .strip_prefix('L')
                                .and_then(|s| s.strip_suffix(';'))
                                .unwrap_or(t_desc);
                            let is_listed_part = part_names.iter().any(|p| p == t_internal);
                            let is_k5_part = matches!(
                                index.metadata(t_def.id).map(|meta| &meta.metadata),
                                Some(KotlinMetadata::MultiFileClassPart { .. })
                            );
                            if t_def.id != c_def.id
                                && t_mdef.access.is_static()
                                && (is_listed_part || is_k5_part)
                            {
                                return Some(*target);
                            }
                        }
                    }
                }
            }
        }
    }
    Some(owner)
}

/// Checks whether `def` has a `Ldalvik/annotation/InnerClass;` annotation.
fn has_inner_class_annotation(program: &Program<'_>, def: &ClassDef) -> bool {
    let Some(dex) = program.get_dex(def.dex) else {
        return false;
    };
    let Ok(item) = dex.class_def(def.def_idx) else {
        return false;
    };
    let Ok(Some(dir)) = dex.annotations_directory(&item) else {
        return false;
    };
    let Ok(Some(set)) = dir.class_annotations() else {
        return false;
    };
    matches!(set.find(dex, "Ldalvik/annotation/InnerClass;"), Ok(Some(_)))
}

/// `docs/KOTLIN.md` §6.3 `lambda.d8` shape:
/// no metadata; synthetic and final; no `InnerClass` annotation; one interface; one
/// constructor; only synthetic final instance fields; no method but the constructor, the
/// methods implementing the interface's and their bridges.
fn is_d8_lambda_shape(
    program: &Program<'_>,
    index: &MetadataIndex,
    def: &ClassDef,
    obj_ty: TypeId,
    fsyms: FactSyms,
) -> bool {
    if index.metadata(def.id).is_some() || index.error(def.id).is_some() {
        return false;
    }
    if !def.access.is_synthetic()
        || !def.access.is_final()
        || def.access.is_interface()
        || def.access.is_enum()
        || def.superclass != Some(obj_ty)
        || def.interfaces.len() != 1
    {
        return false;
    }
    // Only synthetic final instance fields (or no fields).
    for f in &def.fields {
        if f.is_static || !f.access.is_synthetic() || !f.access.is_final() {
            return false;
        }
    }
    let s = program.symbols();
    let mut ctors = 0u32;
    let mut impl_methods = 0u32;
    for m in &def.methods {
        let mname = s.method(m.id).name;
        if fsyms.init_str == Some(mname) {
            ctors += 1;
        } else if fsyms.clinit_str == Some(mname) || m.access.is_static() {
            return false;
        } else {
            impl_methods += 1;
        }
    }
    if ctors != 1 || impl_methods == 0 {
        return false;
    }
    // Check interface methods match (when the interface is in the program) or at least
    // non-bridge virtual methods exist.
    let Some(&iface) = def.interfaces.first() else {
        return false;
    };
    if let Some(ic) = program.class(iface) {
        let iface_names: BTreeSet<&str> = ic
            .methods
            .iter()
            .filter(|m| !m.access.is_static())
            .map(|m| shape::name(program, m.id))
            .collect();
        if !iface_names.is_empty() {
            for m in &def.methods {
                let name = shape::name(program, m.id);
                if name == "<init>" {
                    continue;
                }
                if !m.access.is_bridge() && !iface_names.contains(name) {
                    return false;
                }
            }
        }
    }
    !has_inner_class_annotation(program, def)
}

/// Whether `(name, proto)` is one of the `java.lang.Object` methods that Java functional
/// interfaces (such as `java.util.Comparator`) may redeclare without counting toward SAM arity.
fn is_java_object_method(name: &str, proto: &str) -> bool {
    matches!(
        (name, proto),
        ("equals", "(Ljava/lang/Object;)Z")
            | ("hashCode", "()I")
            | ("toString", "()Ljava/lang/String;")
    )
}

/// Checks whether external/framework type `iface` is a single-abstract-method interface using
/// `program.framework()`, walking superinterfaces in the framework class set and excluding
/// `java.lang.Object` methods (`equals`, `hashCode`, `toString`).
fn is_framework_sam_interface(program: &Program<'_>, iface: TypeId) -> bool {
    let Some(fw_set) = program.framework() else {
        return false;
    };
    let root_desc = program.symbols().type_desc(iface);
    let Some(root) = fw_set.find(root_desc) else {
        return false;
    };
    let root_acc = dexrs_model::AccessFlags(root.access());
    if !root_acc.is_interface() || root_acc.is_annotation() {
        return false;
    }
    let mut visited: BTreeSet<&str> = BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    let mut abstracts: BTreeSet<(&str, &str)> = BTreeSet::new();
    let mut concretes: BTreeSet<(&str, &str)> = BTreeSet::new();
    visited.insert(root.descriptor());
    queue.push_back(root);
    while let Some(ci) = queue.pop_front() {
        for m in ci.methods() {
            let macc = dexrs_model::AccessFlags(m.access());
            if macc.is_static() || is_java_object_method(m.name(), m.descriptor()) {
                continue;
            }
            if macc.is_abstract() {
                abstracts.insert((m.name(), m.descriptor()));
            } else {
                concretes.insert((m.name(), m.descriptor()));
            }
        }
        for sup_desc in ci.interfaces() {
            let Some(sup) = fw_set.find(sup_desc) else {
                return false;
            };
            if !visited.contains(sup.descriptor()) {
                if visited.len() >= 16 {
                    return false;
                }
                visited.insert(sup.descriptor());
                queue.push_back(sup);
            }
        }
    }
    abstracts.difference(&concretes).count() == 1
}

/// Collects all non-static method names declared by interface `iface` (and its superinterfaces
/// when resolved from `program.framework()`).
fn interface_method_names<'a>(program: &'a Program<'a>, iface: TypeId) -> BTreeSet<&'a str> {
    let mut names = BTreeSet::new();
    if let Some(ic) = program.class(iface) {
        for m in &ic.methods {
            if !m.access.is_static() {
                names.insert(shape::name(program, m.id));
            }
        }
        return names;
    }
    let Some(fw_set) = program.framework() else {
        return names;
    };
    let Some(root) = fw_set.find(program.symbols().type_desc(iface)) else {
        return names;
    };
    let mut visited: BTreeSet<&str> = BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    visited.insert(root.descriptor());
    queue.push_back(root);
    while let Some(ci) = queue.pop_front() {
        for m in ci.methods() {
            let macc = dexrs_model::AccessFlags(m.access());
            if !macc.is_static() {
                names.insert(m.name());
            }
        }
        for sup_desc in ci.interfaces() {
            if visited.len() >= 16 {
                break;
            }
            if let Some(sup) = fw_set.find(sup_desc) {
                if visited.insert(sup.descriptor()) {
                    queue.push_back(sup);
                }
            }
        }
    }
    names
}

/// Kotlinc 2.x `Object`-extending class lambda / SAM lambda shape (either `k = 3`
/// `SyntheticClass` metadata or R8-stripped without `ACC_SYNTHETIC`, implementing one `FunctionN`
/// or single-abstract-method interface, with only final/synthetic capture fields or a single
/// `static final Self` singleton `INSTANCE` field, one constructor, and only interface-implementing
/// or bridge/bridge-target methods). Kept disjoint from `d8_lambdas` so the fixed K1 census stays
/// identical.
fn is_object_class_lambda_shape(
    program: &Program<'_>,
    index: &MetadataIndex,
    def: &ClassDef,
    obj_ty: TypeId,
    family: &BTreeSet<TypeId>,
    fsyms: FactSyms,
    fw_sam_cache: &mut HashMap<TypeId, bool>,
) -> bool {
    let is_k3 = matches!(
        index.metadata(def.id).map(|m| &m.metadata),
        Some(KotlinMetadata::SyntheticClass(_))
    );
    if !is_k3 && (index.metadata(def.id).is_some() || index.error(def.id).is_some()) {
        return false;
    }
    if !def.access.is_final()
        || def.access.is_interface()
        || def.access.is_enum()
        || def.superclass != Some(obj_ty)
        || def.interfaces.len() != 1
    {
        return false;
    }
    let Some(&iface) = def.interfaces.first() else {
        return false;
    };
    let is_func_family = family.contains(&iface) || {
        let idesc = program.symbols().type_desc(iface);
        idesc.starts_with("Lkotlin/jvm/functions/Function")
    };
    let is_sam_iface = is_func_family
        || program.class(iface).is_some_and(|ic| {
            ic.access.is_interface()
                && !ic.access.is_annotation()
                && ic
                    .methods
                    .iter()
                    .filter(|m| {
                        !m.access.is_static()
                            && m.access.is_abstract()
                            && !is_java_object_method(
                                shape::name(program, m.id),
                                &shape::proto_desc(program, m.id),
                            )
                    })
                    .count()
                    == 1
        })
        || (program.class(iface).is_none()
            && *fw_sam_cache
                .entry(iface)
                .or_insert_with(|| is_framework_sam_interface(program, iface)));
    if !is_sam_iface {
        return false;
    }

    let mut has_instance = false;
    let mut has_synth_capture = false;
    for f in &def.fields {
        if f.is_static {
            if !has_instance && f.access.is_final() && program.symbols().field(f.id).ty == def.ty {
                has_instance = true;
            } else {
                return false;
            }
        } else {
            if !f.access.is_final() {
                return false;
            }
            if f.access.is_synthetic() {
                has_synth_capture = true;
            }
        }
    }
    // Without `k = 3` metadata, require a strong lambda indicator (`FunctionN` superinterface or
    // synthetic capture field or `ACC_SYNTHETIC`) so real user-written classes are never matched.
    if !is_k3 && !is_func_family && !has_synth_capture && !def.access.is_synthetic() {
        return false;
    }
    if !is_k3
        && !is_func_family
        && !def.access.is_synthetic()
        && program
            .class_decl(def.ty)
            .is_some_and(|d| d.nested && d.simple_name.is_some())
    {
        return false;
    }

    let s = program.symbols();
    let mut only_ctor: Option<MethodId> = None;
    let mut impl_methods = 0u32;
    for m in &def.methods {
        let mname = s.method(m.id).name;
        if fsyms.init_str == Some(mname) {
            if only_ctor.is_some() {
                return false;
            }
            only_ctor = Some(m.id);
        } else if fsyms.clinit_str == Some(mname) {
            if !has_instance {
                return false;
            }
        } else if m.access.is_static() {
            return false;
        } else {
            impl_methods += 1;
        }
    }
    let Some(ctor) = only_ctor else {
        return false;
    };
    if impl_methods == 0 {
        return false;
    }
    if !is_k3
        && !is_func_family
        && !def.access.is_synthetic()
        && !has_instance
        && program.xrefs_to_method(ctor).len() > 1
    {
        return false;
    }
    let iface_names = interface_method_names(program, iface);
    if !iface_names.is_empty() {
        // Under R8, a bridge implementing the erased interface method (e.g. `b(Object)Object`)
        // calls the typed specialization (e.g. `c(Foo)Bar`) whose minified name differs from
        // `iface_names`. Allow a non-bridge instance method when it is the same-arity target
        // called by a bridge method whose name is in `iface_names`.
        let mut bridge_targets: BTreeSet<MethodId> = BTreeSet::new();
        for bm in &def.methods {
            if !bm.access.is_bridge() {
                continue;
            }
            if !iface_names.contains(shape::name(program, bm.id)) {
                continue;
            }
            let Some((b_params, _)) = shape::signature(program, bm.id) else {
                continue;
            };
            for (_, callee, _) in program.callees(bm.id) {
                if program.symbols().method(callee).class == def.ty
                    && shape::signature(program, callee)
                        .is_some_and(|(cp, _)| cp.len() == b_params.len())
                {
                    bridge_targets.insert(callee);
                }
            }
        }
        for m in &def.methods {
            let name = shape::name(program, m.id);
            if name == "<init>" || name == "<clinit>" {
                continue;
            }
            if !m.access.is_bridge()
                && !m.access.is_synthetic()
                && !iface_names.contains(name)
                && !bridge_targets.contains(&m.id)
            {
                return false;
            }
        }
    }
    true
}

fn detect_mapping_class(
    program: &Program<'_>,
    index: &MetadataIndex,
    def: &ClassDef,
    int_array: Option<TypeId>,
    fsyms: FactSyms,
) -> Option<MappingClass> {
    let int_array = int_array?;
    if def.access.is_interface() || def.access.is_enum() || def.access.is_annotation() {
        return None;
    }
    let has_meta = index.metadata(def.id).is_some() || index.error(def.id).is_some();
    // KOTLIN §4.6: `$WhenMappings` is a synthetic class (or `k = 3` SyntheticClass); when R8
    // strips both `@Metadata` and `ACC_SYNTHETIC`, accept a final Object subclass whose only
    // fields are `static final int[]` initialized from `Enum.ordinal()` in `<clinit>`.
    let is_synthetic_class = def.access.is_synthetic()
        || matches!(
            index.metadata(def.id).map(|m| &m.metadata),
            Some(KotlinMetadata::SyntheticClass(_))
        );
    let r8_stripped_shape = !has_meta
        && def.access.is_final()
        && def.superclass == Some(program.object_type())
        && def.interfaces.is_empty();
    if !is_synthetic_class && !r8_stripped_shape {
        return None;
    }
    if def.fields.is_empty() {
        return None;
    }
    let s = program.symbols();
    let mut fields = Vec::new();
    for f in &def.fields {
        let field_ok = f.is_static
            && s.field(f.id).ty == int_array
            && (f.access.is_synthetic() || (r8_stripped_shape && f.access.is_final()));
        if !field_ok {
            return None;
        }
        fields.push(f.id);
    }
    let mut clinit = None;
    for m in &def.methods {
        let mname = s.method(m.id).name;
        if fsyms.clinit_str == Some(mname) {
            clinit = Some(m.id);
        } else if fsyms.init_str != Some(mname) || !is_synthetic_class {
            return None;
        }
    }
    let clinit = clinit?;
    let calls_ordinal = program.callees(clinit).any(|(_, c, _)| {
        let csym = s.method(c);
        fsyms.ordinal_str == Some(csym.name) && fsyms.int_zero_proto == Some(csym.proto)
    });
    if !calls_ordinal {
        return None;
    }
    let writes_ok = if is_synthetic_class {
        fields
            .iter()
            .any(|&f| program.field_writes(f).any(|s| s.method == clinit))
    } else {
        fields.iter().all(|&f| {
            let mut saw = false;
            for w in program.field_writes(f) {
                if w.method != clinit {
                    return false;
                }
                saw = true;
            }
            saw
        })
    };
    if !writes_ok {
        return None;
    }
    Some(MappingClass {
        class: def.id,
        fields,
        has_metadata: index.is_kotlin_class(def.id),
    })
}

fn collect_default_stubs_vec(
    program: &Program<'_>,
    def: &ClassDef,
    int_ty: TypeId,
    obj_ty: TypeId,
    marker_types: &BTreeSet<TypeId>,
    fsyms: FactSyms,
    out: &mut Vec<(MethodId, DefaultStub)>,
) {
    let s = program.symbols();
    for m in &def.methods {
        if !m.access.is_synthetic() || m.code.is_none() {
            continue;
        }
        let Some((stub_params, stub_ret)) = shape::signature(program, m.id) else {
            continue;
        };
        if stub_params.len() < 2 {
            continue;
        }
        let m_name = s.method(m.id).name;
        let Some(&last) = stub_params.last() else {
            continue;
        };

        if fsyms.init_str == Some(m_name) {
            if !marker_types.contains(&last) {
                continue;
            }
            // Must call another `<init>` of the same class whose params equal stub_params
            // without trailing `m >= 1` ints and the marker.
            if let Some((target, mask_count)) =
                find_default_ctor_target(program, def, m.id, stub_params, int_ty)
            {
                out.push((
                    m.id,
                    DefaultStub {
                        stub: m.id,
                        target,
                        kind: DefaultStubKind::Constructor,
                        mask_count,
                    },
                ));
            }
        } else if m.access.is_static() && last == obj_ty {
            if let Some((target, mask_count)) =
                find_default_fun_target(program, def, m.id, stub_params, stub_ret, int_ty)
            {
                out.push((
                    m.id,
                    DefaultStub {
                        stub: m.id,
                        target,
                        kind: DefaultStubKind::Function,
                        mask_count,
                    },
                ));
            }
        }
    }
}

fn find_default_ctor_target(
    program: &Program<'_>,
    def: &ClassDef,
    stub: MethodId,
    stub_params: &[TypeId],
    int_ty: TypeId,
) -> Option<(MethodId, u32)> {
    let mut found: Option<(MethodId, u32)> = None;
    for (_, callee, _) in program.callees(stub) {
        if callee == stub {
            continue;
        }
        let Some((c_def, _)) = shape::method_def(program, callee) else {
            continue;
        };
        if c_def.id != def.id || shape::name(program, callee) != "<init>" {
            continue;
        }
        let Some((t_params, _)) = shape::signature(program, callee) else {
            continue;
        };
        if stub_params.len() < t_params.len() + 2 {
            continue;
        }
        if stub_params.get(..t_params.len()) != Some(t_params) {
            continue;
        }
        let Some(masks) = stub_params.get(t_params.len()..stub_params.len() - 1) else {
            continue;
        };
        if !masks.is_empty() && masks.iter().all(|&t| t == int_ty) {
            let count = u32::try_from(masks.len()).unwrap_or(u32::MAX);
            match found {
                None => found = Some((callee, count)),
                Some((prev, _)) if prev == callee => {}
                Some(_) => return None,
            }
        }
    }
    found
}

fn find_default_fun_target(
    program: &Program<'_>,
    def: &ClassDef,
    stub: MethodId,
    stub_params: &[TypeId],
    stub_ret: TypeId,
    int_ty: TypeId,
) -> Option<(MethodId, u32)> {
    let mut found: Option<(MethodId, u32)> = None;
    for (_, callee, _) in program.callees(stub) {
        if callee == stub {
            continue;
        }
        let Some((c_def, c_method)) = shape::method_def(program, callee) else {
            continue;
        };
        if c_def.id != def.id || shape::name(program, callee) == "<init>" {
            continue;
        }
        let Some((t_params, t_ret)) = shape::signature(program, callee) else {
            continue;
        };
        if t_ret != stub_ret {
            continue;
        }
        let (prefix_len, matches_prefix) = if c_method.access.is_static() {
            let n = t_params.len();
            (
                n,
                stub_params.len() >= n + 2 && stub_params.get(..n) == Some(t_params),
            )
        } else {
            let n = t_params.len() + 1;
            (
                n,
                stub_params.len() >= n + 2
                    && stub_params.first() == Some(&def.ty)
                    && stub_params.get(1..n) == Some(t_params),
            )
        };
        if !matches_prefix {
            continue;
        }
        let Some(masks) = stub_params.get(prefix_len..stub_params.len() - 1) else {
            continue;
        };
        if !masks.is_empty() && masks.iter().all(|&t| t == int_ty) {
            let count = u32::try_from(masks.len()).unwrap_or(u32::MAX);
            match found {
                None => found = Some((callee, count)),
                Some((prev, _)) if prev == callee => {}
                Some(_) => return None,
            }
        }
    }
    found
}

fn collect_composables_vec(
    program: &Program<'_>,
    index: &MetadataIndex,
    def: &ClassDef,
    composers: &BTreeSet<TypeId>,
    int_ty: TypeId,
    out: &mut Vec<MethodId>,
) {
    for m in &def.methods {
        let Some((params, _)) = shape::signature(program, m.id) else {
            continue;
        };
        // Check if parameters end with `[Composer, int+]` (one or more trailing ints after Composer).
        let trailing_ints = params.iter().rev().take_while(|&&t| t == int_ty).count();
        if trailing_ints == 0 || trailing_ints >= params.len() {
            continue;
        }
        let composer_pos = params.len() - trailing_ints - 1;
        if !params
            .get(composer_pos)
            .is_some_and(|t| composers.contains(t))
        {
            continue;
        }
        // If there is a KmFunction, verify that its declared parameters do not already account
        // for the Composer and trailing mask parameters (KOTLIN §4.4).
        if let Some(decl) = index.method(m.id) {
            if let Some(km_fn) = index.function(decl) {
                let declared = km_fn.value_parameters.len()
                    + usize::from(km_fn.receiver_parameter_type.is_some())
                    + km_fn.context_parameters.len();
                if declared <= composer_pos {
                    out.push(m.id);
                }
                continue;
            }
        }
        // Otherwise (e.g., composable lambda block method or synthetic method without KmFunction)
        // the `[Composer, int+]` tail marks it as a composable block.
        out.push(m.id);
    }
}

fn collect_singleton_holders(
    program: &Program<'_>,
    runtime: &RuntimeMap,
    lifter: &mut Lifter<'_>,
    facts: &mut ProgramFacts,
) {
    let factories: BTreeSet<MethodId> = runtime
        .methods(RuntimeRole::ComposableLambdaInstance)
        .into_iter()
        .collect();
    if factories.is_empty() {
        return;
    }
    // Candidate classes: those whose `<clinit>` calls `composableLambdaInstance`.
    let mut candidates: BTreeSet<(ClassId, MethodId)> = BTreeSet::new();
    for &f in &factories {
        for site in program.xrefs_to_method(f) {
            if shape::name(program, site.method) == "<clinit>" {
                if let Some((class, _)) = shape::method_def(program, site.method) {
                    candidates.insert((class.id, site.method));
                }
            }
        }
    }
    for (cid, clinit) in candidates {
        let Some(def) = program.get_class_by_id(cid) else {
            continue;
        };
        let Some(ir) = lifter.lift(clinit) else {
            continue;
        };
        let instance_field = def
            .fields
            .iter()
            .find(|f| f.is_static && program.symbols().field(f.id).ty == def.ty)
            .map(|f| f.id);
        let field_blocks = parse_holder_clinit(program, &ir, def.ty, &factories);
        if field_blocks.is_empty() {
            continue;
        }
        let mut getters = Vec::new();
        for m in &def.methods {
            let n = shape::name(program, m.id);
            if n == "<clinit>" || n == "<init>" || m.code.is_none() {
                continue;
            }
            let Some((ps, _)) = shape::signature(program, m.id) else {
                continue;
            };
            if !ps.is_empty() {
                continue;
            }
            let Some(g_ir) = lifter.lift(m.id) else {
                continue;
            };
            if let Some(field) = getter_returned_static_field(&g_ir) {
                if let Some(&block_class) = field_blocks.get(&field) {
                    getters.push(SingletonGetter {
                        getter: m.id,
                        field,
                        block_class,
                    });
                }
            }
        }
        if !getters.is_empty() {
            for g in &getters {
                facts.singleton_getters.insert(g.getter, cid);
            }
            facts.singleton_holders.insert(
                cid,
                SingletonHolder {
                    class: cid,
                    instance_field,
                    getters,
                },
            );
        }
    }
}

fn unwrap_check_casts(ir: &MethodIr, mut v: ValueId) -> ValueId {
    for _ in 0..8 {
        if let Some(Op::CheckCast { obj, .. }) = shape::def_op(ir, v) {
            v = *obj;
        } else {
            break;
        }
    }
    v
}

/// Maps each static field of `holder_ty` written in `<clinit>` by `composableLambdaInstance`
/// to the block class passed as its 3rd argument.
fn parse_holder_clinit(
    program: &Program<'_>,
    ir: &MethodIr,
    holder_ty: TypeId,
    factories: &BTreeSet<MethodId>,
) -> BTreeMap<FieldId, ClassId> {
    let mut call_block: BTreeMap<ValueId, ClassId> = BTreeMap::new();
    for inst in &ir.insts {
        let Op::Invoke {
            dst: Some(dst),
            target: InvokeTarget::Method(m),
            args,
            ..
        } = inst.op
        else {
            continue;
        };
        if !factories.contains(&m) {
            continue;
        }
        let args = ir.operands_of(args);
        let Some(&block_val) = args.get(2) else {
            continue;
        };
        let block_val = unwrap_check_casts(ir, block_val);
        let block_ty = match shape::def_op(ir, block_val) {
            Some(Op::NewInstance { ty, .. }) => Some(*ty),
            Some(Op::StaticGet {
                field: FieldTarget::Field(f),
                ..
            }) => Some(program.symbols().field(*f).class),
            _ => None,
        };
        if let Some(cid) = block_ty.and_then(|t| program.class_id(t)) {
            call_block.insert(dst, cid);
        }
    }
    let mut field_blocks = BTreeMap::new();
    for inst in &ir.insts {
        if let Op::StaticPut { field, value, .. } = inst.op {
            if program.symbols().field(field).class == holder_ty {
                let unwrapped = unwrap_check_casts(ir, value);
                if let Some(&block_cid) = call_block.get(&unwrapped) {
                    field_blocks.insert(field, block_cid);
                }
            }
        }
    }
    field_blocks
}

fn getter_returned_static_field(ir: &MethodIr) -> Option<FieldId> {
    let mut found = None;
    for v in shape::returned(ir) {
        let Some(Op::StaticGet {
            field: FieldTarget::Field(f),
            ..
        }) = shape::def_op(ir, v)
        else {
            return None;
        };
        match found {
            None => found = Some(*f),
            Some(prev) if prev == *f => {}
            Some(_) => return None,
        }
    }
    found
}

/// Detects a metadata-less companion object nested in metadata-less outer class `def`:
/// `def` holds a single `static final` field of type `C` where `C` is a nested final class
/// extending `Object` with 0 static fields, 0 instance fields, and companion constructor shape
/// (`private <init>()` + optional `synthetic <init>(DefaultConstructorMarker)`, called at most
/// once in `def.<clinit>`).
#[allow(clippy::too_many_arguments)]
fn find_structural_companion(
    program: &Program<'_>,
    index: &MetadataIndex,
    facts: &ProgramFacts,
    def: &ClassDef,
    obj_ty: TypeId,
    marker_types: &BTreeSet<TypeId>,
    fsyms: FactSyms,
) -> Option<ClassId> {
    let s = program.symbols();
    let outer_desc = s.type_desc(def.ty);
    let outer_prefix = outer_desc.strip_suffix(';').map(|stem| format!("{stem}$"));
    let parcelable_creator_ty = fsyms.parcelable_creator_ty;
    let def_clinit = def
        .methods
        .iter()
        .find(|m| m.access.is_static() && fsyms.clinit_str == Some(s.method(m.id).name))
        .map(|m| m.id);

    let mut best: Option<((bool, bool), ClassId)> = None;
    let mut tied_low = false;
    let mut tested: BTreeSet<ClassId> = BTreeSet::new();

    for f in &def.fields {
        if !f.is_static || !f.access.is_final() {
            continue;
        }
        let fsym = s.field(f.id);
        let Some(comp_id) = program.class_id(fsym.ty) else {
            continue;
        };
        if !tested.insert(comp_id) {
            continue;
        }
        if comp_id == def.id
            || facts.companions.contains_key(&comp_id)
            || facts.structural_companions.contains_key(&comp_id)
            || facts.objects.contains(&comp_id)
            || facts.machines.contains_key(&comp_id)
            || facts.is_lambda_class(comp_id)
            || facts.is_mapping_class(comp_id)
            || facts.is_singleton_holder(comp_id)
        {
            continue;
        }
        if index.metadata(comp_id).is_some() || index.error(comp_id).is_some() {
            continue;
        }
        let Some(comp_def) = program.get_class_by_id(comp_id) else {
            continue;
        };
        if !comp_def.access.is_final()
            || comp_def.access.is_interface()
            || comp_def.access.is_enum()
            || comp_def.access.is_annotation()
            || comp_def.superclass != Some(obj_ty)
            || !comp_def.fields.is_empty()
        {
            continue;
        }
        let comp_desc = s.type_desc(comp_def.ty);
        let is_nested = outer_prefix
            .as_deref()
            .is_some_and(|p| comp_desc.starts_with(p))
            || program
                .class_decl(comp_def.ty)
                .is_some_and(|d| d.enclosing == dexrs_model::Enclosing::Class(def.ty));
        if !is_nested {
            continue;
        }
        let fname = s.get_string(fsym.name).unwrap_or("");
        let name_match = fname == "Companion";
        if !name_match
            && parcelable_creator_ty.is_some_and(|pct| {
                comp_def.interfaces.contains(&pct)
                    || program.is_subtype(comp_def.ty, pct) == dexrs_model::Subtype::Yes
            })
        {
            continue;
        }
        let same_type_static_finals = def
            .fields
            .iter()
            .filter(|df| df.is_static && df.access.is_final() && s.field(df.id).ty == comp_def.ty)
            .count();
        if same_type_static_finals != 1 {
            continue;
        }
        let ctors: Vec<&dexrs_model::MethodDef> = comp_def
            .methods
            .iter()
            .filter(|m| !m.access.is_static() && fsyms.init_str == Some(s.method(m.id).name))
            .collect();
        if ctors.is_empty() || ctors.len() > 2 {
            continue;
        }
        let is_zero = |m: &dexrs_model::MethodDef| fsyms.void_proto == Some(s.method(m.id).proto);
        let is_marker = |m: &dexrs_model::MethodDef| {
            shape::signature(program, m.id).is_some_and(|(ps, _)| {
                ps.len() == 1
                    && ps.first().is_some_and(|&t| {
                        is_default_ctor_marker_type(program, marker_types, obj_ty, t)
                    })
            })
        };
        if !ctors.iter().all(|m| is_zero(m) || is_marker(m)) {
            continue;
        }
        let has_marker_ctor = ctors.iter().any(|m| is_marker(m));
        let comp_simple_name = comp_desc.strip_suffix(';').map_or("", |st| {
            st.rsplit_once('$')
                .or_else(|| st.rsplit_once('/'))
                .map_or(st, |(_, tail)| tail)
        });
        if !(name_match || has_marker_ctor || fname == comp_simple_name) {
            continue;
        }
        let has_private_zero = ctors.iter().any(|m| is_zero(m) && m.access.is_private());
        let standard_ctor_shape = has_private_zero
            && ctors.iter().all(|m| {
                (is_zero(m) && m.access.is_private()) || (is_marker(m) && m.access.is_synthetic())
            });
        let mut clinit_calls = 0usize;
        let mut external_call = false;
        for m in &ctors {
            for site in program.xrefs_to_method(m.id) {
                if Some(site.method) == def_clinit {
                    clinit_calls += 1;
                } else if !ctors.iter().any(|c| c.id == site.method) {
                    external_call = true;
                }
            }
        }
        if clinit_calls > 1 || external_call {
            continue;
        }
        let r8_widened_shape =
            !standard_ctor_shape && (has_marker_ctor || name_match) && clinit_calls == 1;
        if !standard_ctor_shape && !r8_widened_shape {
            continue;
        }
        if let Some(cl) = def_clinit {
            if program.field_writes(f.id).any(|w| w.method != cl) {
                continue;
            }
        } else if program.field_writes(f.id).next().is_some() {
            continue;
        }

        let score = (name_match, has_marker_ctor);
        match best {
            None => best = Some((score, comp_id)),
            Some((bs, _)) if score > bs => {
                best = Some((score, comp_id));
                tied_low = false;
            }
            Some((bs, _)) if score == bs && score == (false, false) => {
                tied_low = true;
            }
            Some(_) => {}
        }
    }
    if tied_low {
        return None;
    }
    best.map(|(_, cid)| cid)
}

/// Detects metadata-less pure-static top-level facade classes (the stripped `FileFacade` shape):
/// final (or subclass-free abstract), not enum/interface/annotation, extends `Object`, 0
/// interfaces, top-level, 0 instance fields, 0 non-static methods except optional unused private
/// `()V` `<init>`, at least one static method (other than `<clinit>`) or static field, and not
/// already classified as an object, companion, mapping class, singleton holder, lambda, or state
/// machine.
fn is_structural_facade_shape(
    program: &Program<'_>,
    index: &MetadataIndex,
    facts: &ProgramFacts,
    def: &ClassDef,
    obj_ty: TypeId,
    fsyms: FactSyms,
) -> bool {
    let cid = def.id;
    if index.metadata(cid).is_some() || index.error(cid).is_some() {
        return false;
    }
    if def.access.is_enum() || def.access.is_interface() || def.access.is_annotation() {
        return false;
    }
    if def.superclass != Some(obj_ty) || !def.interfaces.is_empty() {
        return false;
    }
    // 0 instance fields.
    if def.fields.iter().any(|f| !f.is_static) {
        return false;
    }
    if facts.objects.contains(&cid)
        || facts.companions.contains_key(&cid)
        || facts.structural_companions.contains_key(&cid)
        || facts.is_mapping_class(cid)
        || facts.is_singleton_holder(cid)
        || facts.is_lambda_class(cid)
        || facts.machines.contains_key(&cid)
    {
        return false;
    }
    let modality_ok = def.access.is_final()
        || (def.access.is_abstract() && program.subclasses(def.ty).is_empty());
    if !modality_ok {
        return false;
    }
    let s = program.symbols();
    // 0 non-static methods except optional unused private `()V` `<init>`.
    let mut has_static_method = false;
    for m in &def.methods {
        let msym = s.method(m.id);
        if m.access.is_static() {
            if fsyms.clinit_str != Some(msym.name) {
                has_static_method = true;
            }
        } else if fsyms.init_str == Some(msym.name)
            && m.access.is_private()
            && fsyms.void_proto == Some(msym.proto)
            && program.xrefs_to_method(m.id).is_empty()
        {
            // Optional unused private `()V` constructor.
        } else {
            return false;
        }
    }
    if !has_static_method && def.fields.is_empty() {
        return false;
    }
    // Must be top-level (not nested inside an outer class).
    !(program
        .class_decl(def.ty)
        .is_some_and(|d| d.nested || !matches!(d.enclosing, dexrs_model::Enclosing::None))
        || outer_from_desc(program, def.ty).is_some())
}
