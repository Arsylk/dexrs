//! `dexrs classset`: a framework class set from JARs, `.jmod` files and a
//! JDK's `lib/ct.sym` (`docs/DECOMPILE.md` §3).
//!
//! A class set is the compact declarations file of
//! [`dexrs_model::classset`]: per class its descriptor, access flags, its
//! own `InnerClasses` entry, member classes, superclass, interfaces and
//! generic signature; per field and method its declaration. The command
//! reads every class file of its inputs with [`dexrs_classfile`], turns
//! each into a [`ClassRecord`] and writes the set with
//! [`ClassSetBuilder`].
//!
//! # Inputs
//!
//! Every input is a ZIP archive read with `dexrs-container`'s ZIP reader:
//!
//! - a JAR: every `.class` entry outside `META-INF/`. With
//!   [`ClassSetOptions::release`] `N`, a multi-release JAR (its manifest's
//!   main section says `Multi-Release: true`) is read as `javac --release N`
//!   reads it: a class path (`p/C.class`) that `META-INF/versions/<n>/` has
//!   for an `n` from 9 to `N` is read from the highest such `n`, in place of
//!   the base entry, and a class only a version has is read too. Without a
//!   release, only the base entries are read (javac would read the versions
//!   of its own release);
//! - a `.jmod` file: the ZIP archive after its 4-byte `JM` header, and of it
//!   the `.class` entries under `classes/`;
//! - `ct.sym`: the entries `<releases>/<module>/<path>.sig` whose release
//!   directory (such as `89ABCDEFGH`, digits and capitals) holds the letter
//!   of the release [`ClassSetOptions::release`] selects: the release's
//!   digit in base 36, `8` for 8, `A` for 10, `H` for 17. An archive that
//!   holds such entries needs a release; a `.sig` entry of another shape is
//!   a resource like any other.
//!
//! `module-info` and `package-info` entries declare no class anyone can
//! name and are left out, and so is a class file flagged `ACC_MODULE`. A
//! class is read only from the entry its name gives, as javac reads it:
//! `p.A` from `p/A.class` in a JAR, `classes/p/A.class` in a jmod,
//! `<releases>/<module>/p/A.sig` in `ct.sym`. A class file stored at
//! another path (a copy under another directory, the classes of a Spring
//! Boot or WAR archive) is left out and counted in
//! [`InputSummary::misplaced`].
//!
//! Inputs are read in the order given (`docs/DECOMPILE.md` §3). A class
//! whose package (its binary name up to the last `/`) an earlier `ct.sym` or
//! jmod input defines is not taken: a platform module's package hides the
//! same package on the class path, as javac sees it. The platform-matched
//! set of the oracles reads `ct.sym` at release 17 first and `android.jar`
//! second, so that `java.util` comes whole from release 17, as
//! `javac --release 17` sees it, while `android.*` comes from the jar.
//! Between JARs the class path merges: a package split across two JARs
//! takes its classes from both, and the first class of a descriptor wins,
//! within one input as across inputs.
//!
//! # What a class keeps
//!
//! Names, descriptors, access flags (the class file's 16 bits), signatures,
//! `InnerClasses` (the class's own entry, and its member classes: entries
//! whose outer class is the class and that have a name), `Exceptions`,
//! `MethodParameters` (absent when the method has none), `AnnotationDefault`
//! and `ConstantValue`, the last only on a static field, as the JVM reads it
//! (JVMS §4.7.2); an `int`-family constant stays an `int`, which the model
//! types by the field's descriptor. A `ConstantValue` of a kind the field's
//! type cannot hold makes the class unusable, as the JVM refuses to load it,
//! and so does an interface listed twice.
//!
//! A class set holds Unicode text, which a class-file string with an
//! unpaired surrogate is not. A class whose name, descriptor or signature
//! holds one cannot go into the set; a constant value or annotation
//! default that holds one is left out of its member, and the command says
//! so on a `note:` line and in [`ClassSetSummary::dropped`]. A string the
//! record copies that is not well-formed modified UTF-8 at all makes the
//! class an unreadable class file, as the JVM refuses to load it.
//!
//! # Limits
//!
//! A class file names a string by a two-byte index, so a small one can name
//! a long string thousands of times. Every part of a record is charged
//! before it is made (a string its bytes and a little more, a member or
//! value its size), and a class whose record would take more than 32 times
//! its class file, and 64 KiB, cannot go into the set. The records the set
//! keeps may take [`MAX_RECORD_BYTES`] in all; a run that would keep more
//! ends with an error.
//!
//! # Failure
//!
//! An input that cannot be read or used, an entry that is not a readable
//! class file and a class the set cannot hold are each reported on a line
//! starting with `!!` and recorded in [`ClassSetSummary::problems`]; the
//! command goes on to report every one, then writes nothing, so a partial
//! set never replaces a good one. The output is written to a temporary file
//! beside it and renamed into place, and only after the set reads back with
//! [`ClassSet::from_bytes`]. A report that cannot be written does not stop
//! the command: the set is written all the same, and the command then fails
//! with the error the report met (which the binary turns into exit code 0
//! when it is a closed pipe, as for `dexrs classset ... | head`).
//!
//! # Output
//!
//! With [`ClassSetOptions::compress`] the file is the set as one zlib
//! stream (RFC 1950, `miniz_oxide` at its highest level), which is how
//! `assets/framework/android-37.dxcs` is stored; without it, the set as it
//! is. [`load_class_set`] reads either, telling them apart by the first
//! bytes (`DXCS` for the set, a zlib header otherwise).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use dexrs_classfile::{
    CfConstTag, CfElementValue, CfField, CfMethod, ClassFile, CpUtf8, CpValue, JvmAccess,
    Mutf8Defect,
};
use dexrs_container::{Bytes, ZipArchive};
use dexrs_model::ClassSet;
use dexrs_model::classset::{
    ClassRecord, ClassSetBuilder, FieldRecord, InnerRecord, MethodRecord, ParamRecord, SetValue,
};

use crate::commands::render::Safe;
use crate::{Error, Result};

/// The header of a `.jmod` file, before its ZIP archive.
pub const JMOD_MAGIC: [u8; 4] = *b"JM\x01\x00";

/// The largest class set [`load_class_set`] inflates from a compressed
/// file: 256 MiB, forty times the set of `android.jar`.
pub const MAX_CLASS_SET_BYTES: usize = 256 << 20;

/// The `miniz_oxide` level a compressed set is written with: its highest.
const ZLIB_LEVEL: u8 = 10;

/// Options of `dexrs classset`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassSetOptions {
    /// The JARs, `.jmod` files and `ct.sym` files to read, in order of
    /// precedence.
    pub inputs: Vec<PathBuf>,
    /// The class set file to write.
    pub output: PathBuf,
    /// The release whose `.sig` entries are read from `ct.sym`, from 0 to
    /// 35, and whose versioned entries are read from a multi-release JAR.
    pub release: Option<u32>,
    /// The label the set carries; by default the inputs' file names, a
    /// `ct.sym` one, and a multi-release JAR whose versioned entries were
    /// read, with the release.
    pub label: Option<String>,
    /// Write the set as a zlib stream.
    pub compress: bool,
}

impl ClassSetOptions {
    /// Options that read `inputs` and write the set uncompressed to
    /// `output`, with no release and the default label.
    pub fn new<I, P>(inputs: I, output: impl Into<PathBuf>) -> Self
    where
        I: IntoIterator<Item = P>,
        P: Into<PathBuf>,
    {
        Self {
            inputs: inputs.into_iter().map(Into::into).collect(),
            output: output.into(),
            release: None,
            label: None,
            compress: false,
        }
    }
}

/// What an input turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    /// A ZIP archive of `.class` entries.
    Jar,
    /// A `.jmod` file.
    Jmod,
    /// A ZIP archive with `.sig` entries in release directories: a JDK's
    /// `lib/ct.sym`.
    CtSym,
}

impl fmt::Display for InputKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Jar => "JAR",
            Self::Jmod => "jmod",
            Self::CtSym => "ct.sym",
        })
    }
}

