//! Verifies `dexrs_kotlin`'s runtime map on every `.r8o` fixture variant against its R8
//! mapping file (`fixtures/ref/kotlin-<set>.r8o.mapping.txt`, `docs/KOTLIN.md` §2.2, §10.1).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use dexrs_ir::Fuel;
use dexrs_kotlin::{KotlinOptions, RoleMember, RoleResolution, RuntimeRole, plan};
use dexrs_model::Program;

use common::plan_util;

type MethodMappingEntry = (Option<String>, String, String);
type MethodMap = BTreeMap<(String, String), Vec<MethodMappingEntry>>;

struct MethodLine {
    obf_class: String,
    obf_name: String,
    range: Option<String>,
    orig_class: String,
    orig_name: String,
    residual_sig: Option<String>,
}

/// Parsed R8 `ProGuard` mapping file (obfuscated -> original).
#[derive(Default)]
struct R8Mapping {
    /// Obfuscated internal descriptor (`La/b;`) -> original dotted class name (`kotlin.Unit`).
    obf_to_orig_class: BTreeMap<String, String>,
    /// Original dotted class name -> obfuscated descriptor (`La/b;`).
    orig_to_obf_class: BTreeMap<String, String>,
    /// `(obf_class_desc, obf_field_name)` -> original `(orig_class, orig_field_name)`.
    obf_to_orig_field: BTreeMap<(String, String), Vec<(String, String)>>,
    /// `(obf_class_desc, obf_method_name)` -> list of `(residual_sig_opt, orig_class, orig_method_name)`.
    obf_to_orig_method: MethodMap,
}

impl R8Mapping {
    fn parse(text: &str) -> Self {
        let mut map = Self::default();
        let mut cur_orig_class = String::new();
        let mut cur_obf_desc = String::new();

        // Buffer method lines so we only keep the outermost (non-inlined) frame per
        // `(obf_name, start:end)` group.
        let mut pending: Vec<MethodLine> = Vec::new();
        let flush = |pending: &mut Vec<MethodLine>, out: &mut MethodMap| {
            let mut i = 0;
            while i < pending.len() {
                // Find the end of the consecutive frames sharing `(obf_class, obf_name, range)`
                // when `range.is_some()`.
                let mut j = i + 1;
                if pending[i].range.is_some() {
                    while j < pending.len()
                        && pending[j].obf_class == pending[i].obf_class
                        && pending[j].obf_name == pending[i].obf_name
                        && pending[j].range == pending[i].range
                    {
                        j += 1;
                    }
                }
                // The LAST line of a range block is the actual enclosing/outermost method
                // (earlier lines in the same range are inlined callees).
                // Carry any residual signature attached to any line in the block.
                let sig = pending[i..j].iter().find_map(|m| m.residual_sig.clone());
                let outer = &pending[j - 1];
                let entry = out
                    .entry((outer.obf_class.clone(), outer.obf_name.clone()))
                    .or_default();
                let item = (sig, outer.orig_class.clone(), outer.orig_name.clone());
                if !entry.contains(&item) {
                    entry.push(item);
                }
                i = j;
            }
            pending.clear();
        };

        for raw in text.lines() {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix('#') {
                // Residual signature metadata attaches to the immediately preceding method line.
                if let Some(sig) = extract_residual_sig(rest) {
                    if let Some(last) = pending.last_mut() {
                        last.residual_sig = Some(sig);
                    }
                }
                continue;
            }
            if !raw.starts_with(' ') && !raw.starts_with('\t') {
                flush(&mut pending, &mut map.obf_to_orig_method);
                if let Some((orig, obf)) = trimmed.split_once(" -> ") {
                    let obf = obf.trim_end_matches(':');
                    orig.clone_into(&mut cur_orig_class);
                    cur_obf_desc = dotted_to_desc(obf);
                    if !obf.starts_with("R8$$REMOVED$$") {
                        map.obf_to_orig_class
                            .insert(cur_obf_desc.clone(), cur_orig_class.clone());
                        map.orig_to_obf_class
                            .insert(cur_orig_class.clone(), cur_obf_desc.clone());
                    }
                }
                continue;
            }
            if cur_obf_desc.contains("R8$$REMOVED$$") {
                continue;
            }
            let Some((lhs, obf_member)) = trimmed.split_once(" -> ") else {
                continue;
            };
            if lhs.contains('(') {
                // Method mapping: `[start:end:]ret [origClass.]origName(args)[:lines]`
                let (range, after_range) = split_leading_range(lhs);
                let Some((_ret, name_and_args)) = after_range.split_once(' ') else {
                    continue;
                };
                let Some((qualified_name, _)) = name_and_args.split_once('(') else {
                    continue;
                };
                let (orig_class, orig_name) = match qualified_name.rsplit_once('.') {
                    Some((cls, nm)) => (cls.to_owned(), nm.to_owned()),
                    None => (cur_orig_class.clone(), qualified_name.to_owned()),
                };
                pending.push(MethodLine {
                    obf_class: cur_obf_desc.clone(),
                    obf_name: obf_member.to_owned(),
                    range,
                    orig_class,
                    orig_name,
                    residual_sig: None,
                });
            } else {
                // Field mapping: `type [origClass.]origName -> obfName`
                if let Some((_ty, qualified_name)) = lhs.split_once(' ') {
                    let (orig_class, orig_name) = match qualified_name.rsplit_once('.') {
                        Some((cls, nm)) => (cls.to_owned(), nm.to_owned()),
                        None => (cur_orig_class.clone(), qualified_name.to_owned()),
                    };
                    map.obf_to_orig_field
                        .entry((cur_obf_desc.clone(), obf_member.to_owned()))
                        .or_default()
                        .push((orig_class, orig_name));
                }
            }
        }
        flush(&mut pending, &mut map.obf_to_orig_method);
        map
    }

