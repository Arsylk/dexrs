//! `dexrs dump`: a complete, readable dump of every DEX file of an artifact.
//!
//! The dump is organised in sections (see [`Section`]): the header, the map
//! list, the id tables with every index resolved to a name, the class
//! definitions with their class data, static values, annotations and
//! hidden-API flags, the code of every method with every instruction,
//! expanded switch and array payloads, tries and handlers, the debug info as
//! positions and locals tables, the call sites and the method handles. For
//! an archive or a version 041 container every logical DEX file is dumped
//! as its own entry.
//!
//! The dump is best effort: an item that cannot be read is reported in
//! place on a line starting with `!!`, the dump continues with the next
//! item, and the command ends with [`Error::Incomplete`] so the exit code
//! says so. An index that cannot be resolved is printed as a marker such as
//! `<string@0004?>` and keeps the raw index visible. Under the banner of
//! every DEX file come its checksum and the result of [`Dex::verify`]; a
//! file that cannot be opened, fails verification or has a checksum that
//! does not match is a [`Fault`] of the summary, and the dump goes on with
//! the next file. [`DumpSummary::first_error`] is the error the command
//! fails with.

mod classes;
mod code;
mod tables;

use std::fmt;
use std::io::{self, Write};
use std::path::PathBuf;
use std::str::FromStr;

use dexrs_container::{Artifact, DexEntry};
use dexrs_format::{CodeUnit, Dex, LocalVarTable, mutf8};

use crate::commands::render::{Names, Safe};
use crate::{Error, Fault, FaultKind, Result};

/// One part of the dump, selected with `--section`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    /// The `header_item`.
    Header,
    /// The `map_list`.
    Map,
    /// `string_ids` with every string.
    Strings,
    /// `type_ids` with every descriptor.
    Types,
    /// `proto_ids`.
    Protos,
    /// `field_ids`.
    Fields,
    /// `method_ids`.
    Methods,
    /// `class_defs` with class data and static values.
    Classes,
    /// Every method's code: instructions, payloads, tries and handlers.
    Code,
    /// Every method's debug info: parameter names, positions and locals.
    Debug,
    /// Every class's annotations directory with every annotation.
    Annotations,
    /// `call_site_ids` with every call site.
    CallSites,
    /// `method_handles`.
    Handles,
    /// The `hiddenapi_class_data_item` and every class's flags.
    HiddenApi,
}

impl Section {
    /// Every section, in the order the usage text lists them.
    ///
    /// The dump prints the tables in this order, then the header of the
    /// hidden-API data, then every class with the per-class sections
    /// ([`is_per_class`](Self::is_per_class)) printed together under it,
    /// then the call sites and the method handles.
    pub const ALL: [Self; 14] = [
        Self::Header,
        Self::Map,
        Self::Strings,
        Self::Types,
        Self::Protos,
        Self::Fields,
        Self::Methods,
        Self::Classes,
        Self::Code,
        Self::Debug,
        Self::Annotations,
        Self::CallSites,
        Self::Handles,
        Self::HiddenApi,
    ];

    /// The name `--section` takes.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Header => "header",
            Self::Map => "map",
            Self::Strings => "strings",
            Self::Types => "types",
            Self::Protos => "protos",
            Self::Fields => "fields",
            Self::Methods => "methods",
            Self::Classes => "classes",
            Self::Code => "code",
            Self::Debug => "debug",
            Self::Annotations => "annotations",
            Self::CallSites => "callsites",
            Self::Handles => "handles",
            Self::HiddenApi => "hiddenapi",
        }
    }

    /// Whether the section is printed per class, so that `--class` applies
    /// to it.
    #[must_use]
    pub const fn is_per_class(self) -> bool {
        matches!(
            self,
            Self::Classes | Self::Code | Self::Debug | Self::Annotations | Self::HiddenApi
        )
    }
}

impl fmt::Display for Section {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Section {
    type Err = Error;

