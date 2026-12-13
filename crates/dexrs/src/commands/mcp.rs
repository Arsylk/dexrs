//! `dexrs mcp`: Model Context Protocol `2025-03-26` server (`docs/DAEMON.md` §5.1).
//!
//! Runs an in-process MCP server over newline-delimited JSON-RPC 2.0 on stdio (default) or
//! Loopback Streamable HTTP (`--http <addr>`), or proxies stdio transparently to a running
//! `dexrs serve` Unix socket when `--connect <socket>` is supplied.

use dexrs_server::ProjectSpec;
use dexrs_server::mcp::{McpOptions, serve_http, serve_stdio};

use crate::cli::McpCliOptions;
use crate::commands::server_hooks::{build_manager, proxy_unix_socket};
use crate::{Error, Result};

/// Runs `dexrs mcp` over stdio, Streamable HTTP (`--http`), or a Unix socket proxy
/// (`--connect`).
///
/// # Errors
///
/// Connecting to `--connect <socket>` failed, binding `--http` was refused or failed, the
/// cache or framework could not be initialized, or an unrecoverable transport error occurred.
pub fn run(opts: &McpCliOptions) -> Result<()> {
    if let Some(socket) = &opts.connect {
        return proxy_unix_socket(socket);
    }

    let manager = build_manager(
        opts.cache_dir.as_deref(),
        opts.jdk.clone(),
        None,
        !opts.allow_remote,
    )?;
    let initial_spec = build_initial_spec(opts);
    let mcp_opts = McpOptions {
        initial_spec,
        allow_remote: opts.allow_remote,
        auth_token: opts.auth_token.clone(),
        ..McpOptions::default()
    };

    if let Some(addr) = opts.http {
        serve_http(manager, addr, mcp_opts).map_err(|e| Error::Server(e.to_string()))
    } else {
        serve_stdio(manager, mcp_opts).map_err(|e| Error::Server(e.to_string()))
    }
}

/// Builds the startup [`ProjectSpec`] from `--input`, if supplied.
#[must_use]
pub fn build_initial_spec(opts: &McpCliOptions) -> Option<ProjectSpec> {
    let input = opts.input.as_ref()?;
    let mut spec = ProjectSpec::new(input.clone());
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
