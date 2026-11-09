//! Shared helpers of the integration tests: programs joined to the platform-matched class
//! set, lifting and inferring a class, structuring each method at the first tier that
//! succeeds, and the classification the reports print.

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

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use dexrs_ast::{BodyErrorKind, MethodKind, Tier};
use dexrs_container::{Artifact, DexEntry};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassDef, ClassSet, Program, Role};
use dexrs_structure::{OutputTarget, Structured, Typing, structure_tier};
use dexrs_types::{DeclaredTypes, UnitSignatures, infer};

/// The budget of one method's structuring in the tests.
pub const FUEL: u64 = 20_000_000;

/// The platform-matched class set of `docs/DECOMPILE.md` §3, `None` (with the reason
/// printed) when its inputs are missing.
pub fn class_set() -> Option<&'static ClassSet> {
    static SET: LazyLock<Option<ClassSet>> = LazyLock::new(|| {
        let path = dexrs_testkit::platform_class_set_or_skip("dexrs-structure tests")?;
        let bytes = std::fs::read(path).expect("read the class set");
        Some(ClassSet::from_bytes(bytes).expect("parse the class set"))
    });
    SET.as_ref()
}

/// Opens an artifact, panicking with its path on failure.
pub fn open(path: &Path) -> Artifact {
    Artifact::open(path).unwrap_or_else(|e| panic!("open {}: {e}", path.display()))
}

/// The DEX entries of an artifact in load order.
pub fn entries(artifact: &Artifact) -> Vec<DexEntry<'_>> {
    artifact
        .dex_entries()
        .unwrap_or_else(|e| panic!("{}: {e}", artifact.path().display()))
}

/// A finished program of every entry, with `framework` joined.
pub fn program<'a>(entries: &'a [DexEntry<'_>], framework: Option<&'a ClassSet>) -> Program<'a> {
    let mut program = Program::new();
    if let Some(set) = framework {
        program.set_framework(set).unwrap();
    }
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
    program.finish().unwrap();
    program
}

/// The kind of a method, as the AST's verifier needs it.
pub fn method_kind(program: &Program<'_>, ir: &MethodIr) -> MethodKind {
    let s = program.symbols();
    let name = s
        .get_method(ir.method)
        .and_then(|m| s.get_string(m.name))
        .unwrap_or("");
    let access = program
        .method_decl(ir.method)
        .map_or(dexrs_model::AccessFlags(0), |d| d.access);
    MethodKind::of(name, access)
}

/// What became of one method.
#[derive(Debug)]
pub struct Outcome {
    pub name: String,
    /// The tier reached: expression, statement, or `None` when both failed.
    pub tier: Option<Tier>,
    /// Why the expression tier failed, if it did.
    pub fail1: Option<String>,
    /// Why the statement tier failed, if it did.
    pub fail2: Option<String>,
    /// What `dexrs_ast::verify` says about the body of the tier reached.
    pub verify: Option<String>,
    pub time: Duration,
    pub fuel: u64,
    pub body: Option<Structured>,
    /// The stage C2 rules that applied (finally blocks, hoisted constructor calls, ...).
    pub rules: Vec<&'static str>,
    /// A hash of the structured result, when `DEXRS_STRUCTURE_DIGEST` is set: records then
    /// compare two builds' output method by method.
    pub digest: Option<u64>,
    /// Why each monitor handler the structurer kept as a catch-all did not make a
    /// `synchronized` statement (`Ledger::monitor_catch_alls`).
    pub monitor_why: Vec<&'static str>,
}

/// The stage C2 rules a structured method used, read from its ledger.
pub fn rules_of(s: &Structured) -> Vec<&'static str> {
    use dexrs_structure::Removal;
    let mut out = Vec::new();
    let removed = |r: Removal| s.ledger.removed.contains(&Some(r));
    if removed(Removal::FinallyHandler) {
        out.push("finally recovered");
    }
    if s.ledger.hoisted_ctor.is_some() {
        out.push("merged super() hoisted");
    }
    if !s.ledger.const_locals.is_empty() {
        out.push("constant read through its variable");
    }
    out
}