    fn orig_class(&self, obf_desc: &str) -> String {
        self.obf_to_orig_class
            .get(obf_desc)
            .cloned()
            .unwrap_or_else(|| desc_to_dotted(obf_desc))
    }

    /// Original `(class, method_name)` candidates for an obfuscated method `(obf_desc, obf_name, obf_proto)`.
    fn orig_methods(
        &self,
        obf_desc: &str,
        obf_name: &str,
        obf_proto: &str,
    ) -> Vec<(String, String)> {
        let key = (obf_desc.to_owned(), obf_name.to_owned());
        let Some(entries) = self.obf_to_orig_method.get(&key) else {
            return vec![(self.orig_class(obf_desc), obf_name.to_owned())];
        };
        // Prefer entries whose residual signature matches `obf_proto` when any carry a residual signature.
        let matching_sig: Vec<(String, String)> = entries
            .iter()
            .filter(|(sig, _, _)| sig.as_deref() == Some(obf_proto))
            .map(|(_, c, m)| (c.clone(), m.clone()))
            .collect();
        if !matching_sig.is_empty() {
            return matching_sig;
        }
        entries
            .iter()
            .map(|(_, c, m)| (c.clone(), m.clone()))
            .collect()
    }

    fn orig_fields(&self, obf_desc: &str, obf_name: &str) -> Vec<(String, String)> {
        let key = (obf_desc.to_owned(), obf_name.to_owned());
        self.obf_to_orig_field
            .get(&key)
            .cloned()
            .unwrap_or_else(|| vec![(self.orig_class(obf_desc), obf_name.to_owned())])
    }
}

fn extract_residual_sig(comment: &str) -> Option<String> {
    if !comment.contains("residualsignature") {
        return None;
    }
    let key = "\"signature\":\"";
    let start = comment.find(key)? + key.len();
    let end = comment[start..].find('"')? + start;
    Some(comment[start..end].to_owned())
}

fn split_leading_range(s: &str) -> (Option<String>, &str) {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 || bytes.get(i) != Some(&b':') {
        return (None, s);
    }
    let mut j = i + 1;
    while j < bytes.len() && bytes[j].is_ascii_digit() {
        j += 1;
    }
    if j == i + 1 || bytes.get(j) != Some(&b':') {
        return (None, s);
    }
    (Some(s[..j].to_owned()), &s[j + 1..])
}

fn dotted_to_desc(dotted: &str) -> String {
    format!("L{};", dotted.replace('.', "/"))
}

fn desc_to_dotted(desc: &str) -> String {
    desc.strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .unwrap_or(desc)
        .replace('/', ".")
}

