//! `dexrs lsp`: Language Server Protocol 3.17 server (`docs/DAEMON.md` §4.1).
//!
//! Runs an isolated in-process LSP session over `Content-Length`-framed stdio, or acts as a
//! transparent byte proxy from stdio to a running `dexrs serve` Unix socket when
//! `--connect <socket>` is supplied (exiting `0` on socket EOF).

use dexrs_server::ProjectSpec;
use dexrs_server::lsp::{LspOptions, serve_stdio};

use crate::cli::LspCliOptions;
use crate::commands::server_hooks::{build_manager, proxy_unix_socket};
use crate::{Error, Result};

/// Runs `dexrs lsp` and returns the process exit code: for an in-process stdio session, the
/// exact LSP 3.17 exit code (`0` after `shutdown` + `exit`, `1` when `exit` arrives without
/// `shutdown`); for `--connect <socket>`, acts as a transparent byte proxy and exits `0` on
/// socket EOF.
///
/// # Errors
///
/// Connecting to `--connect <socket>` failed, the cache or framework could not be initialized,
/// or an unrecoverable transport error occurred.
pub fn run(opts: &LspCliOptions) -> Result<i32> {
    if let Some(socket) = &opts.connect {
        proxy_unix_socket(socket)?;
        return Ok(0);
    }

    let manager = build_manager(opts.cache_dir.as_deref(), opts.jdk.clone(), None, true)?;
    let initial_spec = build_initial_spec(opts);
    let lsp_opts = LspOptions {
        initial_spec,
        export_all: opts.export_all,
        ..LspOptions::default()
    };

    serve_stdio(manager, lsp_opts).map_err(|e| Error::Server(e.to_string()))
}

/// Builds the startup [`ProjectSpec`] from `--export` and/or `--input`, if either was given.
#[must_use]
pub fn build_initial_spec(opts: &LspCliOptions) -> Option<ProjectSpec> {
    let (path, input_path) = match (&opts.export, &opts.input) {
        (Some(export_dir), paired_input) => (export_dir.clone(), paired_input.clone()),
        (None, Some(input)) => (input.clone(), None),
        (None, None) => return None,
    };
    let mut spec = ProjectSpec::new(path);
    spec.input_path = input_path;
    spec.target = opts.target;
    spec.verify = opts.verify;
    spec.no_tidy = opts.no_tidy;
    spec.rename_short = opts.rename_short;
    spec.compose_plain = opts.compose_plain;
    spec.plugins.clone_from(&opts.plugins);
    spec.plugin_options.clone_from(&opts.plugin_options);
    spec.kotlin_libraries.clone_from(&opts.kotlin_libraries);
    spec.project_file.clone_from(&opts.project_file);
    Some(spec)
}
