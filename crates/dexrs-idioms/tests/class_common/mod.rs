//! Shared helpers of the class-pass tests: fixture programs joined to the platform-matched
//! class set, a skeleton that builds a unit's `UnitAst` the way `docs/DECOMPILE.md` §9 lays
//! it out (there is no `dexrs-decompile` skeleton to use from here), the plan of those
//! units, and the health check the fixture tests run around the passes.
//!
//! The skeleton: every class of the unit with its declaration (kind from the `InnerClass`
//! access flags, superclass, interfaces, type parameters), its fields and methods in DEX
//! order, member classes as `MemberAst::Class` of the class `EnclosingClass` names, local
//! and anonymous classes unplaced, enum constants and record components empty, nothing
//! hidden. Each method is lifted, inferred and structured at the expression tier, else the
//! statement tier, else left as an empty listing-tier body.

#![allow(
    dead_code,
    reason = "each test crate uses a different part of the helpers"
)]
#![allow(
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test support: a skip is reported on stderr, and failures are the test's"
)]

use std::collections::BTreeMap;
use std::sync::LazyLock;

use dexrs_ast::{
    Body, ClassAst, FieldAst, JParam, JType, JTypeParam, MemberAst, MemberKey, MethodAst,
    MethodKind, PrintContext, PrintOptions, Tier, UnitAst, print_java,
};
use dexrs_container::{Artifact, DexEntry};
use dexrs_idioms::{
    DeclRefs, MethodFacts, Plan, PlanParts, RefKey, Scope, UnitFacts, UnitId, UnitIndex, UnitParts,
    check_expr, check_synth, check_types, type_to_jtype,
};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassId, ClassSet, Enclosing, MethodId, Prim, Program, Role, TypeId};
use dexrs_structure::{OutputTarget, Typing, structure_tier};
use dexrs_types::{DeclaredTypes, Type, UnitSignatures, infer};

/// The budget of one method's structuring.
pub const FUEL: u64 = 20_000_000;

/// The platform-matched class set of `docs/DECOMPILE.md` §3, `None` (with the reason
/// printed) when its inputs are missing.
pub fn class_set(test: &str) -> Option<&'static ClassSet> {
    static SET: LazyLock<Option<ClassSet>> = LazyLock::new(|| {
        let path = dexrs_testkit::platform_class_set_or_skip("dexrs-idioms class tests")?;
        let bytes = std::fs::read(path).expect("read the class set");
        Some(ClassSet::from_bytes(bytes).expect("parse the class set"))
    });
    let set = SET.as_ref();
    if set.is_none() {
        eprintln!("skipping {test}: no platform class set");
    }
    set
}

/// A finished program of every entry with `set` joined and the reverse-reference index
/// built.
pub fn program<'a>(entries: &'a [DexEntry<'_>], set: &'a ClassSet) -> Program<'a> {
    let mut program = Program::new();
    program.set_framework(set).expect("framework");
    for entry in entries {
        let dex = entry.open().unwrap_or_else(|e| panic!("{entry}: {e}"));
        program
            .add_dex_with(
                &entry.to_string(),
                dex,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
    }
    program.finish().expect("finish");
    program.build_xrefs();
    program
}

