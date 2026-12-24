//! Live log of the calls native code makes under `--runidbg`.
//!
//! `runidbg-cli` writes one line per libc, JNI and system call to its standard error, marked with
//! [`MARK`]; everything else there is its diagnostics. [`CallLogSink`] prints the lines as they come
//! and keeps them in a file.

use std::io::{BufRead as _, IsTerminal as _, Write as _};
use std::path::{Path, PathBuf};

use dexrs_plugin::EvalOptions;

/// Starts a call log line on the child's standard error.
pub(crate) const MARK: char = '\u{1e}';

/// Starts a line for the user, which is always shown and is not part of the log.
const NOTICE: char = '\u{1d}';

/// Largest log file; the live output goes on.
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// File `dexrs unpack` keeps the log in, inside its output directory.
pub(crate) const FILE_NAME: &str = "native-calls.log";

/// Whether a trace filter names a native library, not a class or method: `libfoo.so`, `lib*.so`,
/// or `[anon]` for unpacked code outside every library.
pub(crate) fn is_library_filter(pattern: &str) -> bool {
    pattern == "[anon]" || pattern.strip_suffix(".so").is_some()
}

/// The part of a trace filter that selects Java calls.
pub(crate) fn java_filters(patterns: &[String]) -> Vec<String> {
    let java = patterns.iter().filter(|p| !is_library_filter(p));
    java.cloned().collect()
}

/// What to log and where, for one `runidbg-cli` process.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct NativeLog {
    live: bool,
    file: Option<PathBuf>,
    pub(crate) include: Vec<String>,
    pub(crate) exclude: Vec<String>,
}

impl NativeLog {
    pub(crate) fn from_options(opts: &EvalOptions) -> Self {
        let libraries = |patterns: &[String]| {
            let libs = patterns.iter().filter(|p| is_library_filter(p));
            libs.cloned().collect()
        };
        Self {
            live: opts.native_log.live,
            file: opts.native_log.file.clone(),
            include: libraries(&opts.trace_include),
            exclude: libraries(&opts.trace_exclude),
        }
    }

    pub(crate) const fn is_on(&self) -> bool {
        self.live || self.file.is_some()
    }

    /// Whether lines are printed. Without a file only a script that starts the log itself makes
    /// any, and it wants to see them.
    const fn prints(&self) -> bool {
        self.live || self.file.is_none()
    }

    /// Whether the child should colour its lines.
    pub(crate) fn color(&self) -> bool {
        self.prints()
            && std::io::stderr().is_terminal()
            && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
    }

    /// Opens the log file.
    pub(crate) fn open(&self) -> std::io::Result<CallLogSink> {
        let file = self.file.as_deref().map(create_new_file).transpose()?;
        Ok(CallLogSink {
            live: self.prints(),
            file: file.map(std::io::LineWriter::new),
            written: 0,
        })
    }
}

/// Replaces `path` without following a symbolic link left there.
fn create_new_file(path: &Path) -> std::io::Result<std::fs::File> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    std::fs::File::create_new(path)
}

/// Removes the colour sequences (`ESC [ … m`) of a line.
fn strip_color(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some((text, tail)) = rest.split_once('\u{1b}') {
        out.push_str(text);
        rest = tail.split_once('m').map_or("", |(_, after)| after);
    }
    out + rest
}

pub(crate) struct CallLogSink {
    live: bool,
    file: Option<std::io::LineWriter<std::fs::File>>,
    written: u64,
}

impl CallLogSink {
    fn line(&mut self, line: &str) {
        // The log must never stop the run: a closed terminal or a full disk is ignored.
        if self.live {
            let _ = writeln!(std::io::stderr().lock(), "{line}");
        }
        if let Some(file) = &mut self.file {
            let _ = writeln!(file, "{}", strip_color(line));
            self.written += line.len() as u64;
            if self.written > MAX_FILE_BYTES {
                let _ = writeln!(file, "log file full, later calls not kept");
                self.file = None;
            }
        }
    }

    /// Reads the child's standard error to its end; gives everything that is not the call log to
    /// `diagnostics`.
    pub(crate) fn split(&mut self, reader: impl std::io::Read, mut diagnostics: impl FnMut(&[u8])) {
        let mut reader = std::io::BufReader::new(reader);
        let mut raw = Vec::new();
        loop {
            raw.clear();
            match reader.read_until(b'\n', &mut raw) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
            let text = String::from_utf8_lossy(&raw);
            if let Some(line) = text.strip_prefix(NOTICE) {
                let _ = write!(std::io::stderr().lock(), "{line}");
                continue;
            }
            match text.strip_prefix(MARK) {
                Some(line) => self.line(line.trim_end_matches('\n')),
                None => diagnostics(&raw),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_lines_go_to_the_file_and_the_rest_to_diagnostics() {
        let dir = std::env::temp_dir().join(format!("dexrs-native-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);
        let opts = EvalOptions {
            native_log: dexrs_plugin::NativeCallLog {
                live: false,
                file: Some(path.clone()),
            },
            trace_include: vec!["libfoo.so".into(), "Lpkg/Foo;".into(), "[anon]".into()],
            ..EvalOptions::default()
        };
        let log = NativeLog::from_options(&opts);
        assert_eq!(log.include, ["libfoo.so", "[anon]"]);
        assert_eq!(java_filters(&opts.trace_include), ["Lpkg/Foo;"]);

        let child = "\u{1e}\u{1b}[2m[getpid]\u{1b}[0m () → 1\nError: boom\n\u{1d}gdb: here\n\u{1e}[close] (fd=3) → 0\n";
        let mut errors = Vec::new();
        log.open()
            .unwrap()
            .split(child.as_bytes(), |b| errors.extend_from_slice(b));
        assert_eq!(errors, b"Error: boom\n");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "[getpid] () → 1\n[close] (fd=3) → 0\n"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
