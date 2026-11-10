//! The hook tests of `docs/PLUGINS.md` §7 that need no driver: what [`HookSet`] collects from
//! the enabled plugins, in id order, and what it refuses (a second IR stage, name provider or
//! local name provider; a pass named like a built-in row, `legalise` or another plugin pass;
//! a plugin added twice), with [`HookSet::finish`] returning the first refusal. Also the hook
//! traits as objects: a test stage, providers, a JVM helper and an in-process pipeline host
//! that encodes and decodes every frame through the crate's JSON encodings.

// Tests assert on values they built themselves; unwrap, indexing and panic are the intended
// failure mode.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::Mutex;

use dexrs_ast::{LocalDecl, UnitAst};
use dexrs_idioms::{COMMON_ORDER, JAVA_ORDER, LEGALISE, Pass, UnitFacts};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassId, FieldId, MethodId, Program, TypeId};
use dexrs_plugin::json::JsonValue;
use dexrs_plugin::{
    Accessor, ClassScan, HookError, HookKind, HookSet, Hooks, IrStage, JdkFailure, JdkIdentity,
    JdkOracle, JdkReply, JdkRequest, LocalNameProvider, MethodDeobf, NameProvider, NameView,
    OptionKind, OptionSpec, PassScope, PipelineHost, PipelineMatcher, PipelineRequest,
    PipelineResponse, PipelineSpec, Plugin, PluginOptions, PluginValue, StageCx, StageFacts,
    StageMethod, StageOutcome, StageReport, WireValue,
};

/// A test-only idiom pass with a chosen name.
struct NamedPass(&'static str);

impl Pass for NamedPass {
    fn name(&self) -> &'static str {
        self.0
    }
    fn run(&self, _: &mut UnitAst, _: &UnitFacts<'_>, _: &mut Fuel) -> bool {
        false
    }
}

static BODY_PASS: NamedPass = NamedPass("test body pass");
static CLASS_PASS: NamedPass = NamedPass("test class pass");
static ANOTHER_PASS: NamedPass = NamedPass("another pass");
static KNOWN_ROW: NamedPass = NamedPass("string concat");
static RECORDS_ROW: NamedPass = NamedPass("records");
static LEGALISE_PASS: NamedPass = NamedPass(LEGALISE);