/// Returns whether `(orig_class, orig_member)` is a valid original target for `role`.
fn matches_role_method(role: RuntimeRole, orig_class: &str, orig_name: &str) -> bool {
    use RuntimeRole as R;
    match role {
        R::CheckNotNullParameter => {
            orig_class == "kotlin.jvm.internal.Intrinsics" && orig_name == "checkNotNullParameter"
        }
        R::CheckParameterIsNotNull => {
            orig_class == "kotlin.jvm.internal.Intrinsics" && orig_name == "checkParameterIsNotNull"
        }
        R::CheckNotNullExpressionValue => {
            orig_class == "kotlin.jvm.internal.Intrinsics"
                && orig_name == "checkNotNullExpressionValue"
        }
        R::CheckExpressionValueIsNotNull => {
            orig_class == "kotlin.jvm.internal.Intrinsics"
                && orig_name == "checkExpressionValueIsNotNull"
        }
        R::CheckNotNull | R::CheckNotNullMessage => {
            orig_class == "kotlin.jvm.internal.Intrinsics" && orig_name == "checkNotNull"
        }
        R::ThrowUninitializedProperty => {
            orig_class == "kotlin.jvm.internal.Intrinsics"
                && orig_name == "throwUninitializedPropertyAccessException"
        }
        R::AreEqual | R::AreEqualIeee => {
            orig_class == "kotlin.jvm.internal.Intrinsics" && orig_name == "areEqual"
        }
        R::StringPlus => {
            orig_class == "kotlin.jvm.internal.Intrinsics" && orig_name == "stringPlus"
        }
        R::Compare => orig_class == "kotlin.jvm.internal.Intrinsics" && orig_name == "compare",
        R::GetCoroutineSuspended => {
            orig_class.starts_with("kotlin.coroutines.intrinsics.IntrinsicsKt")
                && orig_name == "getCOROUTINE_SUSPENDED"
        }
        R::ThrowOnFailure => orig_class == "kotlin.ResultKt" && orig_name == "throwOnFailure",
        R::Boxing => {
            orig_class == "kotlin.coroutines.jvm.internal.Boxing" && orig_name.starts_with("box")
        }
        R::NullOutSpilledVariable => {
            orig_class == "kotlin.coroutines.jvm.internal.SpillingKt"
                && orig_name == "nullOutSpilledVariable"
        }
        R::ReifiedOperationMarker => {
            orig_class == "kotlin.jvm.internal.Intrinsics" && orig_name == "reifiedOperationMarker"
        }
        R::StartRestartGroup => is_composer_class(orig_class) && orig_name == "startRestartGroup",
        R::EndRestartGroup => is_composer_class(orig_class) && orig_name == "endRestartGroup",
        R::UpdateScope => {
            (orig_class == "androidx.compose.runtime.ScopeUpdateScope"
                || orig_class == "androidx.compose.runtime.RecomposeScopeImpl"
                || orig_class == "RecomposeScopeImpl")
                && orig_name == "updateScope"
        }
        R::GetSkipping => is_composer_class(orig_class) && orig_name == "getSkipping",
        R::SkipToGroupEnd => is_composer_class(orig_class) && orig_name == "skipToGroupEnd",
        R::Changed => is_composer_class(orig_class) && orig_name == "changed",
        R::ChangedInstance => is_composer_class(orig_class) && orig_name == "changedInstance",
        R::IsTraceInProgress => {
            orig_class == "androidx.compose.runtime.ComposerKt" && orig_name == "isTraceInProgress"
        }
        R::TraceEventStart => {
            orig_class == "androidx.compose.runtime.ComposerKt" && orig_name == "traceEventStart"
        }
        R::TraceEventEnd => {
            orig_class == "androidx.compose.runtime.ComposerKt" && orig_name == "traceEventEnd"
        }
        R::StartDefaults => is_composer_class(orig_class) && orig_name == "startDefaults",
        R::EndDefaults => is_composer_class(orig_class) && orig_name == "endDefaults",
        R::GetDefaultsInvalid => is_composer_class(orig_class) && orig_name == "getDefaultsInvalid",
        R::RememberedValue => is_composer_class(orig_class) && orig_name == "rememberedValue",
        R::UpdateRememberedValue => {
            is_composer_class(orig_class) && orig_name == "updateRememberedValue"
        }
        R::GetEmpty => {
            orig_class == "androidx.compose.runtime.Composer$Companion" && orig_name == "getEmpty"
        }
        R::StartReplaceGroup => {
            is_composer_class(orig_class)
                && (orig_name == "startReplaceGroup" || orig_name == "startReplaceableGroup")
        }
        R::EndReplaceGroup => {
            is_composer_class(orig_class)
                && (orig_name == "endReplaceGroup" || orig_name == "endReplaceableGroup")
        }
        R::StartMovableGroup => is_composer_class(orig_class) && orig_name == "startMovableGroup",
        R::EndMovableGroup => is_composer_class(orig_class) && orig_name == "endMovableGroup",
        R::JoinKey => is_composer_class(orig_class) && orig_name == "joinKey",
        R::Consume => is_composer_class(orig_class) && orig_name == "consume",
        R::UpdateChangedFlags => {
            orig_class == "androidx.compose.runtime.RecomposeScopeImplKt"
                && orig_name == "updateChangedFlags"
        }
        R::RememberComposableLambda => {
            orig_class == "androidx.compose.runtime.internal.ComposableLambdaKt"
                && orig_name == "rememberComposableLambda"
        }
        R::ComposableLambda => {
            orig_class == "androidx.compose.runtime.internal.ComposableLambdaKt"
                && orig_name == "composableLambda"
        }
        R::ComposableLambdaInstance => {
            orig_class == "androidx.compose.runtime.internal.ComposableLambdaKt"
                && orig_name == "composableLambdaInstance"
        }
        _ => false,
    }
}

fn is_composer_class(orig_class: &str) -> bool {
    matches!(
        orig_class,
        "androidx.compose.runtime.Composer"
            | "androidx.compose.runtime.ComposerImpl"
            | "Composer"
            | "ComposerImpl"
    )
}