/// The verify failure class: `no Java form` (a raw node the idioms or a fallback
/// handle), `statements before super(..)` (the synthetic stores the inner-classes pass
/// removes, `docs/STRUCTURE.md` §2 step 5), or the error.
///
/// A constructor whose top-level `CtorCall` is not first is verified again with the
/// statements before it moved after it (the synthetic stores the inner-classes pass
/// removes): `statements before super(..)` when that body verifies, `statements before
/// super(..), then <kind>` with what verify still finds otherwise (`UndeclaredLocal` when
/// the moved statements compute the call's arguments).
pub fn verify_class(e: &dexrs_ast::BodyError, body: &dexrs_ast::Body) -> String {
    match e.kind {
        BodyErrorKind::RawNode(n) => format!("no Java form: {n}"),
        BodyErrorKind::MisplacedCtorCall | BodyErrorKind::MissingCtorCall
            if body
                .stmts
                .iter()
                .any(|s| matches!(s, dexrs_ast::Stmt::CtorCall { .. })) =>
        {
            let k = body
                .stmts
                .iter()
                .position(|s| matches!(s, dexrs_ast::Stmt::CtorCall { .. }))
                .unwrap();
            let mut moved = body.clone();
            let call = moved.stmts.remove(k);
            moved.stmts.insert(0, call);
            match dexrs_ast::verify(&moved, MethodKind::Constructor) {
                Ok(()) => "statements before super(..)".to_owned(),
                Err(e2) => {
                    let kind = format!("{:?}", e2.kind);
                    let kind = kind.split('(').next().unwrap_or("").to_owned();
                    format!("statements before super(..), then {kind}")
                }
            }
        }
        BodyErrorKind::ThisInStaticContext | BodyErrorKind::InvokeSuperMismatch
            if has_super_call(&body.stmts) =>
        {
            "no Java form: invoke-super from a static method".to_owned()
        }
        ref k => format!("verify: {k:?}"),
    }
}

fn has_super_call(stmts: &[dexrs_ast::Stmt]) -> bool {
    let mut found = false;
    for s in stmts {
        s.for_each_expr(|e| found |= super_in(e));
        for c in s.child_lists() {
            found |= has_super_call(c);
        }
    }
    found
}

fn super_in(e: &dexrs_ast::Expr) -> bool {
    if matches!(
        e.kind,
        dexrs_ast::ExprKind::Super
            | dexrs_ast::ExprKind::Call {
                kind: dexrs_ir::InvokeKind::Super,
                ..
            }
    ) {
        return true;
    }
    let mut f = false;
    e.for_each_child(|c| f |= super_in(c));
    f
}

/// Lifts, infers and structures every method with code of `class`.
pub fn structure_class(program: &Program<'_>, class: &ClassDef, keep: bool) -> (Vec<Outcome>, u64) {
    let mut irs = Vec::new();
    let mut failed = 0;
    for m in &class.methods {
        if m.code.is_none() {
            continue;
        }
        match dexrs_lift::lift_method(program, m.id, &mut Fuel::new(50_000_000)) {
            Ok(ir) => irs.push(ir),
            Err(_) => failed += 1,
        }
    }
    let sigs = UnitSignatures::of_irs(program, irs.iter());
    let mut out = Vec::new();
    for ir in &irs {
        let decl = DeclaredTypes::of_method(ir, program, &sigs);
        let table = infer(ir, program, &decl, &sigs, &mut Fuel::new(10_000_000));
        let types = Typing {
            table: &table,
            sigs: &sigs,
        };
        out.push(structure_one(program, ir, &types, keep));
    }
    (out, failed)
}

/// Structures one method at the expression tier, then the statement tier.
pub fn structure_one(
    program: &Program<'_>,
    ir: &MethodIr,
    types: &Typing<'_>,
    keep: bool,
) -> Outcome {
    let name = program.symbols().method_descriptor(ir.method);
    let kind = method_kind(program, ir);
    let t = Instant::now();
    let mut fuel = Fuel::new(FUEL);
    let r1 = structure_tier(
        ir,
        types,
        program,
        OutputTarget::Java,
        Tier::Expression,
        &mut fuel,
    );
    let mut spent = FUEL - fuel.remaining();
    let (tier, fail1, fail2, body) = match r1 {
        Ok(s) => (Some(Tier::Expression), None, None, Some(s)),
        Err(e1) => {
            let mut fuel = Fuel::new(FUEL);
            let r2 = structure_tier(
                ir,
                types,
                program,
                OutputTarget::Java,
                Tier::Statement,
                &mut fuel,
            );
            spent += FUEL - fuel.remaining();
            match r2 {
                Ok(s) => (
                    Some(Tier::Statement),
                    Some(format!("{}: {e1}", e1.reason())),
                    None,
                    Some(s),
                ),
                Err(e2) => (
                    None,
                    Some(format!("{}: {e1}", e1.reason())),
                    Some(format!("{}: {e2}", e2.reason())),
                    None,
                ),
            }
        }
    };
    let time = t.elapsed();
    let rules = body.as_ref().map(rules_of).unwrap_or_default();
    let monitor_why = body
        .as_ref()
        .map(|s| s.ledger.monitor_catch_alls.iter().map(|m| m.1).collect())
        .unwrap_or_default();
    let digest = digesting().then(|| {
        use std::hash::{Hash as _, Hasher as _};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        format!("{:?}", body.as_ref().map(|s| (&s.body, s.tier))).hash(&mut h);
        h.finish()
    });
    let verify = body.as_ref().and_then(|s| {
        dexrs_ast::verify(&s.body, kind)
            .err()
            .map(|e| verify_class(&e, &s.body))
    });
    Outcome {
        name,
        tier,
        fail1,
        fail2,
        verify,
        time,
        fuel: spent,
        body: if keep { body } else { None },
        rules,
        digest,
        monitor_why,
    }
}

