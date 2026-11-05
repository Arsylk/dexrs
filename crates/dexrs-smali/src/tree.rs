//! Disassembling a whole file into a directory tree, one `.smali` file per
//! class, named as baksmali's `ClassFileNameHandler` names them.
//!
//! A class `Lcom/foo/Bar;` goes to `com/foo/Bar.smali`. Names that collide
//! (two definitions of one class, long names that shorten to the same
//! text, or names that differ only in case on a file system that ignores
//! case) get a numeric suffix before the extension, `Bar.1.smali`, or after
//! a directory name, `foo.1`. As in baksmali, the names are handed out in
//! the order of the class descriptors, and a class gets its name before it
//! is disassembled, so a class that cannot be disassembled keeps its name
//! from the others ([`ClassFiles::reserve`]). A name segment longer than
//! 249 bytes of UTF-8 is shortened by cutting its middle out and putting
//! `#` there. Beyond baksmali, a segment that is `.` or `..` is written as
//! `#.` or `#..` and a NUL character as `#`, so no class can name a path
//! outside the tree; Windows' reserved device names get a `#` suffix on
//! Windows, as baksmali does there.
//!
//! A class is written to its file as it is disassembled
//! ([`Printer::write_class_file`]), and the file is removed again when the
//! class or the file fails, as baksmali does; the text of a class is never
//! held in memory whole.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use dexrs_format::mutf8::Utf16Units;
use dexrs_format::{ClassDefIdx, Dex, DexStr};

use crate::error::{Error, Result};
use crate::{Options, Printer};

/// The longest name segment, in bytes of UTF-8, before it is shortened.
const MAX_SEGMENT: usize = 249;

#[derive(Debug, Default)]
struct DirNode {
    /// This directory, relative to the root.
    path: PathBuf,
    /// Subdirectories by their logical (unmodified) name.
    subdirs: HashMap<String, usize>,
    /// The physical names taken, normalized for comparison.
    taken: HashSet<String>,
    /// The last suffix handed out per normalized logical name.
    last_suffix: HashMap<String, u32>,
}

/// Picks the file of each class of a tree, as baksmali names them.
#[derive(Debug)]
pub struct ClassFiles {
    case_insensitive: bool,
    nodes: Vec<DirNode>,
}

impl Default for ClassFiles {
    fn default() -> Self {
        Self::new(false)
    }
}

impl ClassFiles {
    /// A naming scheme for a tree on a file system that compares names with
    /// (`case_insensitive` false) or without regard to case.
    #[must_use]
    pub fn new(case_insensitive: bool) -> Self {
        Self {
            case_insensitive,
            nodes: vec![DirNode::default()],
        }
    }

    /// A naming scheme for a tree under `dir`, which is created when it does
    /// not exist; whether the file system there compares names without
    /// regard to case is found out by creating a probe file, as baksmali
    /// does.
    pub fn for_directory(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        Ok(Self::new(!is_case_sensitive(dir)?))
    }

    /// The path of the file for the class with descriptor `descriptor`
    /// (MUTF-8), relative to the root of the tree, or `None` when the
    /// descriptor is not a class descriptor (`L...;` with non-empty
    /// segments), which baksmali skips as well. Each call reserves a new
    /// file. To name the classes of a file as baksmali does, reserve them
    /// with [`reserve`](Self::reserve), which calls this in baksmali's
    /// order.
    pub fn path_for(&mut self, descriptor: &[u8]) -> Option<PathBuf> {
        let inner = descriptor.strip_prefix(b"L")?.strip_suffix(b";")?;
        let segments: Vec<&[u8]> = inner.split(|&b| b == b'/').collect();
        if segments.iter().any(|s| s.is_empty()) {
            return None;
        }
        let (file, dirs) = segments.split_last()?;
        let mut node = 0;
        for dir in dirs {
            node = self.subdir(node, &segment_name(dir));
        }
        let name = format!("{}.smali", segment_name(file));
        let physical = self.unique(node, &name, true);
        let parent = self
            .nodes
            .get(node)
            .map(|n| n.path.clone())
            .unwrap_or_default();
        Some(parent.join(physical))
    }

