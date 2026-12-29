//! Limits on what one evaluation may use: the `[limits]` table of `default.toml`.
//!
//! They are set once, before the first evaluation, and hold for the process. Limits that protect
//! parsers and protocols against hostile input are constants where they are used.

use std::sync::OnceLock;

/// What a limit of `0`, "no limit", stands for. Sums of a few and conversions to a JavaScript
/// number stay exact.
pub const UNLIMITED: u64 = 1 << 50;

macro_rules! limits {
    ($($(#[doc = $doc:literal])+ $name:ident: $ty:ty = $default:expr;)+) => {
        /// The value of every limit.
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct Limits {
            $($(#[doc = $doc])+ pub $name: $ty,)+
        }

        impl Limits {
            /// The values without a configuration.
            pub const DEFAULT: Self = Self { $($name: $default,)+ };

            /// The name of every limit.
            pub const NAMES: &'static [&'static str] = &[$(stringify!($name),)+];

            /// Sets the limit `name`; `0` lifts it. False if there is no such limit.
            pub fn set(&mut self, name: &str, value: u64) -> bool {
                let value = if value == 0 { UNLIMITED } else { value.min(UNLIMITED) };
                match name {
                    $(stringify!($name) => {
                        self.$name = <$ty>::try_from(value).unwrap_or(<$ty>::MAX);
                    })+
                    _ => return false,
                }
                true
            }
        }
    };
}

const MIB: usize = 1 << 20;

limits! {
    /// Milliseconds one native call may take.
    native_timeout_ms: u64 = 20_000;
    /// Instructions one native call may run. Counting them makes Unicorn 2.4 times slower.
    native_instructions: u64 = UNLIMITED;
    /// Calls into Java during one native call.
    native_callbacks: usize = 1 << 18;
    /// Instructions one native worker thread may run.
    worker_instructions: u64 = 1_000_000_000;
    /// Times a worker may give up its turn early: a wait, a sleep or a call into Java.
    worker_yields: u64 = 1024;
    /// Instructions a forked child may run before it counts as ended.
    child_instructions: u64 = 20_000_000;
    /// Milliseconds a `dex.hook` callback of a script may take.
    hook_timeout_ms: u64 = 30_000;

    /// Elements all Java arrays, strings and objects may hold.
    heap_elements: usize = 1 << 28;
    /// Entries of one collection or map.
    collection_items: usize = 1 << 20;
    /// Files the app may create.
    vfs_files: usize = 1024;
    /// Bytes of all files the app creates.
    vfs_bytes: usize = 256 * MIB;
    /// Entries of a ZIP file the app opens.
    zip_entries: usize = 16_384;
    /// Bytes of one unpacked ZIP or APK entry.
    zip_entry_bytes: usize = 64 * MIB;

    /// Files and DEX files one evaluation keeps for the report.
    artifacts: usize = 128;
    /// Files `unpack` and `--dump-artifacts` write.
    dump_files: usize = 512;
    /// Bytes of all files `unpack` and `--dump-artifacts` write.
    dump_bytes: usize = 512 * MIB;
    /// DEX files taken from native memory.
    memory_dex_files: usize = 64;
    /// Bytes of one DEX file taken from native memory.
    memory_dex_bytes: usize = 128 * MIB;
    /// Bytes of all DEX files taken from native memory.
    memory_dex_total_bytes: usize = 512 * MIB;
    /// Milliseconds the search of native memory for DEX files may take.
    memory_scan_ms: u64 = 30_000;
    /// Times an evaluation starts again with the DEX files it recovered.
    stage2_rounds: usize = 4;

    /// Captured events of one evaluation.
    events: usize = 256;
    /// Bytes kept of the body of one event.
    event_body_bytes: usize = 256 << 10;
    /// Bytes kept of the bodies of all events.
    event_total_bytes: usize = 4 * MIB;
    /// Bytes of a call log file.
    call_log_bytes: u64 = 256 << 20;

    /// Bytes of one native library of the APK.
    native_lib_bytes: usize = 64 * MIB;
    /// Bytes of all native libraries given to runidbg.
    native_libs_bytes: usize = 256 * MIB;
    /// Bytes of the APK given to runidbg.
    native_apk_bytes: usize = 256 * MIB;
    /// Bytes of the assets given to runidbg.
    native_asset_bytes: u64 = 128 << 20;
    /// Files of the app copied to runidbg where the two do not share a directory.
    vfs_sync_files: usize = 512;
    /// Bytes of these files.
    vfs_sync_bytes: usize = 256 * MIB;

    /// Bytes of one `--overlay` DEX file.
    overlay_bytes: usize = 32 * MIB;
    /// Evaluation sessions open at a time (MCP, LSP).
    sessions: usize = 8;
    /// Seconds after which an unused session is closed.
    session_idle_s: u64 = 600;
}

static LIMITS: OnceLock<Limits> = OnceLock::new();

/// The limits of this process.
#[must_use]
pub fn limits() -> &'static Limits {
    LIMITS.get().unwrap_or(&Limits::DEFAULT)
}

/// Sets the limits of this process. Only the first call counts.
pub fn set_limits(limits: Limits) {
    let _ = LIMITS.set(limits);
}