/// Counts per category.
#[derive(Default, Debug)]
pub struct Tally {
    pub methods: u64,
    pub lift_failed: u64,
    pub tier1: u64,
    pub tier2: u64,
    pub failed: u64,
    pub verified: u64,
    pub reasons: BTreeMap<String, u64>,
    pub verify_reasons: BTreeMap<String, u64>,
    pub examples: BTreeMap<String, Vec<String>>,
    pub verify_examples: BTreeMap<String, Vec<String>>,
    /// How many methods each stage C2 rule applied to.
    pub rules: BTreeMap<&'static str, u64>,
    /// How many monitor handlers were kept as catch-alls, by reason, with examples.
    pub monitor_why: BTreeMap<&'static str, u64>,
    pub monitor_examples: BTreeMap<&'static str, Vec<String>>,
    /// One line per method (`name\ttier\treason\tverify`) when `DEXRS_STRUCTURE_RECORD`
    /// names a file to write them to, for comparing two builds method by method.
    pub records: Vec<String>,
}

/// Whether records carry the rules applied and a digest of each body
/// (`DEXRS_STRUCTURE_DIGEST` is set as well as `DEXRS_STRUCTURE_RECORD`).
pub fn digesting() -> bool {
    static ON: LazyLock<bool> =
        LazyLock::new(|| recording() && std::env::var_os("DEXRS_STRUCTURE_DIGEST").is_some());
    *ON
}

/// Whether per-method records are kept (`DEXRS_STRUCTURE_RECORD` is set).
pub fn recording() -> bool {
    static ON: LazyLock<bool> =
        LazyLock::new(|| std::env::var_os("DEXRS_STRUCTURE_RECORD").is_some());
    *ON
}

/// Writes the records of `tally`, prefixed with `what`, to the file `DEXRS_STRUCTURE_RECORD`
/// names (appending).
pub fn write_records(what: &str, tally: &Tally) {
    use std::io::Write as _;
    let Some(path) = std::env::var_os("DEXRS_STRUCTURE_RECORD") else {
        return;
    };
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .expect("open the record file");
    let mut lines: Vec<&String> = tally.records.iter().collect();
    lines.sort();
    for l in lines {
        writeln!(f, "{what}\t{l}").expect("write a record");
    }
}

impl Tally {
    pub fn add(&mut self, o: &Outcome) {
        if recording() {
            let tier = match o.tier {
                Some(Tier::Expression) => "1",
                Some(_) => "2",
                None => "-",
            };
            let mut line = format!(
                "{}\t{tier}\t{}\t{}",
                o.name,
                o.fail1.as_deref().map(short).unwrap_or_default(),
                o.verify.as_deref().unwrap_or("ok")
            );
            for why in &o.monitor_why {
                line.push_str(" [monitor handler kept as a catch-all: ");
                line.push_str(why);
                line.push(']');
            }
            if let Some(d) = o.digest {
                use std::fmt::Write as _;
                let _ = write!(line, "\t{}\t{d:016x}", o.rules.join(","));
            }
            self.records.push(line);
        }
        self.methods += 1;
        for r in &o.rules {
            *self.rules.entry(r).or_default() += 1;
        }
        for &why in &o.monitor_why {
            *self.monitor_why.entry(why).or_default() += 1;
            let ex = self.monitor_examples.entry(why).or_default();
            if ex.len() < 3 {
                ex.push(o.name.clone());
            }
        }
        match o.tier {
            Some(Tier::Expression) => self.tier1 += 1,
            Some(_) => self.tier2 += 1,
            None => self.failed += 1,
        }
        if let Some(r) = o
            .fail1
            .as_ref()
            .filter(|_| o.tier.is_none() || o.tier == Some(Tier::Statement))
        {
            let key = short(r);
            *self.reasons.entry(key.clone()).or_default() += 1;
            let ex = self.examples.entry(key).or_default();
            if ex.len() < 3 {
                ex.push(format!("{} -- {r}", o.name));
            }
        }
        if o.tier.is_some() {
            match &o.verify {
                None => self.verified += 1,
                Some(v) => {
                    *self.verify_reasons.entry(v.clone()).or_default() += 1;
                    let ex = self.verify_examples.entry(v.clone()).or_default();
                    if ex.len() < 3 {
                        ex.push(o.name.clone());
                    }
                }
            }
        }
    }