    /// Reserves the files of `classes`, classes of `dex`, in the order
    /// baksmali's `disassembleDexFile` reserves them: sorted by descriptor,
    /// compared by UTF-16 code units as Java's `String.compareTo` compares
    /// them, with the classes of one descriptor in the order given. The
    /// paths come back in the order of `classes`: `None` for a class whose
    /// descriptor cannot be read or [names no file](Self::path_for). So
    /// which of two colliding classes gets the suffix depends on their
    /// descriptors, not on where they are in the file, and every class has
    /// its name before any is disassembled.
    pub fn reserve(&mut self, dex: &Dex<'_>, classes: &[ClassDefIdx]) -> Vec<Option<PathBuf>> {
        let mut order: Vec<(usize, DexStr<'_>)> = classes
            .iter()
            .enumerate()
            .filter_map(|(i, &idx)| {
                let def = dex.class_def(idx).ok()?;
                Some((i, dex.type_desc(def.class).ok()?))
            })
            .collect();
        // A stable sort, as Java's sort of objects is.
        order.sort_by(|(_, a), (_, b)| a.cmp_utf16(b));
        let mut paths = vec![None; classes.len()];
        for (i, descriptor) in order {
            if let Some(slot) = paths.get_mut(i) {
                *slot = self.path_for(descriptor.as_bytes());
            }
        }
        paths
    }

    /// The normalized form of a name for comparisons in this tree.
    fn normalize(&self, name: &str) -> String {
        if self.case_insensitive {
            name.to_lowercase()
        } else {
            name.to_owned()
        }
    }

    /// The node of subdirectory `logical` of `parent`, created when needed.
    fn subdir(&mut self, parent: usize, logical: &str) -> usize {
        if let Some(&i) = self.nodes.get(parent).and_then(|n| n.subdirs.get(logical)) {
            return i;
        }
        let physical = self.unique(parent, logical, false);
        let path = self
            .nodes
            .get(parent)
            .map(|n| n.path.join(&physical))
            .unwrap_or_default();
        let i = self.nodes.len();
        self.nodes.push(DirNode {
            path,
            ..DirNode::default()
        });
        if let Some(n) = self.nodes.get_mut(parent) {
            n.subdirs.insert(logical.to_owned(), i);
        }
        i
    }

    /// A physical name for `logical` in `parent` that no other entry there
    /// has, with the lowest free suffix after the last one used for the
    /// name.
    fn unique(&mut self, parent: usize, logical: &str, is_file: bool) -> String {
        let base = shorten(&reserved(logical));
        let key = self.normalize(&base);
        let case_insensitive = self.case_insensitive;
        let Some(node) = self.nodes.get_mut(parent) else {
            return base;
        };
        let mut suffix = node.last_suffix.get(&key).map_or(0, |s| s + 1);
        loop {
            let name = with_suffix(&base, suffix, is_file);
            let taken_key = if case_insensitive {
                name.to_lowercase()
            } else {
                name.clone()
            };
            if node.taken.insert(taken_key) {
                node.last_suffix.insert(key, suffix);
                return name;
            }
            suffix += 1;
        }
    }
}

/// The text of a name segment: its characters, a lone surrogate as `?`, a
/// NUL as `#`, and `.` and `..` as `#.` and `#..`.
fn segment_name(bytes: &[u8]) -> String {
    let mut s = String::new();
    let mut high: Option<u16> = None;
    for u in Utf16Units::new(bytes) {
        if let Some(h) = high.take() {
            if (0xDC00..=0xDFFF).contains(&u) {
                let cp = 0x1_0000 + ((u32::from(h) - 0xD800) << 10) + (u32::from(u) - 0xDC00);
                s.push(char::from_u32(cp).unwrap_or('?'));
                continue;
            }
            s.push('?');
        }
        match u {
            0xD800..=0xDBFF => high = Some(u),
            0xDC00..=0xDFFF => s.push('?'),
            0 => s.push('#'),
            _ => s.push(char::from_u32(u32::from(u)).unwrap_or('?')),
        }
    }
    if high.is_some() {
        s.push('?');
    }
    if s == "." || s == ".." {
        s.insert(0, '#');
    }
    s
}

/// Puts `#` after a Windows device name (`CON`, `aux.smali`), on Windows.
fn reserved(name: &str) -> String {
    if !cfg!(windows) {
        return name.to_owned();
    }
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem
                .as_bytes()
                .get(3)
                .is_some_and(|b| (b'1'..=b'9').contains(b)));
    if device {
        add_suffix_before_extension(name, "#")
    } else {
        name.to_owned()
    }
}

/// baksmali's `addSuffixBeforeExtension`: `suffix` goes before the last
/// `.`, or at the end when there is none.
fn add_suffix_before_extension(name: &str, suffix: &str) -> String {
    match name.rfind('.') {
        Some(dot) => {
            let (stem, ext) = name.split_at(dot);
            format!("{stem}{suffix}{ext}")
        }
        None => format!("{name}{suffix}"),
    }
}