type Offered = [(&'static NamedPass, PassScope); 1];
static CLASS_PASSES: Offered = [(&CLASS_PASS, PassScope::Class)];
static BODY_PASSES: Offered = [(&BODY_PASS, PassScope::Body)];
static ANOTHER_BODY: Offered = [(&ANOTHER_PASS, PassScope::Body)];
static ANOTHER_CLASS: Offered = [(&ANOTHER_PASS, PassScope::Class)];

/// A test-only stage that changes nothing.
struct NoopStage;

struct NoFacts;

impl StageFacts for NoFacts {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl IrStage for NoopStage {
    fn scan(&self, _: &Program<'_>, _: ClassId, _: &StageCx<'_>, _: &mut Fuel) -> ClassScan {
        ClassScan(Box::new(()))
    }
    fn merge(
        &self,
        _: &Program<'_>,
        _: Vec<ClassScan>,
        _: &StageCx<'_>,
        _: &mut Fuel,
    ) -> Box<dyn StageFacts> {
        Box::new(NoFacts)
    }
    fn clean(
        &self,
        _: &Program<'_>,
        _: &dyn StageFacts,
        _: &MethodIr,
        _: &StageCx<'_>,
        _: &mut Fuel,
    ) -> StageOutcome {
        StageOutcome::Unchanged {
            record: MethodDeobf::default(),
        }
    }
    fn notes(&self, _: &MethodDeobf, _: &PluginOptions) -> Vec<Box<str>> {
        Vec::new()
    }
    fn report(
        &self,
        _: &Program<'_>,
        _: &dyn StageFacts,
        _: &[(MethodId, StageMethod<'_>)],
        _: &StageCx<'_>,
    ) -> StageReport {
        StageReport::new()
    }
}

/// Test-only providers that propose nothing.
struct NoNames;

impl NameProvider for NoNames {
    fn class_base(&self, _: &Program<'_>, _: TypeId) -> Option<Box<str>> {
        None
    }
    fn field_base(&self, _: &Program<'_>, _: &dyn NameView, _: FieldId) -> Option<Box<str>> {
        None
    }
    fn accessor(&self, _: &Program<'_>, _: MethodId, _: &MethodIr) -> Option<Accessor> {
        None
    }
}

impl LocalNameProvider for NoNames {
    fn propose(
        &self,
        _: &Program<'_>,
        _: &dyn NameView,
        _: &MethodIr,
        _: &LocalDecl,
    ) -> Option<Box<str>> {
        None
    }
}

static STAGE: NoopStage = NoopStage;
static NAMES: NoNames = NoNames;

/// Which hooks a test plugin offers.
#[derive(Clone, Copy, Default)]
struct Offers {
    stage: bool,
    names: bool,
    locals: bool,
    number: bool,
    passes: &'static [(&'static NamedPass, PassScope)],
}

/// A test plugin offering `offers`, unless its `active` option is false.
struct TestPlugin {
    id: &'static str,
    offers: Offers,
}

static OPTIONS: [OptionSpec; 1] = [OptionSpec {
    name: "active",
    kind: OptionKind::Bool,
    default: PluginValue::Bool(true),
    doc: "whether the plugin offers its hooks",
}];

impl Plugin for TestPlugin {
    fn id(&self) -> &'static str {
        self.id
    }
    fn version(&self) -> &'static str {
        "0.0.1"
    }
    fn options(&self) -> &'static [OptionSpec] {
        &OPTIONS
    }
    fn hooks<'h>(&'h self, opts: &PluginOptions, hooks: &mut HookSet<'h>) {
        if opts.bool(self.id, "active") != Some(true) {
            return;
        }
        let o = self.offers;
        if o.stage {
            hooks.stage(&STAGE);
        }
        if o.names {
            hooks.names(&NAMES);
        }
        if o.locals {
            hooks.locals(&NAMES);
        }
        hooks.number_duplicates(o.number);
        for (pass, scope) in o.passes {
            hooks.pass(*pass, *scope);
        }
    }
}

fn plugin(id: &'static str, offers: Offers) -> TestPlugin {
    TestPlugin { id, offers }
}

/// The hooks of `plugins`, every one enabled, with `settings` applied.
fn collect<'h>(plugins: &[&'h dyn Plugin], settings: &[&str]) -> Result<Hooks<'h>, HookError> {
    let ids: Vec<&str> = plugins.iter().map(|p| p.id()).collect();
    let opts = PluginOptions::resolve(plugins, &ids, settings).unwrap();
    HookSet::collect(plugins, &opts)
}

/// The hooks travel to the driver's worker threads with the plan.
#[test]
fn hooks_and_options_are_shared_across_threads() {
    fn shared<T: Send + Sync>() {}
    shared::<Hooks<'static>>();
    shared::<PluginOptions>();
    shared::<MethodDeobf>();
    shared::<StageReport>();
    shared::<JdkFailure>();
}

#[test]
fn hooks_none_is_empty() {
    let none = Hooks::none();
    assert!(none.is_none());
    assert!(none.plugins.is_empty() && none.passes.is_empty());
    assert!(none.stage.is_none() && none.names.is_none() && none.locals.is_none());
    assert!(!none.number_duplicates && none.pipelines.is_none() && none.jdk.is_none());
    assert!(Hooks::default().is_none());
    let empty = HookSet::new().finish().unwrap();
    assert!(empty.is_none());
}