fn matches_role_type(role: RuntimeRole, orig_class: &str) -> bool {
    use RuntimeRole as R;
    match role {
        R::Unit => orig_class == "kotlin.Unit",
        R::FunctionFamily => {
            orig_class == "kotlin.Function"
                || orig_class.starts_with("kotlin.jvm.functions.Function")
        }
        R::Lambda => orig_class == "kotlin.jvm.internal.Lambda",
        R::RefBoxes => orig_class.starts_with("kotlin.jvm.internal.Ref$"),
        R::DefaultConstructorMarker => orig_class == "kotlin.jvm.internal.DefaultConstructorMarker",
        R::Continuation => orig_class == "kotlin.coroutines.Continuation",
        R::BaseContinuationImpl => {
            orig_class == "kotlin.coroutines.jvm.internal.BaseContinuationImpl"
        }
        R::ContinuationImpl => {
            orig_class == "kotlin.coroutines.jvm.internal.ContinuationImpl"
                || orig_class == "kotlin.coroutines.jvm.internal.BaseContinuationImpl"
        }
        R::SuspendLambda => orig_class == "kotlin.coroutines.jvm.internal.SuspendLambda",
        R::RestrictedContinuationImpl => {
            orig_class == "kotlin.coroutines.jvm.internal.RestrictedContinuationImpl"
        }
        R::RestrictedSuspendLambda => {
            orig_class == "kotlin.coroutines.jvm.internal.RestrictedSuspendLambda"
        }
        R::CoroutineSingletons => orig_class == "kotlin.coroutines.intrinsics.CoroutineSingletons",
        R::DebugMetadata => orig_class == "kotlin.coroutines.jvm.internal.DebugMetadata",
        R::FunctionReferenceImpl => {
            orig_class.starts_with("kotlin.jvm.internal.") && orig_class.contains("Reference")
        }
        R::Composer => orig_class == "androidx.compose.runtime.Composer",
        _ => false,
    }
}

fn matches_role_field(role: RuntimeRole, orig_class: &str, orig_field: &str) -> bool {
    match role {
        RuntimeRole::Unit => orig_class == "kotlin.Unit" && orig_field == "INSTANCE",
        RuntimeRole::CoroutineSingletons => {
            orig_class == "kotlin.coroutines.intrinsics.CoroutineSingletons"
                && orig_field == "COROUTINE_SUSPENDED"
        }
        _ => false,
    }
}

fn r8o_fixtures() -> Vec<(PathBuf, PathBuf)> {
    let root = plan_util::fixtures_dir();
    let dex_dir = root.join("dex");
    let ref_dir = root.join("ref");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dex_dir).expect("read fixtures/dex") {
        let path = entry.unwrap().path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.starts_with("kotlin-") && name.ends_with(".r8o.dex") {
            let stem = name.trim_end_matches(".dex");
            let map_path = ref_dir.join(format!("{stem}.mapping.txt"));
            if map_path.is_file() {
                out.push((path, map_path));
            }
        }
    }
    out.sort();
    assert!(!out.is_empty(), "expected .r8o fixtures with mapping files");
    out
}

fn check_member_against_mapping(
    program: &Program<'_>,
    mapping: &R8Mapping,
    role: RuntimeRole,
    member: RoleMember,
) -> Result<(), String> {
    let symbols = program.symbols();
    match member {
        RoleMember::Type(t) => {
            let obf_desc = symbols.type_desc(t);
            let orig = mapping.orig_class(obf_desc);
            if matches_role_type(role, &orig) {
                Ok(())
            } else {
                Err(format!(
                    "role {} resolved to type {obf_desc} (orig: {orig})",
                    role.name()
                ))
            }
        }
        RoleMember::Field(f) => {
            let sym = symbols.field(f);
            let obf_desc = symbols.type_desc(sym.class);
            let obf_name = symbols.get_string(sym.name).unwrap_or("?");
            let origs = mapping.orig_fields(obf_desc, obf_name);
            if origs.iter().any(|(c, n)| matches_role_field(role, c, n)) {
                Ok(())
            } else {
                Err(format!(
                    "role {} resolved to field {obf_desc}->{obf_name} (origs: {origs:?})",
                    role.name()
                ))
            }
        }
        RoleMember::Method(m) => {
            let sym = symbols.method(m);
            let obf_desc = symbols.type_desc(sym.class);
            let obf_name = symbols.get_string(sym.name).unwrap_or("?");
            let obf_proto = symbols.proto_descriptor(sym.proto);
            let origs = mapping.orig_methods(obf_desc, obf_name, &obf_proto);
            if origs.iter().any(|(c, n)| matches_role_method(role, c, n)) {
                Ok(())
            } else {
                Err(format!(
                    "role {} resolved to method {obf_desc}->{obf_name}{obf_proto} (origs: {origs:?})",
                    role.name()
                ))
            }
        }
    }
}

