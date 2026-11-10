//! Plugins and the hooks they offer (`docs/PLUGINS.md` §3.1): the [`Plugin`] trait, the
//! [`HookSet`] that collects what the enabled plugins offer, with its refusals, and the
//! finished [`Hooks`] the pipeline's entry points take.

use std::fmt;

use dexrs_idioms::{COMMON_ORDER, JAVA_ORDER, LEGALISE, Pass};

use crate::jdk::JdkOracle;
use crate::naming::{LocalNameProvider, NameProvider};
use crate::options::{OptionSpec, PluginOptions};
use crate::pipeline::PipelineHost;
use crate::stage::IrStage;

/// A plugin: a library crate compiled into the `dexrs` binary behind a cargo feature
/// (`docs/PLUGINS.md` §1). It declares its id, version and option schema, and offers hooks for
/// a run through [`hooks`](Self::hooks). A plugin compiled in but not enabled has no effect.
pub trait Plugin: Send + Sync {
    /// The plugin's id, which `--plugins` and `-P` name (`string-decrypt`, `smart-naming`):
    /// ASCII letters, digits and `-`.
    fn id(&self) -> &'static str;

    /// The plugin's version; part of the cache key and of `report.json`.
    fn version(&self) -> &'static str;

    /// The options the plugin takes (`docs/PLUGINS.md` §5).
    fn options(&self) -> &'static [OptionSpec];

    /// Offers the plugin's hooks for a run with options `opts` (every enabled plugin's,
    /// defaults filled in) to `hooks`. A plugin with nothing to offer under `opts` offers
    /// nothing.
    fn hooks<'h>(&'h self, opts: &PluginOptions, hooks: &mut HookSet<'h>);
}

/// How far a plugin idiom pass reaches (`docs/PLUGINS.md` §4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PassScope {
    /// The pass's rewrite of a body depends on that body alone; it also runs in finish's
    /// incremental rebuild.
    Body,
    /// The pass changes declarations or more than one member; it runs in whole-unit rounds
    /// only, and a method it changed is rebuilt in a whole-unit round.
    Class,
}

/// The hooks of the enabled plugins, which `plan`, `decompile_unit`, `decompile_units` and
/// `export` take (`docs/PLUGINS.md` §3.1). [`Hooks::none`] is the Phase 3 pipeline.
///
/// [`HookSet::finish`] builds it from what the plugins offer; the binary then sets
/// [`pipelines`](Self::pipelines) and [`jdk`](Self::jdk), which no plugin offers.
#[derive(Clone)]
pub struct Hooks<'h> {
    /// The id and version of each enabled plugin, in id order.
    pub plugins: Vec<(&'static str, &'static str)>,
    /// The IR stage between lift and infer (`docs/PLUGINS.md` §4.1), at most one per run.
    pub stage: Option<&'h dyn IrStage>,
    /// The plugin idiom passes with their scopes, in name order (`docs/PLUGINS.md` §4.2).
    pub passes: Vec<(&'static dyn Pass, PassScope)>,
    /// The provider of class, field and accessor names (`docs/PLUGINS.md` §4.3).
    pub names: Option<&'h dyn NameProvider>,
    /// The provider of local and parameter names (`docs/PLUGINS.md` §4.3).
    pub locals: Option<&'h dyn LocalNameProvider>,
    /// Whether duplicate local names are numbered `1`, `2`, ... (`docs/PLUGINS.md` §4.3).
    pub number_duplicates: bool,
    /// The replacement-pipeline host (`docs/PLUGINS.md` §4.4), set by the binary.
    pub pipelines: Option<&'h dyn PipelineHost>,
    /// The JVM helper (`docs/PLUGINS.md` §3.5), set by the binary.
    pub jdk: Option<&'h dyn JdkOracle>,
}

impl Hooks<'_> {
    /// The empty set: no plugin, no hook. The oracles of `docs/DECOMPILE.md` §13 and every
    /// caller without plugins use it.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            plugins: Vec::new(),
            stage: None,
            passes: Vec::new(),
            names: None,
            locals: None,
            number_duplicates: false,
            pipelines: None,
            jdk: None,
        }
    }

    /// Whether the set has no plugin and no hook, as [`Hooks::none`].
    #[must_use]
    pub fn is_none(&self) -> bool {
        self.plugins.is_empty()
            && self.stage.is_none()
            && self.passes.is_empty()
            && self.names.is_none()
            && self.locals.is_none()
            && !self.number_duplicates
            && self.pipelines.is_none()
            && self.jdk.is_none()
    }
}