#[test]
fn the_set_collects_every_offer_in_id_order() {
    let naming = plugin(
        "naming",
        Offers {
            names: true,
            locals: true,
            number: true,
            passes: &CLASS_PASSES,
            ..Offers::default()
        },
    );
    let deobf = plugin(
        "deobf",
        Offers {
            stage: true,
            passes: &BODY_PASSES,
            ..Offers::default()
        },
    );
    // Given out of id order; the hooks list the plugins in id order and the passes by name.
    let hooks = collect(&[&naming, &deobf], &[]).unwrap();
    assert_eq!(hooks.plugins, [("deobf", "0.0.1"), ("naming", "0.0.1")]);
    assert!(hooks.stage.is_some() && hooks.names.is_some() && hooks.locals.is_some());
    assert!(hooks.number_duplicates);
    let passes: Vec<(&str, PassScope)> = hooks.passes.iter().map(|(p, s)| (p.name(), *s)).collect();
    assert_eq!(
        passes,
        [
            ("test body pass", PassScope::Body),
            ("test class pass", PassScope::Class)
        ]
    );
    assert!(!hooks.is_none());
    // The binary sets the helper and the pipeline host on the finished hooks.
    let mut hooks = hooks;
    let helper = FakeHelper::default();
    let host = EchoHost::new();
    hooks.jdk = Some(&helper);
    hooks.pipelines = Some(&host);
    let shown = format!("{hooks:?}");
    assert!(
        shown.contains("deobf") && shown.contains("test body pass"),
        "{shown}"
    );
}

#[test]
fn a_plugin_that_is_not_enabled_offers_nothing() {
    let deobf = plugin(
        "deobf",
        Offers {
            stage: true,
            ..Offers::default()
        },
    );
    let naming = plugin(
        "naming",
        Offers {
            stage: true,
            ..Offers::default()
        },
    );
    let all: [&dyn Plugin; 2] = [&deobf, &naming];
    let opts = PluginOptions::resolve(&all, &["naming"], &[]).unwrap();
    let hooks = HookSet::collect(&all, &opts).unwrap();
    assert_eq!(hooks.plugins, [("naming", "0.0.1")]);
    assert!(hooks.stage.is_some());
    // Enabled but told by its options to offer nothing: listed, no hooks.
    let opts = PluginOptions::resolve(&all, &["naming"], &["naming.active=false"]).unwrap();
    let hooks = HookSet::collect(&all, &opts).unwrap();
    assert_eq!(hooks.plugins, [("naming", "0.0.1")]);
    assert!(hooks.stage.is_none());
    // Nothing enabled: the empty set.
    let hooks = HookSet::collect(&all, &PluginOptions::new()).unwrap();
    assert!(hooks.is_none());
}

#[test]
fn a_second_stage_or_provider_is_refused() {
    for (kind, offers) in [
        (
            HookKind::Stage,
            Offers {
                stage: true,
                ..Offers::default()
            },
        ),
        (
            HookKind::Names,
            Offers {
                names: true,
                ..Offers::default()
            },
        ),
        (
            HookKind::Locals,
            Offers {
                locals: true,
                ..Offers::default()
            },
        ),
    ] {
        let a = plugin("alpha", offers);
        let b = plugin("beta", offers);
        let err = collect(&[&b, &a], &[]).unwrap_err();
        assert_eq!(
            err,
            HookError::SecondOffer {
                kind,
                first: "alpha",
                second: "beta"
            }
        );
        assert_eq!(
            err.to_string(),
            format!(
                "plugin `alpha` and plugin `beta` both offer {}; enable only one of them",
                kind.name()
            )
        );
        // With one of the two told to offer nothing, the run is accepted.
        assert!(collect(&[&a, &b], &["beta.active=false"]).is_ok());
    }
}

#[test]
fn a_pass_named_like_a_known_row_is_refused() {
    for pass in [&KNOWN_ROW, &RECORDS_ROW, &LEGALISE_PASS] {
        assert!(
            COMMON_ORDER.contains(&pass.0) || JAVA_ORDER.contains(&pass.0) || pass.0 == LEGALISE
        );
        let p = plugin(
            "alpha",
            Offers {
                passes: Box::leak(Box::new([(pass, PassScope::Body)])),
                ..Offers::default()
            },
        );
        let err = collect(&[&p], &[]).unwrap_err();
        assert_eq!(
            err,
            HookError::PassNameTaken {
                plugin: "alpha",
                pass: pass.0
            }
        );
        assert!(err.to_string().contains("the name of a built-in pass"));
    }
    // Two plugin passes with one name.
    let a = plugin(
        "alpha",
        Offers {
            passes: &ANOTHER_BODY,
            ..Offers::default()
        },
    );
    let b = plugin(
        "beta",
        Offers {
            passes: &ANOTHER_CLASS,
            ..Offers::default()
        },
    );
    assert_eq!(
        collect(&[&a, &b], &[]).unwrap_err(),
        HookError::DuplicatePass {
            plugin: "beta",
            pass: "another pass"
        }
    );
}