fn with_suffix(base: &str, suffix: u32, is_file: bool) -> String {
    if suffix == 0 {
        base.to_owned()
    } else if is_file {
        add_suffix_before_extension(base, &format!(".{suffix}"))
    } else {
        format!("{base}.{suffix}")
    }
}

/// baksmali's `shortenPathComponent`: when `name` is longer than
/// [`MAX_SEGMENT`] bytes of UTF-8, the code points around its middle are
/// removed, alternately on each side, until it fits with a `#` in their
/// place.
fn shorten(name: &str) -> String {
    let len = name.len();
    if len <= MAX_SEGMENT {
        return name.to_owned();
    }
    let to_remove = len - MAX_SEGMENT + 1;
    let chars: Vec<char> = name.chars().collect();
    let mid = chars.len() / 2;
    let mut first_end = mid;
    let mut second_start = mid + 1;
    let mut removed = chars.get(mid).map_or(0, |c| c.len_utf8());
    if chars.len() % 2 == 0 && removed < to_remove {
        removed += chars.get(second_start).map_or(0, |c| c.len_utf8());
        second_start += 1;
    }
    while removed < to_remove && (first_end > 0 || second_start < chars.len()) {
        if first_end > 0 {
            first_end -= 1;
            removed += chars.get(first_end).map_or(0, |c| c.len_utf8());
        }
        if removed < to_remove && second_start < chars.len() {
            removed += chars.get(second_start).map_or(0, |c| c.len_utf8());
            second_start += 1;
        }
    }
    let mut out: String = chars.get(..first_end).unwrap_or_default().iter().collect();
    out.push('#');
    out.extend(chars.get(second_start..).unwrap_or_default());
    out
}

/// Whether names in `dir` differ by case: a probe file with a lower-case
/// name is created and looked for under its upper-case name.
fn is_case_sensitive(dir: &Path) -> io::Result<bool> {
    let lower = dir.join(format!("dexrs-case-probe-{}", std::process::id()));
    let upper = dir.join(format!("DEXRS-CASE-PROBE-{}", std::process::id()));
    fs::write(&lower, b"")?;
    let sensitive = !upper.exists();
    fs::remove_file(&lower)?;
    Ok(sensitive)
}

/// What [`write_dex`] wrote.
#[derive(Debug, Default)]
pub struct DirSummary {
    /// The files written, relative to the directory, in class order.
    pub written: Vec<(ClassDefIdx, PathBuf)>,
    /// The classes that could not be disassembled, or whose file could not
    /// be written, with the reason, in class order; no file is left for
    /// them.
    pub failed: Vec<(ClassDefIdx, Error)>,
}

/// Writes every class of `dex` under `dir`, one `.smali` file each, named
/// as [`ClassFiles`] names them, as `baksmali d` does.
///
/// The names are [reserved](ClassFiles::reserve) first, in baksmali's
/// order, and then the classes are written in file order, each streamed to
/// its file ([`Printer::write_class_file`]). A class that cannot be
/// disassembled, or whose directory or file cannot be created or written
/// (a name the file system refuses, say), is recorded in
/// [`DirSummary::failed`] and the rest go on. The function fails only when
/// `dir` cannot be created or written to, or when an error says that no
/// more can be written ([`Error::is_fatal`]: a full or read-only file
/// system).
pub fn write_dex(dex: &Dex<'_>, dir: &Path, options: Options) -> Result<DirSummary> {
    let mut files = ClassFiles::for_directory(dir).map_err(|source| Error::Io {
        path: Some(dir.to_path_buf()),
        source,
    })?;
    let classes: Vec<ClassDefIdx> = dex.class_defs().entries().map(|(idx, _)| idx).collect();
    let paths = files.reserve(dex, &classes);
    let mut printer = Printer::new(dex, options);
    let mut summary = DirSummary::default();
    for (&idx, rel) in classes.iter().zip(paths) {
        let Some(rel) = rel else {
            let reason = match dex.class_def(idx).and_then(|def| dex.type_desc(def.class)) {
                Ok(descriptor) => Error::Malformed {
                    at: descriptor.offset(),
                    what: "class descriptor names no file",
                },
                Err(e) => e.into(),
            };
            summary.failed.push((idx, reason));
            continue;
        };
        match printer.write_class_file(idx, &dir.join(&rel)) {
            Ok(()) => summary.written.push((idx, rel)),
            Err(e) if e.is_fatal() => return Err(e),
            Err(e) => summary.failed.push((idx, e)),
        }
    }
    Ok(summary)
}