/// Whether `role` has at least one defined class or method with code present in `program`
/// according to `mapping`.
fn role_present_in_program(program: &Program<'_>, mapping: &R8Mapping, role: RuntimeRole) -> bool {
    use RuntimeRole as R;
    let symbols = program.symbols();
    let is_type_role = matches!(
        role,
        R::Unit
            | R::FunctionFamily
            | R::Lambda
            | R::RefBoxes
            | R::DefaultConstructorMarker
            | R::Continuation
            | R::BaseContinuationImpl
            | R::ContinuationImpl
            | R::SuspendLambda
            | R::RestrictedContinuationImpl
            | R::RestrictedSuspendLambda
            | R::CoroutineSingletons
            | R::DebugMetadata
            | R::FunctionReferenceImpl
            | R::Composer
    );
    if is_type_role {
        return program.classes().any(|c| {
            let orig = mapping.orig_class(symbols.type_desc(c.ty));
            if role == R::ContinuationImpl {
                orig == "kotlin.coroutines.jvm.internal.ContinuationImpl"
            } else {
                matches_role_type(role, &orig)
            }
        });
    }
    program.classes().any(|c| {
        let obf_desc = symbols.type_desc(c.ty);
        c.methods.iter().any(|m| {
            if m.code.is_none() {
                return false;
            }
            let sym = symbols.method(m.id);
            let obf_name = symbols.get_string(sym.name).unwrap_or("?");
            let obf_proto = symbols.proto_descriptor(sym.proto);
            let proto_ok = match role {
                R::CheckNotNull => obf_proto == "(Ljava/lang/Object;)V",
                R::CheckNotNullMessage => obf_proto == "(Ljava/lang/Object;Ljava/lang/String;)V",
                R::AreEqual => obf_proto == "(Ljava/lang/Object;Ljava/lang/Object;)Z",
                R::AreEqualIeee => obf_proto != "(Ljava/lang/Object;Ljava/lang/Object;)Z",
                _ => true,
            };
            proto_ok
                && mapping
                    .orig_methods(obf_desc, obf_name, &obf_proto)
                    .iter()
                    .any(|(oc, on)| matches_role_method(role, oc, on))
        })
    })
}

/// Explicit reasoned allowlist for roles present in an `.r8o` mapping that cannot be
/// identified by name-free shape (`docs/ROADMAP.md` Phase 4 K1 acceptance: every role present
/// in the mapping resolves apart from those listed with their reason).
fn allowlisted_unresolved(
    _fname: &str,
    role: RuntimeRole,
    program: &Program<'_>,
    mapping: &R8Mapping,
) -> Option<&'static str> {
    let symbols = program.symbols();
    match role {
        RuntimeRole::FunctionFamily => {
            let has_marker = program
                .classes()
                .any(|c| mapping.orig_class(symbols.type_desc(c.ty)) == "kotlin.Function");
            if !has_marker {
                return Some("R8 removed the kotlin.Function common marker interface");
            }
            // §2.2 requires >= 3 distinct arities with an abstract invoke method under kotlin.Function.
            let active_arities = program
                .classes()
                .filter(|c| {
                    c.access.is_interface()
                        && c.methods.len() == 1
                        && mapping
                            .orig_class(symbols.type_desc(c.ty))
                            .starts_with("kotlin.jvm.functions.Function")
                })
                .count();
            if active_arities < 3 {
                Some("fewer than 3 FunctionN interfaces retain an invoke method after R8 shrinking")
            } else {
                None
            }
        }
        RuntimeRole::Lambda => {
            let has_arity = program.classes().any(|c| {
                mapping.orig_class(symbols.type_desc(c.ty)) == "kotlin.jvm.internal.Lambda"
                    && !c.fields.is_empty()
            });
            if has_arity {
                None
            } else {
                Some("R8 stripped Lambda's arity field, constructor, and FunctionBase interface")
            }
        }
        RuntimeRole::RefBoxes => {
            let obj = program.object_type();
            let has_unspecialized_ref = program.classes().any(|c| {
                mapping
                    .orig_class(symbols.type_desc(c.ty))
                    .starts_with("kotlin.jvm.internal.Ref$")
                    && c.fields.len() == 1
                    && {
                        let fty = symbols.field(c.fields[0].id).ty;
                        symbols.is_primitive(fty) || fty == obj
                    }
            });
            if has_unspecialized_ref {
                None
            } else {
                Some("R8 specialized Ref$ObjectRef.element from Object to a single concrete class")
            }
        }
        RuntimeRole::FunctionReferenceImpl => {
            // R8 may strip the (Class, String, String, int) metadata constructor parameters when unused.
            let has_4_param_ctor = program.classes().any(|c| {
                let orig = mapping.orig_class(symbols.type_desc(c.ty));
                if !(orig.starts_with("kotlin.jvm.internal.") && orig.contains("Reference")) {
                    return false;
                }
                c.methods.iter().any(|m| {
                    let sym = symbols.method(m.id);
                    symbols.get_string(sym.name) == Some("<init>")
                        && symbols
                            .get_proto(sym.proto)
                            .is_some_and(|p| p.params.len() >= 4)
                })
            });
            if has_4_param_ctor {
                None
            } else {
                Some(
                    "R8 stripped the (Class, String, String, int) constructor of FunctionReference",
                )
            }
        }
        _ => None,
    }
}

