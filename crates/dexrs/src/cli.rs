//! Command line parsing, by hand.
//!
//! [`parse`] turns the arguments after the program name into a [`Command`].
//! Options may come before or after the file, `--name value` and
//! `--name=value` are both accepted, and `--` ends the options. Anything
//! the parser does not understand is an [`Error::Usage`], which the binary
//! reports with the usage text and exit code 2.

use std::path::PathBuf;

use crate::commands::classset::{ClassSetOptions, release_letter};
use crate::commands::decompile::{DecompileArgs, FrameworkChoice};
use crate::commands::disasm::DisasmOptions;
use crate::commands::dump::{DumpOptions, Section};
use crate::commands::export::ExportArgs;
use crate::commands::info::InfoOptions;
use crate::jdkhelper::JdkChoice;
use crate::{Error, Result};
use dexrs_decompile::{OutputTarget, VerifyMode};

/// The top-level usage text.
pub const USAGE: &str = "\
usage: dexrs <command> [options] <file>

commands:
  info <file>    summary of a DEX file, DEX container or APK
  dump <file>    every table and item of a DEX file, readable
  disasm <file>  smali text of every class, or of one with --class
  classset <input>... -o <file>
                 framework class set from JARs, .jmod files and ct.sym
  decompile <file>
                 Java or Kotlin source of every class, or of one with --class
  export <file> -o <dir>
                 Java or Kotlin source of every class as files, with source maps
  plugins        the plugins compiled into this build, with their options
  help           this text

run `dexrs <command> --help` for the options of a command.";

/// The usage text of `info`.
pub const INFO_USAGE: &str = "\
usage: dexrs info [options] <file>

Prints what the artifact is, its SHA-256, and for every DEX file in it the
version, size, table counts, code statistics, checksum and verification
result. A problem with one DEX file is reported and the report goes on. The
exit code is 1 when the input cannot be read or a DEX file is invalid: it
cannot be opened, one of its items cannot be read, it fails verification, or
its checksum does not match.

options:
  --list             also list every entry of an archive, not only the DEX
                     files
  --ignore-checksum  accept a DEX file whose checksum does not match; the
                     mismatch is still reported
  -h, --help         this text";

/// The usage text of `dump`.
pub const DUMP_USAGE: &str = "\
usage: dexrs dump [options] <file>

Prints every table and item of every DEX file of the artifact: header, map
list, the id tables with resolved names, class definitions with class data,
static values, annotations, code with every instruction, switch and array
payloads, tries and handlers, debug info, call sites, method handles and
hidden-API flags. Items that cannot be read are marked with `!!` and make
the exit code 1, as does a DEX file that cannot be opened, fails
verification or has a checksum that does not match; the dump goes on past
each of them.