/// What `classset` read from one input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputSummary {
    /// The input.
    pub path: PathBuf,
    /// What it is; [`InputKind::Jar`] when it could not be read.
    pub kind: InputKind,
    /// Class file entries read: `.class` entries, and the `.sig` entries of
    /// the selected release.
    pub entries: u64,
    /// Classes added to the set.
    pub added: u64,
    /// Classes left out because an earlier `ct.sym` or jmod input defines
    /// their package.
    pub shadowed: u64,
    /// Classes left out because this input or an earlier one gave a class
    /// of the same descriptor before.
    pub repeated: u64,
    /// Classes left out because the entry they were read from is not the
    /// one their name gives (`p/A.class` for `p.A`), so javac never reads
    /// them.
    pub misplaced: u64,
    /// `.sig` entries of other releases, not read.
    pub other_releases: u64,
    /// Class files read from the versioned entries of a multi-release JAR
    /// (`META-INF/versions/<n>/`), for [`ClassSetOptions::release`]; they
    /// are counted in [`entries`](Self::entries) too.
    pub versioned: u64,
}

impl InputSummary {
    fn new(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            kind: InputKind::Jar,
            entries: 0,
            added: 0,
            shadowed: 0,
            repeated: 0,
            misplaced: 0,
            other_releases: 0,
            versioned: 0,
        }
    }
}

/// Why an input, or one of its entries, keeps the set from being written.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClassSetProblemKind {
    /// The entry is not a class file that can be read.
    ClassFile(dexrs_classfile::Error),
    /// The class cannot go into a class set: the builder refused its
    /// record, or one of its names holds an unpaired surrogate.
    Record(dexrs_model::Error),
    /// The input or the entry cannot be read or used, for this reason.
    Input(String),
}

/// One thing wrong with the inputs of `classset`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassSetProblem {
    /// The input.
    pub input: PathBuf,
    /// The archive entry, when the problem is one entry's.
    pub entry: Option<String>,
    /// What is wrong.
    pub kind: ClassSetProblemKind,
}

impl ClassSetProblem {
    /// The error a command that found this problem ends with:
    /// [`Error::ClassFile`], [`Error::ClassRecord`] or
    /// [`Error::ClassSetInput`].
    #[must_use]
    pub fn to_error(&self) -> Error {
        let input = self.input.display().to_string();
        let entry = self.entry.clone().unwrap_or_default();
        match &self.kind {
            ClassSetProblemKind::ClassFile(source) => Error::ClassFile {
                input,
                entry,
                source: source.clone(),
            },
            ClassSetProblemKind::Record(source) => Error::ClassRecord {
                input,
                entry,
                source: source.clone(),
            },
            ClassSetProblemKind::Input(reason) => Error::ClassSetInput {
                input,
                reason: match &self.entry {
                    Some(entry) => format!("{entry}: {reason}"),
                    None => reason.clone(),
                },
            },
        }
    }
}

impl fmt::Display for ClassSetProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_error())
    }
}

/// What `classset` read and wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClassSetSummary {
    /// One entry per input, in order.
    pub inputs: Vec<InputSummary>,
    /// Everything that kept the set from being written, in the order found.
    pub problems: Vec<ClassSetProblem>,
    /// The members whose constant value or annotation default was left out
    /// because it holds an unpaired surrogate: a field as `Lcls;->name:desc`
    /// (its constant value), a method as `Lcls;->name(params)ret` (its
    /// annotation default).
    pub dropped: Vec<String>,
    /// The label the set carries.
    pub label: String,
    /// Classes in the set.
    pub classes: usize,
    /// Fields in the set.
    pub fields: usize,
    /// Methods in the set.
    pub methods: usize,
    /// Strings in the set's string table.
    pub strings: usize,
    /// Size of the set, uncompressed.
    pub set_bytes: usize,
    /// Size of the file written, `None` when nothing was written.
    pub written: Option<usize>,
}

impl ClassSetSummary {
    /// The error the command fails with: the first problem, or `None` when
    /// the set was written.
    #[must_use]
    pub fn first_error(&self) -> Option<Error> {
        self.problems.first().map(ClassSetProblem::to_error)
    }
}

/// The character `ct.sym` names release `release` with in its release
/// directories: the release in base 36, upper case (`8`, `9`, `A` for 10,
/// `H` for 17). `None` past 35.
#[must_use]
pub fn release_letter(release: u32) -> Option<u8> {
    char::from_digit(release, 36).map(|c| c.to_ascii_uppercase() as u8)
}

/// Builds the class set `options` describe and writes it, reporting each
/// input, each problem and the result to `out`.
///
/// Fails with [`Error::Usage`] without inputs or with a release past 35, and
/// otherwise only when the set cannot be produced at all: the records the
/// set would keep outgrow [`MAX_RECORD_BYTES`]
/// ([`Error::ClassSetInput`]), the builder refuses the whole set, or the
/// output cannot be written. Problems with the inputs are in the summary;
/// [`ClassSetSummary::first_error`] is the error the command then fails
/// with. Writing to `out` does not stop the command: when it fails, the set
/// is still written (or not, for the problems found), and then the command
/// fails with that error ([`Error::Io`]) if the set was written.
pub fn classset(options: &ClassSetOptions, out: &mut dyn Write) -> Result<ClassSetSummary> {
    if options.inputs.is_empty() {
        return Err(Error::Usage("classset needs an input".into()));
    }
    let letter = match options.release {
        Some(release) => Some(release_letter(release).ok_or_else(|| {
            Error::Usage(format!(
                "release {release} has no ct.sym letter (0 to 35 do)"
            ))
        })?),
        None => None,
    };
    let mut reader = Reader {
        builder: ClassSetBuilder::new(),
        summary: ClassSetSummary::default(),
        letter,
        release: options.release,
        earlier: HashSet::new(),
        record_bytes_left: MAX_RECORD_BYTES,
    };
    // A report that cannot be written does not stop the build: a set whose
    // output is a closed pipe is still written.
    let mut report = Report { out, error: None };
    let out: &mut dyn Write = &mut report;
    for input in &options.inputs {
        reader.read_input(input, out)?;
    }
    let Reader {
        mut builder,
        mut summary,
        ..
    } = reader;
    summary.label = match &options.label {
        Some(label) => label.clone(),
        None => default_label(&summary.inputs, options.release),
    };
    if !summary.problems.is_empty() {
        let n = summary.problems.len();
        writeln!(
            out,
            "nothing written: {n} problem{}",
            if n == 1 { "" } else { "s" }
        )?;
        return Ok(summary);
    }
    builder.set_label(summary.label.clone());
    let output = options.output.display().to_string();
    let set_error = |source| Error::ClassSet {
        path: output.clone(),
        source,
    };
    let set = ClassSet::from_bytes(builder.build().map_err(set_error)?).map_err(set_error)?;
    summary.classes = set.len();
    summary.fields = set.field_count();
    summary.methods = set.method_count();
    summary.strings = set.string_count();
    summary.set_bytes = set.as_bytes().len();
    let compressed;
    let file: &[u8] = if options.compress {
        compressed = miniz_oxide::deflate::compress_to_vec_zlib(set.as_bytes(), ZLIB_LEVEL);
        let back = inflate(&compressed).map_err(|reason| Error::ClassSetInput {
            input: output.clone(),
            reason: format!("the compressed set does not inflate: {reason}"),
        })?;
        if back != set.as_bytes() {
            return Err(Error::ClassSetInput {
                input: output,
                reason: "the compressed set inflates to other bytes".into(),
            });
        }
        &compressed
    } else {
        set.as_bytes()
    };
    write_atomically(&options.output, file).map_err(|e| {
        Error::Io(io::Error::new(
            e.kind(),
            format!("{}: {e}", options.output.display()),
        ))
    })?;
    summary.written = Some(file.len());
    write!(
        out,
        "wrote {}: {} classes, {} fields, {} methods, {} strings, label \"{}\"; {} bytes",
        Safe(options.output.display()),
        summary.classes,
        summary.fields,
        summary.methods,
        summary.strings,
        Safe(&summary.label),
        summary.set_bytes,
    )?;
    if options.compress {
        write!(out, ", compressed to {}", file.len())?;
    }
    writeln!(out)?;
    match report.error {
        Some(e) => Err(Error::Io(e)),
        None => Ok(summary),
    }
}

