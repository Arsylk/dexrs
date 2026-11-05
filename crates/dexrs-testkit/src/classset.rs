//! The class sets of `docs/DECOMPILE.md` §3 for the tests: the inputs of the
//! platform-matched set, and (with the `classset` feature) the set itself,
//! built once per test process.
//!
//! javac `--release 17` takes `java.*`, `javax.*` and the other JDK
//! packages from its release-17 platform, not from `android.jar`, so the
//! decompiler's oracles decompile with a set built from the release-17
//! declarations of the running JDK's `lib/ct.sym` followed by the SDK's
//! `android-37.0/android.jar`: `dexrs classset <ct.sym> <android.jar>
//! --release 17`. A package `ct.sym` defines is not taken from the jar, so
//! `java.util.List` has no `getFirst` there although the jar's has.

use std::path::{Path, PathBuf};

use crate::javacheck::jdk;

/// The Java release whose `ct.sym` declarations come first in the
/// platform-matched set: the `--release` of the fixtures' javac.
pub const PLATFORM_RELEASE: u32 = 17;

/// The Android platform whose `android.jar` follows them, the one the
/// embedded class set `assets/framework/android-37.dxcs` is built from.
pub const ANDROID_PLATFORM: &str = "android-37.0";

/// The `android.jar` of [`ANDROID_PLATFORM`]: `platforms/android-37.0/android.jar`
/// under `$ANDROID_HOME`, `$ANDROID_SDK_ROOT` or `/opt/android-sdk`, the
/// first that has it. `Err` says where it was looked for.
pub fn android_jar() -> Result<PathBuf, String> {
    let mut tried = Vec::new();
    let roots = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .chain(std::iter::once(PathBuf::from("/opt/android-sdk")));
    for root in roots {
        let jar = root
            .join("platforms")
            .join(ANDROID_PLATFORM)
            .join("android.jar");
        if jar.is_file() {
            return Ok(jar);
        }
        tried.push(jar.display().to_string());
    }
    Err(format!(
        "no {ANDROID_PLATFORM} android.jar at {}",
        tried.join(" or ")
    ))
}

/// The `lib/ct.sym` of the JDK the oracle tools run ([`jdk`]): beside the
/// `bin` directory of its `javac`, symbolic links resolved. `Err` says why
/// there is none.
pub fn jdk_ct_sym() -> Result<PathBuf, String> {
    let jdk = jdk().map_err(str::to_owned)?;
    let javac = std::fs::canonicalize(&jdk.javac)
        .map_err(|e| format!("resolve {}: {e}", jdk.javac.display()))?;
    let home = javac
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| format!("{} is not in a JDK's bin directory", javac.display()))?;
    let ct_sym = home.join("lib").join("ct.sym");
    if ct_sym.is_file() {
        Ok(ct_sym)
    } else {
        Err(format!(
            "the JDK {} at {} has no lib/ct.sym",
            jdk.version,
            home.display()
        ))
    }
}

/// The directory the shared class sets are built into:
/// `target-shared/classsets` under the workspace root, which git ignores.
pub fn class_sets_dir() -> PathBuf {
    crate::workspace_root()
        .join("target-shared")
        .join("classsets")
}

#[cfg(feature = "classset")]
pub use built::{platform_class_set, platform_class_set_or_skip};

#[cfg(feature = "classset")]
mod built {
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;

    use super::{ANDROID_PLATFORM, PLATFORM_RELEASE, android_jar, class_sets_dir, jdk_ct_sym};
    use crate::javacheck::{fnv1a, jdk};

    /// The platform-matched class set of `docs/DECOMPILE.md` §3, built once
    /// per test process: the declarations of release [`PLATFORM_RELEASE`]
    /// from the running JDK's `lib/ct.sym` followed by
    /// [`ANDROID_PLATFORM`]'s `android.jar`, uncompressed, which
    /// `ClassSet::from_bytes` reads as it is (`dexrs::commands::load_class_set`
    /// reads it too).
    ///
    /// The file is `target-shared/classsets/platform-r17-android-37.0-<hash>.dxcs`,
    /// named after its inputs (their paths, sizes and modification times),
    /// the release and a fingerprint, taken at compile time by `build.rs`, of
    /// the sources that decide its bytes (the `classset` command, the
    /// class-set writer of `dexrs-model`, `dexrs-classfile` and this module,
    /// which gives the options and the label), so a set already built is
    /// used again by later processes and a binary built from other sources
    /// builds its own. The command writes it through a
    /// temporary file renamed into place, so concurrent test processes
    /// share it safely.
    ///
    /// `Err` says why it cannot be built: no JDK 17 or newer, no `ct.sym`,
    /// a `ct.sym` without release 17, or no `android.jar`. Inputs that are present but cannot be built
    /// into a set panic, since that is a bug.
    pub fn platform_class_set() -> Result<&'static Path, &'static str> {
        static SET: OnceLock<Result<PathBuf, String>> = OnceLock::new();
        SET.get_or_init(build)
            .as_ref()
            .map(PathBuf::as_path)
            .map_err(String::as_str)
    }