options:
  --class <name>      only this class, as a descriptor (Lcom/foo/Bar;) or a
                      dotted name (com.foo.Bar); without --section this
                      selects the class sections only
  --section <name>    only this section; may be repeated. One of: header,
                      map, strings, types, protos, fields, methods, classes,
                      code, debug, annotations, callsites, handles, hiddenapi
  --no-insns          leave out the instruction listings
  --entry <name>      only this DEX file of an archive or container, by name
                      (classes2.dex) or label (container.dex#1)
  --ignore-checksum   accept a DEX file whose checksum does not match; the
                      mismatch is still printed
  -h, --help          this text";

/// The usage text of `disasm`.
pub const DISASM_USAGE: &str = "\
usage: dexrs disasm [options] <file>

Disassembles every class of every DEX file of the artifact into smali, the
text `baksmali d --sequential-labels` writes, which `smali` assembles back.
The classes go to the output one after the other; with --class, exactly the
text of that class's .smali file. With -o, every class gets its own file
under the directory, named as baksmali names it, in a subdirectory per DEX
file when there are several. A DEX file that cannot be opened and a class
that cannot be disassembled are reported on a `!!` line and make the exit
code 1; the command goes on past each of them.

options:
  --class <name>          only this class, as a descriptor (Lcom/foo/Bar;)
                          or a dotted name (com.foo.Bar)
  -o, --output <dir>      write one .smali file per class under <dir>
  --address-labels        name labels by code address (:cond_1a) instead of
                          numbering them (:cond_0)
  --no-debug-info         leave out .line, .local, .param names and the
                          other debug directives
  --no-accessor-comments  leave out the comments on calls of synthetic
                          accessors
  --offsets               tag every instruction and payload line with its DEX
                          code-unit offset (# @0x<hex>)
  -h, --help              this text";

/// The usage text of `classset`.
pub const CLASSSET_USAGE: &str = "\
usage: dexrs classset [options] -o <file> <input>...

Builds a class set, the declarations file the decompiler reads for framework
knowledge, from the class files of its inputs: the .class entries of a JAR
(outside META-INF/), the .class entries under classes/ of a .jmod file, and
the .sig entries of one release of a JDK's lib/ct.sym. A class is read only
from the entry its name gives (p/A.class for p.A), as javac reads it. The set
keeps, per class, its descriptor, access flags, InnerClasses entry, member
classes, superclass, interfaces and generic signature, and per field and
method its declaration. Inputs are read in order: a class whose package an
earlier ct.sym or jmod input defines is left out, as a platform module hides
it; between JARs the class path merges, and the first class of a name wins.

An input that cannot be used, an entry that is not a readable class file and
a class the set cannot hold are each reported on a `!!` line; then nothing is
written and the exit code is 1. The file is replaced only by a whole set.

options:
  -o, --output <file>  the class set file to write (required)
  --release <N>        read the .sig entries of release N (17 for JDK 17) from
                       ct.sym, needed when an input is a ct.sym, and the
                       META-INF/versions/ entries of a multi-release JAR up
                       to release N, as javac --release N does (without it,
                       only the JAR's base entries)
  --label <text>       the label the set carries (default: the input file
                       names)
  --compress           write the set as one zlib stream, as the embedded
                       assets/framework/android-37.dxcs is stored
  -h, --help           this text";

/// The usage text of `decompile`.
pub const DECOMPILE_USAGE: &str = "\
usage: dexrs decompile [options] <file>

Decompiles the classes of the artifact's DEX files into Java (or Kotlin with
--target kotlin) and writes the
source to the output: the unit (a top-level class and everything printed
inside it) holding the class --class names, or every unit, each after a
`// <path>` line naming the file export would write. The DEX files form one
program joined to a framework class set; the whole program is planned (names,
units, throws) even for one class. A method that cannot be decompiled prints
at a fallback tier with its IR listing or smali in a comment and a body that
throws; the exit code is 1 only when the input cannot be read or --class
matches nothing.

options:
  --class <name>       only the unit of this class, as a descriptor
                       (Lcom/foo/Bar;) or a dotted binary name (com.foo.Bar)
  --framework <dxcs>   join this class set (raw or compressed) instead of the
                       embedded android-37 one
  --no-framework       join no class set
  --plugins <id,..>    enable these plugins (`dexrs plugins` lists them)
  -P <plugin>.<option>=<value>
                       set an option of an enabled plugin; may be repeated
  --rename-short       also rename classes, fields and methods whose names are
                       shorter than 3 or longer than 64 characters
  --keep-stage-irs <N> keep at most N cleaned IRs of the deobfuscation stage
                       in the plan (0, the default, keeps all)
  --jdk <path>         the JDK 17 or newer that runs string-decrypt's JVM
                       helper: its home directory or its java (default:
                       $JAVACHECK_JAVA_HOME/bin/java when that is set, else the
                       java on PATH; with the javac beside it)
  --no-jdk-helper      run string-decrypt without the JVM helper
  --no-tidy            leave out the readability passes (labeled blocks,
                       boolean values, negations, constant locals, ...): the
                       code as compiled, without them
  --target <lang>      java (the default) or kotlin: under kotlin, a unit whose
                       top-level class has Kotlin metadata prints as Kotlin
                       where it has a Kotlin form, every other one as Java
  --kotlin-lib <jar>   a class-path jar whose Kotlin metadata describes the
                       library classes the program calls; may be repeated
  --compose-plain      under --target kotlin, print every unit that declares or
                       calls a composable as Java instead of eliding Compose
  --verify <mode>      off, report or enforce: run the re-lowering verifier
                       (default: off for java, enforce for kotlin)
  -h, --help           this text";

/// The usage text of `export`.
pub const EXPORT_USAGE: &str = "\
usage: dexrs export [options] -o <dir> <file>

Decompiles every class of the artifact into Java (or Kotlin with --target kotlin)
and writes one .java/.kt file per unit under its package path, its source map beside it, and
report.json (tier distribution, fallback reasons, budgets hit, framework set,
timings) at the root. The files are the same whatever the thread count. Files
that cannot be written are reported on `!!` lines and make the exit code 1.

The list options read a file with one entry per line; blank lines and lines
starting with # are ignored. Methods are written as descriptors
(Lcom/foo/Bar;->name(I)V), classes as descriptors or dotted binary names.

options:
  -o, --output <dir>       the directory to write to (required)
  --framework <dxcs>       join this class set instead of the embedded one
  --no-framework           join no class set
  --threads <N>            worker threads (default: one per core)
  --force-fallback <file>  methods to print at the bytecode tier (reason
                           `forced`)
  --erase-class <file>     classes to print without generic signatures and
                           annotations
  --qualify-all <file>     units (by top-level class) whose types print fully
                           qualified
  --plugins <id,..>        enable these plugins (`dexrs plugins` lists them)
  -P <plugin>.<option>=<value>
                           set an option of an enabled plugin; may be repeated
  --rename-short           also rename classes, fields and methods whose names
                           are shorter than 3 or longer than 64 characters
  --keep-stage-irs <N>     keep at most N cleaned IRs of the deobfuscation
                           stage in the plan (0, the default, keeps all)
  --jdk <path>             the JDK 17 or newer that runs string-decrypt's JVM
                           helper: its home directory or its java (default:
                           $JAVACHECK_JAVA_HOME/bin/java when that is set,
                           else the java on PATH; with the javac beside it)
  --no-jdk-helper          run string-decrypt without the JVM helper
  --no-tidy                leave out the readability passes (labeled blocks,
                           boolean values, negations, constant locals, ...):
                           the code as compiled, without them
  --target <lang>          java (the default) or kotlin: under kotlin, a unit
                           whose top-level class has Kotlin metadata prints as
                           Kotlin (.kt, one file per source file) where it has
                           a Kotlin form, every other one as Java
  --kotlin-lib <jar>       a class-path jar whose Kotlin metadata describes the
                           library classes the program calls; may be repeated
  --compose-plain          under --target kotlin, print every unit that
                           declares or calls a composable as Java instead of
                           eliding Compose
  --verify <mode>          off, report or enforce: run the re-lowering verifier
                           (default: off for java, enforce for kotlin)
  --nav                    write nav.jsonl beside report.json with exact
                           identifier spans, id tables, tiers, renames and folds
  --progress <format>      write machine-readable progress lines to stderr
                           (only `json` is supported)
  --no-progress            disable the interactive terminal progress line on
                           stderr
  -h, --help               this text";

/// The usage text of `plugins`.
pub const PLUGINS_USAGE: &str = "\
usage: dexrs plugins

Lists the plugins compiled into this build, each with its version and its
options, and the plugins this build leaves out. `decompile` and `export` enable
plugins with --plugins <id,..> and set their options with
-P <plugin>.<option>=<value>; an unknown plugin or option, an option of a
plugin that is not enabled, a value of the wrong kind or out of range, and a
plugin this build leaves out are usage errors.

options:
  -h, --help  this text";

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Print the usage text and exit successfully.
    Help(&'static str),
    /// Print the version and exit successfully.
    Version,
    /// Run `info`.
    Info(InfoOptions),
    /// Run `dump`.
    Dump(DumpOptions),
    /// Run `disasm`.
    Disasm(DisasmOptions),
    /// Run `classset`.
    Classset(ClassSetOptions),
    /// Run `decompile`.
    Decompile(DecompileArgs),
    /// Run `export`.
    Export(ExportArgs),
    /// List the plugins of this build.
    Plugins,
}

/// Parses the arguments after the program name.
pub fn parse<I, S>(args: I) -> Result<Command>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let args: Vec<String> = args.into_iter().map(|a| a.as_ref().to_owned()).collect();
    let Some((first, rest)) = args.split_first() else {
        return Ok(Command::Help(USAGE));
    };
    match first.as_str() {
        "-h" | "--help" | "help" => Ok(Command::Help(USAGE)),
        "-V" | "--version" | "version" => Ok(Command::Version),
        "info" => parse_info(rest),
        "dump" => parse_dump(rest),
        "disasm" => parse_disasm(rest),
        "classset" => parse_classset(rest),
        "decompile" => parse_decompile(rest),
        "export" => parse_export(rest),
        "plugins" => parse_plugins(rest),
        other if other.starts_with('-') => Err(usage(format!("unknown option `{other}`"))),
        other => Err(usage(format!("unknown command `{other}`"))),
    }
}

fn usage(msg: impl Into<String>) -> Error {
    Error::Usage(msg.into())
}

/// Splits `--name=value` into its parts; other arguments have no value.
fn split_option(arg: &str) -> (&str, Option<&str>) {
    match arg.split_once('=') {
        Some((name, value)) if name.starts_with("--") => (name, Some(value)),
        _ => (arg, None),
    }
}

/// The value of an option: the part after `=`, else the next argument.
fn take_value<'x>(
    name: &str,
    inline: Option<&'x str>,
    rest: &mut impl Iterator<Item = &'x str>,
) -> Result<&'x str> {
    inline
        .or_else(|| rest.next())
        .ok_or_else(|| usage(format!("option `{name}` needs a value")))
}