/// The report [`classset`] writes to its caller's output. A failed write
/// does not end the command: the first error is kept, the writes after it
/// are skipped, and [`classset`] returns the error once the set is written.
struct Report<'a> {
    /// The caller's output.
    out: &'a mut dyn Write,
    /// The first error writing to it.
    error: Option<io::Error>,
}

impl Write for Report<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.error.is_none() {
            if let Err(e) = self.out.write_all(buf) {
                self.error = Some(e);
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.error.is_none() {
            if let Err(e) = self.out.flush() {
                self.error = Some(e);
            }
        }
        Ok(())
    }
}

/// The label of a set when none is given: the inputs' file names, joined
/// by ` + `, a `ct.sym` one, and a multi-release JAR whose versions were
/// read, followed by the release.
fn default_label(inputs: &[InputSummary], release: Option<u32>) -> String {
    let names: Vec<String> = inputs
        .iter()
        .map(|i| {
            let name = i.path.file_name().map_or_else(
                || i.path.display().to_string(),
                |n| n.to_string_lossy().into(),
            );
            match (i.kind, release) {
                (InputKind::CtSym, Some(r)) => format!("{name} (release {r})"),
                (InputKind::Jar, Some(r)) if i.versioned > 0 => format!("{name} (release {r})"),
                _ => name,
            }
        })
        .collect();
    names.join(" + ")
}

/// What an archive entry is to the command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    /// A class file to read.
    Class,
    /// A `.sig` entry of the selected release.
    Signature,
    /// A `.sig` entry, when no release is selected.
    Unreleased,
    /// A `.sig` entry of another release.
    OtherRelease,
    /// Anything else: directories, resources, `module-info` and
    /// `package-info`.
    Other,
}

/// What entry `name` of an input of kind `jmod` (or not) is, with `letter`
/// the selected release's.
fn pick(name: &[u8], jmod: bool, letter: Option<u8>) -> Pick {
    let file = name.rsplit(|&b| b == b'/').next().unwrap_or(name);
    if matches!(
        file,
        b"module-info.class" | b"module-info.sig" | b"package-info.class" | b"package-info.sig"
    ) {
        return Pick::Other;
    }
    if jmod {
        return if name.starts_with(b"classes/") && name.ends_with(b".class") {
            Pick::Class
        } else {
            Pick::Other
        };
    }
    if name.ends_with(b".class") {
        return if name.starts_with(b"META-INF/") {
            Pick::Other
        } else {
            Pick::Class
        };
    }
    // A .sig entry elsewhere is a resource like any other.
    let Some((releases, _)) = ct_sym_entry(name) else {
        return Pick::Other;
    };
    match letter {
        None => Pick::Unreleased,
        Some(letter) if releases.contains(&letter) => Pick::Signature,
        Some(_) => Pick::OtherRelease,
    }
}

/// The parts of a `ct.sym` entry, `<releases>/<module>/<path>.sig`: its
/// release directory, made of the letters (digits and capitals) of the
/// releases the entry belongs to, and the path of its class without the
/// `.sig`. `None` for a name of another shape.
fn ct_sym_entry(name: &[u8]) -> Option<(&[u8], &[u8])> {
    let path = name.strip_suffix(b".sig")?;
    let mut parts = path.splitn(3, |&b| b == b'/');
    let releases = parts.next()?;
    let module = parts.next()?;
    let class = parts.next()?;
    let shaped = !releases.is_empty()
        && releases
            .iter()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
        && !module.is_empty()
        && !class.is_empty();
    shaped.then_some((releases, class))
}

/// The path of the class a picked entry `name` holds, which javac reads it
/// as: `p/A` for `p/A.class` in a JAR, `classes/p/A.class` in a jmod and
/// `<releases>/<module>/p/A.sig` in `ct.sym`.
fn entry_class_path(name: &[u8], jmod: bool) -> Option<&[u8]> {
    if jmod {
        name.strip_prefix(b"classes/")?.strip_suffix(b".class")
    } else if let Some(path) = name.strip_suffix(b".class") {
        Some(path)
    } else {
        ct_sym_entry(name).map(|(_, path)| path)
    }
}

/// Whether a class of descriptor `descriptor` read from an entry whose class
/// path ([`entry_class_path`]) is `path` is where javac looks for it. A
/// descriptor that is not `L<name>;` is left to the builder, which refuses
/// it.
fn is_at_its_path(descriptor: &str, path: Option<&[u8]>) -> bool {
    match descriptor
        .strip_prefix('L')
        .and_then(|d| d.strip_suffix(';'))
    {
        Some(name) => path == Some(name.as_bytes()),
        None => true,
    }
}

/// The manifest of a JAR.
const MANIFEST: &str = "META-INF/MANIFEST.MF";

/// The first release whose versioned entries a multi-release JAR may hold.
const FIRST_VERSIONED_RELEASE: u32 = 9;

/// The parts of a versioned entry of a multi-release JAR,
/// `META-INF/versions/<n>/<path>`: its release `n` (decimal digits) and the
/// path it stands for. `None` for another name, or a release past `u32`.
fn versioned_path(name: &[u8]) -> Option<(u32, &[u8])> {
    let rest = name.strip_prefix(b"META-INF/versions/")?;
    let end = rest.iter().position(|&b| b == b'/')?;
    let (digits, path) = (rest.get(..end)?, rest.get(end + 1..)?);
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) || path.is_empty() {
        return None;
    }
    let release = std::str::from_utf8(digits).ok()?.parse().ok()?;
    Some((release, path))
}

/// The versioned entries javac `--release <release>` reads from a
/// multi-release JAR in place of, or besides, its base entries: per class
/// path (`p/C.class`) under `META-INF/versions/<n>/`, the release and index
/// of the entry of the highest `n` from 9 to `release`. Empty when the
/// manifest's main section does not say `Multi-Release: true`, or there is
/// no manifest. `Err` says why the manifest cannot be read; its size is
/// charged to `budget`.
fn versioned_entries<'a>(
    zip: &ZipArchive<'a>,
    release: u32,
    budget: &mut u64,
) -> std::result::Result<HashMap<&'a [u8], (u32, usize)>, String> {
    let mut overlay = HashMap::new();
    // A listing fault before the manifest is the main pass's to report.
    let Ok(Some(manifest)) = zip.find(MANIFEST.as_bytes()) else {
        return Ok(overlay);
    };
    let text = manifest.read_within(budget).map_err(|e| e.to_string())?;
    if release < FIRST_VERSIONED_RELEASE || !is_multi_release(&text) {
        return Ok(overlay);
    }
    for entry in zip.entries().map_while(std::result::Result::ok) {
        let Some((version, path)) = versioned_path(entry.name_bytes()) else {
            continue;
        };
        if !(FIRST_VERSIONED_RELEASE..=release).contains(&version) || entry.is_dir() {
            continue;
        }
        let best = overlay.entry(path).or_insert((version, entry.index()));
        if version > best.0 {
            *best = (version, entry.index());
        }
    }
    Ok(overlay)
}

/// Whether the main section of a JAR manifest says `Multi-Release: true`,
/// as `java.util.jar.Manifest` reads it: lines end with CR LF, LF or CR;
/// a line starting with a space continues the one before; the main section
/// ends at the first empty line; a header is `<name>: <value>`, the name
/// compared without case, and the value is `true` without case.
fn is_multi_release(manifest: &[u8]) -> bool {
    let is_it = |header: &[u8]| {
        let Some(colon) = header.windows(2).position(|w| w == b": ") else {
            return false;
        };
        let (name, value) = (header.get(..colon), header.get(colon + 2..));
        name.is_some_and(|n| n.eq_ignore_ascii_case(b"Multi-Release"))
            && value.is_some_and(|v| v.eq_ignore_ascii_case(b"true"))
    };
    let mut header: Vec<u8> = Vec::new();
    let mut rest = manifest;
    while !rest.is_empty() {
        let end = rest
            .iter()
            .position(|&b| b == b'\r' || b == b'\n')
            .unwrap_or(rest.len());
        let (line, after) = rest.split_at(end);
        rest = match after {
            [b'\r', b'\n', more @ ..] | [b'\r' | b'\n', more @ ..] => more,
            _ => &[],
        };
        if line.is_empty() {
            break;
        }
        if let Some(more) = line.strip_prefix(b" ") {
            header.extend_from_slice(more);
            continue;
        }
        if is_it(&header) {
            return true;
        }
        header.clear();
        header.extend_from_slice(line);
    }
    is_it(&header)
}

