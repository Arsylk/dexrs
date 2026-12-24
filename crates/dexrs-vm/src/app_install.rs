//! Android application install ("code path") layout: the single source of truth for every
//! `/data/app/...` path the emulator exposes (`ApplicationInfo.sourceDir`/`publicSourceDir`/
//! `nativeLibraryDir`, `Context.getPackageCodePath`, `LoadedApk.mAppDir`/`mLibDir`,
//! `DexPathList` entries, the VFS placement of `base.apk`, and the `runidbg` mount paths).
//!
//! Layout, following AOSP:
//!
//! * API >= 30 (Android 11+): `/data/app/~~<A>/<pkg>-<B>` where `<A>` and `<B>` are each
//!   16 bytes encoded with `android.util.Base64.encodeToString(bytes, URL_SAFE | NO_WRAP)`
//!   (RFC 4648 `base64url` alphabet `A-Za-z0-9-_`, `=` padding kept, so 24 chars ending
//!   in `==`). See `PackageManagerServiceUtils.getNextCodePath` (android14-release):
//!   <https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android14-release/services/core/java/com/android/server/pm/PackageManagerServiceUtils.java>
//!   with `RANDOM_DIR_PREFIX = "~~"` and `RANDOM_CODEPATH_PREFIX = '-'` from
//!   <https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android14-release/services/core/java/com/android/server/pm/PackageManagerService.java>.
//!   The two-level layout first appears in android11-release `PackageManagerService.getNextCodePath`.
//! * API < 30: the emulator's legacy flat layout `/data/app/<pkg>`.
//!
//! AOSP draws the 16-byte segments from `SecureRandom`; the emulator instead derives them from
//! the package name with SHA-256 under a fixed domain-separation salt so runs are reproducible
//! while the encoded result is indistinguishable in shape from a genuine install.
//!
//! The native library directory is `<codePath>/lib/<primaryInstructionSet>` (`arm64`), per
//! `PackageAbiHelperImpl.deriveNativeLibraryPaths` (android14-release):
//! <https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android14-release/services/core/java/com/android/server/pm/PackageAbiHelperImpl.java>.

use sha2::{Digest as _, Sha256};

/// Parent of every installed app code directory.
pub const DATA_APP_DIR: &str = "/data/app";
/// AOSP `PackageManagerService.RANDOM_DIR_PREFIX`.
pub const RANDOM_DIR_PREFIX: &str = "~~";
/// AOSP `PackageManagerService.RANDOM_CODEPATH_PREFIX`.
pub const RANDOM_CODEPATH_PREFIX: char = '-';
/// First API level (Android 11 / R) using the randomized two-level code path.
pub const RANDOMIZED_CODE_PATH_MIN_SDK: i32 = 30;
/// Primary instruction set directory name under `<codePath>/lib/`.
pub const PRIMARY_INSTRUCTION_SET: &str = "arm64";

/// Number of random bytes per segment (`new byte[16]` in `getNextCodePath`).
const RANDOM_SEGMENT_BYTES: usize = 16;
/// Domain-separation salt for the deterministic segment derivation.
const SEGMENT_SALT: &[u8] = b"dexrs-vm/app-install-code-path/v1";

/// `android.util.Base64` `ENCODE_WEBSAFE` alphabet.
const BASE64_URL_SAFE: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Install paths of one package on one emulated API level.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AppInstallPaths {
    code_dir: String,
}

impl AppInstallPaths {
    /// Computes the install paths of `package_name` on a device running `sdk_int`.
    #[must_use]
    pub fn new(package_name: &str, sdk_int: i32) -> Self {
        let code_dir = if sdk_int >= RANDOMIZED_CODE_PATH_MIN_SDK {
            let first = encode_url_safe(&derive_segment(b"first-level-dir", package_name));
            let second = encode_url_safe(&derive_segment(b"code-dir", package_name));
            format!(
                "{DATA_APP_DIR}/{RANDOM_DIR_PREFIX}{first}/{package_name}{RANDOM_CODEPATH_PREFIX}{second}"
            )
        } else {
            format!("{DATA_APP_DIR}/{package_name}")
        };
        Self { code_dir }
    }

    /// `ApplicationInfo.getCodePath()` / `scanSourceDir`: the package code directory.
    #[must_use]
    pub fn code_dir(&self) -> &str {
        &self.code_dir
    }

    /// `ApplicationInfo.sourceDir` / `publicSourceDir` / `Context.getPackageCodePath()`.
    #[must_use]
    pub fn base_apk(&self) -> String {
        format!("{}/base.apk", self.code_dir)
    }

    /// `ApplicationInfo.nativeLibraryRootDir` (`<codePath>/lib`).
    #[must_use]
    pub fn native_lib_root(&self) -> String {
        format!("{}/lib", self.code_dir)
    }

    /// `ApplicationInfo.nativeLibraryDir` (`<codePath>/lib/arm64`).
    #[must_use]
    pub fn native_lib_dir(&self) -> String {
        format!("{}/lib/{PRIMARY_INSTRUCTION_SET}", self.code_dir)
    }

    /// What precedes a library's file name in its path: the native library directory, or the
    /// library's directory inside `base.apk` when the installer did not copy it out.
    #[must_use]
    pub fn library_prefix(&self, extracted: bool) -> String {
        if extracted {
            format!("{}/", self.native_lib_dir())
        } else {
            format!("{}!/lib/arm64-v8a/", self.base_apk())
        }
    }