    pub fn merge(&mut self, o: Self) {
        self.methods += o.methods;
        self.lift_failed += o.lift_failed;
        self.tier1 += o.tier1;
        self.tier2 += o.tier2;
        self.failed += o.failed;
        self.verified += o.verified;
        self.records.extend(o.records);
        for (k, v) in o.rules {
            *self.rules.entry(k).or_default() += v;
        }
        for (k, v) in o.monitor_why {
            *self.monitor_why.entry(k).or_default() += v;
        }
        for (k, v) in o.monitor_examples {
            let e = self.monitor_examples.entry(k).or_default();
            for x in v {
                if e.len() < 3 {
                    e.push(x);
                }
            }
        }
        for (k, v) in o.reasons {
            *self.reasons.entry(k).or_default() += v;
        }
        for (k, v) in o.verify_reasons {
            *self.verify_reasons.entry(k).or_default() += v;
        }
        for (k, v) in o.examples {
            let e = self.examples.entry(k).or_default();
            for x in v {
                if e.len() < 3 {
                    e.push(x);
                }
            }
        }
        for (k, v) in o.verify_examples {
            let e = self.verify_examples.entry(k).or_default();
            for x in v {
                if e.len() < 3 {
                    e.push(x);
                }
            }
        }
    }
}

/// The reason without the instance details.
pub fn short(r: &str) -> String {
    let (head, rest) = r.split_once(": ").unwrap_or((r, ""));
    if head.starts_with("structure") {
        // "structure: kind: detail" -> "structure: kind" plus the detail's first words.
        let detail: String = rest
            .split(':')
            .next_back()
            .unwrap_or("")
            .chars()
            .take(60)
            .collect();
        format!("{head}: {}", detail.trim())
    } else {
        head.to_owned()
    }
}

/// The Java text of one structured method, printed as the only member of its class.
pub fn java_of(program: &Program<'_>, ir: &MethodIr, s: &Structured) -> String {
    use dexrs_ast::{
        AliasTable, ClassAst, JParam, LocalId, MemberAst, MethodAst, NameEnv, PrintContext,
        PrintOptions, UnitAst,
    };
    let symbols = program.symbols();
    let sym = symbols.get_method(ir.method).unwrap();
    let class = program.class_id(sym.class).unwrap();
    let access = program
        .method_decl(ir.method)
        .map_or(dexrs_model::AccessFlags(0), |d| d.access);
    let class_access = program
        .class(sym.class)
        .map_or(dexrs_model::AccessFlags(0x1), |c| c.access);
    let ret = symbols
        .get_proto(sym.proto)
        .map_or(dexrs_ast::JType::VOID, |p| jtype_of(symbols, p.ret));
    let kind = method_kind(program, ir);
    let mut m = MethodAst::new(ir.method, kind, access, ret);
    m.params = (0..s.params)
        .map(|i| JParam {
            local: LocalId(i as u32),
            annotations: Vec::new(),
        })
        .collect();
    m.body = s.body.clone();
    m.tier = s.tier;
    let mut c = ClassAst::new(class, sym.class, class_access);
    c.members.push(MemberAst::Method(m));
    let unit = UnitAst {
        top: class,
        classes: vec![c],
    };
    let aliases = AliasTable::default();
    let env = NameEnv::default();
    let options = PrintOptions::default();
    let ctx = PrintContext {
        symbols,
        aliases: &aliases,
        env: &env,
        options: &options,
    };
    dexrs_ast::print_java(&unit, &ctx).text
}

fn jtype_of(symbols: &dexrs_model::Symbols, ty: dexrs_model::TypeId) -> dexrs_ast::JType {
    use dexrs_ast::JType;
    if let Some(p) = symbols.prim(ty) {
        return JType::Prim(p);
    }
    let desc = symbols.type_desc(ty);
    let elem = desc.trim_start_matches('[');
    let dims = desc.len() - elem.len();
    if dims == 0 {
        return JType::class(ty);
    }
    let mut t = match elem {
        "Z" => JType::BOOLEAN,
        "B" => JType::BYTE,
        "S" => JType::SHORT,
        "C" => JType::CHAR,
        "I" => JType::INT,
        "J" => JType::LONG,
        "F" => JType::FLOAT,
        "D" => JType::DOUBLE,
        _ => symbols.lookup_type(elem).map_or(JType::Null, JType::class),
    };
    for _ in 0..dims {
        t = t.array_of();
    }
    t
}
