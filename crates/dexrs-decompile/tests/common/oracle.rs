//! The recompilation protocol of `docs/DECOMPILE.md` §13.2, shared by the oracles that need
//! its final round (§13.3 to §13.5).
//!
//! Per Java fixture set and variant: the DEX is decompiled with the platform-matched class
//! set and exported; round 0 parses every source of each export (a syntax error removes
//! its unit as a printer bug); each round compiles the remaining sources with javacheck
//! against `android.jar` and attributes every error through the units' source maps to the
//! innermost range carrying a `MethodId`. A unit with errors in its imports is re-exported
//! with `--qualify-all`, a unit with an error in a class header, annotation or declaration
//! with that class in `--erase-class` (no method of the unit is forced in that round);
//! otherwise every method with an attributed error is forced to the bytecode tier. A
//! class-level error that persists after its remedy keeps its unit in the source list
//! until the rounds end. After six rounds every method still in error has been forced and
//! one more round runs; units still failing then are removed, as are the failing units of
//! a round that changes nothing. The final round compiles the rest against the original
//! classes and `android.jar` until javac reports no error, removing each unit that reports
//! one. `unreported exception` diagnostics are listed with the caller, and with the callee
//! (the invoke at the diagnostic's provenance) and the `throws` the plan printed for it.
//!
//! The sets of a variant run [`jobs`] at a time (`DEXRS_ORACLE_JOBS`, default 4), and
//! `DEXRS_ORACLE_SETS=a,b` limits the sets. The results are kept under
//! `target-shared/oracle/<key>` (see [`cache_root`]), so the oracle binaries of one
//! `cargo test` run the protocol once per set and variant; `DEXRS_ORACLE_FRESH` set
//! recomputes them in the test's scratch directory.
//!
//! Every export and plan of the oracles starts from [`options`]: the default options, with
//! the tidy passes of `docs/DECOMPILE.md` §8.1 off when `DEXRS_ORACLE_TIDY=0` (see [`tidy`]),
//! so that the oracles compare tidy on and off over the same inputs. The setting is part of
//! the cache key.

#![allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test support: progress goes to stdout, and failures are the test's"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dexrs_ast::{MemberKey, SourceMap, SpanId, Tier};
use dexrs_decompile::{DecompileOptions, ExportReport, TierCounts};
use dexrs_idioms::{Plan, UnitId};
use dexrs_model::{ClassId, MethodId, Program};
use dexrs_testkit::{Javacheck, JsonValue};

/// The rounds of §13.2 step 3 before the last forcing round.
pub const ROUNDS: usize = 6;

/// The timeout of one javacheck call.
pub const JAVACHECK_TIMEOUT: Duration = Duration::from_secs(900);

/// A variant of the Java fixtures (`docs/DECOMPILE.md` §13.1).
#[derive(Clone, Copy, Debug)]
pub struct Variant {
    /// Its name in reports (`d8-debug`, `d8-release`, `r8`).
    pub name: &'static str,
    /// The DEX file suffix before `.dex`.
    pub suffix: &'static str,
}

/// The three variants.
pub const VARIANTS: [Variant; 3] = [
    Variant {
        name: "d8-debug",
        suffix: "",
    },
    Variant {
        name: "d8-release",
        suffix: ".release",
    },
    Variant {
        name: "r8",
        suffix: ".r8",
    },
];

impl Variant {
    /// The fixture DEX file of `set`.
    pub fn dex(&self, set: &str) -> String {
        format!("java-{set}{}.dex", self.suffix)
    }
}

/// One method's outcome.
#[derive(Clone, Debug)]
pub struct MethodOutcome {
    /// Its descriptor.
    pub name: String,
    /// The binary name of its class (dotted).
    pub class: String,
    /// The tier it printed at in the last export.
    pub tier: Tier,
    /// Whether it was forced in any round.
    pub forced: bool,
    /// Whether it is in the denominator (code, not synthetic, not bridge, not hidden).
    pub in_denominator: bool,
    /// Whether its unit compiled in the error-free final round.
    pub unit_compiled: bool,
}

impl MethodOutcome {
    /// Whether it recompiles (§13.2 step 5).
    pub fn recompiles(&self) -> bool {
        self.in_denominator && self.tier <= Tier::Statement && !self.forced && self.unit_compiled
    }
}

/// What the protocol gave for one set and variant.
#[derive(Clone, Debug)]
pub struct SetOutcome {
    /// The fixture set.
    pub set: String,
    /// The variant.
    pub variant: &'static str,
    /// Every method of the DEX.
    pub methods: Vec<MethodOutcome>,
    /// Classes (binary names, dotted) and whether their unit compiled.
    pub classes: Vec<(String, bool)>,
    /// Classes (binary names, dotted) printing a constructor dex-rs synthesised, the input
    /// having none (`docs/DECOMPILE.md` §9), in the last export.
    pub synthesised_ctors: BTreeSet<String>,
    /// The tier counts of the last export.
    pub tiers: TierCounts,
    /// Removed units: top-level class (dotted) and why.
    pub removed: Vec<(String, String)>,
    /// Error diagnostics of every round, by javac code.
    pub codes: BTreeMap<String, usize>,
    /// `unreported exception` diagnostics: the caller, the message, and the callee with
    /// the `throws` the plan printed for it.
    pub unreported: Vec<(String, String, String)>,
    /// The final round's class files.
    pub final_classes: PathBuf,
    /// Top-level classes (dotted) of the units compiled in the final round.
    pub compiled_units: BTreeSet<String>,
    /// The forced methods (descriptors).
    pub forced: BTreeSet<String>,
    /// Rounds run, the final ones included.
    pub rounds: usize,
    /// Time spent exporting.
    pub export_time: Duration,
    /// Time spent in javacheck.
    pub javac_time: Duration,
    /// Whether an earlier oracle binary computed it (its times are that run's).
    pub cached: bool,
}