    /// Parses a section name; a few spellings with underscores or dashes
    /// are accepted too.
    fn from_str(s: &str) -> Result<Self> {
        Ok(match s {
            "header" => Self::Header,
            "map" => Self::Map,
            "strings" => Self::Strings,
            "types" => Self::Types,
            "protos" => Self::Protos,
            "fields" => Self::Fields,
            "methods" => Self::Methods,
            "classes" => Self::Classes,
            "code" => Self::Code,
            "debug" => Self::Debug,
            "annotations" => Self::Annotations,
            "callsites" | "call_sites" | "call-sites" => Self::CallSites,
            "handles" | "method_handles" | "method-handles" => Self::Handles,
            "hiddenapi" | "hidden_api" | "hidden-api" => Self::HiddenApi,
            other => {
                return Err(Error::Usage(format!(
                    "unknown section `{other}`; expected one of header, map, strings, types, \
                     protos, fields, methods, classes, code, debug, annotations, callsites, \
                     handles, hiddenapi"
                )));
            }
        })
    }
}

/// Options of `dexrs dump`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DumpOptions {
    /// The artifact: a DEX file, a DEX container or a ZIP archive.
    pub path: PathBuf,
    /// Only the class with this descriptor (`Lcom/foo/Bar;`) or dotted name
    /// (`com.foo.Bar`). Without `sections`, selects the per-class sections.
    pub class: Option<String>,
    /// The sections to print; empty for all of them.
    pub sections: Vec<Section>,
    /// Whether to print the instruction listings.
    pub insns: bool,
    /// Only the DEX file with this name (`classes2.dex`) or label
    /// (`container.dex#1`).
    pub entry: Option<String>,
    /// Accept a DEX file whose header checksum does not match its bytes:
    /// the mismatch is still printed, but it is not a fault.
    pub ignore_checksum: bool,
}

impl DumpOptions {
    /// Options for `path` with everything else at its default: every
    /// section, every class, every entry, with instructions.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            class: None,
            sections: Vec::new(),
            insns: true,
            entry: None,
            ignore_checksum: false,
        }
    }
}

/// What `dump` printed and found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DumpSummary {
    /// DEX files dumped, those that could not be opened included.
    pub entries: usize,
    /// DEX files that could not be opened or failed verification.
    pub invalid: usize,
    /// DEX files whose header checksum does not match their bytes, whether
    /// or not [`DumpOptions::ignore_checksum`] accepts them.
    pub bad_checksums: usize,
    /// Classes printed.
    pub classes: u64,
    /// Methods whose code item was read.
    pub methods_with_code: u64,
    /// Instructions printed, payloads not counted.
    pub insns: u64,
    /// Items that could not be read (marked `!!` in the output), a DEX file
    /// that could not be opened included.
    pub errors: u64,
    /// The descriptor `--class` asked for, when the dump walked the classes
    /// and none of them had it.
    pub class_not_found: Option<String>,
    /// Everything wrong with the DEX files, in load order: for each file,
    /// that it could not be opened or failed verification, then a checksum
    /// mismatch (unless [`DumpOptions::ignore_checksum`] is set).
    pub faults: Vec<Fault>,
}

impl DumpSummary {
    /// The error the command fails with: that `--class` matched no class,
    /// else the first fault, else that items could not be read
    /// ([`Error::Incomplete`]). `None` when the dump is complete and every
    /// DEX file passed.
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
        (self.errors > 0).then_some(Error::Incomplete {
            errors: self.errors,
        })
    }
}

/// What the dump of one DEX file printed.
#[derive(Debug, Clone, Copy, Default)]
struct Counts {
    classes: u64,
    methods_with_code: u64,
    insns: u64,
    errors: u64,
}

/// Normalizes a `--class` argument to a descriptor: `com.foo.Bar` becomes
/// `Lcom/foo/Bar;`, a descriptor is kept as it is.
#[must_use]
pub fn class_descriptor(name: &str) -> String {
    if (name.starts_with('L') && name.ends_with(';')) || name.starts_with('[') {
        name.to_owned()
    } else {
        format!("L{};", name.replace('.', "/"))
    }
}

/// The sections to print, as flags.
#[derive(Debug, Clone, Copy, Default)]
struct Selection {
    header: bool,
    map: bool,
    strings: bool,
    types: bool,
    protos: bool,
    fields: bool,
    methods: bool,
    classes: bool,
    code: bool,
    debug: bool,
    annotations: bool,
    call_sites: bool,
    handles: bool,
    hiddenapi: bool,
}

impl Selection {
    fn new(options: &DumpOptions) -> Self {
        let mut sel = Self::default();
        if options.sections.is_empty() {
            for section in Section::ALL {
                if options.class.is_none() || section.is_per_class() {
                    sel.set(section);
                }
            }
        } else {
            for &section in &options.sections {
                sel.set(section);
            }
        }
        sel
    }