/// The package of a class descriptor: its binary name up to the last `/`,
/// empty for the unnamed package.
fn package_of(descriptor: &str) -> &str {
    let name = descriptor
        .strip_prefix('L')
        .and_then(|d| d.strip_suffix(';'))
        .unwrap_or(descriptor);
    name.rfind('/').and_then(|i| name.get(..i)).unwrap_or("")
}

/// The state of one run: the set being built and what was found so far.
struct Reader {
    builder: ClassSetBuilder,
    summary: ClassSetSummary,
    letter: Option<u8>,
    release: Option<u32>,
    /// The packages the inputs read so far define.
    earlier: HashSet<String>,
    /// What the records kept so far leave of [`MAX_RECORD_BYTES`].
    record_bytes_left: u64,
}

impl Reader {
    /// Records a problem and reports it on a `!!` line.
    fn problem(
        &mut self,
        out: &mut dyn Write,
        input: &Path,
        entry: Option<&str>,
        kind: ClassSetProblemKind,
    ) -> io::Result<()> {
        let problem = ClassSetProblem {
            input: input.to_path_buf(),
            entry: entry.map(str::to_owned),
            kind,
        };
        // The error's Display escapes what came from the input.
        writeln!(out, "!! {problem}")?;
        self.summary.problems.push(problem);
        Ok(())
    }

    /// Reads one input and reports what it gave.
    fn read_input(&mut self, path: &Path, out: &mut dyn Write) -> Result<()> {
        let mut input = InputSummary::new(path);
        let mut defined = HashSet::new();
        self.read_archive(path, &mut input, &mut defined, out)?;
        write!(out, "{}: {}", Safe(path.display()), input.kind)?;
        if input.kind == InputKind::CtSym {
            if let Some(release) = self.release {
                write!(out, ", release {release}")?;
            }
        }
        write!(out, ": {} class files", input.entries)?;
        if input.versioned > 0 {
            if let Some(release) = self.release {
                write!(
                    out,
                    " ({} of them versioned, for release {release})",
                    input.versioned
                )?;
            }
        }
        write!(out, ", {} classes added", input.added)?;
        if input.shadowed > 0 {
            write!(
                out,
                ", {} in packages of earlier inputs left out",
                input.shadowed
            )?;
        }
        if input.repeated > 0 {
            write!(out, ", {} repeated left out", input.repeated)?;
        }
        if input.misplaced > 0 {
            write!(
                out,
                ", {} at paths that do not name their class left out",
                input.misplaced
            )?;
        }
        if input.other_releases > 0 {
            write!(out, ", {} of other releases", input.other_releases)?;
        }
        writeln!(out)?;
        // Only a module's packages hide later inputs; JARs merge, as on
        // javac's class path.
        if matches!(input.kind, InputKind::CtSym | InputKind::Jmod) {
            self.earlier.extend(defined);
        }
        self.summary.inputs.push(input);
        Ok(())
    }

    /// Reads the class files of one input into the builder, recording the
    /// packages it defines in `defined`.
    fn read_archive(
        &mut self,
        path: &Path,
        input: &mut InputSummary,
        defined: &mut HashSet<String>,
        out: &mut dyn Write,
    ) -> Result<()> {
        let bytes = match Bytes::open(path) {
            Ok(bytes) => bytes,
            Err(e) => {
                let kind = ClassSetProblemKind::Input(e.to_string());
                return Ok(self.problem(out, path, None, kind)?);
            }
        };
        let data = bytes.as_slice();
        let jmod = data.starts_with(&JMOD_MAGIC);
        let archive = if jmod {
            input.kind = InputKind::Jmod;
            data.get(JMOD_MAGIC.len()..).unwrap_or_default()
        } else {
            data
        };
        if !jmod && !ZipArchive::looks_like_zip(archive) {
            let kind = ClassSetProblemKind::Input(
                "not a JAR, jmod or ct.sym: no ZIP archive and no jmod header".into(),
            );
            return Ok(self.problem(out, path, None, kind)?);
        }
        let zip = match ZipArchive::parse(archive) {
            Ok(zip) => zip,
            Err(e) => {
                let kind = ClassSetProblemKind::Input(e.to_string());
                return Ok(self.problem(out, path, None, kind)?);
            }
        };
        let mut budget = zip.limits().max_total_size;
        // With a release, a multi-release JAR is read as javac --release
        // reads it.
        let overlay = match self.release {
            Some(release) if !jmod => match versioned_entries(&zip, release, &mut budget) {
                Ok(overlay) => overlay,
                Err(reason) => {
                    let kind = ClassSetProblemKind::Input(reason);
                    self.problem(out, path, Some(MANIFEST), kind)?;
                    HashMap::new()
                }
            },
            _ => HashMap::new(),
        };
        let (mut signatures, mut unreleased) = (0u64, 0u64);
        let mut listed = true;
        for entry in zip.entries() {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    // The listing stops at a record it cannot read.
                    self.problem(out, path, None, ClassSetProblemKind::Input(e.to_string()))?;
                    listed = false;
                    break;
                }
            };
            if entry.is_dir() {
                continue;
            }
            // The name the entry is read as: the versioned entry chosen for
            // a class path stands for it, and hides the base entry.
            let chosen = versioned_path(entry.name_bytes())
                .map(|(_, rest)| rest)
                .filter(|rest| overlay.get(rest).is_some_and(|&(_, i)| i == entry.index()));
            if chosen.is_none() && overlay.contains_key(entry.name_bytes()) {
                continue;
            }
            let versioned = chosen.is_some();
            let logical = chosen.unwrap_or(entry.name_bytes());
            match pick(logical, jmod, self.letter) {
                Pick::Class => {}
                Pick::Signature => signatures += 1,
                Pick::Unreleased => {
                    unreleased += 1;
                    continue;
                }
                Pick::OtherRelease => {
                    input.other_releases += 1;
                    continue;
                }
                Pick::Other => continue,
            }
            input.entries += 1;
            input.versioned += u64::from(versioned);
            let name = entry.name();
            let data = match entry.read_within(&mut budget) {
                Ok(data) => data,
                Err(e) => {
                    let kind = ClassSetProblemKind::Input(e.to_string());
                    self.problem(out, path, Some(&*name), kind)?;
                    continue;
                }
            };
            let class = match ClassFile::parse(&data) {
                Ok(class) => class,
                Err(e) => {
                    self.problem(out, path, Some(&*name), ClassSetProblemKind::ClassFile(e))?;
                    continue;
                }
            };
            if class.access().contains(JvmAccess::MODULE) {
                continue;
            }
            // The class's own allowance, or what the run has left when that
            // is less.
            let allowance = class_allowance(data.len());
            let limit = allowance.min(self.record_bytes_left);
            let run_bound = allowance > self.record_bytes_left;
            let mut record_budget = Budget::new(limit);
            let mut dropped = Vec::new();
            let record = match class_record(&class, &mut record_budget, &mut dropped) {
                Ok(record) => record,
                Err(_) if run_bound && record_budget.exhausted => {
                    return Err(Error::ClassSetInput {
                        input: path.display().to_string(),
                        reason: format!(
                            "{name}: the classes read so far would take more than {} MiB as \
                             records; a class set is built from less",
                            MAX_RECORD_BYTES >> 20
                        ),
                    });
                }
                Err(kind) => {
                    self.problem(out, path, Some(&*name), kind)?;
                    continue;
                }
            };
            let used = limit.saturating_sub(record_budget.left);
            if !is_at_its_path(&record.descriptor, entry_class_path(logical, jmod)) {
                input.misplaced += 1;
                continue;
            }
            let package = package_of(&record.descriptor);
            if self.earlier.contains(package) {
                input.shadowed += 1;
                continue;
            }
            let package = package.to_owned();
            match self.builder.add(record) {
                Ok(true) => {
                    input.added += 1;
                    self.record_bytes_left = self.record_bytes_left.saturating_sub(used);
                    defined.insert(package);
                    for what in dropped {
                        writeln!(
                            out,
                            "note: {}: {}: {} left out: it holds an unpaired surrogate, which a \
                             class set cannot store",
                            Safe(path.display()),
                            Safe(&what),
                            Safe(dropped_kind(&what)),
                        )?;
                        self.summary.dropped.push(what);
                    }
                }
                Ok(false) => input.repeated += 1,
                Err(e) => {
                    self.problem(out, path, Some(&*name), ClassSetProblemKind::Record(e))?;
                }
            }
        }
        if signatures > 0 || unreleased > 0 || input.other_releases > 0 {
            input.kind = InputKind::CtSym;
        }
        let reason = if !listed {
            None
        } else if unreleased > 0 {
            Some(format!(
                "holds {unreleased} ct.sym signature entries (.sig); --release selects a release"
            ))
        } else if input.entries == 0 && input.other_releases > 0 {
            Some(match self.release {
                Some(release) => format!("has no class for release {release}"),
                None => "has no class".to_owned(),
            })
        } else if input.entries == 0 {
            Some("holds no class files".to_owned())
        } else {
            None
        };
        if let Some(reason) = reason {
            self.problem(out, path, None, ClassSetProblemKind::Input(reason))?;
        }
        Ok(())
    }
}

