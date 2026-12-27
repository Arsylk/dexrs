//! The replacement-pipeline tests of `docs/PLUGINS.md` §7 through the stage (§4.4,
//! `docs/DEOBF.md` §11): an in-process `PipelineHost` that decodes every request frame and
//! encodes every response through `dexrs_plugin`'s JSON (`PipelineRequest::parse`,
//! `PipelineResponse::to_json`), checks that each frame is the canonical encoding of what it
//! decodes to and that each response decodes back to itself, and caches its responses for the
//! run by (pipeline, request) as §4.4 asks of every host. The calls are the appended-key
//! decryptors of the `appkey` set (`ak.Use`, `ak.Pipe`), which the built-ins leave alone in the
//! default mode.
//!
//! - every response kind: `keep`, `comment` (a note in the method comment), `fail` (counted
//!   `pipeline-fail`, no replacement), `replace` with `value`, `targetType`, `cleanupArgs` and
//!   `comment` (the call removed, a fold of category `pipeline` whose assumption names the
//!   pipeline and its version, the comment's line);
//! - the ordering rule: exact-id pipelines before predicate ones, each in registration order;
//!   `keep`, `comment` and `fail` pass to the next pipeline; the first `replace` wins and no
//!   later pipeline is asked;
//! - refusal on a type mismatch (`unrepresentable`), the next pipeline then getting its turn;
//! - `cleanupArgs` removing the named array build that nothing else reads, and only that;
//! - an `unknown` operand (a parameter);
//! - the cache, which is the host's (§4.4): the stage sends one request per call (a host
//!   without a cache sees the shared frame once per site), the same requests whatever the host
//!   answers from its cache, and a host warmed with every frame (every call a hit) gives the
//!   same records and output as a cold one, at 1 and at 16 threads, with the same output at
//!   both;
//! - with no pipeline registered, every export of every deobf fixture is byte-identical to the
//!   export without a host; with `script-pipelines=false` the Java is.
//!
//! Without the platform class set the tests say why and pass.

