//! End-to-end integration tests for Phase 5 Stage D1 `dexrs-decompile` seams:
//! - Default Java & Kotlin output byte-identical (zero impact when unused)
//! - User class, field, method, param, and local renames (Java & Kotlin), override-group
//!   closure, framework/<init> refusal, cross-unit references, and `UserRenames::from_descriptors`
//! - `replan_aliases` produces identical aliases & `NameEnv` to full `plan` with ZERO `IrStage::scan`
//!   calls
//! - `UserComments` (class, field, method, Kotlin property, statement offset, folded offset
//!   fallback, multiline/bidi sanitization) render cleanly and pass `VerifyMode::Enforce`
//! - `local_nav: true` records accurate UTF-16 spans without altering `NavSpans`
//! - `plan_file_paths`, `can_merge_kotlin_group`, and `assemble_kotlin_group` match `export`

use super::common;

#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test assertions"
)]
mod tests {
    use std::any::Any;
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use dexrs_ast::{GroupId, KFlags, Modality, SourceMap, UserComments};
    use dexrs_decompile::{
        DecompileOptions, FileKey, Hooks, KotlinGroupMember, KotlinUnitOutput, OutputTarget,
        UserRenames, VerifyMode, assemble_kotlin_group, can_merge_kotlin_group, decompile_unit,
        export, is_valid_user_identifier, kotlin_facade_simple, kotlin_file_stem, plan,
        plan_file_paths, replan_aliases,
    };
    use dexrs_idioms::UnitId;
    use dexrs_ir::Fuel;
    use dexrs_model::{ClassId, CodeUnit, MethodId, Program};
    use dexrs_plugin::{
        ClassScan, IrStage, MethodDeobf, StageCx, StageFacts, StageMethod, StageOutcome,
        StageReport,
    };

    use super::common;

    fn utf16_slice(text: &str, start: u32, end: u32) -> String {
        let units: Vec<u16> = text.encode_utf16().collect();
        let s = start as usize;
        let e = end as usize;
        assert!(
            s < e && e <= units.len(),
            "invalid UTF-16 range [{s}, {e}) in text of {} UTF-16 units",
            units.len()
        );
        String::from_utf16(&units[s..e]).expect("valid UTF-16")
    }

    #[test]
    fn default_options_java_and_kotlin_are_byte_identical_with_local_nav_off_vs_on() {
        for (fixture, target) in [
            ("java-invoke.dex", OutputTarget::Java),
            ("kotlin-basics.dex", OutputTarget::Kotlin),
        ] {
            let path = dexrs_testkit::fixtures_dir().join(fixture);
            let art = common::open(&path);
            let entries = common::entries(&art);
            let program = common::program(&entries, Some(common::embedded()));

            let opts_off = DecompileOptions {
                target,
                nav: true,
                local_nav: false,
                user_renames: None,
                user_comments: None,
                ..DecompileOptions::default()
            };
            let opts_on = DecompileOptions {
                local_nav: true,
                ..opts_off.clone()
            };
            let p_off = plan(&program, &opts_off, &Hooks::none());
            let p_on = plan(&program, &opts_on, &Hooks::none());

            let mut total_local_spans = 0usize;
            for uid in p_off.unit_ids() {
                let u_off = decompile_unit(&program, &p_off, uid, &opts_off, &Hooks::none())
                    .expect("decompile off");
                let u_on = decompile_unit(&program, &p_on, uid, &opts_on, &Hooks::none())
                    .expect("decompile on");

                assert!(
                    u_off.local_nav.is_none(),
                    "{fixture}: default local_nav must be None"
                );
                assert_eq!(
                    u_on.text, u_off.text,
                    "{fixture}: local_nav must not alter text"
                );
                assert_eq!(
                    u_on.source_map, u_off.source_map,
                    "{fixture}: local_nav must not alter SourceMap"
                );
                assert_eq!(
                    u_on.nav, u_off.nav,
                    "{fixture}: local_nav must not alter NavSpans"
                );

                let lnav = u_on
                    .local_nav
                    .as_ref()
                    .expect("local_nav=true must return Some");
                total_local_spans += lnav.len();
                for sp in lnav {
                    let slice = utf16_slice(&u_on.text, sp.start, sp.end);
                    assert!(
                        !slice.is_empty() && !slice.contains('\n'),
                        "{fixture}: bad LocalNavSpan slice {slice:?}"
                    );
                }
            }
            assert!(
                total_local_spans > 0,
                "{fixture}: expected at least one LocalNavSpan"
            );
        }
    }