impl Default for Hooks<'_> {
    fn default() -> Self {
        Self::none()
    }
}

impl fmt::Debug for Hooks<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let passes: Vec<(&str, PassScope)> =
            self.passes.iter().map(|(p, s)| (p.name(), *s)).collect();
        f.debug_struct("Hooks")
            .field("plugins", &self.plugins)
            .field("stage", &self.stage.is_some())
            .field("passes", &passes)
            .field("names", &self.names.is_some())
            .field("locals", &self.locals.is_some())
            .field("number_duplicates", &self.number_duplicates)
            .field("pipelines", &self.pipelines.is_some())
            .field("jdk", &self.jdk.map(JdkOracle::identity))
            .finish()
    }
}

/// A hook of which a run has at most one (`docs/PLUGINS.md` §3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HookKind {
    /// The IR stage.
    Stage,
    /// The name provider.
    Names,
    /// The local name provider.
    Locals,
}

impl HookKind {
    /// The hook's name in messages.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Stage => "an IR stage",
            Self::Names => "a name provider",
            Self::Locals => "a local name provider",
        }
    }
}

/// What [`HookSet::finish`] refuses: the first offer that cannot join the run. The binary
/// reports it as a usage error (exit status 2, `docs/PLUGINS.md` §5).
///
/// A plugin id is empty when the offer was made outside [`HookSet::add_plugin`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HookError {
    /// Two plugins offered a hook of which a run has at most one.
    SecondOffer {
        /// The hook.
        kind: HookKind,
        /// The plugin whose offer was taken.
        first: &'static str,
        /// The plugin whose offer was refused.
        second: &'static str,
    },
    /// A pass's name equals a row of `COMMON_ORDER` or `JAVA_ORDER`, or `legalise`.
    PassNameTaken {
        /// The plugin that offered the pass.
        plugin: &'static str,
        /// The pass's name.
        pass: &'static str,
    },
    /// Two plugin passes share a name.
    DuplicatePass {
        /// The plugin that offered the second pass.
        plugin: &'static str,
        /// The name.
        pass: &'static str,
    },
    /// One plugin was added twice.
    DuplicatePlugin {
        /// The plugin's id.
        id: &'static str,
    },
}

/// A plugin id in a message.
struct Who(&'static str);

impl fmt::Display for Who {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            f.write_str("a caller outside any plugin")
        } else {
            write!(f, "plugin `{}`", self.0)
        }
    }
}

impl fmt::Display for HookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SecondOffer {
                kind,
                first,
                second,
            } => write!(
                f,
                "{} and {} both offer {}; enable only one of them",
                Who(first),
                Who(second),
                kind.name()
            ),
            Self::PassNameTaken { plugin, pass } => write!(
                f,
                "{} offers an idiom pass named `{pass}`, the name of a built-in pass",
                Who(plugin)
            ),
            Self::DuplicatePass { plugin, pass } => write!(
                f,
                "{} offers an idiom pass named `{pass}`, the name of another plugin pass",
                Who(plugin)
            ),
            Self::DuplicatePlugin { id } => write!(f, "plugin `{id}` is added twice"),
        }
    }
}

impl std::error::Error for HookError {}

/// Collects what each enabled plugin offers (`docs/PLUGINS.md` §3.1), in plugin-id order.
///
/// [`stage`](Self::stage), [`names`](Self::names) and [`locals`](Self::locals) refuse a second
/// offer; [`pass`](Self::pass) refuses a name taken by a built-in pass or another plugin pass.
/// A setter records a refusal instead of failing, and [`finish`](Self::finish) returns the
/// first one. [`collect`](Self::collect) runs the whole sequence over the enabled plugins.
#[derive(Default)]
pub struct HookSet<'h> {
    plugins: Vec<(&'static str, &'static str)>,
    current: &'static str,
    stage: Option<(&'static str, &'h dyn IrStage)>,
    passes: Vec<(&'static dyn Pass, PassScope)>,
    names: Option<(&'static str, &'h dyn NameProvider)>,
    locals: Option<(&'static str, &'h dyn LocalNameProvider)>,
    number_duplicates: bool,
    refusal: Option<HookError>,
}

impl<'h> HookSet<'h> {
    /// An empty set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The hooks of the plugins among `available` that `opts` enables, offered in id order,
    /// as [`finish`](Self::finish) returns them.
    ///
    /// # Errors
    ///
    /// The first refusal, as for [`finish`](Self::finish).
    pub fn collect(
        available: &[&'h dyn Plugin],
        opts: &PluginOptions,
    ) -> Result<Hooks<'h>, HookError> {
        let mut enabled: Vec<&'h dyn Plugin> = available
            .iter()
            .copied()
            .filter(|p| opts.is_enabled(p.id()))
            .collect();
        enabled.sort_by_key(|p| p.id());
        let mut set = Self::new();
        for plugin in enabled {
            set.add_plugin(plugin, opts);
        }
        set.finish()
    }