    /// Every directory from `/data/app` (exclusive) down to the code directory (inclusive),
    /// outermost first: `[/data/app/~~A, /data/app/~~A/pkg-B]` or `[/data/app/pkg]`.
    #[must_use]
    pub fn install_dirs(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(2);
        let rel = self
            .code_dir
            .strip_prefix(DATA_APP_DIR)
            .unwrap_or(&self.code_dir)
            .trim_start_matches('/');
        let mut cur = DATA_APP_DIR.to_owned();
        for seg in rel.split('/').filter(|s| !s.is_empty()) {
            cur.push('/');
            cur.push_str(seg);
            out.push(cur.clone());
        }
        out
    }
}

/// First 16 bytes of `SHA-256(salt || 0 || label || 0 || package_name)`.
fn derive_segment(label: &[u8], package_name: &str) -> [u8; RANDOM_SEGMENT_BYTES] {
    let mut h = Sha256::new();
    h.update(SEGMENT_SALT);
    h.update([0u8]);
    h.update(label);
    h.update([0u8]);
    h.update(package_name.as_bytes());
    let digest = h.finalize();
    let mut out = [0u8; RANDOM_SEGMENT_BYTES];
    for (slot, byte) in out.iter_mut().zip(digest) {
        *slot = byte;
    }
    out
}

/// `android.util.Base64.encodeToString(bytes, URL_SAFE | NO_WRAP)`: web-safe alphabet,
/// `=` padding retained (no `NO_PADDING`), no line breaks.
fn encode_url_safe(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk.first().copied().unwrap_or(0);
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        let sym = |shift: u32| {
            let index = ((n >> shift) & 0x3f) as usize;
            BASE64_URL_SAFE.get(index).copied().map_or('=', char::from)
        };
        out.push(sym(18));
        out.push(sym(12));
        out.push(if chunk.len() > 1 { sym(6) } else { '=' });
        out.push(if chunk.len() > 2 { sym(0) } else { '=' });
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn is_genuine_segment(s: &str) -> bool {
        s.len() == 24
            && s.ends_with("==")
            && s[..22]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    }

    #[test]
    fn base64_matches_android_url_safe_no_wrap() {
        // RFC 4648 test vectors, base64url with padding.
        assert_eq!(encode_url_safe(b""), "");
        assert_eq!(encode_url_safe(b"f"), "Zg==");
        assert_eq!(encode_url_safe(b"fo"), "Zm8=");
        assert_eq!(encode_url_safe(b"foo"), "Zm9v");
        assert_eq!(encode_url_safe(b"foobar"), "Zm9vYmFy");
        // Web-safe symbols for 62/63 (`+`/`/` in the standard alphabet).
        assert_eq!(encode_url_safe(&[0xfb, 0xff, 0xbf]), "-_-_");
        assert_eq!(encode_url_safe(&[0u8; 16]), "AAAAAAAAAAAAAAAAAAAAAA==");
    }

    #[test]
    fn api30_plus_uses_randomized_two_level_layout() {
        for sdk in [30, 31, 33, 34] {
            let p = AppInstallPaths::new("com.example.app", sdk);
            let rest = p.code_dir().strip_prefix("/data/app/~~").unwrap();
            let (first, second) = rest.split_once('/').unwrap();
            assert!(is_genuine_segment(first), "{first}");
            let suffix = second.strip_prefix("com.example.app-").unwrap();
            assert!(is_genuine_segment(suffix), "{suffix}");
            assert_ne!(first, suffix);
            assert_eq!(p.base_apk(), format!("{}/base.apk", p.code_dir()));
            assert_eq!(p.native_lib_root(), format!("{}/lib", p.code_dir()));
            assert_eq!(p.native_lib_dir(), format!("{}/lib/arm64", p.code_dir()));
            assert_eq!(
                p.install_dirs(),
                vec![
                    format!("/data/app/~~{first}"),
                    format!("/data/app/~~{first}/{second}")
                ]
            );
        }
    }

    #[test]
    fn below_api30_keeps_legacy_layout() {
        for sdk in [21, 28, 29] {
            let p = AppInstallPaths::new("com.example.app", sdk);
            assert_eq!(p.code_dir(), "/data/app/com.example.app");
            assert_eq!(p.base_apk(), "/data/app/com.example.app/base.apk");
            assert_eq!(p.native_lib_dir(), "/data/app/com.example.app/lib/arm64");
            assert_eq!(
                p.install_dirs(),
                vec!["/data/app/com.example.app".to_owned()]
            );
        }
    }

    #[test]
    fn deterministic_per_package_and_sdk_independent_above_30() {
        let a = AppInstallPaths::new("com.qihoo360.mobilesafe", 34);
        assert_eq!(a, AppInstallPaths::new("com.qihoo360.mobilesafe", 34));
        assert_eq!(a, AppInstallPaths::new("com.qihoo360.mobilesafe", 30));
        let b = AppInstallPaths::new("com.qihoo360.mobilesafe2", 34);
        assert_ne!(a.code_dir(), b.code_dir());
        // Golden value pins the derivation (salt + encoding) so reruns stay reproducible.
        assert_eq!(a.code_dir(), GOLDEN_QIHOO_CODE_DIR);
    }

    // Cross-checked with Python `base64.urlsafe_b64encode(sha256(...).digest()[:16])`.
    const GOLDEN_QIHOO_CODE_DIR: &str =
        "/data/app/~~cDehj2N5gtJJmeoJcmhMlg==/com.qihoo360.mobilesafe-l56Mkl3q1CRtH9EFGIdotQ==";
}