impl Printer<'_, '_> {
    /// Writes class `idx` to the file at `path`, creating its directory, as
    /// baksmali writes a class file: the text goes to the file through a
    /// buffer as it is made, and when the class cannot be disassembled or
    /// the file cannot be written, the file is removed again (a directory
    /// created for it stays). A problem with the file or its directory is
    /// [`Error::Io`] with the file's path.
    pub fn write_class_file(&mut self, idx: ClassDefIdx, path: &Path) -> Result<()> {
        let io_error = |source| Error::Io {
            path: Some(path.to_path_buf()),
            source,
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(io_error)?;
        }
        let mut file = io::BufWriter::new(fs::File::create(path).map_err(io_error)?);
        let written = self
            .write_class_io(idx, &mut file)
            .and_then(|()| file.flush().map_err(Error::from));
        // Whatever is still buffered after a failure is dropped unwritten.
        drop(file.into_parts());
        written.map_err(|e| {
            // The partial file goes, as baksmali deletes it; there is nothing
            // more to do when that fails too.
            fs::remove_file(path).ok();
            match e {
                Error::Io { path: None, source } => io_error(source),
                other => other,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdex::{Builder, Class};

    /// A scratch directory that is removed when the test ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("dexrs-smali-tree-{}-{name}", std::process::id()));
            fs::remove_dir_all(&dir).ok();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    /// A file that defines the classes `descriptors`, in that order, the
    /// one at `failing` (if any) with a source file that does not exist, so
    /// that it cannot be disassembled.
    fn classes(descriptors: &[&str], failing: Option<usize>) -> Vec<u8> {
        let mut b = Builder::new();
        let object = b.type_("Ljava/lang/Object;");
        for (i, d) in descriptors.iter().enumerate() {
            let class = b.type_(d);
            b.class(Class {
                class,
                access: 1,
                superclass: Some(object),
                source: (failing == Some(i)).then_some(0x00ff_fff0),
                ..Class::default()
            });
        }
        b.build()
    }

    fn reserved(bytes: &[u8], case_insensitive: bool) -> Vec<PathBuf> {
        let dex = Dex::open(bytes).unwrap();
        let classes: Vec<ClassDefIdx> = dex.class_defs().entries().map(|(i, _)| i).collect();
        ClassFiles::new(case_insensitive)
            .reserve(&dex, &classes)
            .into_iter()
            .map(Option::unwrap)
            .collect()
    }

    #[test]
    fn names_are_handed_out_in_descriptor_order() {
        // Both long segments shorten to the same text. The superclass comes
        // first in the file, but X sorts first and gets the bare name, as in
        // baksmali.
        let a = "a".repeat(150);
        let x = format!("L{a}X{a};");
        let y = format!("L{a}Y{a};");
        let paths = reserved(&classes(&[&y, &x], None), false);
        let short = shorten(&format!("{a}X{a}.smali"));
        assert_eq!(short, shorten(&format!("{a}Y{a}.smali")));
        assert_eq!(paths[1], Path::new(&short));
        assert_eq!(
            paths[0],
            Path::new(&add_suffix_before_extension(&short, ".1"))
        );
        // Names that differ only in case, on a file system that ignores case.
        let paths = reserved(&classes(&["La/b;", "La/B;"], None), true);
        assert_eq!(paths, [Path::new("a/b.1.smali"), Path::new("a/B.smali")]);
        // Definitions of one class keep the file order.
        let paths = reserved(&classes(&["LD;", "LC;", "LD;"], None), false);
        assert_eq!(
            paths,
            [
                Path::new("D.smali"),
                Path::new("C.smali"),
                Path::new("D.1.smali")
            ]
        );
    }

    #[test]
    fn a_class_that_fails_keeps_its_name_and_leaves_no_file() {
        let bytes = classes(&["LD;", "LD;"], Some(0));
        let dex = Dex::open(&bytes).unwrap();
        let scratch = Scratch::new("fails");
        let summary = write_dex(&dex, &scratch.0, Options::default()).unwrap();
        assert_eq!(summary.failed.len(), 1);
        assert_eq!(summary.failed[0].0, ClassDefIdx(0));
        assert_eq!(
            summary.written,
            [(ClassDefIdx(1), PathBuf::from("D.1.smali"))]
        );
        assert!(!scratch.0.join("D.smali").exists());
        let text = fs::read_to_string(scratch.0.join("D.1.smali")).unwrap();
        assert!(text.starts_with(".class public LD;\n"), "{text}");
    }

    #[test]
    fn a_class_whose_file_cannot_be_written_is_skipped() {
        // 17 segments of 249 bytes make a path longer than any file system
        // takes (4096 bytes on Linux); baksmali reports such a class and goes
        // on, and so does write_dex.
        let long = format!("L{}X;", format!("{}/", "a".repeat(249)).repeat(17));
        let bytes = classes(&[&long, "LZ;"], None);
        let dex = Dex::open(&bytes).unwrap();
        let scratch = Scratch::new("long");
        let summary = write_dex(&dex, &scratch.0, Options::default()).unwrap();
        assert_eq!(
            summary.written,
            [(ClassDefIdx(1), PathBuf::from("Z.smali"))]
        );
        assert_eq!(summary.failed.len(), 1);
        let (idx, e) = &summary.failed[0];
        assert_eq!(*idx, ClassDefIdx(0));
        assert!(
            matches!(e, Error::Io { path: Some(_), .. }) && !e.is_fatal(),
            "{e:?}"
        );
        assert!(scratch.0.join("Z.smali").is_file());
    }

    #[test]
    fn classes_map_to_package_paths() {
        let mut files = ClassFiles::new(false);
        assert_eq!(
            files.path_for(b"Lcom/foo/Bar;").unwrap(),
            Path::new("com/foo/Bar.smali")
        );
        assert_eq!(files.path_for(b"LTop;").unwrap(), Path::new("Top.smali"));
        assert_eq!(
            files.path_for(b"Lcom/foo/Bar$Inner;").unwrap(),
            Path::new("com/foo/Bar$Inner.smali")
        );
        // A second definition of one class gets a suffix.
        assert_eq!(
            files.path_for(b"Lcom/foo/Bar;").unwrap(),
            Path::new("com/foo/Bar.1.smali")
        );
        assert_eq!(
            files.path_for(b"Lcom/foo/Bar;").unwrap(),
            Path::new("com/foo/Bar.2.smali")
        );
        for bad in [&b"I"[..], b"[La;", b"L;", b"La//b;", b"La/;", b"Lab"] {
            assert!(files.path_for(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn case_insensitive_trees_keep_names_apart() {
        let mut files = ClassFiles::new(true);
        assert_eq!(files.path_for(b"La/B;").unwrap(), Path::new("a/B.smali"));
        assert_eq!(files.path_for(b"La/b;").unwrap(), Path::new("a/b.1.smali"));
        // Directories that differ by case are distinct logical names.
        assert_eq!(files.path_for(b"LA/c;").unwrap(), Path::new("A.1/c.smali"));
        let mut files = ClassFiles::new(false);
        assert_eq!(files.path_for(b"La/B;").unwrap(), Path::new("a/B.smali"));
        assert_eq!(files.path_for(b"La/b;").unwrap(), Path::new("a/b.smali"));
    }

    #[test]
    fn hostile_segments_stay_inside_the_tree() {
        let mut files = ClassFiles::new(false);
        assert_eq!(
            files.path_for(b"L../../etc/passwd;").unwrap(),
            Path::new("#../#../etc/passwd.smali")
        );
        assert_eq!(files.path_for(b"L./x;").unwrap(), Path::new("#./x.smali"));
        assert_eq!(
            files.path_for(b"La\xc0\x80b;").unwrap(),
            Path::new("a#b.smali")
        );
        assert_eq!(
            files.path_for(b"L\xed\xa0\x80;").unwrap(),
            Path::new("?.smali")
        );
    }

    #[test]
    fn long_segments_are_shortened_in_the_middle() {
        let long = "a".repeat(300);
        let short = shorten(&long);
        assert!(short.len() <= MAX_SEGMENT, "{}", short.len());
        assert!(short.contains('#'));
        assert!(short.starts_with("aaaa") && short.ends_with("aaaa"));
        assert_eq!(shorten("short"), "short");
        let wide = "\u{4e2d}".repeat(100);
        let short = shorten(&wide);
        assert!(short.len() <= MAX_SEGMENT && short.contains('#'));
    }

    #[test]
    fn suffixes_go_before_the_extension() {
        assert_eq!(add_suffix_before_extension("A.smali", ".1"), "A.1.smali");
        assert_eq!(add_suffix_before_extension("A", "#"), "A#");
        assert_eq!(with_suffix("dir", 2, false), "dir.2");
        assert_eq!(with_suffix("A.smali", 0, true), "A.smali");
    }
}