#[test]
fn runtime_map_matches_r8o_mapping_files() {
    let opts = KotlinOptions::default();
    let mut wrong = Vec::new();
    let mut missing = Vec::new();
    let mut total_resolved = 0usize;
    let mut fixtures_checked = 0usize;

    for (dex_path, map_path) in r8o_fixtures() {
        let fname = dex_path.file_name().unwrap().to_str().unwrap();
        let mapping_text = std::fs::read_to_string(&map_path).unwrap();
        let mapping = R8Mapping::parse(&mapping_text);

        plan_util::with_program(&dex_path, |program| {
            let mut fuel = Fuel::new(opts.budgets.plan);
            let lift = |m| plan_util::lift_method(program, m);
            let kp = plan(program, &opts, &lift, &mut fuel);
            let rt = kp.runtime();

            let mut resolved_roles: BTreeSet<&'static str> = BTreeSet::new();
            for &role in RuntimeRole::ALL {
                if let RoleResolution::Resolved { members, .. } = rt.get(role) {
                    resolved_roles.insert(role.name());
                    total_resolved += 1;
                    for &member in members {
                        if let Err(msg) =
                            check_member_against_mapping(program, &mapping, role, member)
                        {
                            wrong.push(format!("{fname}: {msg}"));
                        }
                    }
                } else if role_present_in_program(program, &mapping, role) {
                    if let Some(reason) = allowlisted_unresolved(fname, role, program, &mapping) {
                        println!("{fname}: allowlisted unresolved {}: {reason}", role.name());
                    } else {
                        missing.push(format!(
                            "{fname}: role {} present in mapping but got {:?}",
                            role.name(),
                            rt.get(role)
                        ));
                    }
                }
            }
            println!(
                "{fname}: {} roles resolved ({:?})",
                resolved_roles.len(),
                resolved_roles
            );
            fixtures_checked += 1;
        });
    }

    assert!(
        fixtures_checked >= 15,
        "checked {fixtures_checked} .r8o fixtures"
    );
    assert!(
        total_resolved > 0,
        "expected resolved roles across .r8o fixtures"
    );
    assert!(
        wrong.is_empty(),
        "runtime map resolved members not matching R8 mapping:\n{}",
        wrong.join("\n")
    );
    assert!(
        missing.is_empty(),
        "runtime map missed roles present in R8 mapping:\n{}",
        missing.join("\n")
    );
}

#[test]
fn r8s_fixtures_have_no_candidate_units() {
    let dir = plan_util::fixtures_dir().join("dex");
    let opts = KotlinOptions::default();
    let mut checked = 0usize;
    for entry in std::fs::read_dir(&dir).expect("read fixtures/dex") {
        let path = entry.unwrap().path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !name.starts_with("kotlin-") || !name.ends_with(".r8s.dex") {
            continue;
        }
        plan_util::with_program(&path, |program| {
            let unit_plan = plan_util::build_units(program);
            let mut fuel = Fuel::new(opts.budgets.plan);
            let lift = |m| plan_util::lift_method(program, m);
            let kp = plan(program, &opts, &lift, &mut fuel);
            let ku =
                dexrs_kotlin::languages(&kp, program, unit_plan.units(), None, &lift, &mut fuel);
            assert_eq!(
                ku.counts().units,
                0,
                "{name}: metadata-stripped .r8s variant must have 0 candidate units"
            );
            checked += 1;
        });
    }
    assert!(checked >= 15, "checked {checked} .r8s fixtures");
}

/// The additive coroutine helpers of the runtime map (`intercepted`, `probeCoroutineSuspended`,
/// `SafeContinuation` and `getOrThrow`, and the kotlinx `CancellableContinuationImpl` roles of
/// `k4-builders-design.md` §5) resolve to nothing the R8 mapping names otherwise: 0 false
/// positives on every `.r8o` fixture (each may also stay unresolved, review amendment 11).
#[test]
fn coroutine_helpers_match_r8o_mapping_files() {
    let opts = KotlinOptions::default();
    let mut wrong = Vec::new();
    let mut resolved = 0usize;
    let mut fixtures_checked = 0usize;
    for (dex_path, map_path) in r8o_fixtures() {
        let fname = dex_path.file_name().unwrap().to_str().unwrap().to_owned();
        let mapping = R8Mapping::parse(&std::fs::read_to_string(&map_path).unwrap());
        plan_util::with_program(&dex_path, |program| {
            let mut fuel = Fuel::new(opts.budgets.plan);
            let lift = |m| plan_util::lift_method(program, m);
            let kp = plan(program, &opts, &lift, &mut fuel);
            let rt = kp.runtime();
            let s = program.symbols();
            let (bad, n) = check_coroutine_helpers(program, rt, &mapping, &fname);
            resolved += n;
            wrong.extend(bad);
            // The `.r8o` variant of `coroutinesx` keeps `CancellableContinuationImpl` (renamed),
            // but R8 also removed the probe test of every builder tail, so no site has the full
            // prefix-and-tail shape: the shape resolver must refuse (negative case).
            if fname == "kotlin-coroutinesx.r8o.dex" {
                let cci_defined = program.classes().any(|c| {
                    mapping.orig_class(s.type_desc(c.ty))
                        == "kotlinx.coroutines.CancellableContinuationImpl"
                });
                assert!(cci_defined, "coroutinesx.r8o defines the renamed CCI");
                assert!(
                    rt.kotlinx_cancellable().is_none(),
                    "CCI must not resolve by shape without a full shape site"
                );
            }
            println!(
                "{fname}: intercepted {:?}, probe {:?}, safe continuation {:?}, cancellable {}",
                rt.intercepted().map(|m| s.method_descriptor(m)),
                rt.probe_coroutine_suspended()
                    .map(|m| s.method_descriptor(m)),
                rt.safe_continuation().map(|t| s.type_desc(t).to_owned()),
                rt.kotlinx_cancellable().is_some()
            );
            fixtures_checked += 1;
        });
    }
    assert!(
        fixtures_checked >= 15,
        "checked {fixtures_checked} .r8o fixtures"
    );
    println!("{resolved} helper members checked");
    assert!(
        wrong.is_empty(),
        "coroutine helpers resolved to members the R8 mapping names otherwise:\n{}",
        wrong.join("\n")
    );
}

