//! Disassembler to smali text that the smali assembler accepts.
//!
//! [`Printer`] writes one class of a [`Dex`] in the syntax of `baksmali`
//! 3.0.10 and the layout of `baksmali d`, so that `smali` 3.0.10 assembles
//! the text into an equivalent class: `.class` with its access flags,
//! `.super`, `.source`, `.implements`, annotations with every value type,
//! fields with their initial values, methods with `.registers`, `.param`,
//! the debug directives (`.line`, `.local`, `.end local`, `.restart local`,
//! `.prologue`, `.source`), every instruction with its operands, labels,
//! `.catch` and `.catchall`, and the switch and array payloads in place,
//! alignment `nop`s included. [`write_dex`] writes every class of a file
//! into a directory tree named as baksmali names it, [`ClassFiles`] picks
//! those names, and [`Printer::write_class_file`] streams one class to its
//! file. [`Printer::write_method`] writes the block of one method as it
//! stands in its class, for the decompiler's bytecode tier. See
//! `docs/ARCHITECTURE.md` §4.4.
//!
//! The text is baksmali's to the character, including its comments
//! (synthetic accessor comments, float and double values next to literals,
//! duplicate members, payloads no switch refers to, instructions it cannot
//! print), with these deliberate differences, all of which only matter for
//! names that hold spaces, which DEX 040 allows:
//!
//! - the name and return type of a method without code, the exception type
//!   of `.catch` and the type of `.annotation` are written with backticks
//!   around a name segment that holds a space, as everywhere else, when
//!   they are well formed; baksmali writes them bare, which `smali` cannot
//!   read back.
//!
//! An `array-data` payload whose element width is not 1, 2, 4 or 8, on which
//! baksmali fails, is written as a comment with the bytes of each element:
//! packers append such payloads, which no instruction refers to, so that
//! disassemblers reject the class.
//!
//! Where baksmali fails on a class (a truncated instruction, a malformed
//! type descriptor where baksmali checks it, a try block or handler outside
//! the code, a code item without instructions, MUTF-8 that is not well
//! formed, a call site whose linker is not an `invoke-static` handle, and
//! the like),
//! [`Printer::write_class`] fails with an [`Error`] that names the item,
//! and the sink holds a fragment of the class. baksmali checks every type
//! descriptor but two: the exception type of `.catch` and the type of
//! `.annotation`, which it writes as the strings they are, and so does
//! dex-rs (a well-formed descriptor still gets its backticks there). The
//! return type of a method without code is written as it is too, but
//! baksmali has checked it already when it formatted the method's
//! descriptor to find duplicates, so a malformed one fails the class in
//! both.
//!
//! On a few malformed inputs dex-rs and baksmali part ways because the
//! readers below take the encoding differently. baksmali prints something
//! where dex-rs fails the class on a `35c` or `45cc` register count above
//! five and a `3rc` or `4rcc` range past `v65535` (which `dexrs-insn`
//! rejects), a debug-info register of 65536 or more, and a
//! `debug_info_item` that declares more than 65536 parameter names (both of
//! which `dexrs-format` rejects). A `debug_info_item` that declares more
//! parameter names than the method has parameters (one shared with a
//! method of more parameters) has its events read after all the names it
//! declares, as `dexrs-format` reads it, where dexlib2 reads one name per
//! parameter and the rest of the names as opcodes. A string whose declared
//! UTF-16 length disagrees with its bytes is printed as its bytes say, where
//! dexlib2 reads as many units as declared.
//!
//! The time and memory the printer needs grow with the size of a class and
//! of its text, never with their product: a method's labels, debug events,
//! accessor comments and try blocks are collected and sorted, and the
//! instructions and `.catch` lines are read as the text is written.
//!
//! The comments baksmali writes after float and double literals depend on
//! dexlib2's `NumberUtils`, which formats with the JDK's `DecimalFormat`.
//! dex-rs reproduces what the JDK 25 that made the references prints,
//! including the old `FloatingDecimal` digits it still uses for integer
//! values; over 849,087 sampled bit patterns (`tests/data/NumberCheck.java`)
//! every comment and every `Float.toString` and `Double.toString` agrees.
//!
//! # Example
//!
//! ```no_run
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! use dexrs_format::{ClassDefIdx, Dex};
//! use dexrs_smali::{Options, Printer};
//!
//! let bytes = std::fs::read("classes.dex")?;
//! let dex = Dex::open(&bytes)?;
//! let mut printer = Printer::new(&dex, Options::default());
//! let mut text = String::new();
//! printer.write_class(ClassDefIdx(0), &mut text)?;
//! print!("{text}");
//! # Ok(()) }
//! ```