/// Runs `f` over fixture `name` (`fixtures/dex/<name>.dex`) joined to the class set;
/// `None` when the class set is missing.
pub fn with_fixture<R>(name: &str, test: &str, f: impl FnOnce(&Program<'_>) -> R) -> Option<R> {
    let set = class_set(test)?;
    // A name with a slash is a path (an application), for the debugging dump.
    let path = if name.contains('/') {
        std::path::PathBuf::from(name)
    } else {
        dexrs_testkit::fixtures_dir().join(format!("{name}.dex"))
    };
    let artifact = Artifact::open(&path).unwrap_or_else(|e| panic!("open {}: {e}", path.display()));
    let entries = artifact.dex_entries().expect("entries");
    let program = program(&entries, set);
    Some(f(&program))
}

/// The class whose unit `ty` joins: the outermost class its `EnclosingClass` /
/// `EnclosingMethod` chain names (bounded).
fn top_of(program: &Program<'_>, ty: TypeId) -> TypeId {
    let mut cur = ty;
    for _ in 0..64 {
        let next = match program.class_decl(cur).map(|d| d.enclosing) {
            Some(Enclosing::Class(t)) => Some(t),
            Some(Enclosing::Method(m)) => program.symbols().get_method(m).map(|s| s.class),
            Some(Enclosing::None) | None => None,
        };
        match next {
            Some(t) if program.class_id(t).is_some() && t != cur => cur = t,
            _ => break,
        }
    }
    cur
}

/// Lifts a method outside a unit (the `lift_other` of the facts).
pub fn lift_one(program: &Program<'_>, m: MethodId) -> Option<MethodIr> {
    dexrs_lift::lift_method(program, m, &mut Fuel::new(50_000_000)).ok()
}

/// One unit built by [`build`].
pub struct BuiltUnit {
    pub id: UnitId,
    pub unit: UnitAst,
    pub sigs: UnitSignatures,
    pub methods: Vec<MethodFacts>,
}

/// The plan and the units of a program.
pub struct Built {
    pub plan: Plan,
    pub units: Vec<BuiltUnit>,
}

/// The units of `program` by rule (1) of `docs/DECOMPILE.md` §2, plus rule (2) for synthetic
/// classes without an enclosing annotation whose every reference lies in one unit (d8's
/// lambda classes and `-IA` tag classes), each class's top-level class first.
fn groups(program: &Program<'_>, decl: &DeclRefs) -> BTreeMap<ClassId, Vec<ClassId>> {
    let mut top: BTreeMap<ClassId, ClassId> = BTreeMap::new();
    for c in program.classes() {
        let t = top_of(program, c.ty);
        top.insert(c.id, program.class_id(t).unwrap_or(c.id));
    }
    // Rule (2), to a fixpoint in class order: instruction sites and declarations (the
    // prototypes naming d8's -IA tags) alike.
    let candidates: Vec<(ClassId, TypeId)> = program
        .classes()
        .filter(|c| {
            c.access.is_synthetic()
                && program
                    .class_decl(c.ty)
                    .is_none_or(|d| matches!(d.enclosing, Enclosing::None))
        })
        .map(|c| (c.id, c.ty))
        .collect();
    let refs: BTreeMap<ClassId, Vec<ClassId>> = candidates
        .iter()
        .map(|(id, ty)| {
            (
                *id,
                dexrs_idioms::referring_classes(program, decl, RefKey::Class(*ty)),
            )
        })
        .collect();
    for _ in 0..8 {
        let mut moved = false;
        for (id, _) in &candidates {
            if top.get(id) != Some(id) {
                continue;
            }
            let mut units: Vec<ClassId> = refs
                .get(id)
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .filter(|r| *r != id)
                .filter_map(|r| top.get(r).copied())
                .collect();
            units.sort_unstable();
            units.dedup();
            if let [only] = units.as_slice() {
                if only != id {
                    top.insert(*id, *only);
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
    // A class whose top moved into another unit follows it (bounded).
    let resolve = |c: ClassId| {
        let mut cur = c;
        for _ in 0..64 {
            match top.get(&cur) {
                Some(t) if *t != cur => cur = *t,
                _ => break,
            }
        }
        cur
    };
    let mut out: BTreeMap<ClassId, Vec<ClassId>> = BTreeMap::new();
    for c in top.keys() {
        out.entry(resolve(*c)).or_default().push(*c);
    }
    out
}

/// The plan of `program`'s units and each unit's id, top-level class and classes (`only`,
/// when given, keeps the units whose top-level class descriptor contains it).
pub fn plan_units(
    program: &Program<'_>,
    only: Option<&str>,
) -> (Plan, Vec<(UnitId, ClassId, Vec<ClassId>)>) {
    plan_units_with(program, only, dexrs_ast::AliasTable::new())
}

/// [`plan_units`] with the alias table `aliases` (a test that renames members as a name
/// provider would, `docs/PLUGINS.md` §4.3).
pub fn plan_units_with(
    program: &Program<'_>,
    only: Option<&str>,
    aliases: dexrs_ast::AliasTable,
) -> (Plan, Vec<(UnitId, ClassId, Vec<ClassId>)>) {
    plan_units_edited(program, only, |parts| parts.aliases = aliases)
}

/// [`plan_units`] with the plan's parts changed by `edit` before the plan is built (an
/// alias table, a throws table).
pub fn plan_units_edited(
    program: &Program<'_>,
    only: Option<&str>,
    edit: impl FnOnce(&mut PlanParts),
) -> (Plan, Vec<(UnitId, ClassId, Vec<ClassId>)>) {
    let decl = decl_refs(program);
    let mut groups = groups(program, &decl);
    if let Some(o) = only {
        groups.retain(|top, _| {
            let ty = program.class_by_id(*top).ty;
            program.symbols().type_desc(ty).contains(o)
        });
    }
    let mut parts = PlanParts {
        units: groups
            .iter()
            .map(|(top, classes)| UnitParts {
                top: *top,
                classes: classes.clone(),
            })
            .collect(),
        decl_refs: decl,
        ..PlanParts::default()
    };
    edit(&mut parts);
    let plan = Plan::new(program, parts).expect("plan");
    let units = groups
        .into_iter()
        .map(|(top, classes)| (plan.unit_of_top(top).expect("unit id"), top, classes))
        .collect();
    (plan, units)
}

/// Every class grouped into units, each method lifted, inferred and structured.
/// `only`, when given, keeps the units whose top-level class descriptor contains it.
pub fn build(program: &Program<'_>, only: Option<&str>) -> Built {
    let (plan, groups) = plan_units(program, only);
    let units = groups
        .iter()
        .map(|(id, top, classes)| build_unit(program, *id, *top, classes))
        .collect();
    Built { plan, units }
}

/// Every unit of `plan` (the pipeline's own, from `dexrs_decompile::plan`, with its alias
/// table: enum constants named after their `<clinit>` strings, renamed members), each
/// method lifted, inferred and structured. `only`, when given, keeps the units whose
/// top-level class descriptor contains it.
pub fn build_with_plan(program: &Program<'_>, plan: Plan, only: Option<&str>) -> Built {
    let units = plan
        .unit_ids()
        .filter_map(|id| {
            let u = plan.unit(id)?;
            let ty = program.class_by_id(u.top()).ty;
            if only.is_some_and(|o| !program.symbols().type_desc(ty).contains(o)) {
                return None;
            }
            Some(build_unit(program, id, u.top(), u.classes()))
        })
        .collect();
    Built { plan, units }
}

/// The references declarations make, as the plan collects them (`docs/DECOMPILE.md` §2):
/// prototypes, field types, superclasses and interfaces (annotations left out).
pub fn decl_refs(program: &Program<'_>) -> DeclRefs {
    let symbols = program.symbols();
    let mut refs = DeclRefs::new();
    let mut add = |t: TypeId, from: ClassId| {
        let base = symbols.element_type(t).unwrap_or(t);
        refs.add(RefKey::Class(base), from);
    };
    for c in program.classes() {
        if let Some(s) = c.superclass {
            add(s, c.id);
        }
        for i in &*c.interfaces {
            add(*i, c.id);
        }
        for f in &c.fields {
            if let Some(sym) = symbols.get_field(f.id) {
                add(sym.ty, c.id);
            }
        }
        for m in &c.methods {
            let Some(proto) = symbols
                .get_method(m.id)
                .and_then(|s| symbols.get_proto(s.proto))
            else {
                continue;
            };
            add(proto.ret, c.id);
            for p in &proto.params {
                add(*p, c.id);
            }
        }
    }
    refs
}

fn jtype(t: &Type, sigs: &UnitSignatures, program: &Program<'_>) -> JType {
    type_to_jtype(t, sigs).unwrap_or_else(|| JType::class(program.object_type()))
}

fn type_params(ps: &[dexrs_types::TypeParam], sigs: &UnitSignatures) -> Vec<JTypeParam> {
    ps.iter()
        .map(|p| JTypeParam {
            name: p.name.clone(),
            bounds: p
                .bounds
                .iter()
                .filter_map(|b| type_to_jtype(b, sigs))
                .collect(),
        })
        .collect()
}

#[allow(
    clippy::too_many_lines,
    reason = "the skeleton is one walk over the unit's classes"
)]
/// One unit: its classes as the skeleton lays them out, each method lifted, inferred and
/// structured.
pub fn build_unit(
    program: &Program<'_>,
    id: UnitId,
    top: ClassId,
    classes: &[ClassId],
) -> BuiltUnit {
    let symbols = program.symbols();
    let mut irs: Vec<MethodIr> = Vec::new();
    let mut b = UnitSignatures::builder(program);
    for c in classes {
        let def = program.class_by_id(*c);
        b.add_class(def.ty);
        for m in &def.methods {
            b.add_method(m.id);
            if m.code.is_some() {
                if let Ok(ir) = dexrs_lift::lift_method(program, m.id, &mut Fuel::new(50_000_000)) {
                    irs.push(ir);
                }
            }
        }
        for f in &def.fields {
            b.add_field(f.id);
        }
    }
    for ir in &irs {
        b.add_ir(ir);
    }
    let sigs = b.finish();
    let mut facts = Vec::new();
    let mut structured: BTreeMap<MethodId, (Body, Tier, usize)> = BTreeMap::new();
    for ir in irs {
        let decl = DeclaredTypes::of_method(&ir, program, &sigs);
        let table = infer(&ir, program, &decl, &sigs, &mut Fuel::new(10_000_000));
        let typing = Typing {
            table: &table,
            sigs: &sigs,
        };
        let mut result = None;
        for tier in [Tier::Expression, Tier::Statement] {
            if let Ok(s) = structure_tier(
                &ir,
                &typing,
                program,
                OutputTarget::Java,
                tier,
                &mut Fuel::new(FUEL),
            ) {
                result = Some((s.body, s.tier, s.params));
                break;
            }
        }
        let tier = result.as_ref().map_or(Tier::Listing, |r| r.1);
        if let Some(r) = result {
            structured.insert(ir.method, r);
        }
        facts.push(MethodFacts {
            method: ir.method,
            ir: Some(ir),
            types: Some(table),
            tier,
        });
    }
    MethodFacts::sort(&mut facts);
    let mut asts: Vec<ClassAst> = Vec::new();
    for c in classes {
        let def = program.class_by_id(*c);
        let decl = program.class_decl(def.ty);
        let access = decl.as_ref().map_or(def.access, |d| d.access);
        let mut class = ClassAst::new(*c, def.ty, access);
        let generic = sigs.class(def.ty);
        class.superclass = generic
            .and_then(|g| g.superclass.as_ref())
            .and_then(|t| type_to_jtype(t, &sigs))
            .or_else(|| def.superclass.map(JType::class));
        class.interfaces = match generic {
            Some(g) if g.interfaces.len() == def.interfaces.len() => g
                .interfaces
                .iter()
                .map(|t| jtype(t, &sigs, program))
                .collect(),
            _ => def.interfaces.iter().map(|t| JType::class(*t)).collect(),
        };
        if let Some(g) = generic {
            class.type_params = type_params(&g.type_params, &sigs);
        }
        for f in &def.fields {
            let Some(sym) = symbols.get_field(f.id) else {
                continue;
            };
            let ty = sigs
                .field(f.id)
                .map(|g| g.ty.clone())
                .or_else(|| Type::of_descriptor(symbols, sym.ty))
                .map_or_else(
                    || JType::class(program.object_type()),
                    |t| jtype(&t, &sigs, program),
                );
            class
                .members
                .push(MemberAst::Field(FieldAst::new(f.id, f.access, ty)));
        }
        for m in &def.methods {
            let Some(sym) = symbols.get_method(m.id) else {
                continue;
            };
            let name = symbols.get_string(sym.name).unwrap_or("");
            let kind = MethodKind::of(name, m.access);
            let generic = sigs.method(m.id);
            let ret = match kind {
                MethodKind::Constructor | MethodKind::StaticInit => JType::VOID,
                _ => generic.map_or_else(
                    || {
                        let proto = symbols.get_proto(sym.proto).expect("proto");
                        if symbols.prim(proto.ret) == Some(Prim::Void) {
                            JType::VOID
                        } else {
                            Type::of_descriptor(symbols, proto.ret).map_or_else(
                                || JType::class(program.object_type()),
                                |t| jtype(&t, &sigs, program),
                            )
                        }
                    },
                    |g| jtype(&g.ret, &sigs, program),
                ),
            };
            let mut ast = MethodAst::new(m.id, kind, m.access, ret);
            if let Some(g) = generic {
                ast.type_params = type_params(&g.type_params, &sigs);
            }
            match structured.remove(&m.id) {
                Some((body, tier, params)) => {
                    ast.params = (0..params)
                        .map(|i| JParam {
                            local: dexrs_ast::LocalId(u32::try_from(i).unwrap()),
                            annotations: Vec::new(),
                        })
                        .collect();
                    ast.body = body;
                    ast.tier = tier;
                }
                None if m.code.is_some() => ast.tier = Tier::Listing,
                None => {
                    // No code: the parameters come from the descriptor (or the signature).
                    let proto = symbols.get_proto(sym.proto).expect("proto");
                    let gparams = generic
                        .map(|g| &g.params[..])
                        .filter(|p| p.len() == proto.params.len());
                    for (i, p) in proto.params.iter().enumerate() {
                        let t = gparams
                            .and_then(|g| g.get(i))
                            .cloned()
                            .or_else(|| Type::of_descriptor(symbols, *p))
                            .map_or_else(
                                || JType::class(program.object_type()),
                                |t| jtype(&t, &sigs, program),
                            );
                        let local = ast
                            .body
                            .add_local(dexrs_ast::LocalDecl::param(t))
                            .expect("local");
                        ast.params.push(JParam {
                            local,
                            annotations: Vec::new(),
                        });
                    }
                }
            }
            class.members.push(MemberAst::Method(ast));
        }
        asts.push(class);
    }
    // Member classes print inside the class their EnclosingClass names (§9, nesting).
    for c in classes {
        let ty = program.class_by_id(*c).ty;
        let Some(d) = program.class_decl(ty) else {
            continue;
        };
        if d.simple_name.is_none() || !d.nested {
            continue;
        }
        let Enclosing::Class(outer) = d.enclosing else {
            continue;
        };
        if let Some(o) = asts.iter_mut().find(|k| k.ty == outer) {
            o.members.push(MemberAst::Class(*c));
        }
    }
    BuiltUnit {
        id,
        unit: UnitAst { top, classes: asts },
        sigs,
        methods: facts,
    }
}

/// The facts of `u` within `built`, with `lift` as `lift_other`.
pub fn facts<'a>(
    program: &'a Program<'a>,
    built: &'a Built,
    u: &'a BuiltUnit,
    lift: &'a (dyn Fn(MethodId) -> Option<MethodIr> + Sync),
) -> UnitFacts<'a> {
    facts_with(program, &built.plan, u, lift)
}

/// The facts of `u` under `plan`, with `lift` as `lift_other`.
pub fn facts_with<'a>(
    program: &'a Program<'a>,
    plan: &'a Plan,
    u: &'a BuiltUnit,
    lift: &'a (dyn Fn(MethodId) -> Option<MethodIr> + Sync),
) -> UnitFacts<'a> {
    UnitFacts {
        program,
        plan,
        sigs: &u.sigs,
        methods: &u.methods,
        lift_other: lift,
        unit: u.id,
    }
}

