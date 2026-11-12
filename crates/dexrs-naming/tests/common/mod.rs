//! Shared helpers of the plugin's integration tests: fixture programs joined to the embedded
//! framework class set, the plugin's options and hooks, and the printed units of a plan.

#![allow(
    dead_code,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test support: each test crate uses a part of it, and failures are the test's"
)]

use std::collections::BTreeMap;
use std::sync::LazyLock;

use dexrs_container::Artifact;
use dexrs_decompile::{DecompileError, DecompileOptions, Hooks};
use dexrs_idioms::Plan;
use dexrs_model::{ClassSet, Program, Role};
use dexrs_plugin::{HookSet, PluginOptions};

/// The embedded framework class set, as the CLI joins it by default.
pub fn embedded() -> &'static ClassSet {
    static SET: LazyLock<ClassSet> =
        LazyLock::new(|| dexrs_decompile::embedded_framework().expect("the embedded set"));
    &SET
}

/// The options of a run: with `plugin`, the plugin enabled with those settings
/// (`smart-naming.<option>=<value>`), and `rename_short`.
pub fn options(plugin: Option<&[&str]>, rename_short: bool) -> DecompileOptions {
    let plugins = match plugin {
        Some(settings) => {
            PluginOptions::resolve(&[&dexrs_naming::PLUGIN], &[dexrs_naming::ID], settings)
                .expect("the plugin's options")
        }
        None => PluginOptions::default(),
    };
    DecompileOptions {
        plugins,
        rename_short,
        ..DecompileOptions::default()
    }
}

/// The hooks `opts` enables, as the binary builds them.
pub fn hooks(opts: &DecompileOptions) -> Hooks<'static> {
    HookSet::collect(&[&dexrs_naming::PLUGIN], &opts.plugins).expect("the hooks")
}

/// Runs `f` on the finished program of fixture file `name` (under `fixtures/dex`), joined
/// to `framework`, with its reverse-reference index built.
pub fn with_program<R>(
    name: &str,
    framework: Option<&ClassSet>,
    f: impl FnOnce(&Program<'_>) -> R,
) -> R {
    let path = dexrs_testkit::fixtures_dir().join(name);
    with_program_at(&path.display().to_string(), framework, f)
}

/// Runs `f` on the finished program of the artifact at `name` (a path), joined to
/// `framework`, with its reverse-reference index built.
pub fn with_program_at<R>(
    name: &str,
    framework: Option<&ClassSet>,
    f: impl FnOnce(&Program<'_>) -> R,
) -> R {
    let artifact =
        Artifact::open(std::path::Path::new(name)).unwrap_or_else(|e| panic!("open {name}: {e}"));
    let entries = artifact
        .dex_entries()
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut program = Program::new();
    if let Some(set) = framework {
        program.set_framework(set).unwrap();
    }
    for entry in &entries {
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
    program.build_xrefs();
    f(&program)
}

/// Every unit of `plan` printed with `opts` and `hooks`, by its file path.
pub fn texts(
    program: &Program<'_>,
    plan: &Plan,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
) -> BTreeMap<String, String> {
    let units: Vec<_> = plan.unit_ids().collect();
    let mut out = BTreeMap::new();
    dexrs_decompile::decompile_units(program, plan, &units, opts, hooks, |u| {
        out.insert(u.path.clone(), u.text);
        Ok::<(), DecompileError>(())
    })
    .unwrap();
    out
}

/// The printed units of fixture file `name` with the embedded framework, planned and
/// printed with `opts` and the hooks they enable.
pub fn fixture_texts(name: &str, opts: &DecompileOptions) -> BTreeMap<String, String> {
    with_program(name, Some(embedded()), |program| {
        let hooks = hooks(opts);
        let plan = dexrs_decompile::plan(program, opts, &hooks);
        texts(program, &plan, opts, &hooks)
    })
}

/// The text of the unit at `path` among `texts`.
pub fn unit<'t>(texts: &'t BTreeMap<String, String>, path: &str) -> &'t str {
    texts.get(path).unwrap_or_else(|| {
        panic!(
            "no unit {path} among {:?}",
            texts.keys().collect::<Vec<_>>()
        )
    })
}

/// The body of method `name` in `text`: from the line declaring it (`name(` after a space)
/// to the line closing it at the same indentation.
pub fn method<'t>(text: &'t str, name: &str) -> &'t str {
    let needle = format!(" {name}(");
    let start = text
        .find(&needle)
        .unwrap_or_else(|| panic!("no method {name} in\n{text}"));
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let indent = text[line_start..].chars().take_while(|c| *c == ' ').count();
    let close = format!("\n{}}}", " ".repeat(indent));
    let end = text[start..]
        .find(&close)
        .map_or(text.len(), |i| start + i + close.len());
    &text[line_start..end]
}