/// What a dropped-value line of [`ClassSetSummary::dropped`] names.
fn dropped_kind(what: &str) -> &'static str {
    if what.contains('(') {
        "annotation default"
    } else {
        "constant value"
    }
}

/// The error for class `class`, whose record the set cannot hold for reason
/// `what`.
fn record_error(class: &str, what: &'static str) -> dexrs_model::Error {
    dexrs_model::Error::ClassRecord {
        class: class.into(),
        what,
    }
}

/// The error for a class whose names a class set cannot hold.
fn unstorable(class: &str) -> dexrs_model::Error {
    record_error(
        class,
        "a name, descriptor or signature holds an unpaired surrogate, which a class set \
         cannot store",
    )
}

/// The error for a class whose record would outgrow its allowance
/// ([`class_allowance`]).
const TOO_LARGE: &str = "its declarations name its strings so many times that their text would \
                         take far more memory than the class file, which no compiler writes";

/// What the record of a class may take, in [`Budget`]'s units, per byte of
/// its class file, besides [`RECORD_FLOOR`]. Real class files need less
/// than a seventh of it: over `android.jar`, every release of a JDK 25
/// `ct.sym`, its jmods and a hundred library JARs, the most a class took
/// past the floor was 4.2 times its class file (`android.R$attr`), and
/// without the floor 16 times (a 415-byte class). A class file that names
/// one long string thousands of times needs far more.
const RECORD_FACTOR: u64 = 32;

/// What the record of a class may take besides [`RECORD_FACTOR`] times its
/// class file, in [`Budget`]'s units.
const RECORD_FLOOR: u64 = 64 << 10;

/// What the records of the classes a set keeps may take in all, as the
/// command counts it (a string its bytes and a little more, a member or
/// value its size): 1 GiB. A run that would keep more ends with an error.
/// The platform-matched set (`ct.sym` release 17, then `android.jar`) takes
/// about 43 MiB of it, a JDK's `java.base.jmod` 28 MiB, the 26,000 classes
/// of `kotlin-compiler-embeddable` 105 MiB.
pub const MAX_RECORD_BYTES: u64 = 1 << 30;

/// What one string of a record costs besides its bytes, in [`Budget`]'s
/// units: the `String` and the slack of its allocation.
const TEXT_COST: u64 = 32;

/// The memory the record of a class file of `len` bytes may take, in
/// [`Budget`]'s units: [`RECORD_FACTOR`] times `len`, and [`RECORD_FLOOR`].
fn class_allowance(len: usize) -> u64 {
    (len as u64)
        .saturating_mul(RECORD_FACTOR)
        .saturating_add(RECORD_FLOOR)
}

/// Why a class file, or a part of it, cannot go into a class set.
#[derive(Debug)]
enum Unfit {
    /// A string holds an unpaired surrogate, which a class set cannot store.
    Surrogate,
    /// A string is not well-formed modified UTF-8, so the JVM refuses the
    /// class.
    Malformed(dexrs_classfile::Error),
    /// The record would outgrow its [`Budget`].
    TooLarge,
    /// The class cannot go into a class set, for this reason.
    Refused(&'static str),
}

impl Unfit {
    /// The problem a class of descriptor `class` that is unfit for this
    /// reason is.
    fn into_problem(self, class: &str) -> ClassSetProblemKind {
        match self {
            Self::Surrogate => ClassSetProblemKind::Record(unstorable(class)),
            Self::Malformed(e) => ClassSetProblemKind::ClassFile(e),
            Self::TooLarge => ClassSetProblemKind::Record(record_error(class, TOO_LARGE)),
            Self::Refused(what) => ClassSetProblemKind::Record(record_error(class, what)),
        }
    }
}

/// The memory a class's record may still take. Every part of the record is
/// charged before it is made: a string its bytes and [`TEXT_COST`], a
/// member, parameter or value its size. A class file names a string by a
/// two-byte index, so without this a record could hold each of its strings
/// thousands of times.
struct Budget {
    /// What is left.
    left: u64,
    /// Whether a charge failed.
    exhausted: bool,
}

impl Budget {
    /// A budget of `left`.
    const fn new(left: u64) -> Self {
        Self {
            left,
            exhausted: false,
        }
    }

    /// Takes `cost` from what is left.
    fn charge(&mut self, cost: u64) -> std::result::Result<(), Unfit> {
        if let Some(left) = self.left.checked_sub(cost) {
            self.left = left;
            Ok(())
        } else {
            self.exhausted = true;
            Err(Unfit::TooLarge)
        }
    }

    /// Takes the size of `n` values of type `T`.
    fn items<T>(&mut self, n: usize) -> std::result::Result<(), Unfit> {
        self.charge((std::mem::size_of::<T>() as u64).saturating_mul(n as u64))
    }

    /// A class-file string as text of the set. Only a string that is
    /// well-formed modified UTF-8 apart from an unpaired surrogate is
    /// [`Unfit::Surrogate`]; any other defect is [`Unfit::Malformed`].
    fn text(&mut self, s: CpUtf8<'_>) -> std::result::Result<String, Unfit> {
        self.charge((s.len() as u64).saturating_add(TEXT_COST))?;
        match s.to_str() {
            Ok(text) => Ok(text.into_owned()),
            // to_str stops at the first defect; validate passes lone
            // surrogates and finds a malformed sequence anywhere.
            Err(e) => Err(match s.validate() {
                Err(malformed) => Unfit::Malformed(malformed),
                Ok(()) if is_lone_surrogate(&e) => Unfit::Surrogate,
                Ok(()) => Unfit::Malformed(e),
            }),
        }
    }

    /// The descriptor of a class named in internal form (`java/lang/Object`):
    /// `Ljava/lang/Object;`, or the name itself when it is an array
    /// descriptor.
    fn class_name(&mut self, name: CpUtf8<'_>) -> std::result::Result<String, Unfit> {
        self.charge(2)?;
        let name = self.text(name)?;
        Ok(if name.starts_with('[') {
            name
        } else {
            format!("L{name};")
        })
    }