#[test]
fn finish_returns_the_first_refusal() {
    let mut set = HookSet::new();
    set.stage(&STAGE);
    set.pass(&KNOWN_ROW, PassScope::Body);
    set.stage(&STAGE);
    set.names(&NAMES);
    set.names(&NAMES);
    let err = set.finish().unwrap_err();
    assert_eq!(
        err,
        HookError::PassNameTaken {
            plugin: "",
            pass: "string concat"
        }
    );
    assert!(
        err.to_string()
            .starts_with("a caller outside any plugin offers")
    );
    // A plugin added twice.
    let a = plugin("alpha", Offers::default());
    let opts = PluginOptions::resolve(&[&a], &["alpha"], &[]).unwrap();
    let mut set = HookSet::new();
    set.add_plugin(&a, &opts);
    set.add_plugin(&a, &opts);
    assert_eq!(
        set.finish().unwrap_err(),
        HookError::DuplicatePlugin { id: "alpha" }
    );
}

#[test]
fn numbering_is_on_when_any_plugin_asks() {
    let quiet = plugin("alpha", Offers::default());
    let loud = plugin(
        "beta",
        Offers {
            number: true,
            ..Offers::default()
        },
    );
    assert!(collect(&[&quiet, &loud], &[]).unwrap().number_duplicates);
    assert!(!collect(&[&quiet], &[]).unwrap().number_duplicates);
    let mut set = HookSet::new();
    set.number_duplicates(true);
    set.number_duplicates(false);
    assert!(set.finish().unwrap().number_duplicates);
}

/// A JVM helper that answers every request with `void` and counts the calls.
#[derive(Default)]
struct FakeHelper {
    calls: Mutex<u32>,
}

static IDENTITY: std::sync::LazyLock<JdkIdentity> = std::sync::LazyLock::new(|| JdkIdentity {
    vendor: "test".into(),
    version: "17".into(),
});

impl JdkOracle for FakeHelper {
    fn identity(&self) -> &JdkIdentity {
        &IDENTITY
    }
    fn call(&self, req: &JdkRequest) -> Result<JdkReply, JdkFailure> {
        *self.calls.lock().unwrap() += 1;
        // A request survives its own encoding.
        let back = JdkRequest::parse(&req.to_json().to_json()).unwrap();
        assert_eq!(&back, req);
        if req.member.name.as_ref() == "fail" {
            return Err(JdkFailure::new("the helper crashed"));
        }
        Ok(JdkReply::Void)
    }
}

/// An in-process pipeline host: one predicate pipeline that replaces every call whose first
/// declared argument is a constant string by that string reversed, with every frame encoded
/// and decoded through the crate's encodings, and a cache of one answer per distinct
/// (pipeline, frame), as `docs/PLUGINS.md` §4.4 asks of every host: the pipeline runs once per
/// distinct frame, `misses` counting its runs.
struct EchoHost {
    specs: Vec<PipelineSpec>,
    answers: Mutex<BTreeMap<(usize, String), Box<str>>>,
    misses: Mutex<u32>,
}

impl EchoHost {
    fn new() -> Self {
        Self {
            specs: vec![PipelineSpec {
                name: "reverse".into(),
                version: "1".into(),
                matcher: PipelineMatcher::Returns("Ljava/lang/String;".into()),
            }],
            answers: Mutex::new(BTreeMap::new()),
            misses: Mutex::new(0),
        }
    }