/// Whether each method body of `unit` (tiers 1 and 2) passes `dexrs_ast::verify` and
/// `check_types`, each field initialiser `check_expr` against the field's type, and each
/// enum constant's arguments `check_expr`, by member. A constructor whose `CtorCall` a pass
/// has not yet moved first fails verify; that is reported like any other failure.
pub fn health(unit: &UnitAst, facts: &UnitFacts<'_>) -> BTreeMap<MemberKey, Result<(), String>> {
    let index = UnitIndex::new(unit);
    let mut out = BTreeMap::new();
    for c in &unit.classes {
        for m in c.methods() {
            if !matches!(m.tier, Tier::Expression | Tier::Statement)
                || m.has_no_body()
                || m.hidden.is_some()
            {
                continue;
            }
            let r = dexrs_ast::verify(&m.body, m.kind)
                .map_err(|e| format!("verify: {:?}", e.kind))
                .and_then(|()| {
                    let scope = Scope::for_method(facts, unit, c, m).with_index(&index);
                    check_types(&m.body, &scope).map_err(|e| format!("types: {e}"))
                });
            out.insert(MemberKey::Method(m.id), r);
        }
        for f in c.fields() {
            let Some(init) = &f.init else {
                continue;
            };
            let scope = Scope::for_field(facts, unit, c, f).with_index(&index);
            let r = check_expr(init, Some(&f.ty), &scope).map_err(|e| format!("initialiser: {e}"));
            out.insert(MemberKey::Field(f.id), r);
        }
        for k in &c.enum_constants {
            let scope = Scope::new(facts, c.ty).with_index(&index);
            let mut r = Ok(());
            for a in &k.args {
                if let Err(e) = check_expr(a, None, &scope) {
                    r = Err(format!("constant argument: {e}"));
                }
            }
            out.insert(MemberKey::Field(k.field), r);
        }
    }
    // A synthesised method counts for the member that caused it, as the type-check guard
    // counts it.
    for c in &unit.classes {
        for s in c.synth_methods() {
            let r = dexrs_ast::verify(&s.body, s.kind())
                .map_err(|e| format!("synthesised {}: verify: {:?}", s.name, e.kind))
                .and_then(|()| {
                    let scope = Scope::for_synth(facts, unit, c, s).with_index(&index);
                    check_synth(s, &scope)
                        .map_err(|e| format!("synthesised {}: types: {e}", s.name))
                });
            if let Err(e) = r {
                let entry = out.entry(s.cause).or_insert(Ok(()));
                if entry.is_ok() {
                    *entry = Err(e);
                }
            }
        }
    }
    out
}