impl SetOutcome {
    /// Methods recompiling and the denominator.
    pub fn rate(&self) -> (usize, usize) {
        let den = self.methods.iter().filter(|m| m.in_denominator).count();
        let ok = self.methods.iter().filter(|m| m.recompiles()).count();
        (ok, den)
    }

    /// The outcome as the cache keeps it (`final_classes` is the directory beside it).
    pub fn to_json(&self) -> JsonValue {
        let n = |x: usize| JsonValue::int(i64::try_from(x).unwrap_or(i64::MAX));
        let pairs = |v: &[(String, String)]| {
            JsonValue::Array(v.iter().map(|(a, b)| JsonValue::strs([a, b])).collect())
        };
        JsonValue::object([
            ("set", JsonValue::str(&self.set)),
            (
                "methods",
                JsonValue::Array(
                    self.methods
                        .iter()
                        .map(|m| {
                            JsonValue::object([
                                ("name", JsonValue::str(&m.name)),
                                ("class", JsonValue::str(&m.class)),
                                ("tier", n(usize::from(m.tier.number()))),
                                ("forced", JsonValue::Bool(m.forced)),
                                ("in_denominator", JsonValue::Bool(m.in_denominator)),
                                ("unit_compiled", JsonValue::Bool(m.unit_compiled)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "classes",
                JsonValue::Array(
                    self.classes
                        .iter()
                        .map(|(c, ok)| {
                            JsonValue::object([
                                ("name", JsonValue::str(c)),
                                ("compiled", JsonValue::Bool(*ok)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "tiers",
                JsonValue::Array(
                    [
                        self.tiers.expression,
                        self.tiers.statement,
                        self.tiers.listing,
                        self.tiers.bytecode,
                    ]
                    .iter()
                    .map(|&t| JsonValue::int(i64::try_from(t).unwrap_or(i64::MAX)))
                    .collect(),
                ),
            ),
            ("removed", pairs(&self.removed)),
            (
                "codes",
                JsonValue::object(self.codes.iter().map(|(k, v)| (k.clone(), n(*v)))),
            ),
            (
                "unreported",
                JsonValue::Array(
                    self.unreported
                        .iter()
                        .map(|(a, b, c)| JsonValue::strs([a, b, c]))
                        .collect(),
                ),
            ),
            ("compiled_units", JsonValue::strs(&self.compiled_units)),
            (
                "synthesised_ctors",
                JsonValue::strs(&self.synthesised_ctors),
            ),
            ("forced", JsonValue::strs(&self.forced)),
            ("rounds", n(self.rounds)),
            (
                "export_ms",
                n(usize::try_from(self.export_time.as_millis()).unwrap_or(usize::MAX)),
            ),
            (
                "javac_ms",
                n(usize::try_from(self.javac_time.as_millis()).unwrap_or(usize::MAX)),
            ),
        ])
    }

    /// Reads an outcome [`to_json`](Self::to_json) wrote; `None` when it is not one.
    pub fn from_json(
        json: &JsonValue,
        variant: &'static str,
        final_classes: &Path,
    ) -> Option<Self> {
        let j = json;
        let strs = |v: &JsonValue| -> Option<Vec<String>> {
            v.items().iter().map(JsonValue::as_string).collect()
        };
        let tier = |k: u64| match k {
            1 => Some(Tier::Expression),
            2 => Some(Tier::Statement),
            3 => Some(Tier::Listing),
            4 => Some(Tier::Bytecode),
            _ => None,
        };
        let methods = j
            .get("methods")?
            .items()
            .iter()
            .map(|m| {
                Some(MethodOutcome {
                    name: m.get("name")?.as_string()?,
                    class: m.get("class")?.as_string()?,
                    tier: tier(m.get("tier")?.as_u64()?)?,
                    forced: m.get("forced")?.as_bool()?,
                    in_denominator: m.get("in_denominator")?.as_bool()?,
                    unit_compiled: m.get("unit_compiled")?.as_bool()?,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let classes = j
            .get("classes")?
            .items()
            .iter()
            .map(|c| Some((c.get("name")?.as_string()?, c.get("compiled")?.as_bool()?)))
            .collect::<Option<Vec<_>>>()?;
        let tiers: Vec<u64> = j
            .get("tiers")?
            .items()
            .iter()
            .map(JsonValue::as_u64)
            .collect::<Option<_>>()?;
        let [expression, statement, listing, bytecode] = tiers.as_slice() else {
            return None;
        };
        let removed = j
            .get("removed")?
            .items()
            .iter()
            .map(|p| match strs(p)?.as_slice() {
                [a, b] => Some((a.clone(), b.clone())),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        let unreported = j
            .get("unreported")?
            .items()
            .iter()
            .map(|p| match strs(p)?.as_slice() {
                [caller, message, callee] => {
                    Some((caller.clone(), message.clone(), callee.clone()))
                }
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        let codes = j
            .get("codes")?
            .members()
            .iter()
            .map(|(k, v)| Some((k.clone(), usize::try_from(v.as_u64()?).ok()?)))
            .collect::<Option<BTreeMap<_, _>>>()?;
        let ms = |k: &str| Some(Duration::from_millis(j.get(k)?.as_u64()?));
        Some(Self {
            set: j.get("set")?.as_string()?,
            variant,
            methods,
            classes,
            tiers: TierCounts {
                expression: *expression,
                statement: *statement,
                listing: *listing,
                bytecode: *bytecode,
                hollowed: 0,
            },
            removed,
            codes,
            unreported,
            final_classes: final_classes.to_path_buf(),
            compiled_units: strs(j.get("compiled_units")?)?.into_iter().collect(),
            synthesised_ctors: strs(j.get("synthesised_ctors")?)?.into_iter().collect(),
            forced: strs(j.get("forced")?)?.into_iter().collect(),
            rounds: usize::try_from(j.get("rounds")?.as_u64()?).ok()?,
            export_time: ms("export_ms")?,
            javac_time: ms("javac_ms")?,
            cached: true,
        })
    }
}

/// A javac diagnostic.
#[derive(Clone, Debug)]
struct Diag {
    code: String,
    source: Option<String>,
    pos: Option<u64>,
    message: String,
}

fn diags(result: &JsonValue, key: &str) -> Vec<Diag> {
    result
        .get(key)
        .map(JsonValue::items)
        .unwrap_or_default()
        .iter()
        .filter(|d| d.get("kind").and_then(JsonValue::as_string).as_deref() == Some("ERROR"))
        .map(|d| Diag {
            code: d
                .get("code")
                .and_then(JsonValue::as_string)
                .unwrap_or_default(),
            source: d.get("source").and_then(JsonValue::as_string),
            pos: d
                .get("position")
                .and_then(JsonValue::as_u64)
                .or_else(|| d.get("start").and_then(JsonValue::as_u64)),
            message: d
                .get("message")
                .and_then(JsonValue::as_string)
                .unwrap_or_default(),
        })
        .collect()
}

/// Where an error lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    /// Outside every class: package and imports.
    Imports,
    /// In a class's header, annotations or a member's declaration.
    Declaration(ClassId),
    /// In a method's body (or an initialiser attributed to one).
    Method(MethodId),
}

/// The offset in UTF-16 units of each char boundary is not needed: javac's positions are
/// UTF-16 offsets and the source map's ranges are too. The text is scanned in UTF-16 to
/// find the body of a method.
pub fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// The UTF-16 offset of the `{` opening the body of the declaration starting at `start`:
/// the first `{` outside parentheses after the parameter list (or the first one at all,
/// for an initialiser block), skipping comments and literals.
pub fn body_start(text: &[u16], start: usize, end: usize) -> Option<usize> {
    let (mut depth, mut i, mut saw_params) = (0i32, start, false);
    let at = |k: usize| text.get(k).copied().unwrap_or(0);
    while i < end.min(text.len()) {
        let c = at(i);
        match c {
            0x2f if at(i + 1) == 0x2a => {
                // /* ... */
                i += 2;
                while i + 1 < text.len() && !(at(i) == 0x2a && at(i + 1) == 0x2f) {
                    i += 1;
                }
                i += 2;
                continue;
            }
            0x2f if at(i + 1) == 0x2f => {
                while i < text.len() && at(i) != 0x0a {
                    i += 1;
                }
                continue;
            }
            0x22 | 0x27 => {
                let q = c;
                i += 1;
                while i < text.len() && at(i) != q {
                    if at(i) == 0x5c {
                        i += 1;
                    }
                    i += 1;
                }
            }
            0x28 => depth += 1,
            0x29 => {
                depth -= 1;
                if depth == 0 {
                    saw_params = true;
                }
            }
            0x7b if depth == 0 => return Some(i),
            0x3b if depth == 0 && saw_params => return None,
            _ => {}
        }
        i += 1;
    }
    None
}

/// Attributes an error at UTF-16 offset `pos` of a unit's text through its source map.
pub fn place(map: &SourceMap, text: &[u16], pos: Option<u64>) -> Place {
    let Some(pos) = pos else {
        return Place::Imports;
    };
    let p = usize::try_from(pos).unwrap_or(usize::MAX);
    let pos = u32::try_from(pos).unwrap_or(u32::MAX);
    let class = map
        .innermost(pos, |id| matches!(id, SpanId::Class(_)))
        .and_then(|s| match s.id {
            SpanId::Class(c) => Some(c),
            _ => None,
        });
    let Some(class) = class else {
        return Place::Imports;
    };
    match map.attribute(pos) {
        Some(MemberKey::Method(m)) => {
            let span = map.spans_of(SpanId::Method(m)).next();
            let inside = match span {
                None => true,
                Some(s) => {
                    body_start(text, s.start as usize, s.end as usize).is_some_and(|b| p > b)
                }
            };
            // An expression span (provenance) inside the method's range is in its body.
            let in_expr = map
                .innermost(pos, |id| matches!(id, SpanId::Expr(_)))
                .is_some();
            if inside || in_expr {
                Place::Method(m)
            } else {
                Place::Declaration(class)
            }
        }
        _ => Place::Declaration(class),
    }
}

/// Parses the source map file of a unit.
pub fn read_map(path: &Path) -> SourceMap {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    SourceMap::parse(&text).unwrap_or_default()
}

/// The set's javac flags for the current round: with `--release 25` after them (the last
/// `--release` wins) when a live unit prints a flexible constructor body (JEP 513,
/// `docs/DECOMPILE.md` §8), so that only such sets compile as Java 25.
fn release_flags(
    flags: &[String],
    report: &dexrs_decompile::ExportReport,
    removed: &BTreeMap<UnitId, String>,
) -> Vec<String> {
    let mut out = flags.to_vec();
    if report
        .units
        .iter()
        .any(|u| u.java25 && !removed.contains_key(&u.unit))
    {
        out.extend(["--release".to_owned(), "25".to_owned()]);
    }
    out
}

/// Runs a javacheck command.
fn javacheck(jc: &Javacheck, command: &str, input: &JsonValue, time: &mut Duration) -> JsonValue {
    let start = Instant::now();
    let r = jc
        .run_with_timeout(command, input, JAVACHECK_TIMEOUT)
        .unwrap_or_else(|e| panic!("javacheck {command}: {e}"));
    *time += start.elapsed();
    r
}

fn path_strs(paths: &[PathBuf]) -> JsonValue {
    JsonValue::Array(
        paths
            .iter()
            .map(|p| JsonValue::str(&p.display().to_string()))
            .collect(),
    )
}

/// The units of an export that the protocol has not removed, with their source files.
fn live_units(
    report: &ExportReport,
    removed: &BTreeMap<UnitId, String>,
    src: &Path,
) -> Vec<(UnitId, PathBuf)> {
    report
        .units
        .iter()
        .filter(|u| !removed.contains_key(&u.unit))
        .map(|u| (u.unit, src.join(&u.path)))
        .collect()
}

/// The method a call at provenance `prov` names, for listing an `unreported exception`
/// against the callee's `throws`: the invoke the lifted method holds at that code unit.
fn callee_at(program: &Program<'_>, prov: dexrs_ast::Provenance) -> Option<MethodId> {
    let ir =
        dexrs_lift::lift_method(program, prov.method, &mut dexrs_ir::Fuel::new(1 << 24)).ok()?;
    ir.insts.iter().find_map(|i| match &i.op {
        dexrs_ir::Op::Invoke {
            target: dexrs_ir::InvokeTarget::Method(m),
            ..
        } if i.at == prov.at => Some(*m),
        _ => None,
    })
}

/// Runs the protocol for one set and variant. `originals` holds the set's original
/// classes; `scratch` is a fresh directory for this set and variant, which keeps the final
/// round's classes under `final`.
#[allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "the protocol's steps read best in order, over the inputs a round needs"
)]
pub fn recompile(
    jc: &Javacheck,
    program: &Program<'_>,
    plan: &Plan,
    set: &str,
    variant: &Variant,
    android_jar: &Path,
    originals: &Path,
    scratch: &Path,
) -> SetOutcome {
    let s = program.symbols();
    let flags = dexrs_testkit::fixture_set_flags("java", set, "javac.flags");
    let mut force: BTreeSet<MethodId> = BTreeSet::new();
    let mut erase: BTreeSet<ClassId> = BTreeSet::new();
    let mut qualify: BTreeSet<ClassId> = BTreeSet::new();
    let mut removed: BTreeMap<UnitId, String> = BTreeMap::new();
    let mut codes: BTreeMap<String, usize> = BTreeMap::new();
    let mut unreported = Vec::new();
    let (mut export_time, mut javac_time) = (Duration::ZERO, Duration::ZERO);
    let mut rounds = 0;
    let mut report;
    let mut src;
    // Step 3: rounds 1 to ROUNDS, then one more after forcing every method still in error.
    loop {
        rounds += 1;
        let opts = DecompileOptions {
            force_fallback: force.clone(),
            erase_class: erase.clone(),
            print: dexrs_ast::PrintOptions {
                qualify_all: qualify.clone(),
                ..dexrs_ast::PrintOptions::default()
            },
            ..options()
        };
        src = scratch.join(format!("round{rounds}"));
        let _ = std::fs::remove_dir_all(&src);
        std::fs::create_dir_all(&src).unwrap();
        let t = Instant::now();
        report =
            dexrs_decompile::export(program, plan, &src, &opts, &dexrs_decompile::Hooks::none());
        export_time += t.elapsed();
        assert!(
            report.errors.is_empty(),
            "{set} {}: {:?}",
            variant.name,
            report.errors
        );
        // Step 2, on every export: a syntax error removes its unit as a printer bug.
        let parsed_live = live_units(&report, &removed, &src);
        if parsed_live.is_empty() {
            break;
        }
        let by_path: BTreeMap<String, UnitId> = parsed_live
            .iter()
            .map(|(u, p)| (p.display().to_string(), *u))
            .collect();
        let sources: Vec<PathBuf> = parsed_live.iter().map(|(_, p)| p.clone()).collect();
        let parsed = javacheck(
            jc,
            "parse",
            &JsonValue::object([
                ("sources", path_strs(&sources)),
                (
                    "flags",
                    JsonValue::strs(release_flags(&flags, &report, &removed)),
                ),
                ("classpath", JsonValue::Array(Vec::new())),
            ]),
            &mut javac_time,
        );
        for u in parsed
            .get("units")
            .map(JsonValue::items)
            .unwrap_or_default()
        {
            if u.get("ok").and_then(JsonValue::as_bool) != Some(false) {
                continue;
            }
            let path = u
                .get("source")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            if let Some(&id) = by_path.get(&path) {
                let first = u
                    .get("errors")
                    .map(JsonValue::items)
                    .and_then(|e| e.first())
                    .and_then(|d| d.get("message"))
                    .and_then(JsonValue::as_string)
                    .unwrap_or_default();
                removed.insert(id, format!("syntax error (printer bug): {first}"));
            }
        }
        let live = live_units(&report, &removed, &src);
        if live.is_empty() {
            break;
        }
        let by_path: BTreeMap<String, UnitId> = live
            .iter()
            .map(|(u, p)| (p.display().to_string(), *u))
            .collect();
        let sources: Vec<PathBuf> = live.iter().map(|(_, p)| p.clone()).collect();
        let out = scratch.join(format!("classes{rounds}"));
        let _ = std::fs::remove_dir_all(&out);
        let compiled = javacheck(
            jc,
            "compile",
            &JsonValue::object([
                ("sources", path_strs(&sources)),
                (
                    "flags",
                    JsonValue::strs(release_flags(&flags, &report, &removed)),
                ),
                ("classpath", path_strs(&[android_jar.to_path_buf()])),
                ("output", JsonValue::str(&out.display().to_string())),
            ]),
            &mut javac_time,
        );
        let _ = std::fs::remove_dir_all(&out);
        let errors = diags(&compiled, "diagnostics");
        if errors.is_empty() {
            break;
        }
        // Attribute every error.
        let mut per_unit: BTreeMap<UnitId, BTreeSet<Place>> = BTreeMap::new();
        let mut texts: BTreeMap<UnitId, (SourceMap, Vec<u16>)> = BTreeMap::new();
        let mut unowned = false;
        for d in &errors {
            *codes.entry(d.code.clone()).or_default() += 1;
            let Some(&unit) = d.source.as_ref().and_then(|p| by_path.get(p)) else {
                unowned = true;
                continue;
            };
            let (map, text) = texts.entry(unit).or_insert_with(|| {
                let path = live.iter().find(|(u, _)| *u == unit).unwrap().1.clone();
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                (
                    read_map(&PathBuf::from(format!("{}.map", path.display()))),
                    utf16(&text),
                )
            });
            let p = place(map, text, d.pos);
            if d.code.contains("unreported.exception") {
                let caller = match p {
                    Place::Method(m) => s.method_descriptor(m),
                    _ => "class level".to_owned(),
                };
                // The callee: the call whose provenance the diagnostic falls in.
                let prov = d.pos.and_then(|pos| {
                    let pos = u32::try_from(pos).ok()?;
                    match map.innermost(pos, |id| matches!(id, SpanId::Expr(_)))?.id {
                        SpanId::Expr(prov) => Some(prov),
                        _ => None,
                    }
                });
                let callee = prov.and_then(|p| callee_at(program, p)).map(|c| {
                    let throws: Vec<String> = plan
                        .throws(c)
                        .map(|t| {
                            t.printed
                                .iter()
                                .map(|&x| s.type_desc(x).to_owned())
                                .collect()
                        })
                        .unwrap_or_default();
                    format!("{} throws [{}]", s.method_descriptor(c), throws.join(", "))
                });
                unreported.push((
                    caller,
                    d.message.lines().next().unwrap_or("").to_owned(),
                    callee.unwrap_or_else(|| "no call (a throw statement)".to_owned()),
                ));
            }
            per_unit.entry(unit).or_default().insert(p);
        }
        if rounds > ROUNDS {
            // The round after forcing every method still in error: what still fails is
            // removed.
            for unit in per_unit.keys() {
                removed.insert(*unit, format!("errors remain after round {rounds}"));
            }
            break;
        }
        let mut changed = false;
        for (unit, places) in &per_unit {
            let top = plan.unit(*unit).map(dexrs_idioms::UnitPlan::top);
            // Class-level errors: imports re-export the unit with --qualify-all, a header,
            // annotation or declaration error re-exports its class with --erase-class. One
            // that persists after its remedy stays class-level, and the unit is removed
            // when the rounds end.
            let mut remedied = false;
            for p in places {
                match p {
                    Place::Imports => {
                        if let Some(t) = top {
                            remedied |= qualify.insert(t);
                        }
                    }
                    Place::Declaration(c) => remedied |= erase.insert(*c),
                    Place::Method(_) => {}
                }
            }
            if remedied {
                // No method of a unit re-exported this way is forced in this round.
                changed = true;
                continue;
            }
            for p in places {
                if let Place::Method(m) = p {
                    changed |= force.insert(*m);
                }
            }
        }
        if !changed && !unowned {
            // Nothing left to try: the next round would be this one again.
            for unit in per_unit.keys() {
                removed.insert(*unit, format!("errors remain after round {rounds}"));
            }
            break;
        }
        if !changed {
            // Errors no unit owns (javac reports them without a source): nothing compiles.
            for (unit, _) in live_units(&report, &removed, &src) {
                removed.insert(unit, "errors without a source".to_owned());
            }
            break;
        }
    }
    // Step 4: the final round, against the original classes, until no error.
    let final_classes = scratch.join("final");
    let mut compiled_ids: BTreeSet<UnitId> = BTreeSet::new();
    loop {
        rounds += 1;
        let _ = std::fs::remove_dir_all(&final_classes);
        let live = live_units(&report, &removed, &src);
        if live.is_empty() {
            break;
        }
        let by_path: BTreeMap<String, UnitId> = live
            .iter()
            .map(|(u, p)| (p.display().to_string(), *u))
            .collect();
        let sources: Vec<PathBuf> = live.iter().map(|(_, p)| p.clone()).collect();
        let compiled = javacheck(
            jc,
            "compile",
            &JsonValue::object([
                ("sources", path_strs(&sources)),
                (
                    "flags",
                    JsonValue::strs(release_flags(&flags, &report, &removed)),
                ),
                (
                    "classpath",
                    path_strs(&[originals.to_path_buf(), android_jar.to_path_buf()]),
                ),
                (
                    "output",
                    JsonValue::str(&final_classes.display().to_string()),
                ),
            ]),
            &mut javac_time,
        );
        let errors = diags(&compiled, "diagnostics");
        if errors.is_empty() {
            compiled_ids = live.iter().map(|(u, _)| *u).collect();
            break;
        }
        let mut any = false;
        for d in &errors {
            *codes.entry(d.code.clone()).or_default() += 1;
            if let Some(&u) = d.source.as_ref().and_then(|p| by_path.get(p)) {
                removed
                    .entry(u)
                    .or_insert_with(|| format!("final round: {}", d.code));
                any = true;
            }
        }
        if !any {
            // Errors no unit owns: nothing compiles.
            for (u, _) in &live {
                removed.insert(*u, "final round: errors without a source".to_owned());
            }
        }
    }
    // Step 5: the outcomes.
    let dotted = |c: ClassId| {
        program
            .get_class_by_id(c)
            .map(|d| super::binary(program, d.ty).replace('/', "."))
            .unwrap_or_default()
    };
    let mut methods = Vec::new();
    let mut classes = Vec::new();
    let mut synthesised_ctors = BTreeSet::new();
    for u in &report.units {
        let ok = compiled_ids.contains(&u.unit);
        for c in &u.classes {
            classes.push((c.name.clone(), ok));
            if c.synthesised_constructor {
                synthesised_ctors.insert(c.name.clone());
            }
        }
        for m in &u.methods {
            methods.push(MethodOutcome {
                name: m.name.clone(),
                class: dotted(m.class),
                tier: m.tier,
                forced: force.contains(&m.method),
                in_denominator: m.in_denominator() && m.hidden.is_none(),
                unit_compiled: ok,
            });
        }
    }
    for r in 1..rounds {
        let _ = std::fs::remove_dir_all(scratch.join(format!("round{r}")));
    }
    SetOutcome {
        set: set.to_owned(),
        variant: variant.name,
        methods,
        classes,
        synthesised_ctors,
        tiers: report.tiers,
        removed: removed
            .iter()
            .map(|(u, why)| {
                (
                    plan.unit(*u).map(|x| dotted(x.top())).unwrap_or_default(),
                    why.clone(),
                )
            })
            .collect(),
        codes,
        unreported,
        final_classes,
        compiled_units: compiled_ids
            .iter()
            .filter_map(|u| plan.unit(*u).map(|x| dotted(x.top())))
            .collect(),
        forced: force.iter().map(|m| s.method_descriptor(*m)).collect(),
        rounds,
        export_time,
        javac_time,
        cached: false,
    }
}

/// The inputs every oracle needs: javacheck, `android.jar` and the platform class set.
pub struct Inputs {
    /// javacheck.
    pub jc: &'static Javacheck,
    /// The SDK's `android.jar`.
    pub android_jar: PathBuf,
    /// The platform-matched class set file.
    pub class_set: PathBuf,
}

/// The inputs, `None` (with the reason printed) when a JDK, `android.jar` or the class set
/// is missing.
pub fn inputs(test: &str) -> Option<Inputs> {
    let jc = dexrs_testkit::javacheck_or_skip(test)?;
    super::class_set()?;
    let class_set = dexrs_testkit::platform_class_set_or_skip(test)?.to_path_buf();
    let android_jar = match dexrs_testkit::android_jar() {
        Ok(p) => p,
        Err(e) => {
            println!("skipping {test}: {e}");
            return None;
        }
    };
    Some(Inputs {
        jc,
        android_jar,
        class_set,
    })
}

/// Whether the oracles decompile with the tidy passes of `docs/DECOMPILE.md` §8.1 and the
/// tidy printing (`DecompileOptions::tidy`): `DEXRS_ORACLE_TIDY=0` turns them off, so that
/// a run with them and one without compare the oracles over the same inputs; unset or any
/// other value keeps the default, on.
pub fn tidy() -> bool {
    tidy_from(std::env::var("DEXRS_ORACLE_TIDY").ok().as_deref())
}

/// [`tidy`] for the value `v` of `DEXRS_ORACLE_TIDY`.
pub fn tidy_from(v: Option<&str>) -> bool {
    v.map(str::trim) != Some("0")
}

/// The options every export and plan of the oracles starts from: the defaults, with
/// [`tidy`].
pub fn options() -> DecompileOptions {
    DecompileOptions {
        tidy: tidy(),
        ..DecompileOptions::default()
    }
}

/// How many sets run the protocol at once (`DEXRS_ORACLE_JOBS`, default 4): each holds a
/// program, an export and a javac JVM.
pub fn jobs() -> usize {
    std::env::var("DEXRS_ORACLE_JOBS")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .filter(|&n: &usize| n > 0)
        .unwrap_or(4)
}

/// Runs `f` over `items` on at most [`jobs`] threads; the results in `items`' order.
pub fn parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<R>>> =
        items.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..jobs().min(items.len()) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    let r = f(item);
                    *slots[i].lock().unwrap() = Some(r);
                }
            });
        }
    });
    slots
        .into_iter()
        .map(|s| s.into_inner().unwrap().expect("every item ran"))
        .collect()
}

/// The protocol's results are kept under `target-shared/oracle/<key>`, the key a SHA-256
/// of everything they depend on: every source and manifest of the workspace's crates, the
/// javacheck sources, the Java fixtures and their DEX files, the class set, the JDK and
/// whether the tidy passes run ([`tidy`]).
/// The oracle binaries of one `cargo test` share one protocol run per set and variant;
/// any change to the decompiler makes a new key. `DEXRS_ORACLE_FRESH` set recomputes
/// into the test's scratch directory instead.
fn cache_root(inputs: &Inputs) -> Option<PathBuf> {
    use sha2::{Digest, Sha256};
    if std::env::var_os("DEXRS_ORACLE_FRESH").is_some() {
        return None;
    }
    let root = dexrs_testkit::workspace_root();
    let mut files: Vec<PathBuf> = Vec::new();
    let mut stack = vec![
        root.join("crates"),
        root.join("tools/javacheck/src"),
        root.join("fixtures/src/java"),
    ];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                files.push(p);
            }
        }
    }
    for set in dexrs_testkit::java_fixture_sets() {
        for v in &VARIANTS {
            files.push(dexrs_testkit::fixtures_dir().join(v.dex(&set)));
        }
    }
    files.sort();
    let mut h = Sha256::new();
    h.update(b"dexrs oracle protocol 2\n");
    for f in &files {
        h.update(
            f.strip_prefix(&root)
                .unwrap_or(f)
                .to_string_lossy()
                .as_bytes(),
        );
        h.update(b"\n");
        h.update(std::fs::read(f).unwrap_or_default());
    }
    h.update(inputs.class_set.to_string_lossy().as_bytes());
    h.update(inputs.android_jar.to_string_lossy().as_bytes());
    h.update(inputs.jc.jdk().version.as_bytes());
    h.update(if tidy() {
        &b"\ntidy on\n"[..]
    } else {
        &b"\ntidy off\n"[..]
    });
    let mut key = String::new();
    for b in h.finalize().iter().take(12) {
        use std::fmt::Write as _;
        let _ = write!(key, "{b:02x}");
    }
    let base = root.join("target-shared").join("oracle");
    // Results of other keys are removed after a day.
    if let Ok(rd) = std::fs::read_dir(&base) {
        for e in rd.flatten() {
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > Duration::from_secs(24 * 3600));
            if old && e.file_name() != key.as_str() {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    Some(base.join(key))
}

/// A working directory beside `place` for one computation of it: unique to the process and
/// the call, since tests of one binary run in threads of one process and may compute the
/// same place at the same time (a name by process id alone let one remove the other's).
fn tmp_beside(dir: &Path, name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    dir.join(format!("{name}.tmp{}-{n}", std::process::id()))
}

/// Moves a finished directory into its cache place. When another process or thread got
/// there first, its copy (identical, the protocol being deterministic) wins and `tmp` goes.
fn publish(tmp: &Path, place: &Path) -> PathBuf {
    std::fs::create_dir_all(place.parent().unwrap()).unwrap();
    if std::fs::rename(tmp, place).is_err() {
        let _ = std::fs::remove_dir_all(tmp);
    }
    place.to_path_buf()
}

/// The original classes of `set`: compiled once per cache key, or into `scratch` with
/// `DEXRS_ORACLE_FRESH` set.
pub fn originals(inputs: &Inputs, scratch: &Path, set: &str) -> PathBuf {
    originals_of(inputs, cache_root(inputs).as_deref(), scratch, set)
}

/// The original classes of `set`, compiled once per cache key (or into `scratch`).
fn originals_of(inputs: &Inputs, cache: Option<&Path>, scratch: &Path, set: &str) -> PathBuf {
    let jdk = inputs.jc.jdk();
    let compile = |dir: &Path| {
        std::fs::create_dir_all(dir).unwrap();
        dexrs_testkit::compile_java_fixture(jdk, set, dir)
            .unwrap_or_else(|e| panic!("compile the originals of {set}: {e}"));
    };
    let Some(c) = cache else {
        let dir = scratch.join("orig").join(set);
        compile(&dir);
        return dir;
    };
    let place = c.join("orig").join(set);
    if place.join(".done").exists() {
        return place;
    }
    let tmp = tmp_beside(&c.join("orig"), set);
    let _ = std::fs::remove_dir_all(&tmp);
    compile(&tmp);
    std::fs::write(tmp.join(".done"), b"").unwrap();
    publish(&tmp, &place)
}

/// One set and variant through the protocol, or its cached result.
fn outcome_of(
    inputs: &Inputs,
    cache: Option<&Path>,
    scratch: &Path,
    variant: &Variant,
    set: &str,
    originals: &Path,
) -> SetOutcome {
    let compute = |dir: &Path| {
        std::fs::create_dir_all(dir).unwrap();
        super::with_fixture(
            &variant.dex(set),
            super::class_set(),
            &options(),
            |program, plan| {
                recompile(
                    inputs.jc,
                    program,
                    plan,
                    set,
                    variant,
                    &inputs.android_jar,
                    originals,
                    dir,
                )
            },
        )
    };
    let Some(c) = cache else {
        return compute(&scratch.join(variant.name).join(set));
    };
    let place = c.join(variant.name).join(set);
    if let Some(o) = std::fs::read_to_string(place.join("outcome.json"))
        .ok()
        .and_then(|t| JsonValue::parse(&t).ok())
        .and_then(|j| SetOutcome::from_json(&j, variant.name, &place.join("final")))
    {
        return o;
    }
    let tmp = tmp_beside(&c.join(variant.name), set);
    let _ = std::fs::remove_dir_all(&tmp);
    let o = compute(&tmp);
    std::fs::write(tmp.join("outcome.json"), o.to_json().to_pretty()).unwrap();
    let place = publish(&tmp, &place);
    SetOutcome {
        final_classes: place.join("final"),
        ..o
    }
}

/// Runs the protocol over every Java set and variant, [`jobs`] sets at a time
/// (`DEXRS_ORACLE_SETS=a,b` limits the sets), and calls `per_variant` with each variant's
/// outcomes and the directory of the original classes of each set. Results computed by
/// an earlier oracle binary for the same inputs are reused (see [`cache_root`]).
pub fn run_all(
    inputs: &Inputs,
    scratch: &Path,
    mut per_variant: impl FnMut(&Variant, &[SetOutcome], &BTreeMap<String, PathBuf>),
) {
    let sets = selected_sets();
    let jdk = inputs.jc.jdk();
    let cache = cache_root(inputs);
    println!(
        "javacheck on {} ({}); protocol results in {}; {} sets at a time; tidy {}",
        jdk.version,
        jdk.java.display(),
        cache.as_ref().map_or_else(
            || "the scratch directory".to_owned(),
            |c| c.display().to_string()
        ),
        jobs(),
        if tidy() { "on" } else { "off" }
    );
    let originals: BTreeMap<String, PathBuf> = sets
        .iter()
        .cloned()
        .zip(parallel(&sets, |set| {
            originals_of(inputs, cache.as_deref(), scratch, set)
        }))
        .collect();
    for variant in &VARIANTS {
        let outcomes = parallel(&sets, |set| {
            outcome_of(
                inputs,
                cache.as_deref(),
                scratch,
                variant,
                set,
                &originals[set],
            )
        });
        per_variant(variant, &outcomes, &originals);
    }
}

/// The Java fixture sets, or those `DEXRS_ORACLE_SETS` lists.
pub fn selected_sets() -> Vec<String> {
    let all = dexrs_testkit::java_fixture_sets();
    match std::env::var("DEXRS_ORACLE_SETS") {
        Ok(v) if !v.trim().is_empty() => {
            let wanted: BTreeSet<&str> = v.split(',').map(str::trim).collect();
            all.into_iter()
                .filter(|s| wanted.contains(s.as_str()))
                .collect()
        }
        _ => all,
    }
}

/// A percentage for the reports.
#[allow(
    clippy::cast_precision_loss,
    reason = "counts far below 2^52 print as percentages"
)]
pub fn pct(n: usize, d: usize) -> f64 {
    if d == 0 {
        100.0
    } else {
        n as f64 * 100.0 / d as f64
    }
}