    fn set(&mut self, section: Section) {
        match section {
            Section::Header => self.header = true,
            Section::Map => self.map = true,
            Section::Strings => self.strings = true,
            Section::Types => self.types = true,
            Section::Protos => self.protos = true,
            Section::Fields => self.fields = true,
            Section::Methods => self.methods = true,
            Section::Classes => self.classes = true,
            Section::Code => self.code = true,
            Section::Debug => self.debug = true,
            Section::Annotations => self.annotations = true,
            Section::CallSites => self.call_sites = true,
            Section::Handles => self.handles = true,
            Section::HiddenApi => self.hiddenapi = true,
        }
    }

    /// Whether any section is printed per class.
    const fn per_class(self) -> bool {
        self.classes || self.code || self.debug || self.annotations || self.hiddenapi
    }
}

/// The state of dumping one DEX file.
struct Dumper<'w, 'd, 'a> {
    dex: &'d Dex<'a>,
    names: Names<'d, 'a>,
    out: &'w mut dyn Write,
    sel: Selection,
    insns: bool,
    /// The MUTF-8 descriptor of the one class to print, if filtering.
    filter: Option<&'w [u8]>,
    /// The same descriptor as the user gave it, for the output.
    descriptor: Option<&'w str>,
    /// The checksum of the file's bytes, computed once.
    checksum: u32,
    /// Reused across methods, so locals cost no allocation per method.
    locals: LocalVarTable,
    /// The payloads the instructions of the current method refer to, as
    /// `(payload, instruction)` sorted by payload; reused across methods.
    payload_refs: Vec<(CodeUnit, CodeUnit)>,
    counts: Counts,
    class_found: bool,
}

impl Dumper<'_, '_, '_> {
    /// Reports an item that could not be read, on its own `!!` line.
    fn report(&mut self, indent: &str, what: &str, error: &dyn fmt::Display) -> io::Result<()> {
        self.counts.errors += 1;
        writeln!(self.out, "{indent}!! {what}: {}", Safe(error))
    }

    /// Dumps every selected section.
    fn run(&mut self) -> io::Result<()> {
        if self.sel.header {
            self.header()?;
        }
        if self.sel.map {
            self.map()?;
        }
        if self.sel.strings {
            self.strings()?;
        }
        if self.sel.types {
            self.types()?;
        }
        if self.sel.protos {
            self.protos()?;
        }
        if self.sel.fields {
            self.fields()?;
        }
        if self.sel.methods {
            self.methods()?;
        }
        if self.sel.hiddenapi {
            self.hiddenapi_section()?;
        }
        if self.sel.per_class() {
            self.classes()?;
        }
        if self.sel.call_sites {
            self.call_sites()?;
        }
        if self.sel.handles {
            self.method_handles()?;
        }
        Ok(())
    }
}