    /// Records `plugin` as enabled and lets it offer its hooks for `opts`; the offers are
    /// attributed to it in refusals. Add the plugins in id order.
    pub fn add_plugin(&mut self, plugin: &'h dyn Plugin, opts: &PluginOptions) {
        let id = plugin.id();
        if self.plugins.iter().any(|(p, _)| *p == id) {
            self.refuse(HookError::DuplicatePlugin { id });
            return;
        }
        self.plugins.push((id, plugin.version()));
        let outer = std::mem::replace(&mut self.current, id);
        plugin.hooks(opts, self);
        self.current = outer;
    }

    /// Offers the run's IR stage; a second offer is refused.
    pub fn stage(&mut self, stage: &'h dyn IrStage) {
        match self.stage {
            Some((first, _)) => self.refuse(HookError::SecondOffer {
                kind: HookKind::Stage,
                first,
                second: self.current,
            }),
            None => self.stage = Some((self.current, stage)),
        }
    }

    /// Offers an idiom pass with its scope. A pass named like a row of `COMMON_ORDER` or
    /// `JAVA_ORDER`, like `legalise`, or like another plugin pass is refused.
    pub fn pass(&mut self, pass: &'static dyn Pass, scope: PassScope) {
        let name = pass.name();
        if COMMON_ORDER.contains(&name) || JAVA_ORDER.contains(&name) || name == LEGALISE {
            self.refuse(HookError::PassNameTaken {
                plugin: self.current,
                pass: name,
            });
        } else if self.passes.iter().any(|(p, _)| p.name() == name) {
            self.refuse(HookError::DuplicatePass {
                plugin: self.current,
                pass: name,
            });
        } else {
            self.passes.push((pass, scope));
        }
    }

    /// Offers the name provider; a second offer is refused.
    pub fn names(&mut self, names: &'h dyn NameProvider) {
        match self.names {
            Some((first, _)) => self.refuse(HookError::SecondOffer {
                kind: HookKind::Names,
                first,
                second: self.current,
            }),
            None => self.names = Some((self.current, names)),
        }
    }

    /// Offers the local name provider; a second offer is refused.
    pub fn locals(&mut self, locals: &'h dyn LocalNameProvider) {
        match self.locals {
            Some((first, _)) => self.refuse(HookError::SecondOffer {
                kind: HookKind::Locals,
                first,
                second: self.current,
            }),
            None => self.locals = Some((self.current, locals)),
        }
    }

    /// Asks for duplicate local names to be numbered (`docs/PLUGINS.md` §4.3). Numbering is
    /// on when any plugin asks for it; `false` asks for nothing.
    pub fn number_duplicates(&mut self, on: bool) {
        self.number_duplicates |= on;
    }

    /// Keeps the first refusal.
    fn refuse(&mut self, e: HookError) {
        if self.refusal.is_none() {
            self.refusal = Some(e);
        }
    }

    /// The finished hooks: the plugins in id order, the passes in name order, `pipelines`
    /// and `jdk` unset.
    ///
    /// # Errors
    ///
    /// The first refusal any offer met.
    pub fn finish(self) -> Result<Hooks<'h>, HookError> {
        if let Some(e) = self.refusal {
            return Err(e);
        }
        let mut plugins = self.plugins;
        plugins.sort_unstable();
        let mut passes = self.passes;
        passes.sort_by(|a, b| a.0.name().cmp(b.0.name()));
        Ok(Hooks {
            plugins,
            stage: self.stage.map(|(_, s)| s),
            passes,
            names: self.names.map(|(_, n)| n),
            locals: self.locals.map(|(_, l)| l),
            number_duplicates: self.number_duplicates,
            pipelines: None,
            jdk: None,
        })
    }
}

impl fmt::Debug for HookSet<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HookSet")
            .field("plugins", &self.plugins)
            .field("stage", &self.stage.map(|(p, _)| p))
            .field(
                "passes",
                &self
                    .passes
                    .iter()
                    .map(|(p, _)| p.name())
                    .collect::<Vec<_>>(),
            )
            .field("names", &self.names.map(|(p, _)| p))
            .field("locals", &self.locals.map(|(p, _)| p))
            .field("number_duplicates", &self.number_duplicates)
            .field("refusal", &self.refusal)
            .finish()
    }
}