/// Checks every resolved coroutine helper role of `rt` against `mapping`: returns the roles
/// that resolved to a member the mapping names otherwise, and how many roles resolved.
fn check_coroutine_helpers(
    program: &dexrs_model::Program<'_>,
    rt: &dexrs_kotlin::RuntimeMap,
    mapping: &R8Mapping,
    fname: &str,
) -> (Vec<String>, usize) {
    let s = program.symbols();
    let check_method = |what: &str, m: dexrs_model::MethodId, want: &[(&str, &str)]| {
        let sym = s.method(m);
        let obf_desc = s.type_desc(sym.class).to_owned();
        let obf_name = s.get_string(sym.name).unwrap_or("?").to_owned();
        let obf_proto = s.proto_descriptor(sym.proto);
        let origs = mapping.orig_methods(&obf_desc, &obf_name, &obf_proto);
        let ok = origs
            .iter()
            .any(|(c, n)| want.iter().any(|(wc, wn)| c == wc && n == wn));
        (!ok).then(|| {
            format!(
                "{fname}: {what} resolved to {obf_desc}->{obf_name}{obf_proto} (origs: {origs:?})"
            )
        })
    };
    let mut results: Vec<Option<String>> = Vec::new();
    if let Some(m) = rt.intercepted() {
        results.push(check_method(
            "intercepted",
            m,
            &[
                ("kotlin.coroutines.intrinsics.IntrinsicsKt", "intercepted"),
                (
                    "kotlin.coroutines.intrinsics.IntrinsicsKt__IntrinsicsJvmKt",
                    "intercepted",
                ),
            ],
        ));
    }
    if let Some(m) = rt.probe_coroutine_suspended() {
        results.push(check_method(
            "probeCoroutineSuspended",
            m,
            &[(
                "kotlin.coroutines.jvm.internal.DebugProbesKt",
                "probeCoroutineSuspended",
            )],
        ));
    }
    if let Some(m) = rt.safe_continuation_get_or_throw() {
        results.push(check_method(
            "SafeContinuation.getOrThrow",
            m,
            &[("kotlin.coroutines.SafeContinuation", "getOrThrow")],
        ));
    }
    let check_type = |what: &str, t: dexrs_model::TypeId, want: &str| {
        let orig = mapping.orig_class(s.type_desc(t));
        (orig != want).then(|| {
            format!(
                "{fname}: {what} resolved to {} (orig: {orig})",
                s.type_desc(t)
            )
        })
    };
    if let Some(t) = rt.safe_continuation() {
        results.push(check_type(
            "SafeContinuation",
            t,
            "kotlin.coroutines.SafeContinuation",
        ));
    }
    if let Some(c) = rt.kotlinx_cancellable() {
        results.push(check_type(
            "CancellableContinuationImpl",
            c.impl_ty,
            "kotlinx.coroutines.CancellableContinuationImpl",
        ));
        results.push(check_type(
            "CancellableContinuation",
            c.iface,
            "kotlinx.coroutines.CancellableContinuation",
        ));
        let cci = "kotlinx.coroutines.CancellableContinuationImpl";
        results.push(check_method("CCI.<init>", c.ctor, &[(cci, "<init>")]));
        results.push(check_method(
            "CCI.initCancellability",
            c.init_cancellability,
            &[(cci, "initCancellability")],
        ));
        results.push(check_method(
            "CCI.getResult",
            c.get_result,
            &[(cci, "getResult")],
        ));
    }
    let n = results.len();
    (results.into_iter().flatten().collect(), n)
}

/// A hand-verified `ProGuard` mapping for the R8-renamed coroutine runtime of mobywatel (no
/// mapping file ships with the app; each line was checked against the bytecode,
/// `k4-builders-design.md` §5). It drives [`check_coroutine_helpers`] through every K4f
/// resolver the `.r8o` fixtures never reach: the CCI shape roles, the probe tie-break
/// (`->c` is `probeCoroutineSuspended`, `->b` the empty `probeCoroutineResumed`) and the
/// inherited-static `intercepted` alias.
const MOBYWATEL_COROUTINE_MAPPING: &str = "\
kotlin.coroutines.Continuation -> tq.e:
kotlin.coroutines.SafeContinuation -> tq.k:
    java.lang.Object getOrThrow() -> a