/// The members that passed in `before` (or are new) and fail in `after`, with the failure.
pub fn regressions(
    before: &BTreeMap<MemberKey, Result<(), String>>,
    after: &BTreeMap<MemberKey, Result<(), String>>,
) -> Vec<(MemberKey, String)> {
    let mut out = Vec::new();
    for (m, r) in after {
        if let Err(e) = r {
            if before.get(m).is_none_or(Result::is_ok) {
                out.push((*m, e.clone()));
            }
        }
    }
    out
}

/// A member's name, for messages.
pub fn member_name(program: &Program<'_>, key: MemberKey) -> String {
    match key {
        MemberKey::Method(m) => program.symbols().method_descriptor(m),
        MemberKey::Field(f) => program.symbols().field_descriptor(f),
        MemberKey::Class(c) => program.get_class_by_id(c).map_or_else(
            || format!("{c:?}"),
            |d| program.symbols().type_desc(d.ty).to_owned(),
        ),
    }
}

/// The Java text of `unit`.
pub fn java(program: &Program<'_>, plan: &Plan, unit: &UnitAst) -> String {
    let options = PrintOptions::default();
    let ctx = PrintContext {
        symbols: program.symbols(),
        aliases: plan.aliases(),
        env: plan.env(),
        options: &options,
    };
    print_java(unit, &ctx).text
}

/// The descriptor-ish name of a method, for messages.
pub fn method_name(program: &Program<'_>, m: MethodId) -> String {
    program.symbols().method_descriptor(m)
}
