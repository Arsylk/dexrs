//! `dexrs disasm`: smali text for the classes of an artifact.
//!
//! Every class of every DEX file of the artifact, or only the one
//! `--class` names, is disassembled by [`dexrs_smali::Printer`] into the
//! text `baksmali d --sequential-labels` writes, which `smali` assembles
//! back. Without an output directory the classes go to the output one
//! after the other, separated by an empty line; with `--class` that is
//! exactly the text of the class's `.smali` file. With an output directory
//! every class gets its own file, named as baksmali names them
//! (`com/foo/Bar.smali`); when the artifact holds more than one DEX file,
//! each gets a subdirectory named after it (`classes`, `classes2`,
//! `container#1`), and one line per DEX file says how many classes went
//! where.
//!
//! The command is best effort: a DEX file that cannot be opened, a class
//! that cannot be disassembled and a class whose file cannot be written are
//! reported on a line starting with `!!` (`# !!` among smali text, so that
//! the text stays smali) and the command goes on. Each DEX file that could
//! not be opened, and the first class of each file that could not be
//! disassembled, is a [`Fault`] of the summary, and each class file that
//! could not be written is in [`DisasmSummary::unwritten`];
//! [`DisasmSummary::first_error`] is the error the command fails with. The
//! command stops only when the output cannot be written at all: the
//! output, the output directory, or a file system that is full or
//! read-only.
//!
//! With an output directory, the files are named as `baksmali d` names
//! them: every class gets its name before any is written, in the order of
//! the class descriptors, so a class that fails keeps its name from the
//! others, and each class is written to its file as it is disassembled
//! (the file is removed when the class fails). Without one, the text of a
//! class is held back until the class is complete, so that a class that
//! fails is reported instead of written in part; only the text of a class
//! larger than 64 MiB goes out as it is made, and if such a class then
//! fails, its `# !!` line follows the part written. Unlike `info` and
//! `dump`, `disasm` neither verifies the files nor checks their checksums,
//! as baksmali does not.

use std::borrow::Cow;
use std::fmt;
use std::io::{self, Write};
use std::path::PathBuf;

use dexrs_container::{Artifact, DexEntry};
use dexrs_format::{ClassDefIdx, DexStr, mutf8};
use dexrs_smali::{ClassFiles, Options, Printer};

use crate::commands::dump::class_descriptor;
use crate::commands::render::Safe;
use crate::{Error, Fault, FaultKind, Result};

/// Options of `dexrs disasm`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisasmOptions {
    /// The artifact: a DEX file, a DEX container or a ZIP archive.
    pub path: PathBuf,
    /// Only the class with this descriptor (`Lcom/foo/Bar;`) or dotted name
    /// (`com.foo.Bar`).
    pub class: Option<String>,
    /// Write one `.smali` file per class under this directory instead of
    /// writing the text to the output.
    pub out_dir: Option<PathBuf>,
    /// Number labels per kind (`:cond_0`) rather than by code address
    /// (`:cond_1a`).
    pub sequential_labels: bool,
    /// Write the debug info (`.line`, `.local`, `.param` names, ...).
    pub debug_info: bool,
    /// Comment the calls of synthetic accessors with what they access.
    pub accessor_comments: bool,
    /// Tag every instruction and payload line with its DEX code-unit offset (`# @0x<hex>`).
    pub offsets: bool,
}

impl DisasmOptions {
    /// Options for `path` with everything else at its default: every class
    /// to the output, sequential labels, debug info and accessor comments.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            class: None,
            out_dir: None,
            sequential_labels: true,
            debug_info: true,
            accessor_comments: true,
            offsets: false,
        }
    }

    /// The printer options these options ask for.
    #[must_use]
    pub const fn printer_options(&self) -> Options {
        Options::new()
            .with_sequential_labels(self.sequential_labels)
            .with_debug_info(self.debug_info)
            .with_accessor_comments(self.accessor_comments)
            .with_offsets(self.offsets)
    }
}

/// The most text of one class held back from the output, without an output
/// directory, so that a class that fails can be reported instead of its
/// text: 64 MiB.
const CLASS_TEXT_LIMIT: usize = 64 << 20;