/// Rejects `--flag=value` for a flag that takes no value.
fn no_value(name: &str, inline: Option<&str>) -> Result<()> {
    match inline {
        Some(_) => Err(usage(format!("option `{name}` takes no value"))),
        None => Ok(()),
    }
}

/// Records the one positional argument, the file.
fn set_path(path: &mut Option<PathBuf>, arg: &str) -> Result<()> {
    if path.is_some() {
        return Err(usage(format!("unexpected argument `{arg}`")));
    }
    *path = Some(PathBuf::from(arg));
    Ok(())
}

/// Whether `arg` is an option rather than a positional argument.
fn is_option(arg: &str) -> bool {
    arg.len() > 1 && arg.starts_with('-')
}

fn parse_info(args: &[String]) -> Result<Command> {
    let mut path = None;
    let mut list_entries = false;
    let mut ignore_checksum = false;
    let mut positional_only = false;
    for arg in args.iter().map(String::as_str) {
        if positional_only || !is_option(arg) {
            set_path(&mut path, arg)?;
            continue;
        }
        let (name, inline) = split_option(arg);
        match name {
            "--" => positional_only = true,
            "-h" | "--help" => return Ok(Command::Help(INFO_USAGE)),
            "--list" => {
                no_value(name, inline)?;
                list_entries = true;
            }
            "--ignore-checksum" => {
                no_value(name, inline)?;
                ignore_checksum = true;
            }
            _ => return Err(usage(format!("unknown option `{name}` for info"))),
        }
    }
    let path = path.ok_or_else(|| usage("info needs a file"))?;
    Ok(Command::Info(InfoOptions {
        path,
        list_entries,
        ignore_checksum,
    }))
}

fn parse_dump(args: &[String]) -> Result<Command> {
    let mut path = None;
    let mut class = None;
    let mut sections = Vec::new();
    let mut insns = true;
    let mut entry = None;
    let mut ignore_checksum = false;
    let mut positional_only = false;
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        if positional_only || !is_option(arg) {
            set_path(&mut path, arg)?;
            continue;
        }
        let (name, inline) = split_option(arg);
        match name {
            "--" => positional_only = true,
            "-h" | "--help" => return Ok(Command::Help(DUMP_USAGE)),
            "--class" => class = Some(take_value(name, inline, &mut rest)?.to_owned()),
            "--section" => {
                let section: Section = take_value(name, inline, &mut rest)?.parse()?;
                if !sections.contains(&section) {
                    sections.push(section);
                }
            }
            "--no-insns" => {
                no_value(name, inline)?;
                insns = false;
            }
            "--entry" => entry = Some(take_value(name, inline, &mut rest)?.to_owned()),
            "--ignore-checksum" => {
                no_value(name, inline)?;
                ignore_checksum = true;
            }
            _ => return Err(usage(format!("unknown option `{name}` for dump"))),
        }
    }
    let path = path.ok_or_else(|| usage("dump needs a file"))?;
    Ok(Command::Dump(DumpOptions {
        path,
        class,
        sections,
        insns,
        entry,
        ignore_checksum,
    }))
}

fn parse_disasm(args: &[String]) -> Result<Command> {
    let mut path = None;
    let mut options = DisasmOptions::new("");
    let mut positional_only = false;
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        if positional_only || !is_option(arg) {
            set_path(&mut path, arg)?;
            continue;
        }
        let (name, inline) = split_option(arg);
        match name {
            "--" => positional_only = true,
            "-h" | "--help" => return Ok(Command::Help(DISASM_USAGE)),
            "--class" => options.class = Some(take_value(name, inline, &mut rest)?.to_owned()),
            "-o" | "--output" => {
                options.out_dir = Some(PathBuf::from(take_value(name, inline, &mut rest)?));
            }
            "--address-labels" => {
                no_value(name, inline)?;
                options.sequential_labels = false;
            }
            "--no-debug-info" => {
                no_value(name, inline)?;
                options.debug_info = false;
            }
            "--no-accessor-comments" => {
                no_value(name, inline)?;
                options.accessor_comments = false;
            }
            "--offsets" => {
                no_value(name, inline)?;
                options.offsets = true;
            }
            _ => return Err(usage(format!("unknown option `{name}` for disasm"))),
        }
    }
    options.path = path.ok_or_else(|| usage("disasm needs a file"))?;
    Ok(Command::Disasm(options))
}

fn parse_decompile(args: &[String]) -> Result<Command> {
    let mut path = None;
    let mut options = DecompileArgs::new("");
    let mut framework_set = false;
    let mut plugins = PluginFlags::default();
    let mut positional_only = false;
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        if positional_only || !is_option(arg) {
            set_path(&mut path, arg)?;
            continue;
        }
        let (name, inline) = split_option(arg);
        match name {
            "--" => positional_only = true,
            "-h" | "--help" => return Ok(Command::Help(DECOMPILE_USAGE)),
            "--class" => options.class = Some(take_value(name, inline, &mut rest)?.to_owned()),
            "--framework" | "--no-framework" => {
                options.framework = framework_option(name, inline, &mut rest, &mut framework_set)?;
            }
            _ if plugins.take(name, inline, &mut rest)? => {}
            _ => return Err(usage(format!("unknown option `{name}` for decompile"))),
        }
    }
    options.path = path.ok_or_else(|| usage("decompile needs a file"))?;
    options.plugins = plugins.resolve()?;
    options.rename_short = plugins.rename_short;
    options.keep_stage_irs = plugins.keep_stage_irs;
    options.jdk = plugins.jdk();
    options.tidy = !plugins.no_tidy;
    options.target = plugins.target.unwrap_or_default();
    options.kotlin_libraries = plugins.kotlin_libraries;
    options.compose_plain = plugins.compose_plain;
    options.verify = plugins.verify;
    Ok(Command::Decompile(options))
}