#![forbid(unsafe_code)]
// Tests assert on inputs they built themselves, so unwrap, indexing and panic are the intended
// failure mode there. The lints stay on for the library build, which --all-targets also runs.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

mod accessor;
mod class;
mod code;
mod error;
mod method;
mod number;
mod out;
mod text;
mod tree;
mod value;

#[cfg(test)]
mod cases;
#[cfg(test)]
mod testdex;

use std::collections::HashMap;
use std::fmt;
use std::io;

use dexrs_format::{ClassDefIdx, Dex, MethodIdx, TypeIdx};

pub use error::{Error, Result};
pub use tree::{ClassFiles, DirSummary, write_dex};

use crate::class::ClassScratch;
use crate::code::Ins;
use crate::method::{Accessor, AccessorIndex, Scratch};
use crate::out::Out;

/// What the printer writes.
///
/// The defaults are the output of `baksmali d --sequential-labels`, which
/// the reference disassemblies of the fixtures and the round-trip test use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Options {
    /// Number labels per prefix in address order (`:cond_0`, `:cond_1`),
    /// rather than naming them by their code address (`:cond_1a`). On by
    /// default; baksmali's own default is off.
    pub sequential_labels: bool,
    /// Write the debug info: `.param` names, `.line`, `.local`, `.end
    /// local`, `.restart local`, `.prologue`, `.epilogue` and `.source`.
    /// On by default.
    pub debug_info: bool,
    /// Comment an invoke of a synthetic accessor of this file with the
    /// member it accesses (`# getter for: ...`), as baksmali does by
    /// default. On by default.
    pub accessor_comments: bool,
    /// Append `# @0x<hex>` DEX code-unit offset comments to every instruction
    /// and payload line. When an instruction line already has a trailing
    /// `# <comment>` (a float or double literal hint), emits
    /// `# @0x<hex>; <comment>` so valid smali syntax is preserved. Off by
    /// default (byte-identical to baksmali).
    pub offsets: bool,
}

impl Options {
    /// The defaults: sequential labels, debug info, accessor comments, offsets off.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            sequential_labels: true,
            debug_info: true,
            accessor_comments: true,
            offsets: false,
        }
    }

    /// With sequential labels on or off.
    #[must_use]
    pub const fn with_sequential_labels(mut self, on: bool) -> Self {
        self.sequential_labels = on;
        self
    }

    /// With the debug info on or off.
    #[must_use]
    pub const fn with_debug_info(mut self, on: bool) -> Self {
        self.debug_info = on;
        self
    }

    /// With the accessor comments on or off.
    #[must_use]
    pub const fn with_accessor_comments(mut self, on: bool) -> Self {
        self.accessor_comments = on;
        self
    }

    /// With DEX code-unit offset comments on or off.
    #[must_use]
    pub const fn with_offsets(mut self, on: bool) -> Self {
        self.offsets = on;
        self
    }
}

impl Default for Options {
    fn default() -> Self {
        Self::new()
    }
}

/// Disassembles the classes of one DEX file.
///
/// A printer keeps buffers that it reuses from method to method and class
/// to class, so printing allocates nothing per instruction, and remembers
/// which methods of the file are synthetic accessors. It is meant for one
/// thread; use one printer per thread to disassemble in parallel.
pub struct Printer<'d, 'a> {
    dex: &'d Dex<'a>,
    options: Options,
    scratch: Scratch<'a>,
    class_scratch: ClassScratch,
    scratch_insns: Vec<Ins>,
    /// Synthetic accessors found so far, by method index.
    accessors: HashMap<u32, Option<Accessor>>,
    /// The methods with code of the classes searched for accessors.
    accessor_index: AccessorIndex,
    /// The class definition of each type defined in the file, built on first
    /// use.
    classes: Option<HashMap<TypeIdx, ClassDefIdx>>,
}