/// What `disasm` wrote and found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DisasmSummary {
    /// DEX files disassembled, those that could not be opened included.
    pub entries: usize,
    /// Classes written.
    pub classes: u64,
    /// Classes that could not be disassembled, or whose file could not be
    /// written (each reported on a `!!` line).
    pub failed: u64,
    /// The descriptor `--class` asked for, when no DEX file has it.
    pub class_not_found: Option<String>,
    /// Everything wrong with the input, in load order: a DEX file that
    /// could not be opened, or the first class of a DEX file that could not
    /// be disassembled.
    pub faults: Vec<Fault>,
    /// The class files that could not be written, in load order: the file,
    /// the kind of the I/O error and its message. Each class is counted in
    /// [`failed`](Self::failed) as well.
    pub unwritten: Vec<(PathBuf, io::ErrorKind, String)>,
}

impl DisasmSummary {
    /// The error the command fails with: that `--class` matched no class,
    /// else the first fault, else the first class file that could not be
    /// written (as [`Error::Io`]). `None` when every class was written.
    #[must_use]
    pub fn first_error(&self) -> Option<Error> {
        if let Some(class) = &self.class_not_found {
            return Some(Error::ClassNotFound {
                class: class.clone(),
            });
        }
        if let Some(fault) = self.faults.first() {
            return Some(fault.to_error());
        }
        self.unwritten.first().map(|(path, kind, message)| {
            Error::Io(io::Error::new(
                *kind,
                format!("{}: {message}", path.display()),
            ))
        })
    }
}

/// The subdirectory of an output directory that holds the classes of one
/// DEX file of an artifact with several: the entry's label, its `.dex`
/// suffix dropped and every `/` turned into `.`.
fn entry_dir(entry: &DexEntry<'_>) -> String {
    let label = entry.to_string();
    let (name, section) = match label.rsplit_once('#') {
        Some((name, section)) if entry.section_count() > 1 => (name.to_owned(), Some(section)),
        _ => (label.clone(), None),
    };
    let name = name
        .strip_suffix(".dex")
        .unwrap_or(&name)
        .replace(['/', '\\'], ".");
    let mut dir = match section {
        Some(section) => format!("{name}#{section}"),
        None => name,
    };
    if dir.is_empty() || dir == "." || dir == ".." {
        dir.insert(0, '#');
    }
    dir
}

/// Turns an error of the printer about the output into the command's I/O
/// error, naming the file it was about.
fn output_error(e: dexrs_smali::Error) -> Error {
    match e {
        dexrs_smali::Error::Io {
            path: Some(path),
            source,
        } => Error::Io(io::Error::new(
            source.kind(),
            format!("{}: {source}", path.display()),
        )),
        dexrs_smali::Error::Io { path: None, source } => Error::Io(source),
        other => Error::Io(io::Error::other(other.to_string())),
    }
}

/// The text of one class on its way to the output when there is no
/// output directory: held back up to a limit, so that the class can be
/// written whole or not at all, and written through beyond the limit.
struct ClassText<'o> {
    out: &'o mut dyn Write,
    text: &'o mut String,
    /// Whether an empty line goes before the class.
    separate: bool,
    limit: usize,
    /// Whether the text goes through to the output.
    through: bool,
    /// Whether what went to the output last ended a line.
    line_ended: bool,
    /// The first error of the output.
    error: Option<io::Error>,
}

impl<'o> ClassText<'o> {
    fn new(out: &'o mut dyn Write, text: &'o mut String, separate: bool, limit: usize) -> Self {
        text.clear();
        Self {
            out,
            text,
            separate,
            limit,
            through: false,
            line_ended: true,
            error: None,
        }
    }

    fn emit(&mut self, s: &str) -> io::Result<()> {
        if !s.is_empty() {
            self.out.write_all(s.as_bytes())?;
            self.line_ended = s.ends_with('\n');
        }
        Ok(())
    }

    /// Writes what is held back: the empty line before the class and the
    /// text so far.
    fn release(&mut self) -> io::Result<()> {
        if self.separate {
            self.separate = false;
            self.emit("\n")?;
        }
        let text = std::mem::take(self.text);
        let emitted = self.emit(&text);
        *self.text = text;
        self.text.clear();
        emitted
    }

    /// Writes the whole class after it printed.
    fn finish(mut self) -> io::Result<()> {
        self.release()
    }

    /// Drops the text of a class that failed, or, when its text already
    /// began to go through, ends the line it was on, so that the class's
    /// `!!` line starts a line.
    fn abandon(mut self) -> io::Result<()> {
        if self.through && !self.line_ended {
            self.emit("\n")?;
        }
        Ok(())
    }
}

