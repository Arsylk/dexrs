//! Plugin hook abstraction for `dexrs-server` (`docs/DAEMON.md` §3.2).
//!
//! `dexrs-server` stays plugin-neutral: concrete plugin crates (`dexrs-naming`, `dexrs-deobf`)
//! are wired only at the `dexrs` binary layer by supplying an implementation of [`HookFactory`].
//! Callers without plugins use [`NoopHookFactory`].

use dexrs_plugin::{Hooks, PluginOptions};

/// An owned set of configured plugin instances and optional runtime helpers for one open project.
///
/// Kept on the project actor's stack so [`Hooks`] can borrow from it safely under
/// `#![forbid(unsafe_code)]`.
pub trait HookSession: Send + Sync {
    /// Returns the active [`Hooks`] for decompilation calls.
    fn hooks(&self) -> Hooks<'_>;

    /// Returns deterministic identity bytes (plugin ids/versions, resolved options, pipeline and
    /// JVM helper identities) hashed into content-addressed `ProjectId` and unit cache keys.
    fn identity_bytes(&self) -> Vec<u8>;
}

/// Factory that resolves requested plugin names and `-P` option pairs into validated
/// [`PluginOptions`] and an owned [`HookSession`].
pub trait HookFactory: Send + Sync {
    /// Resolves `plugins` and `plugin_options` (`(key, value)` pairs where `key` is
    /// `<plugin>.<option>`) into validated options and a live [`HookSession`].
    fn create(
        &self,
        plugins: &[String],
        plugin_options: &[(String, String)],
    ) -> Result<(PluginOptions, Box<dyn HookSession>), String>;

    /// Optional sandbox evaluation service (`docs/VM.md` §3) for MCP `eval_method` and
    /// LSP `dexrs/eval`. Returns `None` when not wired into this server instance.
    fn eval_service(&self) -> Option<&dyn dexrs_plugin::EvalService> {
        None
    }
}

/// A [`HookSession`] with no plugins or helpers active.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopHookSession;

impl HookSession for NoopHookSession {
    fn hooks(&self) -> Hooks<'_> {
        Hooks::none()
    }

    fn identity_bytes(&self) -> Vec<u8> {
        Vec::new()
    }
}

/// Default [`HookFactory`] returning empty [`Hooks::none`] when no plugins are requested.
///
/// Rejects non-empty `plugins` or `plugin_options` requests rather than silently ignoring them.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopHookFactory;

impl HookFactory for NoopHookFactory {
    fn create(
        &self,
        plugins: &[String],
        plugin_options: &[(String, String)],
    ) -> Result<(PluginOptions, Box<dyn HookSession>), String> {
        if let Some(first) = plugins.first() {
            return Err(format!(
                "unknown plugin `{first}`: no plugins are registered in this server instance"
            ));
        }
        if let Some((key, _)) = plugin_options.first() {
            return Err(format!(
                "cannot apply plugin option `{key}`: no plugins are registered in this server instance"
            ));
        }
        Ok((PluginOptions::new(), Box::new(NoopHookSession)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_factory_returns_empty_hooks() {
        let factory = NoopHookFactory;
        let (opts, session) = factory.create(&[], &[]).unwrap();
        assert!(opts.is_empty());
        assert!(session.hooks().is_none());
        assert!(session.identity_bytes().is_empty());
    }

    #[test]
    fn noop_factory_rejects_unknown_plugin_and_option() {
        let factory = NoopHookFactory;
        let err = factory
            .create(&["string-decrypt".to_owned()], &[])
            .err()
            .unwrap();
        assert!(err.contains("string-decrypt"), "{err}");

        let err = factory
            .create(
                &[],
                &[("string-decrypt.enabled".to_owned(), "true".to_owned())],
            )
            .err()
            .unwrap();
        assert!(err.contains("string-decrypt.enabled"), "{err}");
    }

    #[test]
    fn traits_are_object_safe_and_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<NoopHookFactory>();
        assert_send_sync::<NoopHookSession>();
        assert_send_sync::<Box<dyn HookFactory>>();
        assert_send_sync::<Box<dyn HookSession>>();
    }
}