    #[test]
    fn java_user_renames_classes_fields_methods_override_groups_params_and_locals() {
        let path = dexrs_testkit::fixtures_dir().join("java-invoke.dex");
        let art = common::open(&path);
        let entries = common::entries(&art);
        let program = common::program(&entries, Some(common::embedded()));
        let s = program.symbols();

        let base_opts = DecompileOptions {
            local_nav: true,
            ..DecompileOptions::default()
        };
        let base_plan = plan(&program, &base_opts, &Hooks::none());

        // Inspect Invoke & its nested Base/Sub classes and methods.
        let invoke_ty = s.lookup_type("Lfx/java/invoke/Invoke;").unwrap();
        let base_ty = s.lookup_type("Lfx/java/invoke/Invoke$Base;").unwrap();
        let invoke_cid = program.class_id(invoke_ty).unwrap();
        let base_cid = program.class_id(base_ty).unwrap();
        let invoke_uid = base_plan.unit_of(invoke_cid).unwrap();

        // Find a virtual method overridden in a subclass of Base, plus a constructor, plus a field.
        let mut override_method: Option<MethodId> = None;
        let mut override_sub_method: Option<MethodId> = None;
        let mut ctor_method: Option<MethodId> = None;
        for c in program.classes() {
            for m in &c.methods {
                let name = s
                    .get_method(m.id)
                    .and_then(|x| s.get_string(x.name))
                    .unwrap_or("");
                if name == "<init>" && ctor_method.is_none() {
                    ctor_method = Some(m.id);
                }
                if override_method.is_none() && !name.starts_with('<') {
                    let subs = program.overrides_of(m.id);
                    if !subs.is_empty() {
                        // Ensure it does not override a framework method (e.g. Object.toString).
                        let overrides_fw = program.overridden_by(m.id).into_iter().any(|o| {
                            !matches!(o, dexrs_model::Overridden::Method(id) if program.method_def(id).is_some())
                        });
                        if !overrides_fw {
                            override_method = Some(m.id);
                            override_sub_method = Some(subs[0]);
                        }
                    }
                }
            }
        }
        let ov_base = override_method.expect("fixture should have an overridden program method");
        let ov_sub = override_sub_method.unwrap();
        let ctor = ctor_method.expect("fixture should have a constructor");

        // Find any declared field in the fixture.
        let field_id = program
            .classes()
            .flat_map(|c| c.fields.iter().map(|f| f.id))
            .next()
            .expect("fixture should have a field");
        let field_sym = s.get_field(field_id).unwrap();
        let field_desc = format!(
            "{}->{}:{}",
            s.type_desc(field_sym.class),
            s.get_string(field_sym.name).unwrap(),
            s.type_desc(field_sym.ty)
        );

        // Find a method in Invoke unit with a param and a non-param local (with def_at) via local_nav.
        let base_out =
            decompile_unit(&program, &base_plan, invoke_uid, &base_opts, &Hooks::none()).unwrap();
        let base_lnav = base_out.local_nav.as_ref().unwrap();
        let sample_param = base_lnav
            .iter()
            .find(|sp| sp.is_decl && sp.is_param && sp.param_index == Some(0))
            .copied()
            .expect("expected a param LocalNavSpan");
        let sample_local = base_lnav
            .iter()
            .find(|sp| sp.is_decl && !sp.is_param && sp.def_at.is_some())
            .copied();

        let ov_base_desc = s.method_descriptor(ov_base);
        let ctor_desc = s.method_descriptor(ctor);
        let param_key = format!("{}#param:0", s.method_descriptor(sample_param.method));
        let mut local_entries: Vec<(String, &str)> = vec![(param_key, "customParamName")];
        if let Some(loc) = sample_local {
            let cu = loc.def_at.unwrap().0;
            local_entries.push((
                format!("{}#def:@0x{cu:x}", s.method_descriptor(loc.method)),
                "customLocalVar",
            ));
        }

        // Build via UserRenames::from_descriptors.
        let ur = UserRenames::from_descriptors(
            &program,
            [("Lfx/java/invoke/Invoke$Base;", "CustomBase")],
            [(field_desc.as_str(), "customField")],
            [
                (ov_base_desc.as_str(), "customOverrideMethod"),
                (ctor_desc.as_str(), "illegalCtorRename"),
            ],
            local_entries.iter().map(|(k, v)| (k.as_str(), *v)),
        );
        assert_eq!(ur.classes.get(&base_cid).map(|x| &**x), Some("CustomBase"));

        let edited_opts = DecompileOptions {
            user_renames: Some(Arc::new(ur)),
            local_nav: true,
            ..DecompileOptions::default()
        };
        let edited_plan = replan_aliases(&program, &base_plan, &edited_opts, &Hooks::none());

        // Constructor rename must be refused!
        assert_eq!(edited_plan.aliases().method_name(s, ctor), "<init>");
        // Override group closure: BOTH base and subclass override must get the new name!
        assert_eq!(
            edited_plan.aliases().method_name(s, ov_base),
            "customOverrideMethod"
        );
        assert_eq!(
            edited_plan.aliases().method_name(s, ov_sub),
            "customOverrideMethod"
        );
        assert_eq!(edited_plan.aliases().field_name(s, field_id), "customField");
        assert_eq!(
            edited_plan.aliases().class_name(s, base_ty).simple,
            "CustomBase"
        );

        let edited_out = decompile_unit(
            &program,
            &edited_plan,
            invoke_uid,
            &edited_opts,
            &Hooks::none(),
        )
        .unwrap();
        assert!(
            edited_out.text.contains("class CustomBase"),
            "renamed class must print:\n{}",
            edited_out.text
        );
        assert!(
            edited_out.text.contains("customOverrideMethod("),
            "renamed override method must print:\n{}",
            edited_out.text
        );
        assert!(
            edited_out.text.contains("customParamName"),
            "renamed param must print:\n{}",
            edited_out.text
        );
        if sample_local.is_some() {
            assert!(
                edited_out.text.contains("customLocalVar"),
                "renamed local by def_at must print:\n{}",
                edited_out.text
            );
        }
    }

    #[test]
    fn kotlin_user_renames_and_comments_pass_verify() {
        let path = dexrs_testkit::fixtures_dir().join("kotlin-classes.dex");
        let art = common::open(&path);
        let entries = common::entries(&art);
        let program = common::program(&entries, Some(common::embedded()));

        let base_opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            verify: Some(VerifyMode::Enforce),
            local_nav: true,
            ..DecompileOptions::default()
        };
        let base_plan = plan(&program, &base_opts, &Hooks::none());