use super::common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use dexrs_container::Artifact;
    use dexrs_decompile::Hooks;
    use dexrs_plugin::{
        FoldKind, JdkFailure, MethodDeobf, PipelineHost, PipelineMatcher, PipelineRequest,
        PipelineResponse, PipelineSpec, WireArray, WireValue,
    };
    use dexrs_testkit::{DeobfSet, DeobfVariant};

    use super::common;

    /// The raw id of the decryptor `ak.Dec.a`, as an exact-id matcher names it.
    const DEC_A: &str = "ak.Dec.a([B)Ljava/lang/String;";

    /// What a pipeline answers: its name and the decoded request give the response.
    type Answer = dyn Fn(&str, &PipelineRequest) -> PipelineResponse + Send + Sync;

    /// The in-process host of `docs/PLUGINS.md` §7.
    struct TestHost {
        specs: Vec<PipelineSpec>,
        answer: Box<Answer>,
        /// Whether the host caches its replies (§4.4 asks it of every host; a test turns it
        /// off to count the stage's own requests).
        cached: bool,
        /// The per-run reply cache, by (pipeline, frame); held while a miss is answered, so
        /// that each distinct frame reaches its pipeline once whatever the thread count.
        cache: Mutex<BTreeMap<(usize, String), Box<str>>>,
        /// Every pipeline invocation (a cache miss, or every call without the cache): the
        /// pipeline's name and the frame, in the order they happened.
        asked: Mutex<Vec<(String, String)>>,
        /// Every `call` of the host, hits included.
        calls: AtomicUsize,
        /// What the host found wrong in a frame (asserted after the run: a panic inside the
        /// stage's workers would be the stage's, not the test's).
        problems: Mutex<Vec<String>>,
    }

    impl TestHost {
        fn new(specs: Vec<PipelineSpec>, answer: Box<Answer>) -> Self {
            Self::warmed(specs, answer, BTreeMap::new())
        }

        /// A host without a cache: every call of the stage reaches a pipeline.
        fn uncached(specs: Vec<PipelineSpec>, answer: Box<Answer>) -> Self {
            Self {
                cached: false,
                ..Self::new(specs, answer)
            }
        }

        /// A caching host whose cache starts as `cache` (another run's, [`Self::cache`]).
        fn warmed(
            specs: Vec<PipelineSpec>,
            answer: Box<Answer>,
            cache: BTreeMap<(usize, String), Box<str>>,
        ) -> Self {
            Self {
                specs,
                answer,
                cached: true,
                cache: Mutex::new(cache),
                asked: Mutex::new(Vec::new()),
                calls: AtomicUsize::new(0),
                problems: Mutex::new(Vec::new()),
            }
        }

        /// The decoded requests of every invocation, with the pipeline asked.
        fn asked(&self) -> Vec<(String, PipelineRequest)> {
            self.asked
                .lock()
                .unwrap()
                .iter()
                .map(|(p, f)| (p.clone(), PipelineRequest::parse(f).unwrap()))
                .collect()
        }

        fn problems(&self) -> Vec<String> {
            self.problems.lock().unwrap().clone()
        }

        /// The reply cache as it stands.
        fn cache(&self) -> BTreeMap<(usize, String), Box<str>> {
            self.cache.lock().unwrap().clone()
        }

        /// The invocations of each (pipeline, frame).
        fn asked_counts(&self) -> BTreeMap<(String, String), usize> {
            let mut out = BTreeMap::new();
            for k in self.asked.lock().unwrap().iter() {
                *out.entry(k.clone()).or_default() += 1;
            }
            out
        }
    }

    impl PipelineHost for TestHost {
        fn pipelines(&self) -> &[PipelineSpec] {
            &self.specs
        }

        fn call(&self, pipeline: usize, frame: &str) -> Result<Box<str>, JdkFailure> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            let mut cache = self.cache.lock().unwrap();
            let key = (pipeline, frame.to_owned());
            if let Some(hit) = cache.get(&key).filter(|_| self.cached) {
                return Ok(hit.clone());
            }
            let problem = |p: String| self.problems.lock().unwrap().push(p);
            let Some(spec) = self.specs.get(pipeline) else {
                problem(format!("pipeline index {pipeline} out of range"));
                return Ok(r#"{"action":"keep"}"#.into());
            };
            let req = match PipelineRequest::parse(frame) {
                Ok(r) => r,
                Err(e) => {
                    problem(format!("a frame does not decode ({e}): {frame}"));
                    return Ok(r#"{"action":"keep"}"#.into());
                }
            };
            if req.frame() != frame {
                problem(format!(
                    "a frame is not the canonical encoding of its request: {frame} vs {}",
                    req.frame()
                ));
            }
            if *req.pipeline != *spec.name {
                problem(format!(
                    "pipeline {} asked with a frame naming {}",
                    spec.name, req.pipeline
                ));
            }
            if !spec.matcher.matches(&req) {
                problem(format!(
                    "pipeline {} asked about a call its matcher does not select: {frame}",
                    spec.name
                ));
            }
            let response = (self.answer)(&spec.name, &req);
            let text = response.to_json().to_json();
            match PipelineResponse::parse(&text) {
                Ok(back) if back == response => {}
                other => problem(format!("{text} decodes to {other:?}")),
            }
            self.asked
                .lock()
                .unwrap()
                .push((spec.name.to_string(), frame.to_owned()));
            let text: Box<str> = text.into();
            if self.cached {
                cache.insert(key, text.clone());
            }
            Ok(text)
        }
    }

    fn spec(name: &str, matcher: PipelineMatcher) -> PipelineSpec {
        PipelineSpec {
            name: name.into(),
            version: "1.0".into(),
            matcher,
        }
    }

    fn exact(id: &str) -> PipelineMatcher {
        PipelineMatcher::Exact(id.into())
    }

    fn replace(value: WireValue) -> PipelineResponse {
        PipelineResponse::Replace {
            value,
            target_type: None,
            cleanup_args: Vec::new(),
            comment: None,
        }
    }

    /// What one export gave.
    struct Run {
        /// The exported Java, by path relative to the output directory.
        java: BTreeMap<String, String>,
        /// Every file, `report.json` without its timings.
        files: BTreeMap<String, Vec<u8>>,
        /// The stage's record of every method that has one, by method descriptor.
        records: BTreeMap<String, MethodDeobf>,
    }

    impl Run {
        /// The printed text of method `name` of class `class` (dotted), comments included.
        fn method(&self, class: &str, name: &str) -> String {
            let rel = format!("{}.java", class.replace('.', "/"));
            let text = self
                .java
                .get(&rel)
                .unwrap_or_else(|| panic!("no {rel} in the export"));
            dexrs_testkit::deobf_method_source(text, name)
                .unwrap_or_else(|| panic!("no method {name} in {rel}:\n{text}"))
                .to_owned()
        }

        /// The method comment printed before method `name` of `class`, empty when none.
        fn comment(&self, class: &str, name: &str) -> String {
            let rel = format!("{}.java", class.replace('.', "/"));
            let text = &self.java[&rel];
            let needle = format!(" {name}(");
            let lines: Vec<&str> = text.lines().collect();
            let Some(at) = lines
                .iter()
                .position(|l| l.starts_with("    ") && l.contains(&needle) && l.ends_with('{'))
            else {
                return String::new();
            };
            let mut out = Vec::new();
            for l in lines[..at].iter().rev() {
                let t = l.trim_start();
                if t.starts_with("/*") || t.starts_with('*') || t.starts_with("//") {
                    out.push(*l);
                } else {
                    break;
                }
            }
            out.reverse();
            out.join("\n")
        }

        /// The record of the method whose descriptor is `desc`.
        fn record(&self, desc: &str) -> &MethodDeobf {
            self.records
                .get(desc)
                .unwrap_or_else(|| panic!("no stage record of {desc}"))
        }
    }

    /// The appkey set's DEX of `variant`.
    fn appkey(variant: DeobfVariant) -> PathBuf {
        DeobfSet::new("appkey").dex(variant)
    }

    /// Exports `dex` in process with the plugin (min-sdk 21 and `extra`), the pipeline host
    /// `host` (none when `None`) and `threads` threads into `out`.
    fn run(
        dex: &Path,
        host: Option<&dyn PipelineHost>,
        extra: &[&str],
        threads: usize,
        out: &Path,
    ) -> Option<Run> {
        let set = common::class_set()?;
        let artifact = Artifact::open(dex).unwrap();
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(set));
        let plugins = common::stage_options(extra);
        let mut opts = common::decompile_options(Some(&plugins));
        opts.threads = threads;
        let mut hooks: Hooks<'_> = common::hooks(&plugins);
        hooks.pipelines = host;
        let plan = dexrs_decompile::plan(&program, &opts, &hooks);
        let _ = std::fs::remove_dir_all(out);
        std::fs::create_dir_all(out).unwrap();
        let report = dexrs_decompile::export(&program, &plan, out, &opts, &hooks);
        assert!(
            report.errors.is_empty(),
            "{}: {:?}",
            dex.display(),
            report.errors
        );
        let defects = common::stage_defects(&report);
        assert!(defects.is_empty(), "{}: {defects:?}", dex.display());
        let s = program.symbols();
        let mut records = BTreeMap::new();
        if let Some(stage) = dexrs_decompile::StageRun::of(&plan) {
            for m in s.method_ids() {
                if let Some(r) = stage.record(m) {
                    records.insert(s.method_descriptor(m), r.clone());
                }
            }
        }
        Some(Run {
            java: common::java_files(out),
            files: common::all_files(out),
            records,
        })
    }

    /// The pipeline folds of a record: (value, assumption).
    fn pipeline_folds(r: &MethodDeobf) -> Vec<(Option<WireValue>, Option<String>)> {
        r.folds_of(FoldKind::Pipeline)
            .map(|f| (f.value.clone(), f.assumption.as_deref().map(str::to_owned)))
            .collect()
    }

    #[test]
    fn every_response_kind_through_the_stage() {
        if common::class_set().is_none() {
            return;
        }
        let host = TestHost::new(
            vec![
                spec("replacer", exact(DEC_A)),
                spec("commenter", PipelineMatcher::Name("b".into())),
                spec(
                    "failer",
                    PipelineMatcher::AllOf(vec![
                        PipelineMatcher::Owner("ak.Dec".into()),
                        PipelineMatcher::Returns("Ljava/lang/String;".into()),
                        PipelineMatcher::Descriptor("([B)Ljava/lang/String;".into()),
                    ]),
                ),
                spec(
                    "keeper",
                    PipelineMatcher::AnyOf(vec![
                        PipelineMatcher::Name("b".into()),
                        PipelineMatcher::Name("cipher".into()),
                    ]),
                ),
            ],
            Box::new(|pipeline, req| match pipeline {
                "replacer" => PipelineResponse::Replace {
                    value: WireValue::string("pipelined secret"),
                    target_type: Some("Ljava/lang/String;".into()),
                    cleanup_args: vec![0],
                    comment: Some(format!("{} replaced", req.short_id).into()),
                },
                "commenter" => PipelineResponse::Comment {
                    comment: "post-xor seen".into(),
                },
                "failer" => PipelineResponse::Fail {
                    message: "no key".into(),
                },
                _ => PipelineResponse::Keep,
            }),
        );
        let scratch = common::Scratch::new("pipeline-kinds");
        let r = run(
            &appkey(DeobfVariant::Debug),
            Some(&host),
            &[],
            2,
            &scratch.join("on"),
        )
        .unwrap();
        assert_eq!(host.problems(), Vec::<String>::new());
        // replace: the call and its blob's build gone, the value printed, the fold recorded
        // with the pipeline as its assumption, the comment and the assumption line printed.
        let secret = r.method("ak.Use", "secret");
        println!(
            "ak.Use.secret:\n{}\n{secret}",
            r.comment("ak.Use", "secret")
        );
        assert!(secret.contains("return \"pipelined secret\";"), "{secret}");
        assert!(!secret.contains("Dec.a("), "{secret}");
        assert!(!secret.contains("new byte[]"), "cleanupArgs: {secret}");
        assert_eq!(
            pipeline_folds(r.record("Lak/Use;->secret()Ljava/lang/String;")),
            [(
                Some(WireValue::string("pipelined secret")),
                Some("pipeline replacer 1.0".to_owned())
            )]
        );
        let comment = r.comment("ak.Use", "secret");
        assert!(comment.contains("pipeline replacer 1.0"), "{comment}");
        assert!(
            comment.contains("replacer: a([B)Ljava/lang/String; replaced"),
            "{comment}"
        );
        // comment, fail and keep: no replacement; the note printed, the failure counted.
        let post = r.method("ak.Use", "postXor");
        assert!(post.contains("return Dec.b("), "{post}");
        let rec = r.record("Lak/Use;->postXor()Ljava/lang/String;");
        assert!(pipeline_folds(rec).is_empty(), "{rec:?}");
        assert_eq!(rec.refusals.get("pipeline-fail"), Some(&1), "{rec:?}");
        assert!(
            rec.notes
                .iter()
                .any(|n| &*n.pipeline == "commenter" && &*n.text == "post-xor seen"),
            "{rec:?}"
        );
        // A method whose only change is a note keeps its lifted IR (`Unchanged`): the note
        // stays in its record and the report, and `docs/DEOBF.md` §12.2 prints a method
        // comment only for a method printed from its cleaned IR. The note of a method the
        // stage changes is printed (`exact-comment` in the ordering test).
        let comment = r.comment("ak.Use", "postXor");
        println!("ak.Use.postXor (a note and a failure, no change): comment {comment:?}");
        // The asking: Dec.a goes to the exact pipeline first and to nothing after its replace;
        // Dec.b to commenter, failer and keeper in that order; Dec.cipher (whose result is read
        // in Dec.a and Dec.b) to keeper alone.
        let asked = host.asked();
        let order_of = |name: &str| -> Vec<String> {
            let mut seen = Vec::new();
            for (p, req) in &asked {
                if &*req.name == name && !seen.contains(p) {
                    seen.push(p.clone());
                }
            }
            seen
        };
        assert_eq!(order_of("a"), ["replacer"]);
        assert_eq!(order_of("b"), ["commenter", "failer", "keeper"]);
        assert_eq!(order_of("cipher"), ["keeper"]);
        let report = String::from_utf8(r.files["report.json"].clone()).unwrap();
        assert!(
            report.contains("\"replacer\""),
            "report.json lists the pipelines"
        );
    }

    /// The pipelines asked about the frame `Use.secret`'s call of `Dec.a` sends (its constant
    /// blob, which `Pipe.again` and `Pipe.blobKept` send too), in the order they were asked.
    fn asked_about_the_constant_blob(host: &TestHost) -> Vec<String> {
        let mut frame: Option<String> = None;
        let mut out = Vec::new();
        for (p, mut q) in host.asked() {
            if &*q.id != DEC_A || matches!(q.raw_args.first(), Some(WireValue::Unknown { .. })) {
                continue;
            }
            q.pipeline = "".into();
            if *frame.get_or_insert_with(|| q.frame()) == q.frame() {
                out.push(p);
            }
        }
        out
    }

    #[test]
    fn exact_ids_go_before_predicates_and_the_first_replace_wins() {
        if common::class_set().is_none() {
            return;
        }
        // Registered: a predicate that replaces, an exact one that keeps, an exact one that
        // comments, a third exact one, a predicate after them that replaces too.
        let make = |third: &'static str| {
            TestHost::new(
                vec![
                    spec("pred-replace", PipelineMatcher::Owner("ak.Dec".into())),
                    spec("exact-keep", exact(DEC_A)),
                    spec("exact-comment", exact(DEC_A)),
                    spec("exact-third", exact(DEC_A)),
                    spec("pred-late", PipelineMatcher::Name("a".into())),
                ],
                Box::new(move |pipeline, _| match pipeline {
                    "pred-replace" => replace(WireValue::string("from the predicate")),
                    "exact-comment" => PipelineResponse::Comment {
                        comment: "exact note".into(),
                    },
                    "exact-third" if third == "replace" => {
                        replace(WireValue::string("from the exact one"))
                    }
                    "pred-late" => replace(WireValue::string("too late")),
                    _ => PipelineResponse::Keep,
                }),
            )
        };
        let scratch = common::Scratch::new("pipeline-order");
        // The third exact pipeline replaces: the exact ones in registration order, the
        // predicates never asked.
        let first = make("replace");
        let r = run(
            &appkey(DeobfVariant::Debug),
            Some(&first),
            &[],
            2,
            &scratch.join("a"),
        )
        .unwrap();
        assert_eq!(first.problems(), Vec::<String>::new());
        let secret = r.method("ak.Use", "secret");
        assert!(secret.contains("\"from the exact one\""), "{secret}");
        assert_eq!(
            asked_about_the_constant_blob(&first),
            ["exact-keep", "exact-comment", "exact-third"]
        );
        assert!(
            r.comment("ak.Use", "secret")
                .contains("exact-comment: exact note"),
            "a comment passes to the next pipeline and stays: {}",
            r.comment("ak.Use", "secret")
        );
        // The third keeps too: then the predicates in registration order, until the first
        // replace; the later predicate is not asked.
        let second = make("keep");
        let r = run(
            &appkey(DeobfVariant::Debug),
            Some(&second),
            &[],
            2,
            &scratch.join("b"),
        )
        .unwrap();
        assert_eq!(second.problems(), Vec::<String>::new());
        let secret = r.method("ak.Use", "secret");
        assert!(secret.contains("\"from the predicate\""), "{secret}");
        assert_eq!(
            asked_about_the_constant_blob(&second),
            ["exact-keep", "exact-comment", "exact-third", "pred-replace"],
            "exact ids in registration order, then the predicates, until the first replace"
        );
    }

    #[test]
    fn a_replacement_of_the_wrong_type_is_refused_and_the_next_pipeline_answers() {
        if common::class_set().is_none() {
            return;
        }
        let host = TestHost::new(
            vec![
                spec("int", exact(DEC_A)),
                spec("bytes", exact(DEC_A)),
                spec("not-object", exact(DEC_A)),
                spec("null", exact(DEC_A)),
            ],
            Box::new(|pipeline, _| match pipeline {
                // An int, a byte[] and a string whose targetType is an int: none assignable to
                // the call's String; then a typed null, which is.
                "int" => replace(WireValue::Int(7)),
                "bytes" => replace(WireValue::Array(WireArray::Byte(vec![1, 2]))),
                "not-object" => PipelineResponse::Replace {
                    value: WireValue::string("x"),
                    target_type: Some("I".into()),
                    cleanup_args: Vec::new(),
                    comment: None,
                },
                _ => replace(WireValue::Null("Ljava/lang/String;".into())),
            }),
        );
        let scratch = common::Scratch::new("pipeline-types");
        let r = run(
            &appkey(DeobfVariant::Debug),
            Some(&host),
            &[],
            2,
            &scratch.join("on"),
        )
        .unwrap();
        assert_eq!(host.problems(), Vec::<String>::new());
        let base = run(
            &appkey(DeobfVariant::Debug),
            None,
            &[],
            2,
            &scratch.join("none"),
        )
        .unwrap();
        let unrepresentable = |r: &Run| {
            r.records
                .get("Lak/Use;->secret()Ljava/lang/String;")
                .and_then(|m| m.refusals.get("unrepresentable").copied())
                .unwrap_or(0)
        };
        let rec = r.record("Lak/Use;->secret()Ljava/lang/String;");
        assert_eq!(
            unrepresentable(&r) - unrepresentable(&base),
            3,
            "the int, the byte[] and the string with targetType I are refused: {rec:?}"
        );
        assert_eq!(
            pipeline_folds(rec),
            [(
                Some(WireValue::Null("Ljava/lang/String;".into())),
                Some("pipeline null 1.0".to_owned())
            )]
        );
        let secret = r.method("ak.Use", "secret");
        assert!(secret.contains("return null;"), "{secret}");
    }

    #[test]
    fn cleanup_args_remove_only_builds_nothing_else_reads() {
        if common::class_set().is_none() {
            return;
        }
        let answer = |cleanup: Vec<u32>| -> Box<Answer> {
            Box::new(move |_, req| {
                if matches!(req.raw_args.first(), Some(WireValue::Unknown { .. })) {
                    PipelineResponse::Keep
                } else {
                    PipelineResponse::Replace {
                        value: WireValue::string("clean"),
                        target_type: None,
                        cleanup_args: cleanup.clone(),
                        comment: None,
                    }
                }
            })
        };
        let scratch = common::Scratch::new("pipeline-cleanup");
        let with = TestHost::new(vec![spec("r", exact(DEC_A))], answer(vec![0]));
        let r = run(
            &appkey(DeobfVariant::Debug),
            Some(&with),
            &[],
            2,
            &scratch.join("with"),
        )
        .unwrap();
        let without = TestHost::new(vec![spec("r", exact(DEC_A))], answer(Vec::new()));
        let rw = run(
            &appkey(DeobfVariant::Debug),
            Some(&without),
            &[],
            2,
            &scratch.join("without"),
        )
        .unwrap();
        for (label, r) in [("with cleanupArgs", &r), ("without cleanupArgs", &rw)] {
            println!(
                "{label}:\n{}\n{}",
                r.method("ak.Use", "secret"),
                r.method("ak.Pipe", "blobKept")
            );
        }
        // Named and read by nothing else: gone. Named but stored after the call: kept.
        let secret = r.method("ak.Use", "secret");
        assert!(
            !secret.contains("new byte[]")
                && !secret.contains("Dec.a(")
                && secret.contains("\"clean\""),
            "{secret}"
        );
        let again = r.method("ak.Pipe", "again");
        assert!(
            !again.contains("new byte[]") && again.contains("\"clean\""),
            "{again}"
        );
        let kept = r.method("ak.Pipe", "blobKept");
        assert!(
            kept.contains("\"clean\"") && !kept.contains("Dec.a("),
            "{kept}"
        );
        assert!(
            kept.contains("new byte[]") && kept.contains("last = "),
            "the build that is stored after the call stays: {kept}"
        );
        let rec = r.record("Lak/Pipe;->blobKept()Ljava/lang/String;");
        assert_eq!(pipeline_folds(rec).len(), 1, "{rec:?}");
        // With the default options the orphan-array sweep removes an unread blob whether or
        // not it is named, so the two exports above agree. With `cleanup-orphan-arrays=false`
        // only the consumed-blob sweep runs, and it removes exactly the builds cleanupArgs
        // named: named and unread, gone; not named, kept; named but read after the call, kept.
        let no_orphans = ["string-decrypt.cleanup-orphan-arrays=false"];
        let with = TestHost::new(vec![spec("r", exact(DEC_A))], answer(vec![0]));
        let r = run(
            &appkey(DeobfVariant::Debug),
            Some(&with),
            &no_orphans,
            2,
            &scratch.join("with-no-orphans"),
        )
        .unwrap();
        let without = TestHost::new(vec![spec("r", exact(DEC_A))], answer(Vec::new()));
        let rw = run(
            &appkey(DeobfVariant::Debug),
            Some(&without),
            &no_orphans,
            2,
            &scratch.join("without-no-orphans"),
        )
        .unwrap();
        assert_eq!(with.problems(), Vec::<String>::new());
        assert_eq!(without.problems(), Vec::<String>::new());
        for (label, r) in [
            ("with cleanupArgs, cleanup-orphan-arrays=false", &r),
            ("without cleanupArgs, cleanup-orphan-arrays=false", &rw),
        ] {
            println!("{label}:\n{}", r.method("ak.Use", "secret"));
        }
        for m in ["secret", "again"] {
            let class = if m == "secret" { "ak.Use" } else { "ak.Pipe" };
            let named = r.method(class, m);
            assert!(
                named.contains("\"clean\"") && !named.contains("new byte[]"),
                "cleanupArgs named the blob: {named}"
            );
            let unnamed = rw.method(class, m);
            assert!(
                unnamed.contains("\"clean\"") && unnamed.contains("new byte[]"),
                "no cleanupArgs and no orphan-array sweep: the blob's build stays: {unnamed}"
            );
        }
        let kept = r.method("ak.Pipe", "blobKept");
        assert!(
            kept.contains("new byte[]") && kept.contains("last = "),
            "named but stored after the call: {kept}"
        );
    }

    #[test]
    fn an_unknown_operand_is_sent_as_unknown_with_its_type() {
        if common::class_set().is_none() {
            return;
        }
        let host = TestHost::new(
            vec![spec("r", exact(DEC_A))],
            Box::new(|_, req| match req.raw_args.first() {
                Some(WireValue::Unknown { .. }) => replace(WireValue::string("from a parameter")),
                _ => PipelineResponse::Keep,
            }),
        );
        let scratch = common::Scratch::new("pipeline-unknown");
        let r = run(
            &appkey(DeobfVariant::Debug),
            Some(&host),
            &[],
            2,
            &scratch.join("on"),
        )
        .unwrap();
        assert_eq!(host.problems(), Vec::<String>::new());
        let unknown: Vec<PipelineRequest> = host
            .asked()
            .into_iter()
            .map(|(_, q)| q)
            .filter(|q| matches!(q.raw_args.first(), Some(WireValue::Unknown { .. })))
            .collect();
        let [q] = &unknown[..] else {
            panic!("one request with an unknown blob: {unknown:?}");
        };
        assert_eq!(
            q.raw_args,
            [WireValue::Unknown {
                ty: "[B".into(),
                receiver: false
            }]
        );
        assert_eq!(
            q.args,
            [None],
            "a declared argument that is not constant is null"
        );
        assert_eq!(q.receiver, None);
        assert_eq!(
            (
                &*q.owner,
                &*q.name,
                &*q.short_id,
                &*q.return_type,
                &*q.target_type
            ),
            (
                "ak.Dec",
                "a",
                "a([B)Ljava/lang/String;",
                "Ljava/lang/String;",
                "Ljava/lang/String;"
            )
        );
        let m = r.method("ak.Pipe", "fromParam");
        assert!(m.contains("return \"from a parameter\";"), "{m}");
        // The constant blobs are sent as their values.
        let known: Vec<PipelineRequest> = host
            .asked()
            .into_iter()
            .map(|(_, q)| q)
            .filter(|q| {
                &*q.name == "a" && !matches!(q.raw_args.first(), Some(WireValue::Unknown { .. }))
            })
            .collect();
        assert!(!known.is_empty());
        for q in &known {
            assert_eq!(q.args.len(), 1);
            assert_eq!(q.args[0].as_ref(), q.raw_args.first(), "{q:?}");
        }
    }

    #[test]
    fn one_pipeline_call_per_distinct_frame_at_1_and_16_threads() {
        if common::class_set().is_none() {
            return;
        }
        let specs = || {
            vec![
                spec("r", exact(DEC_A)),
                spec("c", PipelineMatcher::Owner("ak.Dec".into())),
            ]
        };
        let answer = || -> Box<Answer> {
            Box::new(|pipeline, req| match pipeline {
                "r" if !matches!(req.raw_args.first(), Some(WireValue::Unknown { .. })) => {
                    replace(WireValue::string("cached"))
                }
                _ => PipelineResponse::Comment {
                    comment: format!("{} asked", req.name).into(),
                },
            })
        };
        // The frame Use.secret, Pipe.again and Pipe.blobKept all send to r.
        let shared = |(p, f): &(String, String)| p == "r" && !f.contains("\"unknown\"");
        let scratch = common::Scratch::new("pipeline-cache");
        // Without a cache every call reaches its pipeline: one request per call (§4.4), so
        // the shared frame arrives once from each of its three sites, and the fromParam call
        // (an unknown operand) asks r once.
        let bare = TestHost::uncached(specs(), answer());
        let rb = run(
            &appkey(DeobfVariant::Debug),
            Some(&bare),
            &[],
            1,
            &scratch.join("bare"),
        )
        .unwrap();
        assert_eq!(bare.problems(), Vec::<String>::new());
        let counts = bare.asked_counts();
        let bare_calls = bare.calls.load(Ordering::Relaxed);
        assert_eq!(bare_calls, counts.values().sum::<usize>());
        let per_site: Vec<usize> = counts
            .iter()
            .filter(|(k, _)| shared(k))
            .map(|(_, n)| *n)
            .collect();
        assert_eq!(
            per_site,
            [3],
            "one request per call: the shared frame from its three sites: {counts:?}"
        );
        let unknown: usize = counts
            .iter()
            .filter(|((p, f), _)| p == "r" && f.contains("\"unknown\""))
            .map(|(_, n)| *n)
            .sum();
        assert_eq!(unknown, 1, "{counts:?}");
        // Dec.a and Dec.b both call cipher("AES/ECB/PKCS5Padding"): c sees that frame twice.
        let cipher: Vec<usize> = counts
            .iter()
            .filter(|((p, f), _)| p == "c" && f.contains("\"name\":\"cipher\""))
            .map(|(_, n)| *n)
            .collect();
        assert_eq!(cipher, [2], "{counts:?}");
        println!("without a cache: {bare_calls} host calls: {counts:?}");
        let mut outputs = Vec::new();
        for threads in [1, 16] {
            let host = TestHost::new(specs(), answer());
            let r = run(
                &appkey(DeobfVariant::Debug),
                Some(&host),
                &[],
                threads,
                &scratch.join(format!("t{threads}")),
            )
            .unwrap();
            assert_eq!(host.problems(), Vec::<String>::new());
            let asked = host.asked.lock().unwrap().clone();
            let calls = host.calls.load(Ordering::Relaxed);
            let same = asked.iter().filter(|k| shared(k)).count();
            assert_eq!(same, 1, "{threads} threads: {asked:?}");
            assert!(
                calls >= asked.len() + 2,
                "{threads} threads: {calls} calls of the host for {} frames: the two later sites of the shared frame hit the cache",
                asked.len()
            );
            // The stage's requests do not depend on which the host answers from its cache.
            assert_eq!(
                calls, bare_calls,
                "{threads} threads: the stage sent other requests to a caching host"
            );
            assert!(
                r.files == rb.files && r.records == rb.records,
                "{threads} threads: the cache changed the output"
            );
            // Warmed with every frame of that run, the host answers every call from its
            // cache: the same requests, records and files (a hit charges the fuel the miss
            // charged, so no outcome moves).
            let warm = TestHost::warmed(specs(), answer(), host.cache());
            let rw = run(
                &appkey(DeobfVariant::Debug),
                Some(&warm),
                &[],
                threads,
                &scratch.join(format!("w{threads}")),
            )
            .unwrap();
            assert_eq!(warm.problems(), Vec::<String>::new());
            assert!(
                warm.asked.lock().unwrap().is_empty(),
                "{threads} threads: a frame missed a cache warmed with every frame of the same run: {:?}",
                warm.asked.lock().unwrap()
            );
            assert_eq!(warm.calls.load(Ordering::Relaxed), calls);
            assert_eq!(
                rw.records, r.records,
                "{threads} threads: a warmed cache changed the stage's records"
            );
            assert!(
                rw.files == r.files,
                "{threads} threads: a warmed cache changed the export"
            );
            println!(
                "{threads} threads: {calls} host calls, {} pipeline invocations, {} warmed",
                asked.len(),
                warm.calls.load(Ordering::Relaxed)
            );
            let mut sorted = asked.clone();
            sorted.sort();
            outputs.push((r.files, sorted));
        }
        let (a, b) = (&outputs[0], &outputs[1]);
        assert_eq!(a.1, b.1, "the same frames at 1 and 16 threads");
        let differ: Vec<&String> =
            a.0.keys()
                .chain(b.0.keys())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .filter(|k| a.0.get(*k) != b.0.get(*k))
                .collect();
        assert!(differ.is_empty(), "1 and 16 threads differ in {differ:?}");
    }

    #[test]
    fn no_pipeline_registered_leaves_every_export_byte_identical() {
        if common::class_set().is_none() {
            return;
        }
        let empty = TestHost::new(Vec::new(), Box::new(|_, _| PipelineResponse::Keep));
        let scratch = common::Scratch::new("pipeline-none");
        let mut files = 0usize;
        for (set, variant, dex) in common::variants() {
            let label = format!("{}{}", set.name(), variant.suffix());
            let none = run(&dex, None, &[], 2, &scratch.join(format!("{label}-none"))).unwrap();
            let some = run(
                &dex,
                Some(&empty),
                &[],
                2,
                &scratch.join(format!("{label}-empty")),
            )
            .unwrap();
            let differ: Vec<&String> = none
                .files
                .keys()
                .chain(some.files.keys())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .filter(|k| none.files.get(*k) != some.files.get(*k))
                .collect();
            assert!(
                differ.is_empty(),
                "{label}: an empty host changes the export in {differ:?}"
            );
            files += none.files.len();
        }
        assert_eq!(empty.calls.load(Ordering::Relaxed), 0);
        // script-pipelines off with a pipeline registered: nothing asked, the Java as without
        // a host (report.json lists the registered pipeline).
        let host = TestHost::new(
            vec![spec("r", exact(DEC_A))],
            Box::new(|_, _| replace(WireValue::string("never"))),
        );
        let off = ["string-decrypt.script-pipelines=false"];
        let dex = appkey(DeobfVariant::Debug);
        let none = run(&dex, None, &off, 2, &scratch.join("off-none")).unwrap();
        let some = run(&dex, Some(&host), &off, 2, &scratch.join("off-host")).unwrap();
        assert_eq!(host.calls.load(Ordering::Relaxed), 0);
        assert!(
            none.java == some.java,
            "script-pipelines=false asks nothing"
        );
        println!("no pipeline registered: {files} files identical");
    }
}
