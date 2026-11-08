//! Shared helpers of the expression-pass tests: fixture programs joined to the
//! platform-matched class set, a minimal skeleton that structures every method of a unit
//! into a `UnitAst` (there is no `dexrs-decompile` skeleton to use from here), the plan of
//! those units, and the regression oracle the fixture tests run around every pass.

#![allow(
    dead_code,
    reason = "each test crate uses a different part of the helpers"
)]
#![allow(
    clippy::print_stderr,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test support: a skip is reported on stderr, and failures are the test's"
)]

pub mod hand;

use std::collections::BTreeMap;
use std::sync::LazyLock;

use dexrs_ast::{
    Body, ClassAst, FieldAst, JParam, JType, JTypeParam, MemberAst, MethodAst, MethodKind, Tier,
    UnitAst,
};
use dexrs_container::{Artifact, DexEntry};
use dexrs_idioms::{
    MethodFacts, Plan, PlanParts, Scope, UnitFacts, UnitId, UnitIndex, UnitParts, check_types,
    type_to_jtype,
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
        let path = dexrs_testkit::platform_class_set_or_skip("dexrs-idioms expr tests")?;
        let bytes = std::fs::read(path).expect("read the class set");
        Some(ClassSet::from_bytes(bytes).expect("parse the class set"))
    });
    let set = SET.as_ref();
    if set.is_none() {
        eprintln!("skipping {test}: no platform class set");
    }
    set
}

/// Opens an artifact, panicking with its path on failure.
pub fn open(path: &std::path::Path) -> Artifact {
    Artifact::open(path).unwrap_or_else(|e| panic!("open {}: {e}", path.display()))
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
    // A name with a slash is a path (a test data file or an application), for the dump.
    let path = if name.contains('/') {
        std::path::PathBuf::from(name)
    } else {
        dexrs_testkit::fixtures_dir().join(format!("{name}.dex"))
    };
    let artifact = open(&path);
    let entries = artifact.dex_entries().expect("entries");
    let program = program(&entries, set);
    Some(f(&program))
}

/// Runs `f` over `tests/data/<name>.dex` (a DEX assembled for these tests) joined to the
/// class set; `None` when the class set is missing.
pub fn with_data<R>(name: &str, test: &str, f: impl FnOnce(&Program<'_>) -> R) -> Option<R> {
    let set = class_set(test)?;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("{name}.dex"));
    let artifact = open(&path);
    let entries = artifact.dex_entries().expect("entries");
    let program = program(&entries, set);
    Some(f(&program))
}

/// The Java the printer makes of `unit` under `plan`.
pub fn java(program: &Program<'_>, plan: &Plan, unit: &UnitAst) -> String {
    let options = dexrs_ast::PrintOptions::default();
    let ctx = dexrs_ast::PrintContext {
        symbols: program.symbols(),
        aliases: plan.aliases(),
        env: plan.env(),
        options: &options,
    };
    dexrs_ast::print_java(unit, &ctx).text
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

/// Every class grouped into units by its enclosing chain, each method lifted, inferred and
/// structured (expression tier, else statement tier, else an empty listing-tier body).
/// `only`, when given, keeps the units whose top-level class descriptor contains it.
pub fn build(program: &Program<'_>, only: Option<&str>) -> Built {
    build_where(program, |_, top| {
        only.is_none_or(|o| {
            let ty = program.class_by_id(top).ty;
            program.symbols().type_desc(ty).contains(o)
        })
    })
}

/// [`build`] for the units whose position (in top-level class order) and top-level class
/// `keep` accepts.
pub fn build_where(program: &Program<'_>, keep: impl Fn(usize, ClassId) -> bool) -> Built {
    let mut groups: BTreeMap<ClassId, Vec<ClassId>> = BTreeMap::new();
    for c in program.classes() {
        let top = top_of(program, c.ty);
        let top_id = program.class_id(top).unwrap_or(c.id);
        groups.entry(top_id).or_default().push(c.id);
    }
    let mut i = 0;
    groups.retain(|top, _| {
        let k = keep(i, *top);
        i += 1;
        k
    });
    let parts = PlanParts {
        units: groups
            .iter()
            .map(|(top, classes)| UnitParts {
                top: *top,
                classes: classes.clone(),
            })
            .collect(),
        ..PlanParts::default()
    };
    let plan = Plan::new(program, parts).expect("plan");
    let mut units = Vec::new();
    for (top, classes) in &groups {
        let id = plan.unit_of_top(*top).expect("unit id");
        units.push(build_unit(program, id, *top, classes));
    }
    Built { plan, units }
}

fn jtype(t: &Type, sigs: &UnitSignatures, program: &Program<'_>) -> JType {
    type_to_jtype(t, sigs).unwrap_or_else(|| JType::class(program.object_type()))
}

fn build_unit(program: &Program<'_>, id: UnitId, top: ClassId, classes: &[ClassId]) -> BuiltUnit {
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
    let mut asts = Vec::new();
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
            class.type_params = g
                .type_params
                .iter()
                .map(|p| JTypeParam {
                    name: p.name.clone(),
                    bounds: p
                        .bounds
                        .iter()
                        .filter_map(|b| type_to_jtype(b, &sigs))
                        .collect(),
                })
                .collect();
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
                ast.type_params = g
                    .type_params
                    .iter()
                    .map(|p| JTypeParam {
                        name: p.name.clone(),
                        bounds: p
                            .bounds
                            .iter()
                            .filter_map(|b| type_to_jtype(b, &sigs))
                            .collect(),
                    })
                    .collect();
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
                None => {}
            }
            class.members.push(MemberAst::Method(ast));
        }
        asts.push(class);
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
    UnitFacts {
        program,
        plan: &built.plan,
        sigs: &u.sigs,
        methods: &u.methods,
        lift_other: lift,
        unit: u.id,
    }
}

/// Whether each method body of `unit` (tiers 1 and 2) passes `dexrs_ast::verify` and
/// `check_types`, by method.
pub fn health(unit: &UnitAst, facts: &UnitFacts<'_>) -> BTreeMap<MethodId, Result<(), String>> {
    let index = UnitIndex::new(unit);
    let mut out = BTreeMap::new();
    for c in &unit.classes {
        for m in c.methods() {
            if !matches!(m.tier, Tier::Expression | Tier::Statement) || m.has_no_body() {
                continue;
            }
            let r = if let Err(e) = dexrs_ast::verify(&m.body, m.kind) {
                Err(format!("verify: {:?}", e.kind))
            } else {
                let scope = Scope::for_method(facts, unit, c, m).with_index(&index);
                check_types(&m.body, &scope).map_err(|e| format!("types: {e}"))
            };
            out.insert(m.id, r);
        }
    }
    out
}

/// The methods that passed in `before` and fail in `after`, with the failure.
pub fn regressions(
    before: &BTreeMap<MethodId, Result<(), String>>,
    after: &BTreeMap<MethodId, Result<(), String>>,
) -> Vec<(MethodId, String)> {
    let mut out = Vec::new();
    for (m, r) in after {
        if let Err(e) = r {
            if before.get(m).is_some_and(Result::is_ok) {
                out.push((*m, e.clone()));
            }
        }
    }
    out
}