kotlin.coroutines.intrinsics.IntrinsicsKt__IntrinsicsJvmKt -> uq.c:
    kotlin.coroutines.Continuation intercepted(kotlin.coroutines.Continuation) -> c
kotlin.coroutines.intrinsics.IntrinsicsKt -> uq.b:
kotlin.coroutines.jvm.internal.DebugProbesKt -> vq.g:
    void probeCoroutineResumed(kotlin.coroutines.Continuation) -> b
    void probeCoroutineSuspended(kotlin.coroutines.Continuation) -> c
kotlinx.coroutines.CancellableContinuation -> ju.n:
kotlinx.coroutines.CancellableContinuationImpl -> ju.p:
    void <init>(kotlin.coroutines.Continuation,int) -> <init>
    void initCancellability() -> D
    java.lang.Object getResult() -> x
";

/// Positive floor for the K4f resolvers on a real R8 app through a synthetic mapping, plus
/// the tie-break and alias negatives (`docs/KOTLIN.md` §4.2 K4 scope, review finding 6).
#[test]
#[ignore = "real APK test (set DEXRS_MOBYWATEL_APK or DEXRS_APKS)"]
fn coroutine_helpers_match_synthetic_mobywatel_mapping() {
    let path = std::env::var_os("DEXRS_MOBYWATEL_APK")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .or_else(|| {
            std::env::var("DEXRS_APKS").ok().and_then(|env| {
                env.split(':').map(|p| PathBuf::from(p.trim())).find(|pb| {
                    pb.file_name()
                        .is_some_and(|n| n.to_string_lossy().contains("mobywatel"))
                        && pb.is_file()
                })
            })
        });
    let Some(path) = path else {
        eprintln!("skipping: set DEXRS_MOBYWATEL_APK or DEXRS_APKS");
        return;
    };
    let mapping = R8Mapping::parse(MOBYWATEL_COROUTINE_MAPPING);
    let opts = KotlinOptions::default();
    plan_util::with_program(&path, |program| {
        let mut fuel = Fuel::new(opts.budgets.plan);
        let lift = |m| plan_util::lift_method(program, m);
        let kp = plan(program, &opts, &lift, &mut fuel);
        let rt = kp.runtime();
        let s = program.symbols();
        assert!(rt.kotlinx_cancellable().is_some(), "CCI roles by shape");
        assert!(rt.intercepted().is_some() && rt.probe_coroutine_suspended().is_some());
        let (wrong, resolved) = check_coroutine_helpers(program, rt, &mapping, "mobywatel");
        assert!(
            wrong.is_empty(),
            "resolved to members the mapping names otherwise:\n{}",
            wrong.join("\n")
        );
        // intercepted, probe, SafeContinuation + getOrThrow, and the 5 CCI roles.
        assert!(resolved >= 9, "only {resolved} helper roles resolved");
        // The check is not vacuous: a mapping that swaps the probe twins is caught.
        let swapped = R8Mapping::parse(
            &MOBYWATEL_COROUTINE_MAPPING
                .replace(
                    "probeCoroutineResumed(kotlin.coroutines.Continuation) -> b",
                    "probeCoroutineResumed(kotlin.coroutines.Continuation) -> TMP",
                )
                .replace(
                    "probeCoroutineSuspended(kotlin.coroutines.Continuation) -> c",
                    "probeCoroutineSuspended(kotlin.coroutines.Continuation) -> b",
                )
                .replace("-> TMP", "-> c"),
        );
        let (wrong_swapped, _) = check_coroutine_helpers(program, rt, &swapped, "swapped");
        assert_eq!(wrong_swapped.len(), 1, "{wrong_swapped:?}");
        // Tie-break negative: the empty `probeCoroutineResumed` twin is not the probe.
        let resumed = s.lookup_method_desc("Lvq/g;->b(Ltq/e;)V").unwrap();
        assert!(!rt.is_probe_coroutine_suspended(resumed));
        // Alias positive: the facade subclass's inherited static resolves to `intercepted`.
        let alias = s.lookup_method_desc("Luq/b;->c(Ltq/e;)Ltq/e;").unwrap();
        assert!(rt.is_intercepted(alias));
        // CCI shape negatives: neither the CCI's other `()V` / `()Object` members nor the
        // interface are taken for the roles.
        let c = rt.kotlinx_cancellable().unwrap();
        let cci = program.class(c.impl_ty).unwrap();
        let other_void = cci
            .methods
            .iter()
            .map(|m| m.id)
            .filter(|&m| m != c.init_cancellability)
            .filter(|&m| s.proto_descriptor(s.method(m).proto) == "()V")
            .count();
        assert!(
            other_void > 0,
            "the shape must choose among several ()V members"
        );
        assert_ne!(c.impl_ty, c.iface);
    });
}
