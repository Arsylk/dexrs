//! The JVM helper of `string-decrypt` (`docs/DEOBF.md` §3.4, `docs/PLUGINS.md` §3.5): the
//! client the binary sets as `Hooks::jdk`.
//!
//! `tools/jdkhelper` is a few Java files over `java.base`, embedded in the binary. When a run
//! enables `string-decrypt`, [`start_for_run`] finds the JDK (`--jdk <path>`, else
//! `$JAVACHECK_JAVA_HOME/bin/java` when that variable is set, else the `java` on `PATH`; with
//! the `javac` beside it, 17 or newer), compiles the sources into
//! `$XDG_CACHE_HOME/dexrs/jdkhelper/<digest>/` unless that build exists, starts the helper and
//! runs the handshake ([`JdkHelper::start`]). Without a JDK, after a failed build or a failed
//! handshake the run has no helper and every call that needs one is not folded;
//! `--no-jdk-helper` asks for that.
//!
//! The protocol: a frame is a 4-byte big-endian byte count and that many bytes of UTF-8 JSON,
//! at most [`MAX_FRAME`]. Every frame the client sends has an `id` and an `op`, and the reply
//! frame repeats the `id`:
//!
//! - `{"id": n, "op": "hello"}`: `{"id": n, "helper": "dexrs-jdkhelper", "version": ..,
//!   "protocol": 1, "session_protocol": 2, "vendor": <java.vendor>, "jdk": <java.version>,
//!   "unicode": ..}`;
//! - `{"id": n, "op": "self-test"}`: `{"id": n, "passed": <count>, "failed": [<text>, ..]}`;
//! - `{"id": n, "op": "call", "api": {"min": .., "max": ..}, <a JdkRequest's members>}`: the
//!   members of a `JdkReply` with the `id`;
//! - `{"id": n, "op": "session_open", "api": {"min": .., "max": ..}}`: `{"id": n, "session": s}`;
//! - `{"id": n, "op": "session_call", "session": s, <a SessionCall's members>}`: the members of
//!   a `SessionReply` with the `id`;
//! - `{"id": n, "op": "session_close", "session": s}`: `{"id": n, "closed": true}`.
//!
//! A call frame carries the run's [`ApiRange`] (`string-decrypt.min-sdk` to the class set's
//! level, [`api_range`]), which the helper's API-dependent rules read; it is fixed for a
//! client, so a reply is still a pure function of the request and the helper's identity
//! within a run, and the reply cache is keyed by the request alone.

mod client;
mod frame;
mod setup;
mod sources;

pub use client::{
    ApiRange, HELPER_PROTOCOL, HELPER_SESSION_PROTOCOL, HELPER_VERSION, HelperLaunch, HelperLog,
    HelperOptions, HelperStats, JdkHelper, MAX_RECIPE_STEPS, MAX_REQUEST_ELEMENTS,
    MAX_REQUEST_VALUES, MAX_VALUE_ELEMENTS, NoHelper, REQUEST_DEADLINE, RETRIES, quiet_log,
};
pub use frame::MAX_FRAME;
pub use setup::{
    CLASS_SET_API, HelperJdk, JdkChoice, MIN_HELPER_JDK, api_range, build_digest, build_helper,
    cache_root, check_appended_key_cipher, feature_release, launch_for, locate_jdk, start_for_run,
    start_helper, stderr_log,
};