impl fmt::Write for ClassText<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if !self.through && self.text.len().saturating_add(s.len()) <= self.limit {
            self.text.push_str(s);
            return Ok(());
        }
        let written = if self.through {
            self.emit(s)
        } else {
            self.through = true;
            self.release().and_then(|()| self.emit(s))
        };
        written.map_err(|e| {
            self.error = Some(e);
            fmt::Error
        })
    }
}

/// Runs `disasm`, writing the smali text (or, with an output directory, a
/// line per DEX file) to `out`.
///
/// Fails when the artifact cannot be opened, its DEX files cannot be
/// listed, or the output cannot be written. Everything else is reported in
/// place and the command goes on, see the [module docs](self).
pub fn disasm(options: &DisasmOptions, out: &mut dyn Write) -> Result<DisasmSummary> {
    run(options, out, CLASS_TEXT_LIMIT)
}

/// [`disasm`], holding back at most `limit` bytes of a class's text.
fn run(options: &DisasmOptions, out: &mut dyn Write, limit: usize) -> Result<DisasmSummary> {
    let artifact = Artifact::open(&options.path)?;
    let entries = artifact.dex_entries()?;
    let descriptor = options.class.as_deref().map(class_descriptor);
    // Descriptors in the file are MUTF-8, which differs from UTF-8 for NUL
    // and for characters outside the Basic Multilingual Plane.
    let filter = descriptor.as_deref().map(mutf8::encode);
    let several = entries.len() > 1;
    let comment = if options.out_dir.is_some() { "" } else { "# " };
    let mut summary = DisasmSummary::default();
    let mut found = false;
    let mut text = String::new();
    if entries.is_empty() {
        writeln!(
            out,
            "{comment}{}: no DEX files",
            Safe(artifact.path().display())
        )?;
    }
    for entry in &entries {
        summary.entries += 1;
        let label = entry.to_string();
        let dex = match entry.open() {
            Ok(dex) => dex,
            Err(dexrs_container::Error::Format { source, .. }) => {
                writeln!(
                    out,
                    "{comment}!! {}: cannot be opened: {}",
                    Safe(&label),
                    Safe(&source)
                )?;
                summary.faults.push(Fault {
                    entry: label,
                    kind: FaultKind::Unopened(source),
                });
                continue;
            }
            Err(other) => return Err(other.into()),
        };
        // The classes to write, with their descriptors.
        let classes: Vec<(ClassDefIdx, Option<DexStr<'_>>)> = dex
            .class_defs()
            .entries()
            .map(|(idx, def)| (idx, dex.type_desc(def.class).ok()))
            .filter(|(_, descriptor)| {
                filter.as_ref().is_none_or(|filter| {
                    descriptor.is_some_and(|d| d.as_bytes() == filter.as_slice())
                })
            })
            .collect();
        found |= filter.is_some() && !classes.is_empty();
        let tree = match &options.out_dir {
            Some(dir) => {
                let dir = if several {
                    dir.join(entry_dir(entry))
                } else {
                    dir.clone()
                };
                let mut names = ClassFiles::for_directory(&dir).map_err(|source| {
                    Error::Io(io::Error::new(
                        source.kind(),
                        format!("{}: {source}", dir.display()),
                    ))
                })?;
                // As baksmali, every class gets its name before any is
                // written, in the order of the descriptors.
                let idxs: Vec<ClassDefIdx> = classes.iter().map(|&(idx, _)| idx).collect();
                let paths = names.reserve(&dex, &idxs);
                Some((dir, paths))
            }
            None => None,
        };
        if tree.is_none() && several && filter.is_none() {
            if summary.classes > 0 {
                writeln!(out)?;
            }
            writeln!(out, "# {}", Safe(&label))?;
        }
        let mut printer = Printer::new(&dex, options.printer_options());
        let mut written = 0u64;
        let mut first_fault = None;
        for (i, &(idx, descriptor)) in classes.iter().enumerate() {
            let name: Cow<'_, str> = descriptor.map_or(Cow::Borrowed("<unreadable class>"), |d| {
                mutf8::decode_lossy(d.as_bytes())
            });
            let printed = if let Some((dir, paths)) = &tree {
                match paths.get(i).cloned().flatten() {
                    Some(rel) => printer.write_class_file(idx, &dir.join(rel)),
                    None => Err(dexrs_smali::Error::Malformed {
                        at: dex
                            .class_defs()
                            .record_offset(idx)
                            .unwrap_or(dexrs_format::Offset(0)),
                        what: "class descriptor names no file",
                    }),
                }
            } else {
                let separate = summary.classes > 0 || written > 0;
                let mut sink = ClassText::new(out, &mut text, separate, limit);
                let printed = printer.write_class(idx, &mut sink);
                if let Some(error) = sink.error.take() {
                    return Err(Error::Io(error));
                }
                if printed.is_ok() {
                    sink.finish().map_err(Error::Io)?;
                } else {
                    sink.abandon().map_err(Error::Io)?;
                }
                printed
            };
            match printed {
                Ok(()) => {
                    written += 1;
                    summary.classes += 1;
                }
                Err(e) if e.is_fatal() => return Err(output_error(e)),
                Err(dexrs_smali::Error::Io {
                    path: Some(path),
                    source,
                }) => {
                    summary.failed += 1;
                    writeln!(
                        out,
                        "{comment}!! {}: cannot write {}: {}: {}",
                        Safe(&label),
                        Safe(&name),
                        Safe(path.display()),
                        Safe(&source)
                    )?;
                    summary
                        .unwritten
                        .push((path, source.kind(), source.to_string()));
                }
                Err(e) if e.is_output() => return Err(output_error(e)),
                Err(e) => {
                    summary.failed += 1;
                    writeln!(
                        out,
                        "{comment}!! {}: cannot disassemble {}: {}",
                        Safe(&label),
                        Safe(&name),
                        Safe(&e)
                    )?;
                    if first_fault.is_none() {
                        first_fault = e.to_format_error();
                    }
                }
            }
        }
        if let Some(source) = first_fault {
            summary.faults.push(Fault {
                entry: label.clone(),
                kind: FaultKind::Unreadable(source),
            });
        }
        if let Some((dir, _)) = &tree {
            writeln!(
                out,
                "{}: {written} class{} in {}",
                Safe(&label),
                if written == 1 { "" } else { "es" },
                Safe(dir.display())
            )?;
        }
    }
    if let Some(class) = descriptor {
        if !found {
            summary.class_not_found = Some(class);
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    use dexrs_format::Dex;

    /// A scratch directory that is removed when the test ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("dexrs-disasm-unit-{}-{name}", std::process::id()));
            std::fs::remove_dir_all(&dir).ok();
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    fn misc() -> Vec<u8> {
        std::fs::read(dexrs_testkit::fixtures_dir().join("smali-misc.dex")).unwrap()
    }

    /// The offset of the `class_def_item` of class `i`.
    fn class_def_at(bytes: &[u8], i: u32) -> usize {
        let dex = Dex::open(bytes).unwrap();
        dex.class_defs()
            .record_offset(ClassDefIdx(i))
            .unwrap()
            .as_usize()
    }

    /// `bytes` with class 0's source file pointing at a string that does
    /// not exist, so that class 0 cannot be disassembled.
    fn damaged(mut bytes: Vec<u8>) -> Vec<u8> {
        let at = class_def_at(&bytes, 0) + 16;
        bytes[at..at + 4].copy_from_slice(&0x00ff_fff0u32.to_le_bytes());
        bytes
    }

    /// The files under `dir`, relative to it.
    fn files(dir: &Path) -> Vec<PathBuf> {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    out.push(path.strip_prefix(root).unwrap().to_path_buf());
                }
            }
        }
        let mut out = Vec::new();
        walk(dir, dir, &mut out);
        out.sort();
        out
    }

    #[test]
    fn a_class_whose_file_cannot_be_written_is_reported_and_the_rest_written() {
        let scratch = Scratch::new("unwritable");
        let input = scratch.0.join("misc.dex");
        std::fs::write(&input, misc()).unwrap();
        let out_dir = scratch.0.join("out");
        // A directory where class 0's file goes: creating the file fails.
        let blocked = out_dir.join("fx/smali/misc/Misc.smali");
        std::fs::create_dir_all(&blocked).unwrap();
        let options = DisasmOptions {
            out_dir: Some(out_dir.clone()),
            ..DisasmOptions::new(&input)
        };
        let mut out = Vec::new();
        let summary = disasm(&options, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert_eq!(summary.failed, 1, "{text}");
        assert_eq!(summary.classes, 6, "{text}");
        assert!(summary.faults.is_empty());
        assert_eq!(summary.unwritten.len(), 1);
        assert_eq!(summary.unwritten[0].0, blocked);
        assert!(matches!(summary.first_error(), Some(Error::Io(_))));
        assert!(
            text.contains("!! misc.dex: cannot write Lfx/smali/misc/Misc;: "),
            "{text}"
        );
        assert!(text.contains("\nmisc.dex: 6 classes in "), "{text}");
        assert_eq!(files(&out_dir).len(), 6);
    }

    #[test]
    fn a_class_that_fails_keeps_its_name() {
        // Class 1 becomes a second definition of class 0, which cannot be
        // disassembled. baksmali names the files before it disassembles the
        // classes, so the second definition gets the suffix.
        let mut bytes = damaged(misc());
        let (first, second) = (class_def_at(&bytes, 0), class_def_at(&bytes, 1));
        let class = bytes[first..first + 4].to_vec();
        bytes[second..second + 4].copy_from_slice(&class);
        let scratch = Scratch::new("reserved");
        let input = scratch.0.join("misc.dex");
        std::fs::write(&input, &bytes).unwrap();
        let out_dir = scratch.0.join("out");
        let options = DisasmOptions {
            out_dir: Some(out_dir.clone()),
            ..DisasmOptions::new(&input)
        };
        let summary = disasm(&options, &mut Vec::new()).unwrap();
        assert_eq!(summary.failed, 1);
        let dex = Dex::open(&bytes).unwrap();
        let descriptor = dex
            .type_desc(dex.class_def(ClassDefIdx(0)).unwrap().class)
            .unwrap()
            .to_string();
        let stem = descriptor
            .strip_prefix('L')
            .and_then(|d| d.strip_suffix(';'))
            .unwrap();
        let written = files(&out_dir);
        assert!(
            written.contains(&PathBuf::from(format!("{stem}.1.smali"))),
            "{written:?}"
        );
        assert!(
            !written.contains(&PathBuf::from(format!("{stem}.smali"))),
            "{written:?}"
        );
    }

    #[test]
    fn classes_over_the_limit_are_written_through() {
        let scratch = Scratch::new("limit");
        let input = scratch.0.join("misc.dex");
        std::fs::write(&input, misc()).unwrap();
        let options = DisasmOptions::new(&input);
        let mut whole = Vec::new();
        let summary = disasm(&options, &mut whole).unwrap();
        let mut through = Vec::new();
        assert_eq!(run(&options, &mut through, 8).unwrap(), summary);
        assert_eq!(String::from_utf8(through), String::from_utf8(whole));
        // A class that fails after its text began to go out: its `# !!`
        // line follows the part written, on a line of its own.
        std::fs::write(&input, damaged(misc())).unwrap();
        let mut held = Vec::new();
        let summary = disasm(&options, &mut held).unwrap();
        assert_eq!(summary.failed, 1);
        let held = String::from_utf8(held).unwrap();
        assert!(
            held.starts_with("# !! misc.dex: cannot disassemble "),
            "{held}"
        );
        let mut through = Vec::new();
        assert_eq!(run(&options, &mut through, 8).unwrap(), summary);
        let through = String::from_utf8(through).unwrap();
        assert!(through.starts_with(".class "), "{through}");
        assert!(
            through.contains(".source \n# !! misc.dex: cannot disassemble "),
            "{through}"
        );
        // The classes after it are as they were.
        let rest = |text: &str| text.split_once("\n\n.class ").map(|(_, r)| r.to_owned());
        assert_eq!(rest(&through), rest(&held));
    }

    #[test]
    fn options_map_to_the_printer() {
        let o = DisasmOptions::new("a.dex");
        assert_eq!(o.printer_options(), Options::default());
        let o = DisasmOptions {
            sequential_labels: false,
            debug_info: false,
            accessor_comments: false,
            ..DisasmOptions::new("a.dex")
        };
        let p = o.printer_options();
        assert!(!p.sequential_labels && !p.debug_info && !p.accessor_comments);
    }

    #[test]
    fn summaries_fail_with_the_first_problem() {
        let mut s = DisasmSummary::default();
        assert!(s.first_error().is_none());
        s.faults.push(Fault {
            entry: "classes.dex".into(),
            kind: FaultKind::Unreadable(dexrs_format::Error::InputTooLarge { len: 1 }),
        });
        assert!(matches!(s.first_error(), Some(Error::Format { .. })));
        s.class_not_found = Some("LA;".into());
        assert!(matches!(s.first_error(), Some(Error::ClassNotFound { .. })));
    }
}