    /// [`platform_class_set`], or `None` after printing `skipping <test>:
    /// <reason>` when its inputs are missing.
    pub fn platform_class_set_or_skip(test: &str) -> Option<&'static Path> {
        match platform_class_set() {
            Ok(path) => Some(path),
            Err(reason) => {
                // Test support: the skip and its reason belong in the test output.
                #[allow(clippy::print_stderr)]
                {
                    eprintln!("skipping {test}: {reason}");
                }
                None
            }
        }
    }

    /// Hashes a file's identity: its path, size and modification time.
    fn file_identity(hash: u64, path: &Path) -> Result<u64, String> {
        let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        let hash = fnv1a(hash, path.to_string_lossy().as_bytes());
        let hash = fnv1a(hash, &meta.len().to_le_bytes());
        Ok(fnv1a(hash, &modified.to_le_bytes()))
    }

    include!(concat!(env!("OUT_DIR"), "/classset_sources.rs"));

    /// Platform sets older than this that another fingerprint or input
    /// named are removed when a new one is built. A test process that still
    /// reads one is long finished by then (a full `scripts/check.sh --apk`
    /// takes under an hour).
    const STALE_AFTER: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

    fn build() -> Result<PathBuf, String> {
        let ct_sym = jdk_ct_sym()?;
        let jar = android_jar()?;
        let version = jdk().map_or("?", |j| j.version.as_str());
        let mut hash = fnv1a(0xcbf2_9ce4_8422_2325, &PLATFORM_RELEASE.to_le_bytes());
        hash = file_identity(hash, &ct_sym)?;
        hash = file_identity(hash, &jar)?;
        hash = fnv1a(hash, &SOURCES_FINGERPRINT.to_le_bytes());
        let dir = class_sets_dir();
        let path = dir.join(format!(
            "platform-r{PLATFORM_RELEASE}-{ANDROID_PLATFORM}-{hash:016x}.dxcs"
        ));
        if path.is_file() {
            return Ok(path);
        }
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("create {}: {e}", dir.display()));
        let mut options = dexrs::commands::ClassSetOptions::new([ct_sym, jar], path.clone());
        options.release = Some(PLATFORM_RELEASE);
        options.label = Some(format!(
            "ct.sym release {PLATFORM_RELEASE} of JDK {version} + {ANDROID_PLATFORM}/android.jar"
        ));
        let mut report = Vec::new();
        let summary = dexrs::commands::classset(&options, &mut report).unwrap_or_else(|e| {
            panic!(
                "build the platform class set: {e}\n{}",
                String::from_utf8_lossy(&report)
            )
        });
        // An OpenJDK's ct.sym need not hold its own release: a JDK 17 may
        // stop at 16. That JDK cannot give the set; the tests skip.
        if let Some(ct) = summary.inputs.first() {
            if ct.entries == 0 && ct.other_releases > 0 {
                return Err(format!(
                    "the ct.sym of JDK {version} has no release {PLATFORM_RELEASE}; \
                     run the tests with a JDK of release 18 or newer"
                ));
            }
        }
        if let Some(e) = summary.first_error() {
            panic!(
                "build the platform class set: {e}\n{}",
                String::from_utf8_lossy(&report)
            );
        }
        remove_stale(&dir, &path);
        Ok(path)
    }

    /// Removes the platform sets other inputs or sources built that are
    /// older than [`STALE_AFTER`], so the directory does not grow without
    /// bound. A younger one may belong to a test process still running with
    /// another JDK, another checkout state or another target directory, and
    /// stays.
    fn remove_stale(dir: &Path, keep: &Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let now = std::time::SystemTime::now();
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let named = path != keep
                && path.extension().is_some_and(|x| x == "dxcs")
                && path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("platform-"));
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| now.duration_since(t).ok())
                .is_some_and(|age| age > STALE_AFTER);
            if named && old {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inputs_are_found_or_explained() {
        match android_jar() {
            Ok(jar) => assert!(jar.ends_with("platforms/android-37.0/android.jar")),
            Err(reason) => assert!(reason.contains("android-37.0"), "{reason}"),
        }
        match jdk_ct_sym() {
            Ok(ct) => assert!(ct.ends_with("lib/ct.sym") && ct.is_absolute()),
            Err(reason) => assert!(!reason.is_empty()),
        }
        assert!(class_sets_dir().ends_with("target-shared/classsets"));
    }
}