/// Runs `dump`, writing the text to `out`.
///
/// Fails when the artifact cannot be opened, its DEX files cannot be
/// listed, `--entry` matches none of them, or the text cannot be written.
/// Everything else is reported in place and the dump goes on: a DEX file
/// that cannot be opened, fails verification or has a checksum that does
/// not match is a [`Fault`] of the summary, an item that cannot be read is
/// counted in [`DumpSummary::errors`], and [`DumpSummary::first_error`]
/// says whether the command succeeded.
pub fn dump(options: &DumpOptions, out: &mut dyn Write) -> Result<DumpSummary> {
    let artifact = Artifact::open(&options.path)?;
    let entries = artifact.dex_entries()?;
    let selected: Vec<&DexEntry<'_>> = match &options.entry {
        Some(name) => entries
            .iter()
            .filter(|e| e.to_string() == *name || e.name() == name)
            .collect(),
        None => entries.iter().collect(),
    };
    if selected.is_empty() {
        if let Some(entry) = &options.entry {
            return Err(Error::EntryNotFound {
                entry: entry.clone(),
            });
        }
        writeln!(out, "{}: no DEX files", Safe(artifact.path().display()))?;
    }
    let descriptor = options.class.as_deref().map(class_descriptor);
    // Descriptors in the file are MUTF-8, which differs from UTF-8 for NUL
    // and for characters outside the Basic Multilingual Plane.
    let filter = descriptor.as_deref().map(mutf8::encode);
    let sel = Selection::new(options);
    let mut summary = DumpSummary::default();
    let mut class_found = false;
    for entry in selected {
        summary.entries += 1;
        let label = entry.to_string();
        let dex = match entry.open() {
            Ok(dex) => dex,
            Err(dexrs_container::Error::Format { source, .. }) => {
                writeln!(
                    out,
                    "==== {} (#{}): cannot be opened ====",
                    Safe(&label),
                    entry.index()
                )?;
                writeln!(out, "!! open: {}", Safe(&source))?;
                summary.invalid += 1;
                summary.errors += 1;
                summary.faults.push(Fault {
                    entry: label,
                    kind: FaultKind::Unopened(source),
                });
                continue;
            }
            Err(other) => return Err(other.into()),
        };
        writeln!(
            out,
            "==== {} (#{}): version {}, {} bytes ====",
            Safe(&label),
            entry.index(),
            dex.version(),
            entry.range().len()
        )?;
        let stored = dex.header().checksum;
        let computed = dex.compute_checksum();
        if stored == computed {
            writeln!(out, "checksum: ok")?;
        } else {
            summary.bad_checksums += 1;
            writeln!(
                out,
                "checksum: MISMATCH: header {stored:#010x}, computed {computed:#010x}{}",
                if options.ignore_checksum {
                    " (ignored)"
                } else {
                    ""
                }
            )?;
        }
        match dex.verify() {
            Ok(_) => writeln!(out, "verify: ok")?,
            Err(e) => {
                writeln!(out, "verify: FAILED: {}", Safe(&e))?;
                summary.invalid += 1;
                summary.faults.push(Fault {
                    entry: label.clone(),
                    kind: FaultKind::Invalid(e),
                });
            }
        }
        if stored != computed && !options.ignore_checksum {
            summary.faults.push(Fault {
                entry: label.clone(),
                kind: FaultKind::Checksum { stored, computed },
            });
        }
        let mut dumper = Dumper {
            dex: &dex,
            names: Names::new(&dex),
            out,
            sel,
            insns: options.insns,
            filter: filter.as_deref(),
            descriptor: descriptor.as_deref(),
            checksum: computed,
            locals: LocalVarTable::new(),
            payload_refs: Vec::new(),
            counts: Counts::default(),
            class_found: false,
        };
        dumper.run()?;
        class_found |= dumper.class_found;
        summary.classes += dumper.counts.classes;
        summary.methods_with_code += dumper.counts.methods_with_code;
        summary.insns += dumper.counts.insns;
        summary.errors += dumper.counts.errors;
    }
    // The filter is checked only where it applies: `--section strings`
    // with `--class` prints the string table and walks no class.
    if let Some(class) = descriptor {
        if sel.per_class() && !class_found {
            summary.class_not_found = Some(class);
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_names_normalize_to_descriptors() {
        assert_eq!(class_descriptor("com.foo.Bar"), "Lcom/foo/Bar;");
        assert_eq!(class_descriptor("Lcom/foo/Bar;"), "Lcom/foo/Bar;");
        assert_eq!(class_descriptor("Bar"), "LBar;");
        assert_eq!(class_descriptor("Outer$Inner"), "LOuter$Inner;");
        assert_eq!(class_descriptor("[Lfoo;"), "[Lfoo;");
    }

    #[test]
    fn sections_parse_and_print() {
        for section in Section::ALL {
            assert_eq!(section.name().parse::<Section>().unwrap(), section);
            assert_eq!(section.to_string(), section.name());
        }
        assert_eq!("call_sites".parse::<Section>().unwrap(), Section::CallSites);
        assert_eq!("hidden-api".parse::<Section>().unwrap(), Section::HiddenApi);
        assert_eq!(
            "method_handles".parse::<Section>().unwrap(),
            Section::Handles
        );
        assert!(matches!("nope".parse::<Section>(), Err(Error::Usage(_))));
        assert!(Section::Code.is_per_class());
        assert!(!Section::Strings.is_per_class());
    }

    #[test]
    fn selection_follows_the_options() {
        let all = Selection::new(&DumpOptions::new("x"));
        assert!(all.header && all.map && all.strings && all.classes && all.code && all.handles);
        let filtered = Selection::new(&DumpOptions {
            class: Some("La;".into()),
            ..DumpOptions::new("x")
        });
        assert!(!filtered.header && !filtered.strings && !filtered.handles);
        assert!(filtered.classes && filtered.code && filtered.debug && filtered.annotations);
        assert!(filtered.hiddenapi && filtered.per_class());
        let explicit = Selection::new(&DumpOptions {
            class: Some("La;".into()),
            sections: vec![Section::Strings, Section::Map],
            ..DumpOptions::new("x")
        });
        assert!(explicit.strings && explicit.map);
        assert!(!explicit.classes && !explicit.per_class());
    }
}