        // Pick a Kotlin unit with a visible property (with backing field) and a visible
        // non-constructor method with code (and preferably a parameter + expr provenance).
        let mut chosen: Option<(
            UnitId,
            ClassId,
            dexrs_model::FieldId,
            MethodId,
            bool,
            Option<CodeUnit>,
        )> = None;
        for uid in base_plan.unit_ids() {
            if !base_plan.kotlin().is_some_and(|k| k.is_kotlin_unit(uid)) {
                continue;
            }
            let base_out =
                decompile_unit(&program, &base_plan, uid, &base_opts, &Hooks::none()).unwrap();
            let Some(top_cls) = base_out.ast.top_class() else {
                continue;
            };
            // Skip data/value classes whose generated toString() encodes the literal class/property name.
            if top_cls.kotlin.as_deref().is_some_and(|kd| {
                kd.modifiers.flags.contains(dexrs_ast::KFlags::DATA)
                    || kd.modifiers.flags.contains(dexrs_ast::KFlags::VALUE)
            }) {
                continue;
            }
            if base_out.verify.as_ref().is_some_and(|v| {
                v.methods
                    .iter()
                    .any(|m| matches!(m.verdict, dexrs_verify::Verdict::Rejected(_)))
            }) {
                continue;
            }
            let prop_field = top_cls
                .kotlin
                .as_deref()
                .and_then(|kd| kd.properties.iter().find_map(|p| p.field));
            let visible_method = top_cls.methods().find(|m| {
                m.hidden.is_none()
                    && !m.has_no_body()
                    && m.kind == dexrs_ast::MethodKind::Instance
                    && program.overridden_by(m.id).is_empty()
            });
            if let (Some(fid), Some(m)) = (prop_field, visible_method) {
                let has_param = !m.params.is_empty();
                let stmt_offset = base_out.source_map.spans.iter().find_map(|sp| match sp.id {
                    dexrs_ast::SpanId::Expr(p) if p.method == m.id => Some(p.at),
                    _ => None,
                });
                chosen = Some((uid, top_cls.id, fid, m.id, has_param, stmt_offset));
                if has_param && stmt_offset.is_some() {
                    break;
                }
            }
        }
        let (uid, top_cid, fid, mid, has_param, stmt_offset) =
            chosen.expect("expected a Kotlin unit with visible property and method");

        let mut ur = UserRenames::new();
        ur.classes.insert(top_cid, "RenamedKotlinClass".into());
        ur.fields.insert(fid, "renamedKtProp".into());
        ur.methods.insert(mid, "renamedKtFun".into());
        if has_param {
            ur.params.insert((mid, 0), "renamedKtParam".into());
        }

        // Add user comments including multiline, bidi spoofing, statement offset, and folded offset fallback.
        let mut uc = UserComments::new();
        uc.set_class(top_cid, "Kotlin class note\r\nsecond line\u{202E}spoof");
        uc.set_field(fid, "Kotlin property backing field note");
        uc.set_method(mid, "Kotlin method note");
        if let Some(cu) = stmt_offset {
            uc.set_offset(mid, cu, "Kotlin statement offset note");
        }
        uc.set_offset(mid, CodeUnit(0xFFFF), "Unmatched folded offset note");

        // 1. UserComments alone must produce 100% identical verifier verdicts to base_out!
        let base_out =
            decompile_unit(&program, &base_plan, uid, &base_opts, &Hooks::none()).unwrap();
        let comment_only_opts = DecompileOptions {
            user_comments: Some(Arc::new(uc.clone())),
            ..base_opts.clone()
        };
        let comment_only_out = decompile_unit(
            &program,
            &base_plan,
            uid,
            &comment_only_opts,
            &Hooks::none(),
        )
        .expect("Kotlin decompile with comments");
        assert_eq!(
            comment_only_out.verify, base_out.verify,
            "UserComments must be invisible to dexrs-verify"
        );