    /// The pipeline itself, run on a miss.
    fn run(&self, pipeline: usize, frame: &str) -> Result<Box<str>, JdkFailure> {
        *self.misses.lock().unwrap() += 1;
        let req = PipelineRequest::parse(frame).map_err(|e| JdkFailure::new(e.to_string()))?;
        let response = match req.args.first() {
            Some(Some(WireValue::String(units))) => PipelineResponse::Replace {
                value: WireValue::String(units.iter().rev().copied().collect()),
                target_type: None,
                cleanup_args: vec![0],
                comment: Some(format!("reversed by {}", self.specs[pipeline].name).into()),
            },
            _ => PipelineResponse::Keep,
        };
        Ok(response.to_json().to_json().into())
    }
}

impl PipelineHost for EchoHost {
    fn pipelines(&self) -> &[PipelineSpec] {
        &self.specs
    }
    fn call(&self, pipeline: usize, frame: &str) -> Result<Box<str>, JdkFailure> {
        let key = (pipeline, frame.to_owned());
        if let Some(answer) = self.answers.lock().unwrap().get(&key) {
            return Ok(answer.clone());
        }
        // A transport failure is not an answer, so it is not kept.
        let answer = self.run(pipeline, frame)?;
        self.answers.lock().unwrap().insert(key, answer.clone());
        Ok(answer)
    }
}

#[test]
fn hook_objects_speak_through_the_encodings() {
    let helper = FakeHelper::default();
    let oracle: &dyn JdkOracle = &helper;
    let req = JdkRequest {
        member: dexrs_plugin::MemberRef::new("Ljava/lang/StrictMath;", "fail", "()V"),
        receiver: None,
        args: vec![],
    };
    assert_eq!(
        oracle.call(&req).unwrap_err(),
        JdkFailure::new("the helper crashed")
    );
    assert_eq!(oracle.identity().to_string(), "test 17");
    assert_eq!(*helper.calls.lock().unwrap(), 1);

    let echo = EchoHost::new();
    let host: &dyn PipelineHost = &echo;
    let mut r = PipelineRequest::for_call(
        "Lda/ba/aa/fa;",
        "s",
        "(Ljava/lang/String;)Ljava/lang/String;",
        "Ljava/lang/String;",
        None,
        vec![Some(WireValue::string("olleh"))],
        vec![WireValue::string("olleh")],
    )
    .unwrap();
    let (i, spec) = host
        .pipelines()
        .iter()
        .enumerate()
        .find(|(_, s)| s.matcher.matches(&r))
        .unwrap();
    r.pipeline = spec.name.clone();
    let replaced = host.call(i, &r.frame()).unwrap();
    let answer = PipelineResponse::parse(&replaced).unwrap();
    assert_eq!(
        answer,
        PipelineResponse::Replace {
            value: WireValue::string("hello"),
            target_type: None,
            cleanup_args: vec![0],
            comment: Some("reversed by reverse".into()),
        }
    );
    // The same frame again: the cached answer, without running the pipeline.
    assert_eq!(host.call(i, &r.frame()).unwrap(), replaced);
    assert_eq!(*echo.misses.lock().unwrap(), 1);
    // An unknown operand: the pipeline keeps the call.
    r.args = vec![None];
    r.raw_args = vec![WireValue::Unknown {
        ty: "Ljava/lang/String;".into(),
        receiver: false,
    }];
    let answer = PipelineResponse::parse(&host.call(i, &r.frame()).unwrap()).unwrap();
    assert_eq!(answer, PipelineResponse::Keep);
    assert_eq!(
        host.call(i, &r.frame()).unwrap().as_ref(),
        r#"{"action":"keep"}"#
    );
    // One run per distinct frame, however often each was sent.
    assert_eq!(*echo.misses.lock().unwrap(), 2);
    assert_eq!(echo.answers.lock().unwrap().len(), 2);
    // A malformed frame is a transport failure, and failures are not kept.
    assert!(host.call(i, "{").is_err());
    assert!(host.call(i, "{").is_err());
    assert_eq!(*echo.misses.lock().unwrap(), 4);
    assert_eq!(echo.answers.lock().unwrap().len(), 2);
    let frame: JsonValue = JsonValue::parse(&r.frame()).unwrap();
    assert_eq!(
        frame.get("rawArgs").unwrap().items()[0].get("t"),
        Some(&JsonValue::str("unknown"))
    );
}