/// The plugin flags `decompile` and `export` share (`docs/PLUGINS.md` §5, `docs/DECOMPILE.md`
/// §12), collected in any order and resolved once the command line is read.
#[derive(Default)]
struct PluginFlags {
    /// The ids `--plugins` names, `None` before the flag.
    enabled: Option<Vec<String>>,
    /// The `-P` settings, in order.
    settings: Vec<String>,
    /// `--rename-short`.
    rename_short: bool,
    /// `--keep-stage-irs`.
    keep_stage_irs: usize,
    /// `--jdk` or `--no-jdk-helper`, `None` before either.
    jdk: Option<JdkChoice>,
    /// `--no-tidy` (not a plugin flag, but shared by the same two commands).
    no_tidy: bool,
    /// `--target`, `None` before the flag.
    target: Option<OutputTarget>,
    /// `--kotlin-lib`, in order.
    kotlin_libraries: Vec<PathBuf>,
    /// `--compose-plain`.
    compose_plain: bool,
    /// `--verify`, `None` before the flag.
    verify: Option<VerifyMode>,
}

impl PluginFlags {
    /// Takes `name` when it is one of the shared flags, with its value; returns whether it
    /// was.
    fn take<'x>(
        &mut self,
        name: &str,
        inline: Option<&'x str>,
        rest: &mut impl Iterator<Item = &'x str>,
    ) -> Result<bool> {
        match name {
            "--plugins" => {
                let value = take_value(name, inline, rest)?;
                if self.enabled.is_some() {
                    return Err(usage("give --plugins once, with every plugin id"));
                }
                let ids: Vec<String> = value.split(',').map(str::to_owned).collect();
                if ids.iter().any(String::is_empty) {
                    return Err(usage(format!(
                        "`--plugins {value}`: a comma-separated list of plugin ids"
                    )));
                }
                self.enabled = Some(ids);
            }
            "-P" => self
                .settings
                .push(take_value(name, inline, rest)?.to_owned()),
            "--rename-short" => {
                no_value(name, inline)?;
                self.rename_short = true;
            }
            "--no-tidy" => {
                no_value(name, inline)?;
                self.no_tidy = true;
            }
            "--target" => {
                let v = take_value(name, inline, rest)?;
                let t = match v {
                    "java" => OutputTarget::Java,
                    "kotlin" => OutputTarget::Kotlin,
                    _ => {
                        return Err(usage(format!(
                            "--target needs `java` or `kotlin`, not `{v}`"
                        )));
                    }
                };
                if self.target.replace(t).is_some() {
                    return Err(usage("give --target once"));
                }
            }
            "--kotlin-lib" => {
                let v = take_value(name, inline, rest)?;
                if v.is_empty() {
                    return Err(usage("--kotlin-lib needs the path of a jar"));
                }
                self.kotlin_libraries.push(PathBuf::from(v));
            }
            "--compose-plain" => {
                no_value(name, inline)?;
                self.compose_plain = true;
            }
            "--verify" => {
                let v = take_value(name, inline, rest)?;
                let mode = VerifyMode::parse(v).ok_or_else(|| {
                    usage(format!(
                        "--verify needs `off`, `report` or `enforce`, not `{v}`"
                    ))
                })?;
                if self.verify.replace(mode).is_some() {
                    return Err(usage("give --verify once"));
                }
            }
            "--keep-stage-irs" => {
                let v = take_value(name, inline, rest)?;
                self.keep_stage_irs = v.parse().map_err(|_| {
                    usage(format!(
                        "--keep-stage-irs needs a number (0 keeps every IR), not `{v}`"
                    ))
                })?;
            }
            "--jdk" | "--no-jdk-helper" => {
                let choice = if name == "--jdk" {
                    let v = take_value(name, inline, rest)?;
                    if v.is_empty() {
                        return Err(usage("--jdk needs the path of a JDK"));
                    }
                    JdkChoice::Jdk(PathBuf::from(v))
                } else {
                    no_value(name, inline)?;
                    JdkChoice::Off
                };
                if self.jdk.is_some() {
                    return Err(usage("give one of --jdk and --no-jdk-helper, once"));
                }
                self.jdk = Some(choice);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The JDK choice the flags give: [`JdkChoice::Auto`] without either flag.
    fn jdk(&self) -> JdkChoice {
        self.jdk.clone().unwrap_or_default()
    }

    /// The plugin options the flags give.
    fn resolve(&self) -> Result<dexrs_plugin::PluginOptions> {
        crate::plugins::resolve(self.enabled.as_deref().unwrap_or_default(), &self.settings)
    }
}

/// `--framework <dxcs>` or `--no-framework`, at most one of them.
fn framework_option<'x>(
    name: &str,
    inline: Option<&'x str>,
    rest: &mut impl Iterator<Item = &'x str>,
    seen: &mut bool,
) -> Result<FrameworkChoice> {
    if std::mem::replace(seen, true) {
        return Err(usage("give --framework or --no-framework once"));
    }
    if name == "--no-framework" {
        no_value(name, inline)?;
        Ok(FrameworkChoice::None)
    } else {
        Ok(FrameworkChoice::File(PathBuf::from(take_value(
            name, inline, rest,
        )?)))
    }
}

fn parse_export(args: &[String]) -> Result<Command> {
    let mut path = None;
    let mut out_dir = None;
    let mut options = ExportArgs::new("", "");
    let mut framework_set = false;
    let mut plugins = PluginFlags::default();
    let mut positional_only = false;
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        if positional_only || !is_option(arg) {
            set_path(&mut path, arg)?;
            continue;
        }
        let (name, inline) = split_option(arg);
        match name {
            "--" => positional_only = true,
            "-h" | "--help" => return Ok(Command::Help(EXPORT_USAGE)),
            "-o" | "--output" => {
                out_dir = Some(PathBuf::from(take_value(name, inline, &mut rest)?));
            }
            "--framework" | "--no-framework" => {
                options.framework = framework_option(name, inline, &mut rest, &mut framework_set)?;
            }
            "--threads" => {
                let v = take_value(name, inline, &mut rest)?;
                options.threads = v
                    .parse()
                    .ok()
                    .filter(|&n: &usize| n > 0 && n <= 4096)
                    .ok_or_else(|| {
                        usage(format!(
                            "--threads needs a number from 1 to 4096, not `{v}`"
                        ))
                    })?;
            }
            "--force-fallback" => {
                options.force_fallback = Some(PathBuf::from(take_value(name, inline, &mut rest)?));
            }
            "--erase-class" => {
                options.erase_class = Some(PathBuf::from(take_value(name, inline, &mut rest)?));
            }
            "--qualify-all" => {
                options.qualify_all = Some(PathBuf::from(take_value(name, inline, &mut rest)?));
            }
            "--nav" => {
                no_value(name, inline)?;
                options.nav = true;
            }
            "--progress" => {
                let v = take_value(name, inline, &mut rest)?;
                if v != "json" {
                    return Err(usage(format!("--progress needs `json`, not `{v}`")));
                }
                if options.progress_json {
                    return Err(usage("give --progress once"));
                }
                options.progress_json = true;
            }
            "--no-progress" => {
                no_value(name, inline)?;
                options.no_progress = true;
            }
            _ if plugins.take(name, inline, &mut rest)? => {}
            _ => return Err(usage(format!("unknown option `{name}` for export"))),
        }
    }
    if options.progress_json && options.no_progress {
        return Err(usage("--no-progress cannot be combined with --progress"));
    }
    options.path = path.ok_or_else(|| usage("export needs a file"))?;
    options.out_dir = out_dir.ok_or_else(|| usage("export needs -o <dir>"))?;
    options.plugins = plugins.resolve()?;
    options.rename_short = plugins.rename_short;
    options.keep_stage_irs = plugins.keep_stage_irs;
    options.jdk = plugins.jdk();
    options.tidy = !plugins.no_tidy;
    options.target = plugins.target.unwrap_or_default();
    options.kotlin_libraries = plugins.kotlin_libraries;
    options.compose_plain = plugins.compose_plain;
    options.verify = plugins.verify;
    Ok(Command::Export(options))
}