        // 2. Combined UserRenames + UserComments + VerifyMode::Enforce.
        let edited_opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            verify: Some(VerifyMode::Enforce),
            user_renames: Some(Arc::new(ur)),
            user_comments: Some(Arc::new(uc)),
            local_nav: true,
            ..DecompileOptions::default()
        };
        let edited_plan = replan_aliases(&program, &base_plan, &edited_opts, &Hooks::none());
        let out = decompile_unit(&program, &edited_plan, uid, &edited_opts, &Hooks::none())
            .expect("Kotlin decompile with edits");

        // VerifyMode::Enforce must pass cleanly (comments are outside UnitAst!).
        let verdicts = out.verify.as_ref().expect("VerifyMode::Enforce ran");
        for m in &verdicts.methods {
            assert!(
                !matches!(m.verdict, dexrs_verify::Verdict::Rejected(_)),
                "unexpected verifier rejection on {:?}: {:?}",
                m.method,
                m.verdict
            );
        }

        assert!(
            out.text
                .contains("// Kotlin class note\n// second linespoof\n"),
            "class comment missing or unsanitized:\n{}",
            out.text
        );
        assert!(!out.text.contains('\u{202E}'));
        assert!(
            out.text.contains("// Kotlin property backing field note\n"),
            "Kotlin property comment missing:\n{}",
            out.text
        );
        assert!(
            out.text.contains("// Kotlin method note\n"),
            "method comment missing:\n{}",
            out.text
        );
        if stmt_offset.is_some() {
            assert!(
                out.text.contains("// Kotlin statement offset note\n"),
                "statement offset comment missing:\n{}",
                out.text
            );
        }
        assert!(
            out.text.contains("// Unmatched folded offset note\n"),
            "unmatched offset fallback comment missing:\n{}",
            out.text
        );
        assert!(
            out.text.contains("RenamedKotlinClass"),
            "renamed Kotlin class missing:\n{}",
            out.text
        );
        assert!(
            out.text.contains("renamedKtProp"),
            "renamed Kotlin property missing:\n{}",
            out.text
        );
        assert!(
            out.text.contains("renamedKtFun"),
            "renamed Kotlin function missing:\n{}",
            out.text
        );
        if has_param {
            assert!(
                out.text.contains("renamedKtParam"),
                "renamed Kotlin param missing:\n{}",
                out.text
            );
        }
    }

    struct EmptyFacts;
    impl StageFacts for EmptyFacts {
        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    /// Counting `IrStage` that tracks `scan` and `merge` invocations.
    struct CountingStage {
        scans: AtomicUsize,
        merges: AtomicUsize,
    }

    impl IrStage for CountingStage {
        fn scan(&self, _: &Program<'_>, _: ClassId, _: &StageCx<'_>, _: &mut Fuel) -> ClassScan {
            self.scans.fetch_add(1, Ordering::SeqCst);
            ClassScan(Box::new(()))
        }

        fn merge(
            &self,
            _: &Program<'_>,
            _: Vec<ClassScan>,
            _: &StageCx<'_>,
            _: &mut Fuel,
        ) -> Box<dyn StageFacts> {
            self.merges.fetch_add(1, Ordering::SeqCst);
            Box::new(EmptyFacts)
        }

        fn clean(
            &self,
            _: &Program<'_>,
            _: &dyn StageFacts,
            _: &dexrs_ir::MethodIr,
            _: &StageCx<'_>,
            _: &mut Fuel,
        ) -> StageOutcome {
            StageOutcome::Unchanged {
                record: MethodDeobf::default(),
            }
        }

        fn notes(&self, _: &MethodDeobf, _: &dexrs_plugin::PluginOptions) -> Vec<Box<str>> {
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

    #[test]
    fn replan_aliases_matches_full_plan_and_never_reruns_ir_stage() {
        let path = dexrs_testkit::fixtures_dir().join("java-invoke.dex");
        let art = common::open(&path);
        let entries = common::entries(&art);
        let program = common::program(&entries, Some(common::embedded()));

        let stage = CountingStage {
            scans: AtomicUsize::new(0),
            merges: AtomicUsize::new(0),
        };
        let hooks = Hooks {
            stage: Some(&stage),
            ..Hooks::none()
        };

        let base_opts = DecompileOptions::default();
        let base_plan = plan(&program, &base_opts, &hooks);
        assert!(
            stage.scans.load(Ordering::SeqCst) > 0,
            "initial plan must run IrStage::scan"
        );
        assert_eq!(stage.merges.load(Ordering::SeqCst), 1);

        // Reset counters and run `replan_aliases` with UserRenames.
        stage.scans.store(0, Ordering::SeqCst);
        stage.merges.store(0, Ordering::SeqCst);

        let first_cid = program.classes().next().unwrap().id;
        let mut ur = UserRenames::new();
        ur.classes.insert(first_cid, "ReplannedTop".into());
        let edited_opts = DecompileOptions {
            user_renames: Some(Arc::new(ur)),
            ..DecompileOptions::default()
        };

        let replanned = replan_aliases(&program, &base_plan, &edited_opts, &hooks);
        assert_eq!(
            stage.scans.load(Ordering::SeqCst),
            0,
            "replan_aliases MUST NOT re-run IrStage::scan"
        );
        assert_eq!(
            stage.merges.load(Ordering::SeqCst),
            0,
            "replan_aliases MUST NOT re-run IrStage::merge"
        );
        // Verify Arc reuse of units and decl_refs.
        assert!(std::ptr::eq(base_plan.units(), replanned.units()));
        assert!(std::ptr::eq(base_plan.decl_refs(), replanned.decl_refs()));

        // Compare aliases and env against a fresh full `plan()` call.
        let full = plan(&program, &edited_opts, &hooks);
        assert_eq!(replanned.aliases(), full.aliases());
        assert_eq!(replanned.env(), full.env());
    }

    #[test]
    fn plan_file_paths_and_kotlin_group_assembly_match_export() {
        // 1. Java fixture: plan_file_paths matches export paths 1-to-1.
        let java_path = dexrs_testkit::fixtures_dir().join("java-invoke.dex");
        let java_art = common::open(&java_path);
        let java_entries = common::entries(&java_art);
        let java_prog = common::program(&java_entries, Some(common::embedded()));
        let java_opts = DecompileOptions::default();
        let java_plan = plan(&java_prog, &java_opts, &Hooks::none());

        let tmp_java =
            std::env::temp_dir().join(format!("dexrs-d1-seams-java-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_java);
        let java_report = export(
            &java_prog,
            &java_plan,
            &tmp_java,
            &java_opts,
            &Hooks::none(),
        );
        let planned_java = plan_file_paths(&java_prog, &java_plan, &java_opts, false);
        assert_eq!(planned_java.len(), java_report.units.len());
        for (pf, us) in planned_java.iter().zip(&java_report.units) {
            assert_eq!(pf.key, FileKey::Unit(us.unit));
            assert_eq!(pf.path, us.path);
            assert!(!pf.is_kotlin);
        }
        let _ = std::fs::remove_dir_all(&tmp_java);

        // 2. Kotlin multifile fixture: plan_file_paths + assemble_kotlin_group match export!
        let kt_path = dexrs_testkit::fixtures_dir().join("kotlin-multifile.dex");
        let kt_art = common::open(&kt_path);
        let kt_entries = common::entries(&kt_art);
        let kt_prog = common::program(&kt_entries, Some(common::embedded()));
        let kt_opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            nav: true,
            local_nav: true,
            ..DecompileOptions::default()
        };
        let kt_plan = plan(&kt_prog, &kt_opts, &Hooks::none());

        let tmp_kt = std::env::temp_dir().join(format!("dexrs-d1-seams-kt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_kt);
        let kt_report = export(&kt_prog, &kt_plan, &tmp_kt, &kt_opts, &Hooks::none());
        let planned_kt = plan_file_paths(&kt_prog, &kt_plan, &kt_opts, false);
        assert!(!planned_kt.is_empty());

        // Verify every merged/standalone Kotlin PlannedFile matches export's written file!
        let exported_paths: BTreeSet<&str> = kt_report
            .units
            .iter()
            .filter(|u| !u.path.is_empty())
            .map(|u| u.path.as_str())
            .collect();
        let mut group_by_id: BTreeMap<GroupId, Vec<UnitId>> = BTreeMap::new();
        for pf in &planned_kt {
            if pf.is_kotlin {
                if let FileKey::Group(g) = pf.key {
                    group_by_id.insert(g, pf.units.clone());
                }
                let unit_outs: Vec<_> = pf
                    .units
                    .iter()
                    .map(|&uid| {
                        decompile_unit(&kt_prog, &kt_plan, uid, &kt_opts, &Hooks::none()).unwrap()
                    })
                    .collect();
                let facades: Vec<Option<String>> = unit_outs
                    .iter()
                    .map(|o| kotlin_facade_simple(&kt_prog, &kt_plan, o))
                    .collect();
                let members: Vec<KotlinGroupMember<'_>> = unit_outs
                    .iter()
                    .zip(&facades)
                    .filter_map(|(o, fac)| {
                        Some(KotlinGroupMember {
                            unit: o.unit,
                            output: o.kotlin_output.as_ref()?,
                            facade_simple: fac.as_deref(),
                        })
                    })
                    .collect();
                if members.len() == unit_outs.len()
                    && (members.len() == 1 || can_merge_kotlin_group(&members))
                {
                    let stem = kotlin_file_stem(&pf.path);
                    let assembled = assemble_kotlin_group(&members, stem, true);
                    if !assembled.text.is_empty() && exported_paths.contains(pf.path.as_str()) {
                        let on_disk = std::fs::read_to_string(tmp_kt.join(&pf.path)).unwrap();
                        assert_eq!(
                            assembled.text, on_disk,
                            "assemble_kotlin_group must match export for {}",
                            pf.path
                        );
                        if let Some(ref lnav) = assembled.local_nav {
                            for sp in lnav {
                                let slice = utf16_slice(&assembled.text, sp.start, sp.end);
                                assert!(!slice.is_empty() && !slice.contains('\n'));
                            }
                        }
                    }
                }
            }
        }
        let _ = std::fs::remove_dir_all(&tmp_kt);
    }

    #[test]
    fn hierarchy_method_and_field_collisions_root_package_and_noop_renamed_from() {
        // 1. Method hierarchy collision (against java.lang.Object & superclass/subclass) +
        //    no-op rename skips `renamed_from`.
        let path = dexrs_testkit::fixtures_dir().join("java-invoke.dex");
        let art = common::open(&path);
        let entries = common::entries(&art);
        let program = common::program(&entries, Some(common::embedded()));
        let s = program.symbols();

        let base_opts = DecompileOptions::default();
        let base_plan = plan(&program, &base_opts, &Hooks::none());

        // Find a 0-arg non-override program method on any class to test Object.toString /
        // Object.getClass collision.
        let zero_arg_method = program
            .classes()
            .flat_map(|c| c.methods.iter())
            .find(|m| {
                let Some(sym) = s.get_method(m.id) else {
                    return false;
                };
                let name = s.get_string(sym.name).unwrap_or("");
                let arity = s.get_proto(sym.proto).map_or(99, |p| p.params.len());
                !name.starts_with('<')
                    && arity == 0
                    && program.overridden_by(m.id).is_empty()
                    && program.overrides_of(m.id).is_empty()
            })
            .expect("expected a 0-arg standalone method in java-invoke.dex")
            .id;
        let orig_method_name = s
            .get_method(zero_arg_method)
            .and_then(|x| s.get_string(x.name))
            .unwrap()
            .to_owned();

        // Attempting to rename a 0-arg method to `toString` or `getClass` must disambiguate
        // against java.lang.Object rather than colliding / accidentally overriding.
        for obj_method in ["toString", "getClass", "wait"] {
            let mut ur = UserRenames::new();
            ur.methods.insert(zero_arg_method, obj_method.into());
            let opts = DecompileOptions {
                user_renames: Some(Arc::new(ur)),
                ..DecompileOptions::default()
            };
            let edited = replan_aliases(&program, &base_plan, &opts, &Hooks::none());
            let printed = edited.aliases().method_name(s, zero_arg_method);
            assert_ne!(
                printed, obj_method,
                "0-arg method must disambiguate against java.lang.Object.{obj_method}"
            );
            assert!(
                printed.starts_with(&format!("{obj_method}_")),
                "expected disambiguated `{obj_method}_<id>`, got `{printed}`"
            );
        }

        // Renaming a method to its own original name must NOT record `renamed_from`.
        {
            let mut ur = UserRenames::new();
            ur.methods
                .insert(zero_arg_method, orig_method_name.clone().into());
            let opts = DecompileOptions {
                user_renames: Some(Arc::new(ur)),
                ..DecompileOptions::default()
            };
            let edited = replan_aliases(&program, &base_plan, &opts, &Hooks::none());
            assert_eq!(
                edited.aliases().method_name(s, zero_arg_method),
                orig_method_name
            );
            assert!(
                edited.aliases().method_rename(zero_arg_method).is_none(),
                "no-op user method rename must not record renamed_from"
            );
        }

        // Find a subclass method and an unrelated superclass method of the same arity (or
        // two methods in a superclass/subclass pair) and verify renaming one to the other's
        // name disambiguates rather than creating an accidental override.
        let mut hierarchy_pair: Option<(MethodId, String)> = None;
        for c in program.classes() {
            for sup_ty in program.superclass_chain(c.ty) {
                let Some(sup) = program.class(sup_ty) else {
                    continue;
                };
                for sub_m in &c.methods {
                    let Some(sub_sym) = s.get_method(sub_m.id) else {
                        continue;
                    };
                    let sub_name = s.get_string(sub_sym.name).unwrap_or("");
                    if sub_name.starts_with('<') || !program.overridden_by(sub_m.id).is_empty() {
                        continue;
                    }
                    let sub_arity = s.get_proto(sub_sym.proto).map_or(99, |p| p.params.len());
                    for sup_m in &sup.methods {
                        let Some(sup_sym) = s.get_method(sup_m.id) else {
                            continue;
                        };
                        let sup_name = s.get_string(sup_sym.name).unwrap_or("");
                        let sup_arity = s.get_proto(sup_sym.proto).map_or(99, |p| p.params.len());
                        if !sup_name.starts_with('<')
                            && sup_name != sub_name
                            && sup_arity == sub_arity
                        {
                            hierarchy_pair = Some((sub_m.id, sup_name.to_owned()));
                            break;
                        }
                    }
                    if hierarchy_pair.is_some() {
                        break;
                    }
                }
                if hierarchy_pair.is_some() {
                    break;
                }
            }
            if hierarchy_pair.is_some() {
                break;
            }
        }
        if let Some((sub_mid, sup_name)) = hierarchy_pair {
            let mut ur = UserRenames::new();
            ur.methods.insert(sub_mid, sup_name.clone().into());
            let opts = DecompileOptions {
                user_renames: Some(Arc::new(ur)),
                ..DecompileOptions::default()
            };
            let edited = replan_aliases(&program, &base_plan, &opts, &Hooks::none());
            let printed = edited.aliases().method_name(s, sub_mid);
            assert_ne!(
                printed, sup_name,
                "subclass method must not silently collide with superclass method `{sup_name}`"
            );
            assert!(printed.starts_with(&format!("{sup_name}_")), "{printed}");
        }

        // 2. Field root-package obscuring (`java`) + hierarchy shadowing + no-op `renamed_from`.
        let naming_path = dexrs_testkit::fixtures_dir().join("java-naming.dex");
        let naming_art = common::open(&naming_path);
        let naming_entries = common::entries(&naming_art);
        let naming_prog = common::program(&naming_entries, Some(common::embedded()));
        let ns = naming_prog.symbols();
        let naming_base = plan(&naming_prog, &base_opts, &Hooks::none());

        // Pick a non-enum field whose declaring class references `java.*` (every class
        // inherits from `java.lang.Object`).
        let root_field = naming_prog
            .classes()
            .filter(|c| !c.access.is_enum())
            .flat_map(|c| c.fields.iter().map(move |f| (c, f)))
            .find(|(_, f)| !f.access.is_enum())
            .expect("expected a non-enum field in java-naming.dex");
        let orig_field_name = ns
            .get_field(root_field.1.id)
            .and_then(|x| ns.get_string(x.name))
            .unwrap()
            .to_owned();

        // Renaming to `"java"` in a scope referencing `java.*` must disambiguate.
        {
            let mut ur = UserRenames::new();
            ur.fields.insert(root_field.1.id, "java".into());
            let opts = DecompileOptions {
                user_renames: Some(Arc::new(ur)),
                ..DecompileOptions::default()
            };
            let edited = replan_aliases(&naming_prog, &naming_base, &opts, &Hooks::none());
            let printed = edited.aliases().field_name(ns, root_field.1.id);
            assert_ne!(
                printed, "java",
                "user field rename to root package `java` must disambiguate"
            );
            assert!(printed.starts_with("java_"), "{printed}");
        }

        // No-op user field rename must NOT record `renamed_from`.
        {
            let mut ur = UserRenames::new();
            ur.fields
                .insert(root_field.1.id, orig_field_name.clone().into());
            let opts = DecompileOptions {
                user_renames: Some(Arc::new(ur)),
                ..DecompileOptions::default()
            };
            let edited = replan_aliases(&naming_prog, &naming_base, &opts, &Hooks::none());
            assert_eq!(
                edited.aliases().field_name(ns, root_field.1.id),
                orig_field_name
            );
            assert!(
                edited.aliases().field_rename(root_field.1.id).is_none(),
                "no-op user field rename must not record renamed_from"
            );
        }

        // Hierarchy field shadowing: find a subclass/superclass pair in `java-naming.dex` or
        // `java-invoke.dex` where both declare fields and rename the subclass field to the
        // superclass field's printed name.
        let mut field_pair = None;
        for (prog, bp) in [(&naming_prog, &naming_base), (&program, &base_plan)] {
            let syms = prog.symbols();
            for c in prog.classes() {
                for sup_ty in prog.superclass_chain(c.ty) {
                    let Some(sup) = prog.class(sup_ty) else {
                        continue;
                    };
                    if let (Some(sub_f), Some(sup_f)) = (c.fields.first(), sup.fields.first()) {
                        let sup_name = bp.aliases().field_name(syms, sup_f.id).to_owned();
                        if is_valid_user_identifier(&sup_name, false, false) {
                            field_pair = Some((prog, bp, sub_f.id, sup_name));
                            break;
                        }
                    }
                }
                if field_pair.is_some() {
                    break;
                }
            }
            if field_pair.is_some() {
                break;
            }
        }
        let (fprog, fbase, sub_fid, sup_fname) =
            field_pair.expect("expected a subclass/superclass field pair in fixtures");
        {
            let mut ur = UserRenames::new();
            ur.fields.insert(sub_fid, sup_fname.clone().into());
            let opts = DecompileOptions {
                user_renames: Some(Arc::new(ur)),
                ..DecompileOptions::default()
            };
            let edited = replan_aliases(fprog, fbase, &opts, &Hooks::none());
            let printed = edited.aliases().field_name(fprog.symbols(), sub_fid);
            assert_ne!(
                printed, sup_fname,
                "subclass field rename must disambiguate against superclass field `{sup_fname}`"
            );
            assert!(printed.starts_with(&format!("{sup_fname}_")), "{printed}");
        }
    }

    #[test]
    fn external_ancestor_refuses_overridable_method_rename_but_allows_static_or_private() {
        // Without a framework class set, `java.lang.Object` is an external unresolved ancestor
        // (`program.class_decl(Object).is_none()`). Overridable methods MUST be refused, while
        // non-overridable (`static`/`private`) methods may still be renamed.
        let path = dexrs_testkit::fixtures_dir().join("java-invoke.dex");
        let art = common::open(&path);
        let entries = common::entries(&art);
        let program = common::program(&entries, None);
        let s = program.symbols();

        let base_opts = DecompileOptions::default();
        let base_plan = plan(&program, &base_opts, &Hooks::none());

        let overridable_m = program
            .classes()
            .flat_map(|c| c.methods.iter())
            .find(|m| {
                let name = s
                    .get_method(m.id)
                    .and_then(|x| s.get_string(x.name))
                    .unwrap_or("");
                !name.starts_with('<')
                    && !m.access.is_static()
                    && !m.access.is_private()
                    && !m.access.is_constructor()
            })
            .expect("expected an overridable method")
            .id;
        let non_overridable_m = program
            .classes()
            .flat_map(|c| c.methods.iter())
            .find(|m| {
                let name = s
                    .get_method(m.id)
                    .and_then(|x| s.get_string(x.name))
                    .unwrap_or("");
                !name.starts_with('<') && (m.access.is_static() || m.access.is_private())
            })
            .expect("expected a static or private method")
            .id;
        let orig_overridable = s
            .get_method(overridable_m)
            .and_then(|x| s.get_string(x.name))
            .unwrap()
            .to_owned();

        let mut ur = UserRenames::new();
        ur.methods.insert(overridable_m, "shouldBeRefused".into());
        ur.methods
            .insert(non_overridable_m, "allowedNonOverridable".into());
        let opts = DecompileOptions {
            user_renames: Some(Arc::new(ur)),
            ..DecompileOptions::default()
        };
        let edited = replan_aliases(&program, &base_plan, &opts, &Hooks::none());
        assert_eq!(
            edited.aliases().method_name(s, overridable_m),
            orig_overridable,
            "overridable method with external/unresolved ancestor must NOT be renamed"
        );
        assert_eq!(
            edited.aliases().method_name(s, non_overridable_m),
            "allowedNonOverridable",
            "non-overridable static/private method must still be renamable"
        );
    }

    #[test]
    fn kotlin_dollar_identifier_is_rejected_for_renames() {
        assert!(!is_valid_user_identifier("foo$bar", false, true));
        assert!(!is_valid_user_identifier("$secret", false, true));
        assert!(!is_valid_user_identifier("My$Class", true, true));
        assert!(is_valid_user_identifier("foo$bar", false, false));

        let path = dexrs_testkit::fixtures_dir().join("kotlin-classes.dex");
        let art = common::open(&path);
        let entries = common::entries(&art);
        let program = common::program(&entries, Some(common::embedded()));
        let s = program.symbols();

        let base_opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            ..DecompileOptions::default()
        };
        let base_plan = plan(&program, &base_opts, &Hooks::none());

        let cls = program.classes().next().expect("class");
        let field = program
            .classes()
            .flat_map(|c| c.fields.iter().map(|f| f.id))
            .next()
            .expect("field");
        let method = program
            .classes()
            .flat_map(|c| c.methods.iter())
            .find(|m| {
                let name = s
                    .get_method(m.id)
                    .and_then(|x| s.get_string(x.name))
                    .unwrap_or("");
                !name.starts_with('<') && program.overridden_by(m.id).is_empty()
            })
            .expect("method")
            .id;

        let mut ur = UserRenames::new();
        ur.classes.insert(cls.id, "Bad$Class".into());
        ur.fields.insert(field, "bad$field".into());
        ur.methods.insert(method, "bad$method".into());
        ur.params.insert((method, 0), "bad$param".into());
        let opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            user_renames: Some(Arc::new(ur)),
            ..DecompileOptions::default()
        };
        let edited = replan_aliases(&program, &base_plan, &opts, &Hooks::none());
        assert_eq!(
            edited.aliases(),
            base_plan.aliases(),
            "Kotlin renames containing `$` must be rejected without modifying AliasTable"
        );
    }

    #[test]
    fn kotlin_open_or_override_property_backing_field_rename_is_safe() {
        let path = dexrs_testkit::fixtures_dir().join("kotlin-classes.dex");
        let art = common::open(&path);
        let entries = common::entries(&art);
        let program = common::program(&entries, Some(common::embedded()));

        let base_opts = DecompileOptions {
            target: OutputTarget::Kotlin,
            verify: Some(VerifyMode::Enforce),
            ..DecompileOptions::default()
        };
        let base_plan = plan(&program, &base_opts, &Hooks::none());

        // Find a Kotlin unit with an `open` or `override` property that has a backing field
        // and a renamable getter (not overriding a framework method).
        let mut target_prop = None;
        for uid in base_plan.unit_ids() {
            if !base_plan.kotlin().is_some_and(|k| k.is_kotlin_unit(uid)) {
                continue;
            }
            let out =
                decompile_unit(&program, &base_plan, uid, &base_opts, &Hooks::none()).unwrap();
            if out.verify.as_ref().is_some_and(|v| {
                v.methods
                    .iter()
                    .any(|m| matches!(m.verdict, dexrs_verify::Verdict::Rejected(_)))
            }) {
                continue;
            }
            for c in &out.ast.classes {
                let Some(kd) = c.kotlin.as_deref() else {
                    continue;
                };
                for p in &kd.properties {
                    let is_open_or_override =
                        matches!(p.modifiers.modality, Modality::Open | Modality::Abstract)
                            || p.modifiers.flags.contains(KFlags::OVERRIDE);
                    if let (true, Some(fid), Some(gid)) = (is_open_or_override, p.field, p.getter) {
                        let overrides_fw = program.overridden_by(gid).into_iter().any(|o| {
                            !matches!(o, dexrs_model::Overridden::Method(id) if program.method_def(id).is_some())
                        });
                        if !overrides_fw {
                            target_prop = Some((uid, fid, gid, p.setter, p.name.to_string()));
                            break;
                        }
                    }
                }
                if target_prop.is_some() {
                    break;
                }
            }
            if target_prop.is_some() {
                break;
            }
        }
        let (uid, fid, gid, sid, orig_prop_name) = target_prop
            .expect("expected an open/override Kotlin property with backing field and getter in kotlin-classes.dex");

        // Case A: Rename ONLY the backing field without renaming the getter/setter.
        // Must NOT trigger `no Kotlin form: JVM name on open/override property getter`!
        let mut ur_field_only = UserRenames::new();
        ur_field_only.fields.insert(fid, "renamedOpenProp".into());
        let opts_field_only = DecompileOptions {
            target: OutputTarget::Kotlin,
            verify: Some(VerifyMode::Enforce),
            user_renames: Some(Arc::new(ur_field_only)),
            ..DecompileOptions::default()
        };
        let plan_field_only =
            replan_aliases(&program, &base_plan, &opts_field_only, &Hooks::none());
        let out_field_only = decompile_unit(
            &program,
            &plan_field_only,
            uid,
            &opts_field_only,
            &Hooks::none(),
        )
        .expect("open/override property field-only rename must decompile cleanly");
        assert!(
            !out_field_only
                .text
                .contains("JVM name on open/override property"),
            "must not emit invalid @get:JvmName no-form marker:\n{}",
            out_field_only.text
        );
        assert!(
            out_field_only.text.contains(&orig_prop_name),
            "open/override property must retain original Kotlin name when accessor is not renamed:\n{}",
            out_field_only.text
        );
        for m in &out_field_only.verify.as_ref().unwrap().methods {
            assert!(
                !matches!(m.verdict, dexrs_verify::Verdict::Rejected(_)),
                "unexpected verifier rejection on {:?}: {:?}",
                m.method,
                m.verdict
            );
        }

        // Case B: Rename backing field AND getter/setter in lockstep -> property cleanly renames!
        let mut ur_lockstep = UserRenames::new();
        ur_lockstep.fields.insert(fid, "renamedOpenProp".into());
        ur_lockstep.methods.insert(gid, "getRenamedOpenProp".into());
        if let Some(setter) = sid {
            ur_lockstep
                .methods
                .insert(setter, "setRenamedOpenProp".into());
        }
        let opts_lockstep = DecompileOptions {
            target: OutputTarget::Kotlin,
            verify: Some(VerifyMode::Enforce),
            user_renames: Some(Arc::new(ur_lockstep)),
            ..DecompileOptions::default()
        };
        let plan_lockstep = replan_aliases(&program, &base_plan, &opts_lockstep, &Hooks::none());
        let out_lockstep = decompile_unit(
            &program,
            &plan_lockstep,
            uid,
            &opts_lockstep,
            &Hooks::none(),
        )
        .expect("lockstep open/override property rename must decompile cleanly");
        assert!(
            out_lockstep.text.contains("renamedOpenProp"),
            "lockstep renamed open/override property must print under new name:\n{}",
            out_lockstep.text
        );
        assert!(
            !out_lockstep
                .text
                .contains("JVM name on open/override property"),
            "lockstep rename must not emit no-form marker:\n{}",
            out_lockstep.text
        );
    }

    #[test]
    fn assemble_kotlin_group_preserves_empty_local_nav_when_enabled() {
        let empty = KotlinUnitOutput {
            file_annotations: Vec::new(),
            package: "com.example".to_owned(),
            imports: Vec::new(),
            body: String::new(),
            body_source_map: SourceMap::default(),
            qualified: Vec::new(),
            body_nav: None,
            import_targets: Vec::new(),
            body_local_nav: Some(Vec::new()),
        };
        let members = [KotlinGroupMember {
            unit: UnitId(0),
            output: &empty,
            facade_simple: None,
        }];
        let assembled = assemble_kotlin_group(&members, "Empty", true);
        assert!(assembled.text.is_empty());
        assert_eq!(assembled.local_nav, Some(Vec::new()));
    }
}