impl fmt::Debug for Printer<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Printer")
            .field("dex", self.dex)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl<'d, 'a> Printer<'d, 'a> {
    /// A printer for the classes of `dex`.
    #[must_use]
    pub fn new(dex: &'d Dex<'a>, options: Options) -> Self {
        Self {
            dex,
            options,
            scratch: Scratch::default(),
            class_scratch: ClassScratch::default(),
            scratch_insns: Vec::new(),
            accessors: HashMap::new(),
            accessor_index: AccessorIndex::default(),
            classes: None,
        }
    }

    /// The file this printer disassembles.
    #[must_use]
    pub const fn dex(&self) -> &'d Dex<'a> {
        self.dex
    }

    /// The options.
    #[must_use]
    pub const fn options(&self) -> Options {
        self.options
    }

    /// Writes class `idx` to `out`, as baksmali writes its `.smali` file.
    pub fn write_class(&mut self, idx: ClassDefIdx, out: &mut dyn fmt::Write) -> Result<()> {
        let mut out = Out::new(out);
        self.write_class_to(idx, &mut out)
    }

    /// Writes the block of method `method` of class `idx` to `out`, from `.method` to
    /// `.end method`, exactly as [`write_class`](Self::write_class) writes it inside the
    /// class: the first definition of `method` in the class data (direct methods first,
    /// as the class data lists them), with its annotations, parameter names and hidden-API
    /// flags taken as baksmali takes them while it walks the class. When baksmali comments
    /// that definition out, as a duplicate of an earlier method with the same name and
    /// prototype, the block is commented out the same way; the comment lines baksmali
    /// writes before a block are not part of it.
    ///
    /// Fails with [`Error::Malformed`] at the class data (or the class definition, when the
    /// class has no class data) when the class data does not list `method`, and like
    /// [`write_class`](Self::write_class) when the method, or the class data up to it,
    /// cannot be read.
    pub fn write_method(
        &mut self,
        idx: ClassDefIdx,
        method: MethodIdx,
        out: &mut dyn fmt::Write,
    ) -> Result<()> {
        let mut out = Out::new(out);
        self.write_method_of(idx, method, &mut out)
    }

    /// Writes class `idx` to an I/O sink. The text is written in many small
    /// pieces, so `out` should be buffered.
    pub fn write_class_io(&mut self, idx: ClassDefIdx, out: &mut dyn io::Write) -> Result<()> {
        let mut adapter = IoAdapter {
            inner: out,
            error: None,
        };
        match self.write_class(idx, &mut adapter) {
            Err(Error::Write) => Err(adapter.error.take().map_or(Error::Write, Error::from)),
            other => other,
        }
    }

    /// Class `idx` as one string.
    pub fn class_text(&mut self, idx: ClassDefIdx) -> Result<String> {
        let mut text = String::new();
        self.write_class(idx, &mut text)?;
        Ok(text)
    }

    /// The class definition of type `t` in this file: the last one, when the
    /// file defines the type more than once, as dexlib2 picks it.
    fn class_of_type(&mut self, t: TypeIdx) -> Option<ClassDefIdx> {
        let dex = self.dex;
        let map = self.classes.get_or_insert_with(|| {
            let mut map = HashMap::new();
            for (idx, def) in dex.class_defs().entries() {
                map.insert(def.class, idx);
            }
            map
        });
        map.get(&t).copied()
    }
}

/// Forwards text to an I/O sink and keeps the first I/O error, which
/// [`fmt::Write`] cannot carry.
struct IoAdapter<'w> {
    inner: &'w mut dyn io::Write,
    error: Option<io::Error>,
}

impl fmt::Write for IoAdapter<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.inner.write_all(s.as_bytes()).map_err(|e| {
            self.error = Some(e);
            fmt::Error
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_default_to_the_reference_settings() {
        let o = Options::default();
        assert!(o.sequential_labels && o.debug_info && o.accessor_comments && !o.offsets);
        let o = Options::new()
            .with_sequential_labels(false)
            .with_debug_info(false)
            .with_accessor_comments(false)
            .with_offsets(true);
        assert!(!o.sequential_labels && !o.debug_info && !o.accessor_comments && o.offsets);
    }
}