    /// Like [`text`](Self::text), but a string with an unpaired surrogate
    /// gives an empty string and sets `surrogate`, so that the strings
    /// after it are still checked.
    fn text_or_flag(
        &mut self,
        s: CpUtf8<'_>,
        surrogate: &mut bool,
    ) -> std::result::Result<String, Unfit> {
        match self.text(s) {
            Err(Unfit::Surrogate) => {
                *surrogate = true;
                Ok(String::new())
            }
            other => other,
        }
    }
}

/// Whether `e` is a lone surrogate, the one defect a well-formed class-file
/// string has as Rust text.
fn is_lone_surrogate(e: &dexrs_classfile::Error) -> bool {
    matches!(
        e,
        dexrs_classfile::Error::BadMutf8 {
            defect: Mutf8Defect::LoneSurrogate,
            ..
        }
    )
}

/// The class set record of one class file, made within `budget`. A
/// constant value or annotation default that holds an unpaired surrogate is
/// left out and named in `dropped`.
fn class_record(
    class: &ClassFile<'_>,
    budget: &mut Budget,
    dropped: &mut Vec<String>,
) -> std::result::Result<ClassRecord, ClassSetProblemKind> {
    let descriptor = budget
        .class_name(class.name())
        .map_err(|e| e.into_problem(&format!("L{};", class.name().to_string_lossy())))?;
    match class_body(class, &descriptor, budget, dropped) {
        Ok(mut record) => {
            record.descriptor = descriptor;
            Ok(record)
        }
        Err(e) => Err(e.into_problem(&descriptor)),
    }
}

/// The record of `class`, whose descriptor is `descriptor`, with an empty
/// descriptor.
fn class_body(
    class: &ClassFile<'_>,
    descriptor: &str,
    budget: &mut Budget,
    dropped: &mut Vec<String>,
) -> std::result::Result<ClassRecord, Unfit> {
    // HotSpot refuses a class that lists an interface twice (ClassFormatError
    // "Duplicate interface name"), and the set has no use for the repeat.
    let mut named = HashSet::with_capacity(class.interfaces().len());
    if !class
        .interfaces()
        .iter()
        .all(|c| named.insert(c.name.as_bytes()))
    {
        return Err(Unfit::Refused(
            "it lists an interface twice, which the JVM refuses",
        ));
    }
    let inner = match class.own_inner_class() {
        Some(entry) => Some(InnerRecord {
            outer: entry
                .outer_class
                .map(|c| budget.class_name(c.name))
                .transpose()?,
            name: entry.inner_name.map(|n| budget.text(n)).transpose()?,
            access: u32::from(entry.access.bits()),
        }),
        None => None,
    };
    let superclass = class
        .super_class()
        .map(|c| budget.class_name(c.name))
        .transpose()?;
    let interfaces = class
        .interfaces()
        .iter()
        .map(|c| budget.class_name(c.name))
        .collect::<std::result::Result<_, _>>()?;
    let signature = class.signature().map(|s| budget.text(s)).transpose()?;
    let member_classes = class
        .member_classes()
        .filter(|e| e.inner_name.is_some())
        .map(|e| budget.class_name(e.inner_class.name))
        .collect::<std::result::Result<_, _>>()?;
    budget.items::<FieldRecord>(class.fields().len())?;
    budget.items::<MethodRecord>(class.methods().len())?;
    let mut fields = Vec::with_capacity(class.fields().len());
    for f in class.fields() {
        fields.push(field_record(descriptor, f, budget, dropped)?);
    }
    let mut methods = Vec::with_capacity(class.methods().len());
    for m in class.methods() {
        methods.push(method_record(descriptor, m, budget, dropped)?);
    }
    Ok(ClassRecord {
        descriptor: String::new(),
        access: u32::from(class.access().bits()),
        superclass,
        interfaces,
        signature,
        inner,
        member_classes,
        fields,
        methods,
    })
}

/// Names member `what` in `dropped`, charging `budget` for the line.
fn drop_value(
    what: String,
    budget: &mut Budget,
    dropped: &mut Vec<String>,
) -> std::result::Result<(), Unfit> {
    budget.charge((what.len() as u64).saturating_add(TEXT_COST))?;
    dropped.push(what);
    Ok(())
}

/// The record of one field of class `class`.
fn field_record(
    class: &str,
    f: &CfField<'_>,
    budget: &mut Budget,
    dropped: &mut Vec<String>,
) -> std::result::Result<FieldRecord, Unfit> {
    let name = budget.text(f.name)?;
    let descriptor = budget.text(f.descriptor)?;
    let signature = f.signature.map(|s| budget.text(s)).transpose()?;
    // The JVM reads ConstantValue only on a static field (JVMS §4.7.2).
    let constant = match &f.constant_value {
        Some(c) if f.access.contains(JvmAccess::STATIC) => {
            match constant_value(c.value, &descriptor, budget) {
                Ok(v) => Some(v),
                Err(Unfit::Surrogate) => {
                    drop_value(format!("{class}->{name}:{descriptor}"), budget, dropped)?;
                    None
                }
                Err(e) => return Err(e),
            }
        }
        _ => None,
    };
    Ok(FieldRecord {
        name,
        descriptor,
        access: u32::from(f.access.bits()),
        signature,
        constant,
    })
}

/// A static field's `ConstantValue` as the set holds it. A constant the
/// field's type cannot hold is [`Unfit::Refused`]: the JVM refuses to load
/// the class.
fn constant_value(
    value: CpValue<'_>,
    descriptor: &str,
    budget: &mut Budget,
) -> std::result::Result<SetValue, Unfit> {
    Ok(match (value, descriptor) {
        (CpValue::Integer(i), "B" | "C" | "I" | "S" | "Z") => SetValue::Int(i),
        (CpValue::Long(l), "J") => SetValue::Long(l),
        (CpValue::Float(x), "F") => SetValue::Float(x),
        (CpValue::Double(x), "D") => SetValue::Double(x),
        (CpValue::String(s), "Ljava/lang/String;") => SetValue::String(budget.text(s)?),
        _ => {
            return Err(Unfit::Refused(
                "a ConstantValue of a kind its field's type cannot hold",
            ));
        }
    })
}

/// The record of one method of class `class`.
fn method_record(
    class: &str,
    m: &CfMethod<'_>,
    budget: &mut Budget,
    dropped: &mut Vec<String>,
) -> std::result::Result<MethodRecord, Unfit> {
    let name = budget.text(m.name)?;
    let descriptor = budget.text(m.descriptor)?;
    let signature = m.signature.map(|s| budget.text(s)).transpose()?;
    let exceptions = m
        .exceptions
        .iter()
        .flatten()
        .map(|c| budget.class_name(c.name))
        .collect::<std::result::Result<_, _>>()?;
    let parameters = match &m.parameters {
        Some(params) => {
            budget.items::<ParamRecord>(params.len())?;
            let mut out = Vec::with_capacity(params.len());
            for p in params {
                out.push(ParamRecord {
                    name: p.name.map(|n| budget.text(n)).transpose()?,
                    access: u32::from(p.access.bits()),
                });
            }
            Some(out)
        }
        None => None,
    };
    let annotation_default = match &m.annotation_default {
        Some(v) => {
            let mut surrogate = false;
            let value = element_value(v, budget, &mut surrogate)?;
            if surrogate {
                drop_value(format!("{class}->{name}{descriptor}"), budget, dropped)?;
                None
            } else {
                Some(value)
            }
        }
        None => None,
    };
    Ok(MethodRecord {
        name,
        descriptor,
        access: u32::from(m.access.bits()),
        signature,
        exceptions,
        parameters,
        annotation_default,
    })
}

/// An `AnnotationDefault` value as the set holds it. A string with an
/// unpaired surrogate sets `surrogate` and the conversion goes on, so that
/// a malformed string after it still refuses the class. The class-file
/// reader bounds the nesting (`MAX_ELEMENT_DEPTH`), so the recursion is
/// bounded; the builder refuses what nests deeper than the set allows.
fn element_value(
    v: &CfElementValue<'_>,
    budget: &mut Budget,
    surrogate: &mut bool,
) -> std::result::Result<SetValue, Unfit> {
    Ok(match v {
        CfElementValue::Const { tag, value, .. } => match (tag, *value) {
            (CfConstTag::Byte, CpValue::Integer(i)) => SetValue::Byte(i as i8),
            (CfConstTag::Char, CpValue::Integer(i)) => SetValue::Char(i as u16),
            (CfConstTag::Short, CpValue::Integer(i)) => SetValue::Short(i as i16),
            (CfConstTag::Boolean, CpValue::Integer(i)) => SetValue::Boolean(i != 0),
            (CfConstTag::Int, CpValue::Integer(i)) => SetValue::Int(i),
            (CfConstTag::Long, CpValue::Long(l)) => SetValue::Long(l),
            (CfConstTag::Float, CpValue::Float(x)) => SetValue::Float(x),
            (CfConstTag::Double, CpValue::Double(x)) => SetValue::Double(x),
            (CfConstTag::String, CpValue::String(u)) => {
                SetValue::String(budget.text_or_flag(u, surrogate)?)
            }
            _ => return Err(Unfit::Refused(UNKNOWN_DEFAULT)),
        },
        CfElementValue::Enum {
            type_descriptor,
            const_name,
        } => SetValue::Enum {
            ty: budget.text_or_flag(*type_descriptor, surrogate)?,
            name: budget.text_or_flag(*const_name, surrogate)?,
        },
        CfElementValue::Class { return_descriptor } => {
            SetValue::Class(budget.text_or_flag(*return_descriptor, surrogate)?)
        }
        CfElementValue::Annotation(a) => {
            budget.items::<(String, SetValue)>(a.elements.len())?;
            let ty = budget.text_or_flag(a.type_descriptor, surrogate)?;
            let mut elements = Vec::with_capacity(a.elements.len());
            for p in &a.elements {
                let name = budget.text_or_flag(p.name, surrogate)?;
                elements.push((name, element_value(&p.value, budget, surrogate)?));
            }
            SetValue::Annotation { ty, elements }
        }
        CfElementValue::Array(items) => {
            budget.items::<SetValue>(items.len())?;
            let mut values = Vec::with_capacity(items.len());
            for item in items {
                values.push(element_value(item, budget, surrogate)?);
            }
            SetValue::Array(values)
        }
        _ => return Err(Unfit::Refused(UNKNOWN_DEFAULT)),
    })
}

/// The reason a class whose annotation default the set has no form for is
/// refused.
const UNKNOWN_DEFAULT: &str = "an annotation default of a kind a class set cannot hold";

/// Writes `bytes` to `path` through a temporary file beside it, renamed
/// into place, so that the file is either the old one or the whole new one.
fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the output names no file"))?;
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let tmp = dir.join(format!(
        ".{}.tmp-{}-{nanos}-{}",
        name.to_string_lossy(),
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let result = write_and_rename(&tmp, bytes, path);
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Writes `bytes` to the new file `tmp`, flushes it to disk and renames it
/// to `path`.
fn write_and_rename(tmp: &Path, bytes: &[u8], path: &Path) -> io::Result<()> {
    let mut file = fs::File::create(tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(tmp, path)
}

/// Whether `bytes` start with a zlib header (RFC 1950: deflate, a check
/// that divides by 31) rather than a class set's `DXCS`.
#[must_use]
pub fn is_compressed_class_set(bytes: &[u8]) -> bool {
    match bytes {
        [cmf, flg, ..] => cmf & 0x0F == 8 && ((u16::from(*cmf) << 8) | u16::from(*flg)) % 31 == 0,
        _ => false,
    }
}

/// Inflates a compressed class set, refusing one larger than
/// [`MAX_CLASS_SET_BYTES`].
fn inflate(bytes: &[u8]) -> std::result::Result<Vec<u8>, String> {
    miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(bytes, MAX_CLASS_SET_BYTES).map_err(
        |e| match e.status {
            miniz_oxide::inflate::TINFLStatus::HasMoreOutput => {
                format!("it inflates to more than {MAX_CLASS_SET_BYTES} bytes")
            }
            _ => e.to_string(),
        },
    )
}

/// Reads a class set file, compressed (as `classset --compress` writes it)
/// or not.
///
/// Fails with [`Error::ClassSetInput`] when the file cannot be read or a
/// compressed one does not inflate, and with [`Error::ClassSet`] when the
/// bytes are not a class set [`ClassSet::from_bytes`] accepts.
pub fn load_class_set(path: impl AsRef<Path>) -> Result<ClassSet> {
    let path = path.as_ref();
    let name = || path.display().to_string();
    let bytes = fs::read(path).map_err(|e| Error::ClassSetInput {
        input: name(),
        reason: e.to_string(),
    })?;
    class_set_from_file_bytes(bytes).map_err(|e| match e {
        Ok(source) => Error::ClassSet {
            path: name(),
            source,
        },
        Err(reason) => Error::ClassSetInput {
            input: name(),
            reason,
        },
    })
}

/// The class set in the bytes of a class set file, inflating them when they
/// are compressed: `Err(Ok(_))` when the model refuses the set,
/// `Err(Err(_))` when a compressed one does not inflate.
fn class_set_from_file_bytes(
    bytes: Vec<u8>,
) -> std::result::Result<ClassSet, std::result::Result<dexrs_model::Error, String>> {
    let raw = if is_compressed_class_set(&bytes) {
        inflate(&bytes).map_err(|reason| Err(format!("not a class set: {reason}")))?
    } else {
        bytes
    };
    ClassSet::from_bytes(raw).map_err(Ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_letters_follow_ct_sym() {
        assert_eq!(release_letter(8), Some(b'8'));
        assert_eq!(release_letter(9), Some(b'9'));
        assert_eq!(release_letter(10), Some(b'A'));
        assert_eq!(release_letter(17), Some(b'H'));
        assert_eq!(release_letter(25), Some(b'P'));
        assert_eq!(release_letter(35), Some(b'Z'));
        assert_eq!(release_letter(36), None);
    }

    #[test]
    fn entries_are_picked_by_kind_and_release() {
        let h = Some(b'H');
        assert_eq!(pick(b"java/lang/A.class", false, h), Pick::Class);
        assert_eq!(pick(b"A.class", false, None), Pick::Class);
        assert_eq!(pick(b"META-INF/versions/9/A.class", false, h), Pick::Other);
        assert_eq!(pick(b"module-info.class", false, h), Pick::Other);
        assert_eq!(pick(b"a/package-info.class", false, h), Pick::Other);
        assert_eq!(pick(b"res/x.png", false, h), Pick::Other);
        assert_eq!(pick(b"classes/a/B.class", true, None), Pick::Class);
        assert_eq!(pick(b"a/B.class", true, None), Pick::Other);
        assert_eq!(pick(b"classes/module-info.class", true, None), Pick::Other);
        assert_eq!(pick(b"lib/a.so", true, None), Pick::Other);
        assert_eq!(pick(b"GH/java.base/a/B.sig", false, h), Pick::Signature);
        assert_eq!(
            pick(b"89ABCDEFGHIJKLMNOP/java.base/a/B.sig", false, h),
            Pick::Signature
        );
        assert_eq!(
            pick(b"9ABCDEFG/java.base/a/B.sig", false, h),
            Pick::OtherRelease
        );
        assert_eq!(pick(b"9/java.base/module-info.sig", false, h), Pick::Other);
        assert_eq!(pick(b"H/a/B.sig", false, None), Pick::Unreleased);
        assert_eq!(pick(b"G/a/B.sig", false, h), Pick::OtherRelease);
        // A .sig entry not under <releases>/<module>/ is a resource.
        for name in [
            &b"H.sig"[..],
            b"H/B.sig",
            b"H//B.sig",
            b"/a/B.sig",
            b"META-INF/H/a.sig",
            b"p/keys/release.sig",
            b"9a/m/B.sig",
        ] {
            assert_eq!(pick(name, false, h), Pick::Other, "{name:?}");
            assert_eq!(pick(name, false, None), Pick::Other, "{name:?}");
        }
    }

    #[test]
    fn entries_name_the_class_javac_reads_from_them() {
        assert_eq!(
            entry_class_path(b"java/lang/A.class", false),
            Some(&b"java/lang/A"[..])
        );
        assert_eq!(
            entry_class_path(b"classes/a/B.class", true),
            Some(&b"a/B"[..])
        );
        assert_eq!(entry_class_path(b"a/B.class", true), None);
        assert_eq!(
            entry_class_path(b"89ABCDEFGH/java.base/java/util/List.sig", false),
            Some(&b"java/util/List"[..])
        );
        assert_eq!(entry_class_path(b"H/B.sig", false), None);
        assert!(is_at_its_path("Ljava/lang/A;", Some(b"java/lang/A")));
        assert!(is_at_its_path(
            "La/\u{e9}$1;",
            Some("a/\u{e9}$1".as_bytes())
        ));
        assert!(!is_at_its_path("Lp/A;", Some(b"zzz/A")));
        assert!(!is_at_its_path("Lp/A;", Some(b"p/A.class")));
        assert!(!is_at_its_path("Lp/A;", None));
        // An array name is the builder's to refuse.
        assert!(is_at_its_path("[Lp/A;", Some(b"[Lp/A;")));
    }

    #[test]
    fn packages_are_binary_names_up_to_the_last_slash() {
        assert_eq!(package_of("Ljava/util/Map$Entry;"), "java/util");
        assert_eq!(package_of("LTop;"), "");
        assert_eq!(package_of("La/b/c/D;"), "a/b/c");
    }

    #[test]
    fn compressed_sets_are_told_apart_by_their_header() {
        assert!(!is_compressed_class_set(b"DXCS\x01\x00"));
        assert!(!is_compressed_class_set(b"x"));
        let z = miniz_oxide::deflate::compress_to_vec_zlib(b"DXCS", ZLIB_LEVEL);
        assert!(is_compressed_class_set(&z));
        assert_eq!(inflate(&z).unwrap(), b"DXCS");
        assert!(inflate(&z[..z.len() - 2]).is_err());
    }

    #[test]
    fn constant_values_must_fit_their_field() {
        let mut budget = Budget::new(u64::MAX);
        let mut value = |v, d| constant_value(v, d, &mut budget);
        assert!(matches!(
            value(CpValue::Integer(3), "C"),
            Ok(SetValue::Int(3))
        ));
        assert!(matches!(
            value(CpValue::Long(-1), "J"),
            Ok(SetValue::Long(-1))
        ));
        for (v, d) in [
            (CpValue::Integer(3), "J"),
            (CpValue::Float(1.0), "D"),
            (CpValue::Integer(1), "Ljava/lang/Object;"),
        ] {
            assert!(matches!(value(v, d), Err(Unfit::Refused(_))), "{d}");
        }
    }

    #[test]
    fn manifests_say_multi_release_in_their_main_section() {
        for yes in [
            &b"Manifest-Version: 1.0\r\nMulti-Release: true\r\n"[..],
            b"multi-release: TRUE",
            b"Created-By: x\nMulti-Rel\n ease: tr\n ue\n\nName: a\n",
            b"Multi-Release: true\rName: b\r",
        ] {
            assert!(is_multi_release(yes), "{:?}", String::from_utf8_lossy(yes));
        }
        for no in [
            &b""[..],
            b"Multi-Release: false\n",
            b"Multi-Release:true\n",
            b"Multi-Release: true \n",
            b"X-Multi-Release: true\n",
            b"Manifest-Version: 1.0\n\nName: a\nMulti-Release: true\n",
            b"Manifest-Version: 1.0\r\n\r\nMulti-Release: true\r\n",
        ] {
            assert!(!is_multi_release(no), "{:?}", String::from_utf8_lossy(no));
        }
        assert_eq!(
            versioned_path(b"META-INF/versions/17/p/A.class"),
            Some((17, &b"p/A.class"[..]))
        );
        assert_eq!(
            versioned_path(b"META-INF/versions/09/p/A.class"),
            Some((9, &b"p/A.class"[..]))
        );
        for name in [
            &b"META-INF/versions/p/A.class"[..],
            b"META-INF/versions/x1/p/A.class",
            b"META-INF/versions/-1/p/A.class",
            b"META-INF/versions/17/",
            b"META-INF/versions/99999999999/p/A.class",
            b"p/A.class",
        ] {
            assert_eq!(versioned_path(name), None, "{name:?}");
        }
    }

    /// A ZIP archive of stored entries.
    fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut out, mut central) = (Vec::new(), Vec::new());
        for &(name, data) in entries {
            let offset = u32::try_from(out.len()).unwrap();
            let (crc, size) = (dexrs_container::crc32(data), data.len() as u32);
            let mut fields = Vec::new();
            for v in [crc, size, size] {
                fields.extend(v.to_le_bytes());
            }
            fields.extend((name.len() as u16).to_le_bytes());
            out.extend(0x0403_4B50u32.to_le_bytes());
            out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
            out.extend(&fields);
            out.extend([0, 0]);
            out.extend(name.as_bytes());
            out.extend(data);
            central.extend(0x0201_4B50u32.to_le_bytes());
            central.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
            central.extend(&fields);
            central.extend([0; 12]);
            central.extend(offset.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let (cd_offset, cd_size) = (out.len() as u32, central.len() as u32);
        let count = (entries.len() as u16).to_le_bytes();
        out.extend(central);
        out.extend(0x0605_4B50u32.to_le_bytes());
        out.extend([0, 0, 0, 0, count[0], count[1], count[0], count[1]]);
        out.extend(cd_size.to_le_bytes());
        out.extend(cd_offset.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    /// A committed class file of `dexrs-classfile`'s tests.
    fn demo_class(name: &str) -> Vec<u8> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../dexrs-classfile/tests/data/classes/plain/demo")
            .join(format!("{name}.class"));
        fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    #[test]
    fn a_run_ends_when_the_records_it_keeps_outgrow_the_limit() {
        let (square, circle) = (demo_class("Square"), demo_class("Circle"));
        let charge = |bytes: &[u8]| {
            let class = ClassFile::parse(bytes).unwrap();
            let mut budget = Budget::new(u64::MAX);
            class_record(&class, &mut budget, &mut Vec::new()).unwrap();
            u64::MAX - budget.left
        };
        let (for_square, for_circle) = (charge(&square), charge(&circle));
        let dir = std::env::temp_dir().join(format!("dexrs-classset-limit-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let jar = dir.join("two.jar");
        fs::write(
            &jar,
            stored_zip(&[
                ("demo/Square.class", &square),
                ("demo/Circle.class", &circle),
            ]),
        )
        .unwrap();
        let reader = |left: u64| Reader {
            builder: ClassSetBuilder::new(),
            summary: ClassSetSummary::default(),
            letter: None,
            release: None,
            earlier: HashSet::new(),
            record_bytes_left: left,
        };
        // Room for both: both are kept, and charged.
        let mut fits = reader(for_square + for_circle);
        fits.read_input(&jar, &mut Vec::new()).unwrap();
        assert_eq!(fits.summary.inputs[0].added, 2);
        assert_eq!(fits.record_bytes_left, 0);
        // Room for the first only: the second ends the run.
        let mut out = Vec::new();
        let e = reader(for_square + for_circle - 1)
            .read_input(&jar, &mut out)
            .unwrap_err();
        assert!(matches!(e, Error::ClassSetInput { .. }), "{e:?}");
        assert!(
            e.to_string().ends_with(
                "two.jar: demo/Circle.class: the classes read so far would take more than 1024 \
                 MiB as records; a class set is built from less"
            ),
            "{e}"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn default_labels_name_the_inputs() {
        let mut ct = InputSummary::new(Path::new("/jdk/lib/ct.sym"));
        ct.kind = InputKind::CtSym;
        let jar = InputSummary::new(Path::new("/sdk/android.jar"));
        assert_eq!(
            default_label(&[ct.clone(), jar.clone()], Some(17)),
            "ct.sym (release 17) + android.jar"
        );
        assert_eq!(
            default_label(std::slice::from_ref(&jar), None),
            "android.jar"
        );
        assert_eq!(default_label(&[jar], Some(11)), "android.jar");
        let mut mr = InputSummary::new(Path::new("mr.jar"));
        mr.versioned = 1;
        assert_eq!(default_label(&[mr], Some(11)), "mr.jar (release 11)");
    }

    #[test]
    fn writing_replaces_the_file_whole() {
        let dir = std::env::temp_dir().join(format!("dexrs-classset-unit-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("set.dxcs");
        write_atomically(&path, b"one").unwrap();
        write_atomically(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        let left: Vec<_> = fs::read_dir(&dir).unwrap().collect();
        assert_eq!(left.len(), 1, "no temporary file stays behind");
        assert!(write_atomically(&dir.join("missing/set.dxcs"), b"x").is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