fn parse_plugins(args: &[String]) -> Result<Command> {
    let Some(arg) = args.first().map(String::as_str) else {
        return Ok(Command::Plugins);
    };
    let (name, _) = split_option(arg);
    match name {
        "-h" | "--help" => Ok(Command::Help(PLUGINS_USAGE)),
        _ if is_option(arg) => Err(usage(format!("unknown option `{name}` for plugins"))),
        _ => Err(usage(format!("unexpected argument `{arg}`"))),
    }
}

fn parse_classset(args: &[String]) -> Result<Command> {
    let mut options = ClassSetOptions::new(Vec::<PathBuf>::new(), PathBuf::new());
    let mut output = None;
    let mut positional_only = false;
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        if positional_only || !is_option(arg) {
            options.inputs.push(PathBuf::from(arg));
            continue;
        }
        let (name, inline) = split_option(arg);
        match name {
            "--" => positional_only = true,
            "-h" | "--help" => return Ok(Command::Help(CLASSSET_USAGE)),
            "-o" | "--output" => {
                if output.is_some() {
                    return Err(usage(format!("option `{name}` given twice")));
                }
                output = Some(PathBuf::from(take_value(name, inline, &mut rest)?));
            }
            "--release" => {
                let value = take_value(name, inline, &mut rest)?;
                let release = value
                    .parse::<u32>()
                    .ok()
                    .filter(|&r| release_letter(r).is_some())
                    .ok_or_else(|| {
                        usage(format!(
                            "`--release {value}`: a release is a number from 0 to 35"
                        ))
                    })?;
                options.release = Some(release);
            }
            "--label" => options.label = Some(take_value(name, inline, &mut rest)?.to_owned()),
            "--compress" => {
                no_value(name, inline)?;
                options.compress = true;
            }
            _ => return Err(usage(format!("unknown option `{name}` for classset"))),
        }
    }
    if options.inputs.is_empty() {
        return Err(usage("classset needs an input: a JAR, jmod or ct.sym"));
    }
    options.output = output.ok_or_else(|| usage("classset needs an output file: -o <file>"))?;
    Ok(Command::Classset(options))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_ok(args: &[&str]) -> Command {
        parse(args).unwrap()
    }

    fn parse_err(args: &[&str]) -> String {
        match parse(args) {
            Err(Error::Usage(msg)) => msg,
            other => panic!("expected a usage error, got {other:?}"),
        }
    }

    #[test]
    fn help_and_version() {
        assert_eq!(parse_ok(&[]), Command::Help(USAGE));
        assert_eq!(parse_ok(&["help"]), Command::Help(USAGE));
        assert_eq!(parse_ok(&["--help"]), Command::Help(USAGE));
        assert_eq!(parse_ok(&["-h"]), Command::Help(USAGE));
        assert_eq!(parse_ok(&["--version"]), Command::Version);
        assert_eq!(parse_ok(&["info", "--help"]), Command::Help(INFO_USAGE));
        assert_eq!(
            parse_ok(&["dump", "-h", "x.dex"]),
            Command::Help(DUMP_USAGE)
        );
    }

    #[test]
    fn info_arguments() {
        assert_eq!(
            parse_ok(&["info", "a.apk"]),
            Command::Info(InfoOptions {
                path: PathBuf::from("a.apk"),
                list_entries: false,
                ignore_checksum: false,
            })
        );
        assert_eq!(
            parse_ok(&["info", "--list", "a.apk"]),
            Command::Info(InfoOptions {
                path: PathBuf::from("a.apk"),
                list_entries: true,
                ignore_checksum: false,
            })
        );
        assert_eq!(
            parse_ok(&["info", "a.apk", "--list", "--ignore-checksum"]),
            Command::Info(InfoOptions {
                path: PathBuf::from("a.apk"),
                list_entries: true,
                ignore_checksum: true,
            })
        );
        // `--` ends the options, so a file whose name starts with a dash works.
        assert_eq!(
            parse_ok(&["info", "--", "--odd.dex"]),
            Command::Info(InfoOptions::new("--odd.dex"))
        );
        // A lone dash is a file name, not an option.
        assert_eq!(
            parse_ok(&["info", "-"]),
            Command::Info(InfoOptions::new("-"))
        );
        assert_eq!(parse_err(&["info"]), "info needs a file");
        assert_eq!(parse_err(&["info", "a", "b"]), "unexpected argument `b`");
        assert_eq!(
            parse_err(&["info", "--list=1", "a"]),
            "option `--list` takes no value"
        );
        assert_eq!(
            parse_err(&["info", "--ignore-checksum=yes", "a"]),
            "option `--ignore-checksum` takes no value"
        );
        assert_eq!(
            parse_err(&["info", "--class", "x", "a"]),
            "unknown option `--class` for info"
        );
    }

    #[test]
    fn dump_arguments() {
        let base = DumpOptions::new("c.dex");
        assert_eq!(parse_ok(&["dump", "c.dex"]), Command::Dump(base.clone()));
        let full = parse_ok(&[
            "dump",
            "--class",
            "Lfoo/Bar;",
            "--section=code",
            "--section",
            "debug",
            "--section",
            "code",
            "--no-insns",
            "--entry=classes2.dex",
            "--ignore-checksum",
            "c.dex",
        ]);
        assert_eq!(
            full,
            Command::Dump(DumpOptions {
                path: PathBuf::from("c.dex"),
                class: Some("Lfoo/Bar;".to_owned()),
                sections: vec![Section::Code, Section::Debug],
                insns: false,
                entry: Some("classes2.dex".to_owned()),
                ignore_checksum: true,
            })
        );
        assert_eq!(parse_err(&["dump"]), "dump needs a file");
        assert_eq!(
            parse_err(&["dump", "c.dex", "--class"]),
            "option `--class` needs a value"
        );
        assert!(
            parse_err(&["dump", "--section", "nope", "c.dex"]).contains("unknown section `nope`")
        );
        assert_eq!(
            parse_err(&["dump", "--no-insns=0", "c.dex"]),
            "option `--no-insns` takes no value"
        );
        assert_eq!(
            parse_err(&["dump", "--bogus", "c.dex"]),
            "unknown option `--bogus` for dump"
        );
        assert_eq!(parse_err(&["frobnicate"]), "unknown command `frobnicate`");
        assert_eq!(parse_err(&["--bogus"]), "unknown option `--bogus`");
    }

    #[test]
    fn classset_arguments() {
        assert_eq!(
            parse_ok(&["classset", "a.jar", "-o", "out.dxcs"]),
            Command::Classset(ClassSetOptions::new(["a.jar"], "out.dxcs"))
        );
        let full = parse_ok(&[
            "classset",
            "--release=17",
            "ct.sym",
            "--output=s.dxcs",
            "--label",
            "platform",
            "android.jar",
            "--compress",
            "--",
            "-odd.jar",
        ]);
        assert_eq!(
            full,
            Command::Classset(ClassSetOptions {
                inputs: vec!["ct.sym".into(), "android.jar".into(), "-odd.jar".into()],
                output: "s.dxcs".into(),
                release: Some(17),
                label: Some("platform".into()),
                compress: true,
            })
        );
        assert_eq!(
            parse_ok(&["classset", "--help"]),
            Command::Help(CLASSSET_USAGE)
        );
        assert_eq!(
            parse_err(&["classset", "-o", "x"]),
            "classset needs an input: a JAR, jmod or ct.sym"
        );
        assert_eq!(
            parse_err(&["classset", "a.jar"]),
            "classset needs an output file: -o <file>"
        );
        assert_eq!(
            parse_err(&["classset", "a.jar", "-o"]),
            "option `-o` needs a value"
        );
        assert_eq!(
            parse_err(&["classset", "a.jar", "-o", "x", "--output", "y"]),
            "option `--output` given twice"
        );
        for bad in ["36", "-1", "x", ""] {
            assert_eq!(
                parse_err(&["classset", "a.jar", "-o", "x", &format!("--release={bad}")]),
                format!("`--release {bad}`: a release is a number from 0 to 35")
            );
        }
        assert_eq!(
            parse_err(&["classset", "a.jar", "-o", "x", "--compress=1"]),
            "option `--compress` takes no value"
        );
        assert_eq!(
            parse_err(&["classset", "a.jar", "-o", "x", "--class", "y"]),
            "unknown option `--class` for classset"
        );
    }

    #[test]
    fn plugin_flags_of_decompile_and_export() {
        // Without plugin flags: no plugin, no rename, every IR kept.
        let Command::Decompile(d) = parse_ok(&["decompile", "a.dex"]) else {
            panic!("decompile")
        };
        assert!(d.plugins.is_empty() && !d.rename_short && d.keep_stage_irs == 0);
        assert_eq!(d, DecompileArgs::new("a.dex"));
        let Command::Export(e) = parse_ok(&[
            "export",
            "a.dex",
            "-o",
            "out",
            "--rename-short",
            "--keep-stage-irs=1",
        ]) else {
            panic!("export")
        };
        assert!(e.rename_short && e.plugins.is_empty());
        assert_eq!(e.keep_stage_irs, 1);
        let Command::Decompile(d) = parse_ok(&["decompile", "--keep-stage-irs", "7", "a.dex"])
        else {
            panic!("decompile")
        };
        assert_eq!(d.keep_stage_irs, 7);
        for command in [
            &["decompile", "a.dex"][..],
            &["export", "a.dex", "-o", "out"],
        ] {
            let with = |extra: &[&'static str]| {
                let mut args = command.to_vec();
                args.extend_from_slice(extra);
                args
            };
            assert_eq!(
                parse_err(&with(&["--plugins", "nope"])),
                "unknown plugin `nope`"
            );
            assert_eq!(
                parse_err(&with(&["--plugins="])),
                "`--plugins `: a comma-separated list of plugin ids"
            );
            assert_eq!(
                parse_err(&with(&["--plugins", "a,,b"])),
                "`--plugins a,,b`: a comma-separated list of plugin ids"
            );
            assert_eq!(
                parse_err(&with(&["--plugins", "nope", "--plugins", "nope"])),
                "give --plugins once, with every plugin id"
            );
            assert_eq!(parse_err(&with(&["-P"])), "option `-P` needs a value");
            assert_eq!(
                parse_err(&with(&["-P", "x"])),
                "`-P x`: a setting is written <plugin>.<option>=<value>"
            );
            assert_eq!(
                parse_err(&with(&["-P", "nope.x=1"])),
                "unknown plugin `nope`"
            );
            assert_eq!(
                parse_err(&with(&["--rename-short=yes"])),
                "option `--rename-short` takes no value"
            );
            assert_eq!(
                parse_err(&with(&["--keep-stage-irs", "-1"])),
                "--keep-stage-irs needs a number (0 keeps every IR), not `-1`"
            );
            assert_eq!(parse_err(&with(&["--jdk"])), "option `--jdk` needs a value");
            assert_eq!(
                parse_err(&with(&["--jdk="])),
                "--jdk needs the path of a JDK"
            );
            assert_eq!(
                parse_err(&with(&["--no-jdk-helper=1"])),
                "option `--no-jdk-helper` takes no value"
            );
            for twice in [
                &["--jdk", "/a", "--jdk", "/b"][..],
                &["--jdk", "/a", "--no-jdk-helper"],
                &["--no-jdk-helper", "--no-jdk-helper"],
            ] {
                assert_eq!(
                    parse_err(&with(twice)),
                    "give one of --jdk and --no-jdk-helper, once"
                );
            }
        }
    }

    #[test]
    fn kotlin_flags_of_decompile_and_export() {
        // Java, no library, no plain Compose and the target's verifier default unless asked
        // (docs/KOTLIN.md §1.1, §2.1, §11 D5, D8).
        let Command::Decompile(d) = parse_ok(&["decompile", "a.dex"]) else {
            panic!("decompile")
        };
        assert_eq!(d.target, OutputTarget::Java);
        assert!(d.kotlin_libraries.is_empty() && !d.compose_plain && d.verify.is_none());
        let Command::Decompile(d) = parse_ok(&[
            "decompile",
            "--target",
            "kotlin",
            "--kotlin-lib",
            "a.jar",
            "--kotlin-lib=b.jar",
            "--compose-plain",
            "--verify=report",
            "a.dex",
        ]) else {
            panic!("decompile")
        };
        assert_eq!(d.target, OutputTarget::Kotlin);
        assert_eq!(
            d.kotlin_libraries,
            [PathBuf::from("a.jar"), PathBuf::from("b.jar")]
        );
        assert!(d.compose_plain);
        assert_eq!(d.verify, Some(VerifyMode::Report));
        let Command::Export(e) = parse_ok(&[
            "export",
            "-o",
            "out",
            "--verify",
            "enforce",
            "--target=java",
            "a.dex",
        ]) else {
            panic!("export")
        };
        assert_eq!(e.target, OutputTarget::Java);
        assert_eq!(e.verify, Some(VerifyMode::Enforce));
        let with = |extra: &[&'static str]| -> Vec<&'static str> {
            let mut v = vec!["export", "-o", "out"];
            v.extend_from_slice(extra);
            v.push("a.dex");
            v
        };
        assert_eq!(
            parse_err(&with(&["--target", "scala"])),
            "--target needs `java` or `kotlin`, not `scala`"
        );
        assert_eq!(
            parse_err(&with(&["--target", "java", "--target", "kotlin"])),
            "give --target once"
        );
        assert_eq!(
            parse_err(&with(&["--verify", "on"])),
            "--verify needs `off`, `report` or `enforce`, not `on`"
        );
        assert_eq!(
            parse_err(&with(&["--verify", "off", "--verify", "off"])),
            "give --verify once"
        );
        assert_eq!(
            parse_err(&with(&["--kotlin-lib="])),
            "--kotlin-lib needs the path of a jar"
        );
        assert_eq!(
            parse_err(&with(&["--compose-plain=1"])),
            "option `--compose-plain` takes no value"
        );
        for usage in [DECOMPILE_USAGE, EXPORT_USAGE] {
            for flag in ["--target", "--kotlin-lib", "--compose-plain", "--verify"] {
                assert!(usage.contains(flag), "{flag}");
            }
        }
    }

    #[test]
    fn no_tidy_flag_of_decompile_and_export() {
        // Tidy is on by default (docs/DECOMPILE.md §8.1); --no-tidy turns it off, in any
        // position, with or without plugins.
        let Command::Decompile(d) = parse_ok(&["decompile", "a.dex"]) else {
            panic!("decompile")
        };
        assert!(d.tidy);
        let Command::Decompile(d) = parse_ok(&["decompile", "--no-tidy", "a.dex"]) else {
            panic!("decompile")
        };
        assert!(!d.tidy);
        assert_eq!(
            d,
            DecompileArgs {
                tidy: false,
                ..DecompileArgs::new("a.dex")
            }
        );
        let Command::Export(e) = parse_ok(&[
            "export",
            "a.dex",
            "-o",
            "out",
            "--plugins",
            "string-decrypt",
            "--no-tidy",
        ]) else {
            panic!("export")
        };
        assert!(!e.tidy);
        let Command::Export(e) = parse_ok(&["export", "a.dex", "-o", "out"]) else {
            panic!("export")
        };
        assert!(e.tidy);
        for command in [
            &["decompile", "a.dex"][..],
            &["export", "a.dex", "-o", "out"],
        ] {
            let mut args = command.to_vec();
            args.push("--no-tidy=1");
            assert_eq!(parse_err(&args), "option `--no-tidy` takes no value");
        }
        assert!(DECOMPILE_USAGE.contains("--no-tidy"));
        assert!(EXPORT_USAGE.contains("--no-tidy"));
        assert!(!DISASM_USAGE.contains("--no-tidy"));
    }

    #[test]
    fn jdk_flags_of_decompile_and_export() {
        let Command::Decompile(d) = parse_ok(&["decompile", "a.dex"]) else {
            panic!("decompile")
        };
        assert_eq!(d.jdk, JdkChoice::Auto);
        let Command::Decompile(d) = parse_ok(&["decompile", "--jdk", "/opt/jdk-21", "a.dex"])
        else {
            panic!("decompile")
        };
        assert_eq!(d.jdk, JdkChoice::Jdk(PathBuf::from("/opt/jdk-21")));
        let Command::Export(e) = parse_ok(&[
            "export",
            "a.dex",
            "-o",
            "out",
            "--jdk=/usr/bin/java",
            "--plugins",
            "string-decrypt",
        ]) else {
            panic!("export")
        };
        assert_eq!(e.jdk, JdkChoice::Jdk(PathBuf::from("/usr/bin/java")));
        let Command::Export(e) = parse_ok(&["export", "a.dex", "-o", "out", "--no-jdk-helper"])
        else {
            panic!("export")
        };
        assert_eq!(e.jdk, JdkChoice::Off);
        for usage in [DECOMPILE_USAGE, EXPORT_USAGE] {
            assert!(usage.contains("--jdk <path>") && usage.contains("--no-jdk-helper"));
        }
    }

    #[cfg(all(feature = "smart-naming", feature = "string-decrypt"))]
    #[test]
    fn plugin_options_resolve_on_the_command_line() {
        let Command::Export(e) = parse_ok(&[
            "export",
            "-P",
            "string-decrypt.min-sdk=21",
            "a.apk",
            "--plugins=string-decrypt,smart-naming",
            "-o",
            "out",
            "-P",
            "smart-naming.number-duplicates=no",
        ]) else {
            panic!("export")
        };
        assert_eq!(
            e.plugins.enabled().collect::<Vec<_>>(),
            ["smart-naming", "string-decrypt"]
        );
        assert_eq!(e.plugins.int("string-decrypt", "min-sdk"), Some(21));
        assert_eq!(
            e.plugins.bool("smart-naming", "number-duplicates"),
            Some(false)
        );
        assert_eq!(
            e.plugins.str("string-decrypt", "cipher"),
            Some("AES/ECB/PKCS5Padding")
        );
        let err = |extra: &[&str]| {
            let mut args = vec!["decompile", "a.dex"];
            args.extend_from_slice(extra);
            parse_err(&args)
        };
        assert!(
            err(&["-P", "smart-naming.impl-naming=false"]).contains("which is not enabled"),
            "an option of a plugin that is not enabled"
        );
        assert_eq!(
            err(&["--plugins", "smart-naming", "-P", "smart-naming.nope=1"]),
            "plugin `smart-naming` has no option `nope`"
        );
        assert_eq!(
            err(&[
                "--plugins",
                "smart-naming",
                "-P",
                "smart-naming.impl-naming=2"
            ]),
            "`-P smart-naming.impl-naming=2`: the option takes a boolean (true or false)"
        );
        assert_eq!(
            err(&[
                "--plugins",
                "string-decrypt",
                "-P",
                "string-decrypt.min-sdk=0"
            ]),
            "`-P string-decrypt.min-sdk=0`: the option takes an integer from 1 to 1000"
        );
        assert_eq!(
            err(&[
                "--plugins",
                "string-decrypt",
                "-P",
                "string-decrypt.min-sdk=2",
                "-P",
                "string-decrypt.min-sdk=3"
            ]),
            "option `string-decrypt.min-sdk` set twice"
        );
    }

    #[test]
    fn plugins_command() {
        assert_eq!(parse_ok(&["plugins"]), Command::Plugins);
        assert_eq!(
            parse_ok(&["plugins", "--help"]),
            Command::Help(PLUGINS_USAGE)
        );
        assert_eq!(
            parse_err(&["plugins", "--all"]),
            "unknown option `--all` for plugins"
        );
        assert_eq!(parse_err(&["plugins", "x"]), "unexpected argument `x`");
    }

    #[test]
    fn every_section_name_parses() {
        for section in Section::ALL {
            let parsed = parse_ok(&["dump", "--section", section.name(), "c.dex"]);
            assert_eq!(
                parsed,
                Command::Dump(DumpOptions {
                    sections: vec![section],
                    ..DumpOptions::new("c.dex")
                })
            );
        }
    }

    #[test]
    fn n1_flags_of_export_and_disasm() {
        let Command::Export(e) = parse_ok(&["export", "-o", "out", "a.dex"]) else {
            panic!("export")
        };
        assert!(!e.nav);
        assert!(!e.progress_json);
        assert!(!e.no_progress);

        let Command::Export(e) = parse_ok(&["export", "--no-progress", "-o", "out", "a.dex"])
        else {
            panic!("export")
        };
        assert!(e.no_progress);
        assert!(!e.progress_json);
        assert_eq!(
            parse_err(&["export", "--no-progress=1", "-o", "out", "a.dex"]),
            "option `--no-progress` takes no value"
        );
        assert_eq!(
            parse_err(&[
                "export",
                "--progress=json",
                "--no-progress",
                "-o",
                "out",
                "a.dex"
            ]),
            "--no-progress cannot be combined with --progress"
        );

        let Command::Export(e) =
            parse_ok(&["export", "--nav", "--progress=json", "-o", "out", "a.dex"])
        else {
            panic!("export")
        };
        assert!(e.nav);
        assert!(e.progress_json);

        let Command::Export(e) = parse_ok(&["export", "--progress", "json", "-o", "out", "a.dex"])
        else {
            panic!("export")
        };
        assert!(!e.nav);
        assert!(e.progress_json);

        assert_eq!(
            parse_err(&["export", "--nav=1", "-o", "out", "a.dex"]),
            "option `--nav` takes no value"
        );
        assert_eq!(
            parse_err(&["export", "--progress=xml", "-o", "out", "a.dex"]),
            "--progress needs `json`, not `xml`"
        );
        assert_eq!(
            parse_err(&[
                "export",
                "--progress=json",
                "--progress=json",
                "-o",
                "out",
                "a.dex"
            ]),
            "give --progress once"
        );

        let Command::Disasm(d) = parse_ok(&["disasm", "a.dex"]) else {
            panic!("disasm")
        };
        assert!(!d.offsets);
        let Command::Disasm(d) = parse_ok(&["disasm", "--offsets", "a.dex"]) else {
            panic!("disasm")
        };
        assert!(d.offsets);
        assert_eq!(
            parse_err(&["disasm", "--offsets=1", "a.dex"]),
            "option `--offsets` takes no value"
        );

        assert!(EXPORT_USAGE.contains("--nav"));
        assert!(EXPORT_USAGE.contains("--progress"));
        assert!(EXPORT_USAGE.contains("--no-progress"));
        assert!(DISASM_USAGE.contains("--offsets"));
    }
}
