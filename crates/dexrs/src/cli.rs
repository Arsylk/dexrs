//! Command line parsing, by hand.
//!
//! [`parse`] turns the arguments after the program name into a [`Command`].
//! Options may come before or after the file, `--name value` and
//! `--name=value` are both accepted, and `--` ends the options. Anything
//! the parser does not understand is an [`Error::Usage`], which the binary
//! reports with the usage text and exit code 2.

use std::net::SocketAddr;
use std::path::PathBuf;

use crate::commands::classset::{ClassSetOptions, release_letter};
use crate::commands::decompile::{DecompileArgs, FrameworkChoice};
use crate::commands::disasm::DisasmOptions;
use crate::commands::dump::{DumpOptions, Section};
use crate::commands::eval::{
    DEFAULT_DEPTH, DEFAULT_FUEL, DEFAULT_TRACE_LIMIT, EvalArgs, MAX_CAPTURE_CALL_PATTERNS,
    MAX_DEPTH, MAX_HTTP_MOCKS, normalize_class_descriptor, parse_caller_spec,
    parse_capture_call_spec, parse_device_preset, parse_http_mock_spec, parse_overlay_path,
    parse_setup_call_spec, parse_trace_limit, parse_wire_spec, unescape_java_unicode,
    validate_cli_arg,
};
use crate::commands::export::ExportArgs;
use crate::commands::info::InfoOptions;
use crate::commands::unpack::{DEFAULT_UNPACK_FUEL, UnpackArgs, UnpackEntry};
use crate::commands::vm_config::{
    INLINE_PROBE_METHOD, ParsedMock, expand_presets, load_scenario_config, parse_mock_or_wildcard,
    parse_vfs_spec, wrap_inline_java,
};
use crate::jdkhelper::JdkChoice;
use crate::{Error, Result};
use dexrs_decompile::{OutputTarget, StrippedKotlinMode, VerifyMode};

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
  eval <file> --method <ref>
                 evaluate a DEX method in the fuel-bounded sandbox
  unpack <apk> -o <dir>
                 unpack stage-2 DEX/JAR/VFS payloads from a packed APK
  vm classes [--filter <pat>] [--json]
                 list VM classes and methods registered in ClassRegistry
  plugins        the plugins compiled into this build, with their options
  lsp [options]  LSP 3.17 language server (stdio or --connect)
  mcp [options]  MCP 2025-03-26 server (stdio, --http, or --connect)
  serve [options]
                 shared multi-project daemon (Unix sockets and/or HTTP)
  help           this text

defaults:
  Per-command default arguments are loaded from ~/.config/dexrs/default.toml
  ($XDG_CONFIG_HOME/dexrs/default.toml, or $DEXRS_CONFIG). Pass --no-defaults
  or set DEXRS_NO_DEFAULTS=1 to ignore defaults.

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
  --kotlin-stripped[=off|auto|all]
                       under --target kotlin, recover Kotlin classes whose
                       @kotlin.Metadata was stripped (bare flag = auto;
                       default: off)
  --verify <mode>      off, report or enforce: run the re-lowering verifier
                       (default: off for java, enforce for kotlin)
  --resolve-resources  annotate matching Android resource IDs from resources.arsc
                       as inline `/* R.<type>.<name> */` comments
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
  --kotlin-stripped[=off|auto|all]
                           under --target kotlin, recover Kotlin classes whose
                           @kotlin.Metadata was stripped (bare flag = auto;
                           default: off)
  --verify <mode>          off, report or enforce: run the re-lowering verifier
                           (default: off for java, enforce for kotlin)
  --resolve-resources      annotate matching Android resource IDs from resources.arsc
                           as inline `/* R.<type>.<name> */` comments
  --nav                    write nav.jsonl beside report.json with exact
                           identifier spans, id tables, tiers, renames and folds
  --progress <format>      write machine-readable progress lines to stderr
                           (only `json` is supported)
  --no-progress            disable the interactive terminal progress line on
                           stderr
  -h, --help               this text";

/// The usage text of `eval`.
pub const EVAL_USAGE: &str = "\
usage: dexrs eval [options] <file> --method <Lcls;->name(desc)ret>
   or: dexrs eval [options] <file> --class <name> --name <method> [--sig <proto>]
   or: dexrs eval [options] <file> --java '<snippet>'
   or: dexrs eval [options] <file> --script <solve.js>
   or: dexrs eval --config <scenario.toml> [overrides...]

Evaluates a DEX method, inline Java probe, or unified single-file JS session
in the fuel-bounded interactive sandbox (`docs/VM.md` §2-§3), with lazy per-run
mutable statics, full `try/catch` unwinding, read-only APK assets/resources
context, composable `--preset` bundles, user mocks (exact, dotted, or wildcard
`pkg.**=noop`), VFS seeding/whiteouts, synthetic caller frames, Protocol v2
stateful JVM helper calls, and two-process `--runidbg` ARM64 co-emulation
sharing a unified `tmpfs` VFS.

Method/class/descriptor options (`--method`, `--class`, `--name`, `--sig`,
`--mock`, `--wire`) accept Java-style `\\uXXXX` Unicode escapes (including
UTF-16 surrogate pairs) for non-ASCII/obfuscated names. `.java` overlays may
`import dexrs.Vm;` (`callStatic`/`callVirtual`/`callDirect`/`newInstance`/
`getStatic`/`setStatic`/`getField`/`setField`) to invoke obfuscated target
APK methods and fields from pure ASCII Java.

options:
  --method <ref>           full DEX method ref (`La/b;->foo(I)Ljava/lang/String;`;
                           supports `\\uXXXX` Unicode escapes)
  --class <name>           target class descriptor (`La/b;`) or dotted name (`a.b`)
  --name <method>          target method name (requires `--class`; supports `\\uXXXX`)
  --sig <proto>            method prototype descriptor (e.g. `(I)Ljava/lang/String;`)
  --java <snippet>         compile & run an inline Java probe (`__DexrsProbe.run(Context ctx)`
                           with `import dexrs.Vm;`)
  --script <file.js>       run a unified single-file JS session controlling shared `tmpfs`
                           VFS (`vfs`), Java/DEX (`dex`), and ARM64 native (`native`/`emu`)
                           in two isolated processes (implies `--runidbg`)
  --config <scenario.toml> load declarative TOML scenario (CLI flags override file values)
  --preset <name>          apply a composable environment preset (repeatable: `clean-device`,
                           `root-clean`, `telemetry-noop`, `net-offline`, `all-permissions`,
                           `dexguard`)
  --arg <val>              argument value in declaration order (repeatable): bare
                           literal (`true`, `false`, `null`, `\"...\"`, `<int>`), typed
                           prefix (`null`, `z:`, `b:`, `s:`, `c:`, `i:`, `j:`, `f:`, `d:`,
                           `str:`, `bytes:hex:`, `bytes:b64:`, `file:<path>`, `text:<path>`,
                           `ints:`, `longs:`, `shorts:`, `chars:`, `chars:codes:`,
                           `booleans:`, `floats:`, `doubles:`, `strings:`), live sandbox
                           context (`context:`, `ctx:`), or 0-arg instance
                           (`new:<Lpkg/Cls;>`, `new:<pkg.Cls>`)
  --mock <spec>            stub a method/static field (`Lcls;->m(I)I=42`, dotted
                           `pkg.Cls.m(I)I=42`) or wildcard noop (`io.sentry.**=noop`;
                           repeatable; supports `\\uXXXX` escapes)
  --vfs <path>=<val>       seed or hide a VFS path (`@<host_file>`, `missing`, or UTF-8
                           text; repeatable; shared with `runidbg` when `--runidbg` is set)
  --pkg <name>             override Android package name (`Context.getPackageName()` and
                           `/data/data/<pkg>` -> `/data/user/0/<pkg>` canonicalization)
  --overlay <path>         join a non-mutating `.dex` or `.java` overlay in memory
                           without modifying the target APK/DEX (repeatable; `.java`
                           overlays may `import dexrs.Vm;`)
  --wire <target>=<repl>   redirect method calls (`Ltarget;->m(D)R=Lprobe/K;->impl(D)R`;
                           repeatable; supports `\\uXXXX` escapes)
  --capture-call <pat>     tap matching method calls' args & return values into
                           `captured_events` (repeatable; supports `\\uXXXX` escapes)
  --mock-http <spec>       canned offline HTTP response for `HttpURLConnection`
                           (`[url_prefix=]body`, `[url_prefix=]b64:...`, or
                           `[url_prefix=]status:body`; repeatable)
  --no-silent-logging      disable default silent `android.util.Log` and `System.out`/`err`
                           stubs (strict mode)
  --fuel <N>               fuel budget (default: 500000; no upper limit)
  --depth <N>              maximum call-stack depth (default: 16, max: 64)
  --trace                  record and print the call trace (default limit: 8192); with
                           `--runidbg` also prints each libc, JNI and system call of native
                           code to standard error as it happens
  --trace-limit <N|0|none|unlimited>
                           max call-trace entries (`0`, `none`, or `unlimited` = unlimited,
                           bounded only by `--fuel`; implies `--trace`)
  --trace-program-only     record only program/overlay DEX calls, skipping JDK/framework
                           before consuming `--trace-limit` (implies `--trace`)
  --trace-include <pat>    substring include filter on DEX method descriptor or dotted
                           class name applied before `--trace-limit` (repeatable; implies `--trace`);
                           `libfoo.so`, `lib*.so` or `[anon]` (unpacked code) selects the
                           libraries whose native calls are printed
  --trace-exclude <pat>    substring exclude filter (wins over `--trace-include`;
                           repeatable; implies `--trace`)
  --json                   emit JSON matching `EvalResponse`
  --jdk <path>             JDK 17+ home or java executable for stateful JVM calls
  --no-jdk-helper          run without the JVM helper
  --min-sdk <N>            API-availability floor (1..=1000) for VM/JVM helper API gating;
                           does NOT change `Build.VERSION.SDK_INT` (controlled by `--device`
                           or `--mock Landroid/os/Build$VERSION;->SDK_INT:I=<N>`)
  --caller <cls:method[:line]>
                           synthetic caller frame for `getStackTrace()` inspection
  --device <preset>        emulated Android device profile (`pixel8pro` [API 34],
                           `pixel5` [API 33], `s24ultra` [API 34], `xiaomi14` [API 34];
                           sets `Build.VERSION.SDK_INT` and system properties; default: `pixel8pro`)
  --runidbg                co-emulate `System.loadLibrary` and `ACC_NATIVE` methods via
                           `runidbg-cli` with bidirectional JNI callbacks and a unified
                           shared `tmpfs` VFS
  --runidbg-path <path>    explicit path to `runidbg-cli` binary (implies `--runidbg`)
  --setup-call <ref>       run a setup method (`Lcls;->init()V`) in the same stateful
                           session before `--method` (repeatable; supports `\\uXXXX`)
  --dump-artifacts <dir>   write captured VFS files and dynamically loaded DEX/JAR
                           artifacts into <dir> using flat sanitized filenames (mode 0700)
  --ignore-checksum        accept a DEX file whose checksum does not match
  --no-stage2              do not re-run with captured stage-2 DEX payloads loaded when
                           the run stops on a class only they define (default: re-run,
                           up to 4 rounds; the classes stay visible only through their
                           dynamic ClassLoader)
  -h, --help               this text";

/// The usage text of `unpack`.
pub const UNPACK_USAGE: &str = "\
usage: dexrs unpack [options] <apk> -o <dir>
   or: dexrs unpack --config <scenario.toml> [overrides...]

Automatically discovers the APK's custom `Application` subclass (or
`appComponentFactory`) from `AndroidManifest.xml`, instantiates it inside the
fuel-bounded sandbox without needing `javac`/`d8`, runs
`attachBaseContext(Landroid/content/Context;)V` (and optionally `onCreate()V`),
atomically dumps all recovered stage-2 DEX/JAR/VFS payloads into `<dir>`, and
writes `<dir>/unpack-report.json` with DEX class/method counts, SHA-256 digests,
captured C2/exec events, and `missing_env` hints.

When `--script <file.js>` is supplied, the unified JS session runs with shared
`tmpfs` VFS + Java (`dex`) + ARM64 native (`native`/`emu`) hooks; if the script
only registers hooks without calling `dex.unpack()`, the unpack lifecycle runs
automatically while all Java and native hooks remain live.

options:
  -o, --output <dir>       output directory for recovered payloads and
                           `unpack-report.json` (required)
  --script <file.js>       run a unified JS hook/session script alongside unpacking
                           (auto-runs unpack after hook setup if `dex.unpack()` is
                           not called explicitly; implies `--runidbg`)
  --config <scenario.toml> load declarative TOML scenario (CLI flags override file values)
  --preset <name>          apply a composable environment preset (repeatable: `clean-device`,
                           `root-clean`, `telemetry-noop`, `net-offline`, `all-permissions`,
                           `dexguard`)
  --app-class <Lpkg/App;>  override the discovered `Application` class
                           (accepts `Lpkg/App;` or dotted `pkg.App`)
  --entry <mode>           which lifecycle entry beyond the `Application` to drive:
                           `auto` (default: only when no DEX was recovered, the first
                           launcher Activity, then provider, then service),
                           `application`, `activity`, `provider`, `service` or `all`
                           (ignored with `--script`)
  --run-on-create          also invoke `onCreate()V` in the same stateful session
                           after `attachBaseContext(Context)`
  --fuel <N>               fuel budget per lifecycle call (default: 1000000000;
                           no upper limit)
  --depth <N>              maximum call-stack depth (default and most: 64)
  --jdk <path>             JDK 17+ home or java executable for stateful JVM calls
  --no-jdk-helper          run without the JVM helper
  --min-sdk <N>            API-availability floor (1..=1000) for VM/JVM helper API gating;
                           does NOT change `Build.VERSION.SDK_INT` (use `--device` or `--mock`)
  --device <preset>        emulated Android device profile (`pixel8pro` [API 34],
                           `pixel5` [API 33], `s24ultra` [API 34], `xiaomi14` [API 34];
                           sets `Build.VERSION.SDK_INT` and system properties; default: `pixel8pro`)
  --runidbg                co-emulate `System.loadLibrary` and `ACC_NATIVE` methods via
                           `runidbg-cli` with bidirectional JNI callbacks and a unified
                           shared `tmpfs` VFS; every libc, JNI and system call of native
                           code is kept in `<dir>/native-calls.log` and shown live on a
                           terminal (scenario keys `trace`, `trace_include`, `trace_exclude`
                           with library names such as `libfoo.so`)
  --runidbg-path <path>    explicit path to `runidbg-cli` binary (implies `--runidbg`)
  --mock <spec>            stub a method/static field (`Lcls;->m(I)I=42`, dotted
                           `pkg.Cls.m(I)I=42`) or wildcard noop (`io.sentry.**=noop`;
                           repeatable)
  --vfs <path>=<val>       seed or hide a VFS path (`@<host_file>`, `missing`, or UTF-8
                           text; repeatable; shared with `runidbg`)
  --pkg <name>             override Android package name (`Context.getPackageName()` and
                           `/data/data/<pkg>` -> `/data/user/0/<pkg>` canonicalization)
  --wire <target>=<repl>   redirect method calls (`Ltarget;->m(D)R=Lprobe/K;->impl(D)R`;
                           repeatable)
  --overlay <path>         join a non-mutating `.dex` or `.java` overlay in memory
                           (repeatable)
  --capture-call <pat>     tap matching method calls' args & return values into
                           `captured_events` (repeatable)
  --mock-http <spec>       canned offline HTTP response for `HttpURLConnection`
                           (`[url_prefix=]body`, `[url_prefix=]b64:...`, or
                           `[url_prefix=]status:body`; repeatable)
  --no-silent-logging      disable default silent `android.util.Log` and `System.out`/`err`
                           stubs (strict mode)
  --ignore-checksum        accept a DEX file whose checksum does not match
  --json                   emit JSON unpack report to standard output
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

/// The usage text of `lsp`.
pub const LSP_USAGE: &str = "\
usage: dexrs lsp [options]

Runs the Language Server Protocol 3.17 server over standard input/output
(`Content-Length`-framed JSON-RPC 2.0), or proxies transparently to a running
`dexrs serve` instance with --connect <socket> (a transparent byte proxy that
exits 0 on socket EOF). All diagnostics and helper messages go to standard
error.

options:
  --input <apk|dex|dir>   artifact or unpacked APK directory to open at
                          startup (or paired binary when --export is given)
  --export <dir>          existing `dexrs export` directory to attach at
                          startup
  --export-all            eagerly export every class into the cache src/ dir
                          in the background on open (for filesystem browsing
                          and editor picker previews)
  --target <lang>         java (the default) or kotlin
  --plugins <id,..>       enable these plugins (`dexrs plugins` lists them)
  -P <plugin>.<option>=<value>
                          set an option of an enabled plugin; may be repeated
  --verify <mode>         off, report or enforce (default: off for java,
                          enforce for kotlin)
  --no-tidy               leave out the readability passes
  --rename-short          also rename classes, fields and methods whose names
                          are shorter than 3 or longer than 64 characters
  --compose-plain         under --target kotlin, print composable units as Java
  --kotlin-lib <jar>      class-path jar with Kotlin metadata; may be repeated
  --project-file <path>   explicit `.dexrs-project.json` sidecar file path
  --cache-dir <dir>       override the persistent cache root directory
  --jdk <path>            JDK 17+ home or java executable for string-decrypt's
                          JVM helper
  --no-jdk-helper         run string-decrypt without the JVM helper
  --connect <socket>      transparent byte proxy from stdio to a running
                          `dexrs serve` LSP socket (exits 0 on socket EOF;
                          cannot be combined with --input/--export/--target/
                          --plugins; open projects via RPC/initializationOptions)
  -h, --help              this text";

/// The usage text of `mcp`.
pub const MCP_USAGE: &str = "\
usage: dexrs mcp [options]

Runs the Model Context Protocol 2025-03-26 server over newline-delimited
JSON-RPC 2.0 on standard input/output, over Loopback Streamable HTTP with
--http <addr>, or proxied to a running `dexrs serve` instance with
--connect <socket>. All diagnostics and helper messages go to standard error.

options:
  --input <apk|dex|dir>   artifact, unpacked APK directory, or export directory
                          to open at startup
  --target <lang>         java (the default) or kotlin
  --plugins <id,..>       enable these plugins (`dexrs plugins` lists them)
  -P <plugin>.<option>=<value>
                          set an option of an enabled plugin; may be repeated
  --verify <mode>         off, report or enforce (default: off for java,
                          enforce for kotlin)
  --no-tidy               leave out the readability passes
  --rename-short          also rename classes, fields and methods whose names
                          are shorter than 3 or longer than 64 characters
  --compose-plain         under --target kotlin, print composable units as Java
  --kotlin-lib <jar>      class-path jar with Kotlin metadata; may be repeated
  --project-file <path>   explicit `.dexrs-project.json` sidecar file path
  --cache-dir <dir>       override the persistent cache root directory
  --jdk <path>            JDK 17+ home or java executable for string-decrypt's
                          JVM helper
  --no-jdk-helper         run string-decrypt without the JVM helper
  --http <addr>           serve Streamable HTTP on <ip:port> instead of stdio
  --allow-remote          allow --http on a non-loopback address (requires
                          --auth-token)
  --auth-token <token>    require `Authorization: Bearer <token>` on HTTP
  --connect <socket>      proxy stdio to a running `dexrs serve` MCP socket
                          (cannot be combined with --input/--target/--plugins/
                          --http; open projects via the `open_project` tool)
  -h, --help              this text";

/// The usage text of `serve`.
pub const SERVE_USAGE: &str = "\
usage: dexrs serve [options]

Runs the shared multi-project daemon hosting one ProjectManager across
separate LSP Unix socket, MCP Unix socket, and/or MCP Streamable HTTP
listeners. If no listener flag is given on Unix, listens on default `lsp.sock`
and `mcp.sock` under `$XDG_RUNTIME_DIR/dexrs/` (or `<cache_dir>/run/`). Passing
only `--http` starts HTTP alone; pass `--lsp-socket` explicitly to combine both.
Unix socket parent directories must be mode 0700 (not world-writable `/tmp`).
Projects are opened dynamically by connected LSP/MCP clients.

options:
  --lsp-socket <path>     Unix domain socket path for LSP 3.17 clients
  --mcp-socket <path>     Unix domain socket path for MCP 2025-03-26 clients
  --http <addr>           Streamable HTTP MCP 2025-03-26 listener (<ip:port>)
  --allow-remote          allow --http on a non-loopback address (requires
                          --auth-token)
  --auth-token <token>    require `Authorization: Bearer <token>` on HTTP
  --cache-dir <dir>       override the persistent cache root directory
  --jdk <path>            JDK 17+ home or java executable for string-decrypt's
                          JVM helper
  --no-jdk-helper         run string-decrypt without the JVM helper
  --max-projects <N>      maximum resident in-memory projects before LRU
                          eviction (default: 4)
  -h, --help              this text";

/// Command-line options for `dexrs lsp` (`docs/DAEMON.md` §4.1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LspCliOptions {
    /// `--input <apk|dex|dir>`: artifact or unpacked APK directory to open at startup
    /// (or paired binary when `--export` is also supplied).
    pub input: Option<PathBuf>,
    /// `--export <dir>`: existing `dexrs export` directory to attach at startup.
    pub export: Option<PathBuf>,
    /// `--export-all`: eagerly export all classes into the project's cache `src/` directory in
    /// the background as soon as a project opens.
    pub export_all: bool,
    /// `--target java|kotlin`: output language target.
    pub target: OutputTarget,
    /// `--plugins <id,..>`: enabled plugin identifiers.
    pub plugins: Vec<String>,
    /// `-P <plugin>.<option>=<value>`: plugin option key-value pairs.
    pub plugin_options: Vec<(String, String)>,
    /// `--verify off|report|enforce`: optional explicit verifier mode.
    pub verify: Option<VerifyMode>,
    /// `--no-tidy`: disable readability tidy passes.
    pub no_tidy: bool,
    /// `--rename-short`: also rename short and long obfuscated identifiers.
    pub rename_short: bool,
    /// `--compose-plain`: print composable units as Java under `--target kotlin`.
    pub compose_plain: bool,
    /// `--kotlin-lib <jar>`: additional Kotlin library classpath JARs.
    pub kotlin_libraries: Vec<PathBuf>,
    /// `--project-file <path>`: explicit `.dexrs-project.json` sidecar path.
    pub project_file: Option<PathBuf>,
    /// `--cache-dir <dir>`: override persistent disk cache root.
    pub cache_dir: Option<PathBuf>,
    /// `--jdk <path>` or `--no-jdk-helper`: JVM helper selection for `string-decrypt`.
    pub jdk: JdkChoice,
    /// `--connect <socket>`: proxy stdio transparently to a running `dexrs serve` LSP socket.
    pub connect: Option<PathBuf>,
}

/// Command-line options for `dexrs mcp` (`docs/DAEMON.md` §5.1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpCliOptions {
    /// `--input <apk|dex|dir>`: artifact, unpacked directory, or export directory to open at startup.
    pub input: Option<PathBuf>,
    /// `--target java|kotlin`: output language target.
    pub target: OutputTarget,
    /// `--plugins <id,..>`: enabled plugin identifiers.
    pub plugins: Vec<String>,
    /// `-P <plugin>.<option>=<value>`: plugin option key-value pairs.
    pub plugin_options: Vec<(String, String)>,
    /// `--verify off|report|enforce`: optional explicit verifier mode.
    pub verify: Option<VerifyMode>,
    /// `--no-tidy`: disable readability tidy passes.
    pub no_tidy: bool,
    /// `--rename-short`: also rename short and long obfuscated identifiers.
    pub rename_short: bool,
    /// `--compose-plain`: print composable units as Java under `--target kotlin`.
    pub compose_plain: bool,
    /// `--kotlin-lib <jar>`: additional Kotlin library classpath JARs.
    pub kotlin_libraries: Vec<PathBuf>,
    /// `--project-file <path>`: explicit `.dexrs-project.json` sidecar path.
    pub project_file: Option<PathBuf>,
    /// `--cache-dir <dir>`: override persistent disk cache root.
    pub cache_dir: Option<PathBuf>,
    /// `--jdk <path>` or `--no-jdk-helper`: JVM helper selection for `string-decrypt`.
    pub jdk: JdkChoice,
    /// `--http <addr>`: serve Streamable HTTP MCP `2025-03-26` on `<addr>` instead of stdio.
    pub http: Option<SocketAddr>,
    /// `--allow-remote`: allow `--http` to bind a non-loopback address (requires `--auth-token`).
    pub allow_remote: bool,
    /// `--auth-token <token>`: require `Authorization: Bearer <token>` on HTTP requests.
    pub auth_token: Option<String>,
    /// `--connect <socket>`: proxy stdio transparently to a running `dexrs serve` MCP socket.
    pub connect: Option<PathBuf>,
}

/// Command-line options for `dexrs serve` (`docs/DAEMON.md` §6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServeCliOptions {
    /// `--lsp-socket <path>`: Unix domain socket path for LSP 3.17 clients.
    pub lsp_socket: Option<PathBuf>,
    /// `--mcp-socket <path>`: Unix domain socket path for MCP `2025-03-26` NDJSON clients.
    pub mcp_socket: Option<PathBuf>,
    /// `--http <addr>`: Streamable HTTP MCP `2025-03-26` listener address.
    pub http: Option<SocketAddr>,
    /// `--allow-remote`: allow `--http` to bind a non-loopback address (requires `--auth-token`).
    pub allow_remote: bool,
    /// `--auth-token <token>`: require `Authorization: Bearer <token>` on HTTP requests.
    pub auth_token: Option<String>,
    /// `--cache-dir <dir>`: override persistent disk cache root.
    pub cache_dir: Option<PathBuf>,
    /// `--jdk <path>` or `--no-jdk-helper`: JVM helper selection for `string-decrypt`.
    pub jdk: JdkChoice,
    /// `--max-projects <N>`: maximum resident in-memory project actors before LRU eviction.
    pub max_projects: Option<usize>,
}

/// What the command line asks for.
#[allow(clippy::large_enum_variant)]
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
    /// Run `eval`.
    Eval(EvalArgs),
    /// Run `unpack`.
    Unpack(UnpackArgs),
    /// Run `vm classes`.
    VmClasses {
        /// Optional case-insensitive substring filter.
        filter: Option<String>,
        /// Include all `jdk::table` pure-Rust and helper-backed classes in addition to
        /// `ClassRegistry` (`--all`).
        all: bool,
        /// Emit machine-readable JSON instead of human text (`--json`).
        json: bool,
    },
    /// List the plugins of this build.
    Plugins,
    /// Run the LSP 3.17 server (`dexrs lsp`).
    Lsp(LspCliOptions),
    /// Run the MCP `2025-03-26` server (`dexrs mcp`).
    Mcp(McpCliOptions),
    /// Run the shared multi-project daemon (`dexrs serve`).
    Serve(ServeCliOptions),
}

/// Parses the arguments after the program name.
pub fn parse<I, S>(args: I) -> Result<Command>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let args: Vec<String> = args.into_iter().map(|a| a.as_ref().to_owned()).collect();
    let slice = if args.first().map(String::as_str) == Some("--no-defaults") {
        args.get(1..).unwrap_or_default()
    } else {
        args.as_slice()
    };
    let Some((first, rest)) = slice.split_first() else {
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
        "eval" => parse_eval(rest),
        "unpack" => parse_unpack(rest),
        "vm" => parse_vm(rest),
        "plugins" => parse_plugins(rest),
        "lsp" => parse_lsp(rest),
        "mcp" => parse_mcp(rest),
        "serve" => parse_serve(rest),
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
            "--resolve-resources" => {
                no_value(name, inline)?;
                options.resolve_resources = true;
            }
            _ if plugins.take(name, inline, &mut rest, true)? => {}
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
    options.kotlin_stripped = plugins.kotlin_stripped.unwrap_or_default();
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
    /// `--kotlin-stripped[=off|auto|all]`, `None` before the flag.
    kotlin_stripped: Option<StrippedKotlinMode>,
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
        allow_keep_stage_irs: bool,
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
            "--kotlin-stripped" if allow_keep_stage_irs => {
                let mode = match inline {
                    None => StrippedKotlinMode::Auto,
                    Some(v) => StrippedKotlinMode::parse(v).ok_or_else(|| {
                        usage(format!(
                            "--kotlin-stripped needs `off`, `auto` or `all`, not `{v}`"
                        ))
                    })?,
                };
                if self.kotlin_stripped.replace(mode).is_some() {
                    return Err(usage("give --kotlin-stripped once"));
                }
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
            "--keep-stage-irs" if allow_keep_stage_irs => {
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

    /// Returns the first set local-engine flag name, if any.
    fn first_set_flag(&self) -> Option<&'static str> {
        if self.target.is_some() {
            Some("--target")
        } else if self.enabled.is_some() {
            Some("--plugins")
        } else if !self.settings.is_empty() {
            Some("-P")
        } else if self.verify.is_some() {
            Some("--verify")
        } else if self.no_tidy {
            Some("--no-tidy")
        } else if self.rename_short {
            Some("--rename-short")
        } else if self.compose_plain {
            Some("--compose-plain")
        } else if self.kotlin_stripped.is_some() {
            Some("--kotlin-stripped")
        } else if !self.kotlin_libraries.is_empty() {
            Some("--kotlin-lib")
        } else {
            match self.jdk {
                Some(JdkChoice::Jdk(_)) => Some("--jdk"),
                Some(JdkChoice::Off) => Some("--no-jdk-helper"),
                Some(JdkChoice::Auto) | None => None,
            }
        }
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
            "--resolve-resources" => {
                no_value(name, inline)?;
                options.resolve_resources = true;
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
            _ if plugins.take(name, inline, &mut rest, true)? => {}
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
    options.kotlin_stripped = plugins.kotlin_stripped.unwrap_or_default();
    options.verify = plugins.verify;
    Ok(Command::Export(options))
}

fn parse_eval(args: &[String]) -> Result<Command> {
    let mut path = None;
    let mut method: Option<String> = None;
    let mut class: Option<String> = None;
    let mut method_name: Option<String> = None;
    let mut sig: Option<String> = None;
    let mut raw_args: Vec<String> = Vec::new();
    let mut mocks = Vec::new();
    let mut wildcard_mocks: Vec<String> = Vec::new();
    let mut vfs_seeds: Vec<(String, Option<Vec<u8>>)> = Vec::new();
    let mut package_override: Option<String> = None;
    let mut presets: Vec<String> = Vec::new();
    let mut inline_java: Option<String> = None;
    let mut script_path: Option<PathBuf> = None;
    let mut config_path: Option<PathBuf> = None;
    let mut wires = Vec::new();
    let mut overlays = Vec::new();
    let mut silent_logging = true;
    let mut fuel: Option<u64> = None;
    let mut depth: Option<usize> = None;
    let mut trace = false;
    let mut trace_limit: Option<Option<usize>> = None;
    let mut trace_program_only = false;
    let mut trace_include: Vec<String> = Vec::new();
    let mut trace_exclude: Vec<String> = Vec::new();
    let mut json = false;
    let mut jdk: Option<JdkChoice> = None;
    let mut min_sdk: Option<u32> = None;
    let mut caller = None;
    let mut device: Option<String> = None;
    let mut use_runidbg = false;
    let mut runidbg_path: Option<PathBuf> = None;
    let mut setup_calls = Vec::new();
    let mut capture_calls = Vec::new();
    let mut http_mocks = Vec::new();
    let mut dump_artifacts: Option<PathBuf> = None;
    let mut ignore_checksum = false;
    let mut load_stage2 = true;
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
            "-h" | "--help" => return Ok(Command::Help(EVAL_USAGE)),
            "--method" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.is_empty() {
                    return Err(usage("--method needs a non-empty DEX method reference"));
                }
                let decoded = unescape_java_unicode(v).map_err(usage)?;
                if method.replace(decoded).is_some() {
                    return Err(usage("give `--method` once"));
                }
            }
            "--class" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.is_empty() {
                    return Err(usage("--class needs a non-empty class name"));
                }
                let decoded = unescape_java_unicode(v).map_err(usage)?;
                if class.replace(decoded).is_some() {
                    return Err(usage("give `--class` once"));
                }
            }
            "--name" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.is_empty() {
                    return Err(usage("--name needs a non-empty method name"));
                }
                let decoded = unescape_java_unicode(v).map_err(usage)?;
                if method_name.replace(decoded).is_some() {
                    return Err(usage("give `--name` once"));
                }
            }
            "--sig" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.is_empty() {
                    return Err(usage("--sig needs a non-empty method descriptor"));
                }
                let decoded = unescape_java_unicode(v).map_err(usage)?;
                if sig.replace(decoded).is_some() {
                    return Err(usage("give `--sig` once"));
                }
            }
            "--arg" => {
                let v = take_value(name, inline, &mut rest)?;
                validate_cli_arg(v)?;
                raw_args.push(v.to_owned());
            }
            "--mock" => {
                let v = take_value(name, inline, &mut rest)?;
                match parse_mock_or_wildcard(v)? {
                    ParsedMock::Member(m) => mocks.push(m),
                    ParsedMock::Wildcard(w) => wildcard_mocks.push(w),
                }
            }
            "--preset" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.trim().is_empty() {
                    return Err(usage("--preset needs a non-empty preset name"));
                }
                presets.push(v.to_owned());
            }
            "--vfs" => {
                let v = take_value(name, inline, &mut rest)?;
                vfs_seeds.push(parse_vfs_spec(v, None)?);
            }
            "--pkg" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.trim().is_empty() {
                    return Err(usage("--pkg needs a non-empty package name"));
                }
                if package_override.replace(v.trim().to_owned()).is_some() {
                    return Err(usage("give `--pkg` once"));
                }
            }
            "--java" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.trim().is_empty() {
                    return Err(usage("--java needs a non-empty Java snippet"));
                }
                if inline_java.replace(v.to_owned()).is_some() {
                    return Err(usage("give `--java` once"));
                }
            }
            "--script" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.is_empty() {
                    return Err(usage("--script needs a JS session file path"));
                }
                if script_path.replace(PathBuf::from(v)).is_some() {
                    return Err(usage("give `--script` once"));
                }
            }
            "--config" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.is_empty() {
                    return Err(usage("--config needs a TOML scenario file path"));
                }
                if config_path.replace(PathBuf::from(v)).is_some() {
                    return Err(usage("give `--config` once"));
                }
            }
            "--overlay" => {
                let v = take_value(name, inline, &mut rest)?;
                overlays.push(parse_overlay_path(v)?);
            }
            "--wire" => {
                let v = take_value(name, inline, &mut rest)?;
                wires.push(parse_wire_spec(v)?);
            }
            "--no-silent-logging" => {
                no_value(name, inline)?;
                silent_logging = false;
            }
            "--fuel" => {
                let v = take_value(name, inline, &mut rest)?;
                let n: u64 =
                    v.parse().ok().filter(|&n| n > 0).ok_or_else(|| {
                        usage(format!("--fuel needs a positive integer, not `{v}`"))
                    })?;
                if fuel.replace(n).is_some() {
                    return Err(usage("give `--fuel` once"));
                }
            }
            "--depth" => {
                let v = take_value(name, inline, &mut rest)?;
                let n: usize =
                    v.parse().ok().filter(|&n| n > 0).ok_or_else(|| {
                        usage(format!("--depth needs a positive integer, not `{v}`"))
                    })?;
                if depth.replace(n.min(MAX_DEPTH)).is_some() {
                    return Err(usage("give `--depth` once"));
                }
            }
            "--trace" => {
                no_value(name, inline)?;
                trace = true;
            }
            "--trace-limit" => {
                let v = take_value(name, inline, &mut rest)?;
                let parsed = parse_trace_limit(v)?;
                if trace_limit.replace(parsed).is_some() {
                    return Err(usage("give `--trace-limit` once"));
                }
                trace = true;
            }
            "--trace-program-only" => {
                no_value(name, inline)?;
                trace_program_only = true;
                trace = true;
            }
            "--trace-include" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.trim().is_empty() {
                    return Err(usage("--trace-include needs a non-empty substring pattern"));
                }
                let decoded = unescape_java_unicode(v).map_err(usage)?;
                trace_include.push(decoded);
                trace = true;
            }
            "--trace-exclude" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.trim().is_empty() {
                    return Err(usage("--trace-exclude needs a non-empty substring pattern"));
                }
                let decoded = unescape_java_unicode(v).map_err(usage)?;
                trace_exclude.push(decoded);
                trace = true;
            }
            "--json" => {
                no_value(name, inline)?;
                json = true;
            }
            "--jdk" | "--no-jdk-helper" => {
                let choice = if name == "--jdk" {
                    let v = take_value(name, inline, &mut rest)?;
                    if v.is_empty() {
                        return Err(usage("--jdk needs the path of a JDK"));
                    }
                    JdkChoice::Jdk(PathBuf::from(v))
                } else {
                    no_value(name, inline)?;
                    JdkChoice::Off
                };
                if jdk.is_some() {
                    return Err(usage("give one of --jdk and --no-jdk-helper, once"));
                }
                jdk = Some(choice);
            }
            "--min-sdk" => {
                let v = take_value(name, inline, &mut rest)?;
                let n: u32 = v
                    .parse()
                    .ok()
                    .filter(|n| (1..=1000).contains(n))
                    .ok_or_else(|| {
                        usage(format!(
                            "--min-sdk needs an integer from 1 to 1000, not `{v}`"
                        ))
                    })?;
                if min_sdk.replace(n).is_some() {
                    return Err(usage("give `--min-sdk` once"));
                }
            }
            "--caller" => {
                let v = take_value(name, inline, &mut rest)?;
                let parsed = parse_caller_spec(v)?;
                if caller.replace(parsed).is_some() {
                    return Err(usage("give `--caller` once"));
                }
            }
            "--device" => {
                let v = take_value(name, inline, &mut rest)?;
                let canonical = parse_device_preset(v)?;
                if device.replace(canonical).is_some() {
                    return Err(usage("give `--device` once"));
                }
            }
            "--runidbg" => {
                no_value(name, inline)?;
                use_runidbg = true;
            }
            "--runidbg-path" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.is_empty() {
                    return Err(usage("--runidbg-path needs a non-empty binary path"));
                }
                if runidbg_path.replace(PathBuf::from(v)).is_some() {
                    return Err(usage("give `--runidbg-path` once"));
                }
                use_runidbg = true;
            }
            "--setup-call" => {
                let v = take_value(name, inline, &mut rest)?;
                setup_calls.push(parse_setup_call_spec(v)?);
            }
            "--capture-call" => {
                let v = take_value(name, inline, &mut rest)?;
                if capture_calls.len() >= MAX_CAPTURE_CALL_PATTERNS {
                    return Err(usage(format!(
                        "too many `--capture-call` patterns (max {MAX_CAPTURE_CALL_PATTERNS})"
                    )));
                }
                capture_calls.push(parse_capture_call_spec(v)?);
            }
            "--mock-http" => {
                let v = take_value(name, inline, &mut rest)?;
                if http_mocks.len() >= MAX_HTTP_MOCKS {
                    return Err(usage(format!(
                        "too many `--mock-http` entries (max {MAX_HTTP_MOCKS})"
                    )));
                }
                http_mocks.push(parse_http_mock_spec(v)?);
            }
            "--dump-artifacts" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.is_empty() || v.contains('\0') {
                    return Err(usage("--dump-artifacts needs a non-empty directory path"));
                }
                if dump_artifacts.replace(PathBuf::from(v)).is_some() {
                    return Err(usage("give `--dump-artifacts` once"));
                }
            }
            "--ignore-checksum" => {
                no_value(name, inline)?;
                ignore_checksum = true;
            }
            "--no-stage2" => {
                no_value(name, inline)?;
                load_stage2 = false;
            }
            _ => return Err(usage(format!("unknown option `{name}` for eval"))),
        }
    }

    if let Some(cfg_file) = config_path.as_deref() {
        let cfg = load_scenario_config(cfg_file)?;
        if path.is_none() {
            path = cfg.apk;
        }
        if method.is_none()
            && class.is_none()
            && method_name.is_none()
            && inline_java.is_none()
            && script_path.is_none()
        {
            method = cfg.method;
            class = cfg.class;
            method_name = cfg.name;
            sig = cfg.sig;
            inline_java = cfg.java;
            script_path = cfg.script;
        }
        if device.is_none() {
            if let Some(d) = cfg.device {
                device = Some(parse_device_preset(&d)?);
            }
        }
        if package_override.is_none() {
            package_override = cfg.pkg;
        }
        if fuel.is_none() {
            fuel = cfg.fuel;
        }
        if depth.is_none() {
            depth = cfg.depth.map(|n| n.min(MAX_DEPTH));
        }
        if min_sdk.is_none() {
            min_sdk = cfg.min_sdk;
        }
        if !use_runidbg && cfg.runidbg == Some(true) {
            use_runidbg = true;
        }
        if runidbg_path.is_none() {
            runidbg_path = cfg.runidbg_path;
        }
        if dump_artifacts.is_none() {
            dump_artifacts = cfg.dump_artifacts;
        }
        if !trace && cfg.trace == Some(true) {
            trace = true;
        }
        if !cfg.trace_include.is_empty() || !cfg.trace_exclude.is_empty() {
            prepend_vec(&mut trace_include, cfg.trace_include);
            prepend_vec(&mut trace_exclude, cfg.trace_exclude);
            trace = true;
        }
        if !trace_program_only && cfg.trace_program_only == Some(true) {
            trace_program_only = true;
            trace = true;
        }
        if trace_limit.is_none() {
            if let Some(lim) = cfg.trace_limit {
                trace_limit = Some(Some(lim));
                trace = true;
            }
        }
        if !ignore_checksum && cfg.ignore_checksum == Some(true) {
            ignore_checksum = true;
        }
        if load_stage2 && cfg.no_stage2 == Some(true) {
            load_stage2 = false;
        }
        prepend_vec(&mut presets, cfg.presets);
        prepend_vec(&mut raw_args, cfg.args);
        prepend_vec(&mut overlays, cfg.overlays);
        prepend_vec(&mut mocks, cfg.mocks);
        prepend_vec(&mut wildcard_mocks, cfg.wildcard_mocks);
        prepend_vec(&mut vfs_seeds, cfg.vfs_seeds);
        prepend_vec(&mut wires, cfg.wires);
        prepend_vec(&mut capture_calls, cfg.capture_calls);
        prepend_vec(&mut http_mocks, cfg.http_mocks);
    }

    apply_vm_presets(
        &presets,
        &mut device,
        &mut fuel,
        &mut mocks,
        &mut wildcard_mocks,
        &mut vfs_seeds,
        &mut http_mocks,
    )?;

    if let Some(snippet) = inline_java {
        if script_path.is_some()
            || method.is_some()
            || class.is_some()
            || method_name.is_some()
            || sig.is_some()
        {
            return Err(usage(
                "cannot combine `--java` with `--script`, `--method`, `--class`, `--name`, or `--sig`",
            ));
        }
        overlays.push(wrap_inline_java(&snippet));
        method = Some(INLINE_PROBE_METHOD.to_owned());
        if raw_args.is_empty() {
            raw_args.push("context:".to_owned());
        }
    }

    let path = path.ok_or_else(|| usage("eval needs a file"))?;
    if script_path.is_some()
        && (method.is_some() || class.is_some() || method_name.is_some() || sig.is_some())
    {
        return Err(usage(
            "cannot combine `--script` with `--method`, `--class`, `--name`, or `--sig`",
        ));
    }
    if method.is_some() && (class.is_some() || method_name.is_some() || sig.is_some()) {
        return Err(usage(
            "cannot combine `--method` with `--class`, `--name`, or `--sig`",
        ));
    }
    if script_path.is_none() && method.is_none() {
        match (&class, &method_name) {
            (Some(_), Some(_)) => {}
            (Some(_), None) => {
                return Err(usage("eval with `--class` also needs `--name <method>`"));
            }
            (None, Some(_)) => return Err(usage("eval with `--name` also needs `--class <name>`")),
            (None, None) => {
                return Err(usage(
                    "eval needs `--method <ref>`, `--java '<snippet>'`, `--script <file.js>`, or `--class <name> --name <method>`",
                ));
            }
        }
    }

    Ok(Command::Eval(EvalArgs {
        path,
        method,
        class,
        name: method_name,
        sig,
        args: raw_args,
        mocks,
        wires,
        overlays,
        silent_logging,
        fuel: fuel.unwrap_or(DEFAULT_FUEL),
        depth: depth.unwrap_or(DEFAULT_DEPTH),
        trace,
        trace_limit: trace_limit.unwrap_or(Some(DEFAULT_TRACE_LIMIT)),
        trace_program_only,
        trace_include,
        trace_exclude,
        json,
        jdk: jdk.unwrap_or_default(),
        min_sdk,
        caller,
        device,
        use_runidbg,
        runidbg_path,
        setup_calls,
        capture_calls,
        http_mocks,
        dump_artifacts,
        ignore_checksum,
        load_stage2,
        wildcard_mocks,
        vfs_seeds,
        package_override,
        script: script_path,
    }))
}

fn parse_unpack(args: &[String]) -> Result<Command> {
    let mut path = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut app_class: Option<String> = None;
    let mut entry: Option<UnpackEntry> = None;
    let mut run_on_create = false;
    let mut fuel: Option<u64> = None;
    let mut depth: Option<usize> = None;
    let mut jdk: Option<JdkChoice> = None;
    let mut min_sdk: Option<u32> = None;
    let mut device: Option<String> = None;
    let mut use_runidbg = false;
    let mut runidbg_path: Option<PathBuf> = None;
    let mut mocks = Vec::new();
    let mut wildcard_mocks: Vec<String> = Vec::new();
    let mut vfs_seeds: Vec<(String, Option<Vec<u8>>)> = Vec::new();
    let mut package_override: Option<String> = None;
    let mut presets: Vec<String> = Vec::new();
    let mut config_path: Option<PathBuf> = None;
    let mut script_path: Option<PathBuf> = None;
    let mut wires = Vec::new();
    let mut overlays = Vec::new();
    let mut capture_calls = Vec::new();
    let mut http_mocks = Vec::new();
    let mut silent_logging = true;
    let mut ignore_checksum = false;
    let mut json = false;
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
            "-h" | "--help" => return Ok(Command::Help(UNPACK_USAGE)),
            "-o" | "--output" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.is_empty() || v.contains('\0') {
                    return Err(usage("-o / --output needs a non-empty directory path"));
                }
                if out_dir.replace(PathBuf::from(v)).is_some() {
                    return Err(usage("give `-o` / `--output` once"));
                }
            }
            "--app-class" => {
                let v = take_value(name, inline, &mut rest)?;
                let normalized = normalize_class_descriptor(v, "--app-class")?;
                if app_class.replace(normalized).is_some() {
                    return Err(usage("give `--app-class` once"));
                }
            }
            "--entry" => {
                let v = take_value(name, inline, &mut rest)?;
                let parsed = UnpackEntry::parse(v.trim()).ok_or_else(|| {
                    usage(format!(
                        "--entry needs one of application, auto, activity, provider, service, all; not `{v}`"
                    ))
                })?;
                if entry.replace(parsed).is_some() {
                    return Err(usage("give `--entry` once"));
                }
            }
            "--run-on-create" => {
                no_value(name, inline)?;
                run_on_create = true;
            }
            "--fuel" => {
                let v = take_value(name, inline, &mut rest)?;
                let n: u64 =
                    v.parse().ok().filter(|&n| n > 0).ok_or_else(|| {
                        usage(format!("--fuel needs a positive integer, not `{v}`"))
                    })?;
                if fuel.replace(n).is_some() {
                    return Err(usage("give `--fuel` once"));
                }
            }
            "--depth" => {
                let v = take_value(name, inline, &mut rest)?;
                let n: usize =
                    v.parse().ok().filter(|&n| n > 0).ok_or_else(|| {
                        usage(format!("--depth needs a positive integer, not `{v}`"))
                    })?;
                if depth.replace(n.min(MAX_DEPTH)).is_some() {
                    return Err(usage("give `--depth` once"));
                }
            }
            "--jdk" | "--no-jdk-helper" => {
                let choice = if name == "--jdk" {
                    let v = take_value(name, inline, &mut rest)?;
                    if v.is_empty() {
                        return Err(usage("--jdk needs the path of a JDK"));
                    }
                    JdkChoice::Jdk(PathBuf::from(v))
                } else {
                    no_value(name, inline)?;
                    JdkChoice::Off
                };
                if jdk.is_some() {
                    return Err(usage("give one of --jdk and --no-jdk-helper, once"));
                }
                jdk = Some(choice);
            }
            "--min-sdk" => {
                let v = take_value(name, inline, &mut rest)?;
                let n: u32 = v
                    .parse()
                    .ok()
                    .filter(|n| (1..=1000).contains(n))
                    .ok_or_else(|| {
                        usage(format!(
                            "--min-sdk needs an integer from 1 to 1000, not `{v}`"
                        ))
                    })?;
                if min_sdk.replace(n).is_some() {
                    return Err(usage("give `--min-sdk` once"));
                }
            }
            "--device" => {
                let v = take_value(name, inline, &mut rest)?;
                let canonical = parse_device_preset(v)?;
                if device.replace(canonical).is_some() {
                    return Err(usage("give `--device` once"));
                }
            }
            "--runidbg" => {
                no_value(name, inline)?;
                use_runidbg = true;
            }
            "--runidbg-path" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.is_empty() {
                    return Err(usage("--runidbg-path needs a non-empty binary path"));
                }
                if runidbg_path.replace(PathBuf::from(v)).is_some() {
                    return Err(usage("give `--runidbg-path` once"));
                }
                use_runidbg = true;
            }
            "--mock" => {
                let v = take_value(name, inline, &mut rest)?;
                match parse_mock_or_wildcard(v)? {
                    ParsedMock::Member(m) => mocks.push(m),
                    ParsedMock::Wildcard(w) => wildcard_mocks.push(w),
                }
            }
            "--preset" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.trim().is_empty() {
                    return Err(usage("--preset needs a non-empty preset name"));
                }
                presets.push(v.to_owned());
            }
            "--vfs" => {
                let v = take_value(name, inline, &mut rest)?;
                vfs_seeds.push(parse_vfs_spec(v, None)?);
            }
            "--pkg" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.trim().is_empty() {
                    return Err(usage("--pkg needs a non-empty package name"));
                }
                if package_override.replace(v.trim().to_owned()).is_some() {
                    return Err(usage("give `--pkg` once"));
                }
            }
            "--config" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.is_empty() {
                    return Err(usage("--config needs a TOML scenario file path"));
                }
                if config_path.replace(PathBuf::from(v)).is_some() {
                    return Err(usage("give `--config` once"));
                }
            }
            "--script" => {
                let v = take_value(name, inline, &mut rest)?;
                if v.trim().is_empty() {
                    return Err(usage("--script needs a JS script file path"));
                }
                if script_path.replace(PathBuf::from(v)).is_some() {
                    return Err(usage("give `--script` once"));
                }
                use_runidbg = true;
            }
            "--wire" => {
                let v = take_value(name, inline, &mut rest)?;
                wires.push(parse_wire_spec(v)?);
            }
            "--overlay" => {
                let v = take_value(name, inline, &mut rest)?;
                overlays.push(parse_overlay_path(v)?);
            }
            "--capture-call" => {
                let v = take_value(name, inline, &mut rest)?;
                if capture_calls.len() >= MAX_CAPTURE_CALL_PATTERNS {
                    return Err(usage(format!(
                        "too many `--capture-call` patterns (max {MAX_CAPTURE_CALL_PATTERNS})"
                    )));
                }
                capture_calls.push(parse_capture_call_spec(v)?);
            }
            "--mock-http" => {
                let v = take_value(name, inline, &mut rest)?;
                if http_mocks.len() >= MAX_HTTP_MOCKS {
                    return Err(usage(format!(
                        "too many `--mock-http` entries (max {MAX_HTTP_MOCKS})"
                    )));
                }
                http_mocks.push(parse_http_mock_spec(v)?);
            }
            "--no-silent-logging" => {
                no_value(name, inline)?;
                silent_logging = false;
            }
            "--ignore-checksum" => {
                no_value(name, inline)?;
                ignore_checksum = true;
            }
            "--json" => {
                no_value(name, inline)?;
                json = true;
            }
            _ => return Err(usage(format!("unknown option `{name}` for unpack"))),
        }
    }

    let (mut trace, mut trace_include, mut trace_exclude) = (None, Vec::new(), Vec::new());
    if let Some(cfg_file) = config_path.as_deref() {
        let cfg = load_scenario_config(cfg_file)?;
        (trace, trace_include, trace_exclude) = (cfg.trace, cfg.trace_include, cfg.trace_exclude);
        if path.is_none() {
            path = cfg.apk;
        }
        if out_dir.is_none() {
            out_dir = cfg.out_dir;
        }
        if script_path.is_none() {
            if let Some(s) = cfg.script {
                script_path = Some(s);
                use_runidbg = true;
            }
        }
        if app_class.is_none() {
            if let Some(ac) = cfg.app_class {
                app_class = Some(normalize_class_descriptor(&ac, "app_class")?);
            }
        }
        if entry.is_none() {
            if let Some(raw) = cfg.entry.as_deref() {
                entry = Some(UnpackEntry::parse(raw.trim()).ok_or_else(|| {
                    usage(format!(
                        "scenario entry needs one of application, auto, activity, provider, service, all; not `{raw}`"
                    ))
                })?);
            }
        }
        if !run_on_create && cfg.run_on_create == Some(true) {
            run_on_create = true;
        }
        if device.is_none() {
            if let Some(d) = cfg.device {
                device = Some(parse_device_preset(&d)?);
            }
        }
        if package_override.is_none() {
            package_override = cfg.pkg;
        }
        if fuel.is_none() {
            fuel = cfg.fuel;
        }
        if depth.is_none() {
            depth = cfg.depth.map(|n| n.min(MAX_DEPTH));
        }
        if min_sdk.is_none() {
            min_sdk = cfg.min_sdk;
        }
        if !use_runidbg && cfg.runidbg == Some(true) {
            use_runidbg = true;
        }
        if runidbg_path.is_none() {
            runidbg_path = cfg.runidbg_path;
        }
        if !ignore_checksum && cfg.ignore_checksum == Some(true) {
            ignore_checksum = true;
        }

        prepend_vec(&mut presets, cfg.presets);
        prepend_vec(&mut overlays, cfg.overlays);
        prepend_vec(&mut mocks, cfg.mocks);
        prepend_vec(&mut wildcard_mocks, cfg.wildcard_mocks);
        prepend_vec(&mut vfs_seeds, cfg.vfs_seeds);
        prepend_vec(&mut wires, cfg.wires);
        prepend_vec(&mut capture_calls, cfg.capture_calls);
        prepend_vec(&mut http_mocks, cfg.http_mocks);
    }

    apply_vm_presets(
        &presets,
        &mut device,
        &mut fuel,
        &mut mocks,
        &mut wildcard_mocks,
        &mut vfs_seeds,
        &mut http_mocks,
    )?;

    let path = path.ok_or_else(|| usage("unpack needs an APK or DEX file"))?;
    let out_dir = out_dir.ok_or_else(|| usage("unpack needs -o <dir>"))?;

    Ok(Command::Unpack(UnpackArgs {
        path,
        out_dir,
        app_class,
        entry: entry.unwrap_or_default(),
        run_on_create,
        fuel: fuel.unwrap_or(DEFAULT_UNPACK_FUEL),
        depth: depth.unwrap_or(MAX_DEPTH),
        jdk: jdk.unwrap_or_default(),
        min_sdk,
        device,
        use_runidbg,
        runidbg_path,
        mocks,
        wires,
        overlays,
        capture_calls,
        http_mocks,
        silent_logging,
        ignore_checksum,
        json,
        wildcard_mocks,
        vfs_seeds,
        package_override,
        script: script_path,
        trace,
        trace_include,
        trace_exclude,
    }))
}

fn prepend_vec<T>(dst: &mut Vec<T>, mut prefix: Vec<T>) {
    if prefix.is_empty() {
        return;
    }
    prefix.append(dst);
    *dst = prefix;
}

fn apply_vm_presets(
    presets: &[String],
    device: &mut Option<String>,
    fuel: &mut Option<u64>,
    mocks: &mut Vec<dexrs_plugin::EvalMock>,
    wildcard_mocks: &mut Vec<String>,
    vfs_seeds: &mut Vec<(String, Option<Vec<u8>>)>,
    http_mocks: &mut Vec<dexrs_plugin::EvalHttpMock>,
) -> Result<()> {
    if presets.is_empty() {
        return Ok(());
    }
    let bundle = expand_presets(presets)?;
    if device.is_none() {
        *device = bundle.default_device;
    }
    if fuel.is_none() {
        if let Some(min_f) = bundle.min_fuel {
            *fuel = Some(min_f);
        }
    }
    prepend_vec(mocks, bundle.mocks);
    prepend_vec(wildcard_mocks, bundle.wildcard_mocks);
    prepend_vec(vfs_seeds, bundle.vfs_seeds);
    prepend_vec(http_mocks, bundle.http_mocks);
    Ok(())
}

const VM_USAGE: &str = "\
usage: dexrs vm <subcommand> [options]

subcommands:
  classes [--filter <pat>] [--all] [--json]
                             list classes, fields, and methods in ClassRegistry
                             (add --all to include the full jdk::table catalog)

options:
  --filter <pat>             case-insensitive substring filter on class/member name
  --all                      include pure-Rust and JVM-helper classes from jdk::table
  --json                     emit machine-readable JSON
  -h, --help                 this text";

fn parse_vm(args: &[String]) -> Result<Command> {
    let Some((sub, rest)) = args.split_first() else {
        return Ok(Command::Help(VM_USAGE));
    };
    match sub.as_str() {
        "-h" | "--help" | "help" => Ok(Command::Help(VM_USAGE)),
        "classes" => {
            let mut filter: Option<String> = None;
            let mut all = false;
            let mut json = false;
            let mut iter = rest.iter().map(String::as_str);
            while let Some(arg) = iter.next() {
                let (name, inline) = split_option(arg);
                match name {
                    "-h" | "--help" => return Ok(Command::Help(VM_USAGE)),
                    "--all" => {
                        no_value(name, inline)?;
                        all = true;
                    }
                    "--json" => {
                        no_value(name, inline)?;
                        json = true;
                    }
                    "--filter" => {
                        let v = take_value(name, inline, &mut iter)?;
                        if filter.replace(v.to_owned()).is_some() {
                            return Err(usage("give `--filter` once"));
                        }
                    }
                    _ if is_option(arg) => {
                        return Err(usage(format!("unknown option `{name}` for vm classes")));
                    }
                    _ => {
                        if filter.replace(arg.to_owned()).is_some() {
                            return Err(usage(format!("unexpected argument `{arg}`")));
                        }
                    }
                }
            }
            Ok(Command::VmClasses { filter, all, json })
        }
        other => Err(usage(format!(
            "unknown `vm` subcommand `{other}` (expected `classes`)"
        ))),
    }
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

/// Takes a non-empty path option at most once.
fn take_path_once<'x>(
    slot: &mut Option<PathBuf>,
    name: &str,
    inline: Option<&'x str>,
    rest: &mut impl Iterator<Item = &'x str>,
) -> Result<()> {
    let value = take_value(name, inline, rest)?;
    if value.is_empty() {
        return Err(usage(format!("option `{name}` needs a non-empty path")));
    }
    if slot.replace(PathBuf::from(value)).is_some() {
        return Err(usage(format!("give `{name}` once")));
    }
    Ok(())
}

/// Takes a non-empty `--http <ip:port>` address at most once.
fn take_http_once<'x>(
    slot: &mut Option<SocketAddr>,
    name: &str,
    inline: Option<&'x str>,
    rest: &mut impl Iterator<Item = &'x str>,
) -> Result<()> {
    let value = take_value(name, inline, rest)?;
    let addr: SocketAddr = value.parse().map_err(|_| {
        usage(format!(
            "--http needs a socket address `<ip:port>`, not `{value}`"
        ))
    })?;
    if slot.replace(addr).is_some() {
        return Err(usage("give `--http` once"));
    }
    Ok(())
}

/// Takes a non-empty `--auth-token <token>` value at most once.
fn take_token_once<'x>(
    slot: &mut Option<String>,
    name: &str,
    inline: Option<&'x str>,
    rest: &mut impl Iterator<Item = &'x str>,
) -> Result<()> {
    let value = take_value(name, inline, rest)?;
    if value.is_empty() {
        return Err(usage("--auth-token needs a non-empty token"));
    }
    if slot.replace(value.to_owned()).is_some() {
        return Err(usage("give `--auth-token` once"));
    }
    Ok(())
}

/// Splits validated `-P <plugin>.<option>=<value>` settings into `(key, value)` pairs.
fn split_plugin_settings(settings: &[String]) -> Result<Vec<(String, String)>> {
    settings
        .iter()
        .map(|s| {
            let (k, v) = s.split_once('=').ok_or_else(|| {
                usage(format!(
                    "`-P {s}`: a setting is written <plugin>.<option>=<value>"
                ))
            })?;
            Ok((k.to_owned(), v.to_owned()))
        })
        .collect()
}

/// Validates `--http`, `--allow-remote`, and `--auth-token` combinations for `mcp` and `serve`.
fn validate_http_options(
    http: Option<SocketAddr>,
    allow_remote: bool,
    auth_token: Option<&str>,
) -> Result<()> {
    let Some(addr) = http else {
        if allow_remote {
            return Err(usage("--allow-remote requires --http <addr>"));
        }
        if auth_token.is_some() {
            return Err(usage("--auth-token requires --http <addr>"));
        }
        return Ok(());
    };
    if !addr.ip().is_loopback() {
        let has_token = auth_token.is_some_and(|t| !t.is_empty());
        if !allow_remote || !has_token {
            return Err(usage(format!(
                "--http {addr} is non-loopback and requires both --allow-remote and \
                 --auth-token <token>"
            )));
        }
    }
    Ok(())
}

fn parse_lsp(args: &[String]) -> Result<Command> {
    let mut options = LspCliOptions::default();
    let mut plugins = PluginFlags::default();
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        if !is_option(arg) {
            return Err(usage(format!("unexpected argument `{arg}` for lsp")));
        }
        let (name, inline) = split_option(arg);
        match name {
            "-h" | "--help" => return Ok(Command::Help(LSP_USAGE)),
            "--input" => take_path_once(&mut options.input, name, inline, &mut rest)?,
            "--export" => take_path_once(&mut options.export, name, inline, &mut rest)?,
            "--export-all" => {
                no_value(name, inline)?;
                options.export_all = true;
            }
            "--project-file" => {
                take_path_once(&mut options.project_file, name, inline, &mut rest)?;
            }
            "--cache-dir" => take_path_once(&mut options.cache_dir, name, inline, &mut rest)?,
            "--connect" => take_path_once(&mut options.connect, name, inline, &mut rest)?,
            _ if plugins.take(name, inline, &mut rest, false)? => {}
            _ => return Err(usage(format!("unknown option `{name}` for lsp"))),
        }
    }
    if options.connect.is_some() {
        let conflict = if options.input.is_some() {
            Some("--input")
        } else if options.export.is_some() {
            Some("--export")
        } else if options.export_all {
            Some("--export-all")
        } else if options.project_file.is_some() {
            Some("--project-file")
        } else if options.cache_dir.is_some() {
            Some("--cache-dir")
        } else {
            plugins.first_set_flag()
        };
        if let Some(flag) = conflict {
            return Err(usage(format!("{flag} cannot be combined with --connect")));
        }
    }
    let _ = plugins.resolve()?;
    options.jdk = plugins.jdk();
    options.target = plugins.target.unwrap_or_default();
    options.plugins = plugins.enabled.unwrap_or_default();
    options.plugin_options = split_plugin_settings(&plugins.settings)?;
    options.verify = plugins.verify;
    options.no_tidy = plugins.no_tidy;
    options.rename_short = plugins.rename_short;
    options.compose_plain = plugins.compose_plain;
    options.kotlin_libraries = plugins.kotlin_libraries;
    Ok(Command::Lsp(options))
}

fn parse_mcp(args: &[String]) -> Result<Command> {
    let mut options = McpCliOptions::default();
    let mut plugins = PluginFlags::default();
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        if !is_option(arg) {
            return Err(usage(format!("unexpected argument `{arg}` for mcp")));
        }
        let (name, inline) = split_option(arg);
        match name {
            "-h" | "--help" => return Ok(Command::Help(MCP_USAGE)),
            "--input" => take_path_once(&mut options.input, name, inline, &mut rest)?,
            "--project-file" => {
                take_path_once(&mut options.project_file, name, inline, &mut rest)?;
            }
            "--cache-dir" => take_path_once(&mut options.cache_dir, name, inline, &mut rest)?,
            "--http" => take_http_once(&mut options.http, name, inline, &mut rest)?,
            "--allow-remote" => {
                no_value(name, inline)?;
                options.allow_remote = true;
            }
            "--auth-token" => take_token_once(&mut options.auth_token, name, inline, &mut rest)?,
            "--connect" => take_path_once(&mut options.connect, name, inline, &mut rest)?,
            _ if plugins.take(name, inline, &mut rest, false)? => {}
            _ => return Err(usage(format!("unknown option `{name}` for mcp"))),
        }
    }
    if options.connect.is_some() {
        let conflict = if options.http.is_some() {
            Some("--http")
        } else if options.allow_remote {
            Some("--allow-remote")
        } else if options.auth_token.is_some() {
            Some("--auth-token")
        } else if options.input.is_some() {
            Some("--input")
        } else if options.project_file.is_some() {
            Some("--project-file")
        } else if options.cache_dir.is_some() {
            Some("--cache-dir")
        } else {
            plugins.first_set_flag()
        };
        if let Some(flag) = conflict {
            return Err(usage(format!("{flag} cannot be combined with --connect")));
        }
    }
    validate_http_options(
        options.http,
        options.allow_remote,
        options.auth_token.as_deref(),
    )?;
    let _ = plugins.resolve()?;
    options.jdk = plugins.jdk();
    options.target = plugins.target.unwrap_or_default();
    options.plugins = plugins.enabled.unwrap_or_default();
    options.plugin_options = split_plugin_settings(&plugins.settings)?;
    options.verify = plugins.verify;
    options.no_tidy = plugins.no_tidy;
    options.rename_short = plugins.rename_short;
    options.compose_plain = plugins.compose_plain;
    options.kotlin_libraries = plugins.kotlin_libraries;
    Ok(Command::Mcp(options))
}

fn parse_serve(args: &[String]) -> Result<Command> {
    let mut options = ServeCliOptions::default();
    let mut jdk: Option<JdkChoice> = None;
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        if !is_option(arg) {
            return Err(usage(format!("unexpected argument `{arg}` for serve")));
        }
        let (name, inline) = split_option(arg);
        match name {
            "-h" | "--help" => return Ok(Command::Help(SERVE_USAGE)),
            "--lsp-socket" => take_path_once(&mut options.lsp_socket, name, inline, &mut rest)?,
            "--mcp-socket" => take_path_once(&mut options.mcp_socket, name, inline, &mut rest)?,
            "--http" => take_http_once(&mut options.http, name, inline, &mut rest)?,
            "--allow-remote" => {
                no_value(name, inline)?;
                options.allow_remote = true;
            }
            "--auth-token" => take_token_once(&mut options.auth_token, name, inline, &mut rest)?,
            "--cache-dir" => take_path_once(&mut options.cache_dir, name, inline, &mut rest)?,
            "--max-projects" => {
                let value = take_value(name, inline, &mut rest)?;
                let n: usize = value
                    .parse()
                    .ok()
                    .filter(|n| (1..=1024).contains(n))
                    .ok_or_else(|| {
                        usage(format!(
                            "--max-projects needs a number from 1 to 1024, not `{value}`"
                        ))
                    })?;
                if options.max_projects.replace(n).is_some() {
                    return Err(usage("give `--max-projects` once"));
                }
            }
            "--jdk" | "--no-jdk-helper" => {
                let choice = if name == "--jdk" {
                    let v = take_value(name, inline, &mut rest)?;
                    if v.is_empty() {
                        return Err(usage("--jdk needs the path of a JDK"));
                    }
                    JdkChoice::Jdk(PathBuf::from(v))
                } else {
                    no_value(name, inline)?;
                    JdkChoice::Off
                };
                if jdk.is_some() {
                    return Err(usage("give one of --jdk and --no-jdk-helper, once"));
                }
                jdk = Some(choice);
            }
            _ => return Err(usage(format!("unknown option `{name}` for serve"))),
        }
    }
    if let (Some(lsp), Some(mcp)) = (&options.lsp_socket, &options.mcp_socket) {
        if lsp == mcp {
            return Err(usage(
                "--lsp-socket and --mcp-socket must be different paths",
            ));
        }
    }
    validate_http_options(
        options.http,
        options.allow_remote,
        options.auth_token.as_deref(),
    )?;
    options.jdk = jdk.unwrap_or_default();
    Ok(Command::Serve(options))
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

    #[test]
    fn kotlin_stripped_flag_of_decompile_and_export() {
        let Command::Decompile(d) = parse_ok(&["decompile", "a.dex"]) else {
            panic!("decompile")
        };
        assert_eq!(d.kotlin_stripped, StrippedKotlinMode::Off);

        let Command::Decompile(d) = parse_ok(&["decompile", "--kotlin-stripped", "a.dex"]) else {
            panic!("decompile")
        };
        assert_eq!(d.kotlin_stripped, StrippedKotlinMode::Auto);

        for (raw, want) in [
            ("off", StrippedKotlinMode::Off),
            ("auto", StrippedKotlinMode::Auto),
            ("all", StrippedKotlinMode::All),
        ] {
            let flag = format!("--kotlin-stripped={raw}");
            let Command::Decompile(d) = parse_ok(&["decompile", &flag, "a.dex"]) else {
                panic!("decompile")
            };
            assert_eq!(d.kotlin_stripped, want);
            let Command::Export(e) = parse_ok(&["export", &flag, "-o", "out", "a.dex"]) else {
                panic!("export")
            };
            assert_eq!(e.kotlin_stripped, want);
        }

        let Command::Export(e) = parse_ok(&["export", "--kotlin-stripped", "-o", "out", "a.dex"])
        else {
            panic!("export")
        };
        assert_eq!(e.kotlin_stripped, StrippedKotlinMode::Auto);

        assert_eq!(
            parse_err(&["decompile", "--kotlin-stripped=yes", "a.dex"]),
            "--kotlin-stripped needs `off`, `auto` or `all`, not `yes`"
        );
        assert_eq!(
            parse_err(&[
                "decompile",
                "--kotlin-stripped",
                "--kotlin-stripped=all",
                "a.dex"
            ]),
            "give --kotlin-stripped once"
        );
        assert!(DECOMPILE_USAGE.contains("--kotlin-stripped"));
        assert!(EXPORT_USAGE.contains("--kotlin-stripped"));

        let mut flags = PluginFlags::default();
        assert_eq!(flags.first_set_flag(), None);
        flags.kotlin_stripped = Some(StrippedKotlinMode::Auto);
        assert_eq!(flags.first_set_flag(), Some("--kotlin-stripped"));
    }

    #[test]
    fn lsp_arguments() {
        assert_eq!(parse_ok(&["lsp"]), Command::Lsp(LspCliOptions::default()));
        assert_eq!(parse_ok(&["lsp", "--help"]), Command::Help(LSP_USAGE));
        assert_eq!(parse_ok(&["lsp", "-h"]), Command::Help(LSP_USAGE));

        let Command::Lsp(opts) = parse_ok(&[
            "lsp",
            "--input",
            "app.apk",
            "--export=out-dir",
            "--target",
            "kotlin",
            "--verify=report",
            "--no-tidy",
            "--rename-short",
            "--compose-plain",
            "--kotlin-lib",
            "k1.jar",
            "--kotlin-lib=k2.jar",
            "--project-file",
            "edits.json",
            "--cache-dir=/tmp/cache",
            "--no-jdk-helper",
        ]) else {
            panic!("lsp");
        };
        assert_eq!(opts.input, Some(PathBuf::from("app.apk")));
        assert_eq!(opts.export, Some(PathBuf::from("out-dir")));
        assert_eq!(opts.target, OutputTarget::Kotlin);
        assert_eq!(opts.verify, Some(VerifyMode::Report));
        assert!(opts.no_tidy);
        assert!(opts.rename_short);
        assert!(opts.compose_plain);
        assert_eq!(
            opts.kotlin_libraries,
            vec![PathBuf::from("k1.jar"), PathBuf::from("k2.jar")]
        );
        assert_eq!(opts.project_file, Some(PathBuf::from("edits.json")));
        assert_eq!(opts.cache_dir, Some(PathBuf::from("/tmp/cache")));
        assert_eq!(opts.jdk, JdkChoice::Off);
        assert!(opts.connect.is_none());

        let Command::Lsp(proxied) = parse_ok(&["lsp", "--connect", "/run/dexrs/lsp.sock"]) else {
            panic!("lsp");
        };
        assert_eq!(
            proxied,
            LspCliOptions {
                connect: Some(PathBuf::from("/run/dexrs/lsp.sock")),
                ..LspCliOptions::default()
            }
        );

        // Local-server/project flags cannot be combined with --connect.
        for (flag, extra) in [
            ("--input", &["--input", "app.apk"][..]),
            ("--export", &["--export", "out-dir"]),
            ("--export-all", &["--export-all"]),
            ("--target", &["--target", "java"]),
            ("--plugins", &["--plugins", "smart-naming"]),
            ("-P", &["-P", "smart-naming.impl-naming=false"]),
            ("--verify", &["--verify", "off"]),
            ("--no-tidy", &["--no-tidy"]),
            ("--rename-short", &["--rename-short"]),
            ("--compose-plain", &["--compose-plain"]),
            ("--kotlin-lib", &["--kotlin-lib", "k.jar"]),
            ("--project-file", &["--project-file", "p.json"]),
            ("--cache-dir", &["--cache-dir", "/tmp/c"]),
            ("--jdk", &["--jdk", "/opt/jdk"]),
            ("--no-jdk-helper", &["--no-jdk-helper"]),
        ] {
            let mut args = vec!["lsp", "--connect", "/run/dexrs/lsp.sock"];
            args.extend_from_slice(extra);
            assert_eq!(
                parse_err(&args),
                format!("{flag} cannot be combined with --connect"),
                "{args:?}"
            );
        }

        assert_eq!(
            parse_err(&["lsp", "extra.apk"]),
            "unexpected argument `extra.apk` for lsp"
        );
        assert_eq!(
            parse_err(&["lsp", "--bogus"]),
            "unknown option `--bogus` for lsp"
        );
        assert_eq!(
            parse_err(&["lsp", "--input="]),
            "option `--input` needs a non-empty path"
        );
        assert_eq!(
            parse_err(&["lsp", "--input", "a", "--input", "b"]),
            "give `--input` once"
        );
        assert_eq!(
            parse_err(&["lsp", "--keep-stage-irs", "5"]),
            "unknown option `--keep-stage-irs` for lsp"
        );
        assert!(USAGE.contains("lsp [options]"));
        assert!(LSP_USAGE.contains("--connect <socket>"));
        assert!(LSP_USAGE.contains("transparent byte proxy"));
        assert!(LSP_USAGE.contains("--export <dir>"));
        assert!(LSP_USAGE.contains("--export-all"));
        let Command::Lsp(eager) = parse_ok(&["lsp", "--input", "app.apk", "--export-all"]) else {
            panic!("lsp");
        };
        assert!(eager.export_all);
    }

    #[test]
    fn mcp_arguments() {
        assert_eq!(parse_ok(&["mcp"]), Command::Mcp(McpCliOptions::default()));
        assert_eq!(parse_ok(&["mcp", "--help"]), Command::Help(MCP_USAGE));
        assert_eq!(parse_ok(&["mcp", "-h"]), Command::Help(MCP_USAGE));

        let Command::Mcp(opts) = parse_ok(&[
            "mcp",
            "--input=app.apk",
            "--target=kotlin",
            "--verify",
            "enforce",
            "--no-tidy",
            "--rename-short",
            "--compose-plain",
            "--kotlin-lib",
            "lib.jar",
            "--project-file=p.json",
            "--cache-dir",
            "/tmp/c",
            "--jdk=/opt/jdk-21",
            "--http",
            "127.0.0.1:8765",
            "--allow-remote",
            "--auth-token=secret",
        ]) else {
            panic!("mcp");
        };
        assert_eq!(opts.input, Some(PathBuf::from("app.apk")));
        assert_eq!(opts.target, OutputTarget::Kotlin);
        assert_eq!(opts.verify, Some(VerifyMode::Enforce));
        assert!(opts.no_tidy && opts.rename_short && opts.compose_plain);
        assert_eq!(opts.kotlin_libraries, vec![PathBuf::from("lib.jar")]);
        assert_eq!(opts.project_file, Some(PathBuf::from("p.json")));
        assert_eq!(opts.cache_dir, Some(PathBuf::from("/tmp/c")));
        assert_eq!(opts.jdk, JdkChoice::Jdk(PathBuf::from("/opt/jdk-21")));
        assert_eq!(opts.http, Some("127.0.0.1:8765".parse().unwrap()));
        assert!(opts.allow_remote);
        assert_eq!(opts.auth_token.as_deref(), Some("secret"));
        assert!(opts.connect.is_none());

        // Non-loopback --http is accepted when BOTH --allow-remote and --auth-token are supplied,
        // and IPv6 loopback [::1] needs neither.
        assert!(matches!(
            parse_ok(&[
                "mcp",
                "--http",
                "0.0.0.0:8765",
                "--allow-remote",
                "--auth-token",
                "secret"
            ]),
            Command::Mcp(_)
        ));
        assert!(matches!(
            parse_ok(&["mcp", "--http", "[::1]:8765"]),
            Command::Mcp(_)
        ));

        let Command::Mcp(proxied) = parse_ok(&["mcp", "--connect=/run/dexrs/mcp.sock"]) else {
            panic!("mcp");
        };
        assert_eq!(proxied.connect, Some(PathBuf::from("/run/dexrs/mcp.sock")));

        // Local-server/project/HTTP flags cannot be combined with --connect.
        for (flag, extra) in [
            ("--http", &["--http", "127.0.0.1:8080"][..]),
            ("--allow-remote", &["--allow-remote"]),
            ("--auth-token", &["--auth-token", "secret"]),
            ("--input", &["--input", "app.apk"]),
            ("--target", &["--target", "kotlin"]),
            ("--plugins", &["--plugins", "smart-naming"]),
            ("-P", &["-P", "smart-naming.impl-naming=false"]),
            ("--verify", &["--verify", "report"]),
            ("--no-tidy", &["--no-tidy"]),
            ("--rename-short", &["--rename-short"]),
            ("--compose-plain", &["--compose-plain"]),
            ("--kotlin-lib", &["--kotlin-lib", "lib.jar"]),
            ("--project-file", &["--project-file", "p.json"]),
            ("--cache-dir", &["--cache-dir", "/tmp/c"]),
            ("--jdk", &["--jdk", "/opt/jdk"]),
            ("--no-jdk-helper", &["--no-jdk-helper"]),
        ] {
            let mut args = vec!["mcp", "--connect", "/tmp/m.sock"];
            args.extend_from_slice(extra);
            assert_eq!(
                parse_err(&args),
                format!("{flag} cannot be combined with --connect"),
                "{args:?}"
            );
        }

        // --allow-remote and --auth-token require --http.
        assert_eq!(
            parse_err(&["mcp", "--allow-remote"]),
            "--allow-remote requires --http <addr>"
        );
        assert_eq!(
            parse_err(&["mcp", "--auth-token", "secret"]),
            "--auth-token requires --http <addr>"
        );

        // Non-loopback --http requires BOTH --allow-remote and --auth-token.
        for bad in [
            &["mcp", "--http", "0.0.0.0:8765"][..],
            &["mcp", "--http", "0.0.0.0:8765", "--allow-remote"],
            &["mcp", "--http", "0.0.0.0:8765", "--auth-token", "secret"],
            &["mcp", "--http", "[::]:8765", "--allow-remote"],
        ] {
            let err = parse_err(bad);
            assert!(
                err.contains("non-loopback")
                    && err.contains("--allow-remote")
                    && err.contains("--auth-token"),
                "{bad:?}: {err}"
            );
        }

        assert_eq!(
            parse_err(&["mcp", "--http", "not-an-addr"]),
            "--http needs a socket address `<ip:port>`, not `not-an-addr`"
        );
        assert_eq!(
            parse_err(&["mcp", "--allow-remote=1"]),
            "option `--allow-remote` takes no value"
        );
        assert_eq!(
            parse_err(&["mcp", "--auth-token="]),
            "--auth-token needs a non-empty token"
        );
        assert_eq!(
            parse_err(&["mcp", "extra.dex"]),
            "unexpected argument `extra.dex` for mcp"
        );
        assert!(USAGE.contains("mcp [options]"));
        assert!(MCP_USAGE.contains("--http <addr>"));
        assert!(MCP_USAGE.contains("--auth-token <token>"));
    }

    #[test]
    fn serve_arguments() {
        assert_eq!(
            parse_ok(&["serve"]),
            Command::Serve(ServeCliOptions::default())
        );
        assert_eq!(parse_ok(&["serve", "--help"]), Command::Help(SERVE_USAGE));
        assert_eq!(parse_ok(&["serve", "-h"]), Command::Help(SERVE_USAGE));

        let Command::Serve(opts) = parse_ok(&[
            "serve",
            "--lsp-socket",
            "/tmp/lsp.sock",
            "--mcp-socket=/tmp/mcp.sock",
            "--http=127.0.0.1:0",
            "--allow-remote",
            "--auth-token",
            "tok123",
            "--cache-dir=/tmp/cache",
            "--no-jdk-helper",
            "--max-projects",
            "8",
        ]) else {
            panic!("serve");
        };
        assert_eq!(opts.lsp_socket, Some(PathBuf::from("/tmp/lsp.sock")));
        assert_eq!(opts.mcp_socket, Some(PathBuf::from("/tmp/mcp.sock")));
        assert_eq!(opts.http, Some("127.0.0.1:0".parse().unwrap()));
        assert!(opts.allow_remote);
        assert_eq!(opts.auth_token.as_deref(), Some("tok123"));
        assert_eq!(opts.cache_dir, Some(PathBuf::from("/tmp/cache")));
        assert_eq!(opts.jdk, JdkChoice::Off);
        assert_eq!(opts.max_projects, Some(8));

        assert!(matches!(
            parse_ok(&[
                "serve",
                "--http",
                "0.0.0.0:8765",
                "--allow-remote",
                "--auth-token",
                "tok123"
            ]),
            Command::Serve(_)
        ));

        // --allow-remote and --auth-token require --http.
        assert_eq!(
            parse_err(&["serve", "--allow-remote"]),
            "--allow-remote requires --http <addr>"
        );
        assert_eq!(
            parse_err(&["serve", "--auth-token", "tok123"]),
            "--auth-token requires --http <addr>"
        );

        // Non-loopback --http requires BOTH --allow-remote and --auth-token.
        for bad in [
            &["serve", "--http", "0.0.0.0:8765"][..],
            &["serve", "--http", "0.0.0.0:8765", "--allow-remote"],
            &["serve", "--http", "0.0.0.0:8765", "--auth-token", "tok123"],
        ] {
            let err = parse_err(bad);
            assert!(
                err.contains("non-loopback")
                    && err.contains("--allow-remote")
                    && err.contains("--auth-token"),
                "{bad:?}: {err}"
            );
        }

        assert_eq!(
            parse_err(&[
                "serve",
                "--lsp-socket",
                "/tmp/same.sock",
                "--mcp-socket",
                "/tmp/same.sock"
            ]),
            "--lsp-socket and --mcp-socket must be different paths"
        );
        assert_eq!(
            parse_err(&["serve", "--max-projects", "0"]),
            "--max-projects needs a number from 1 to 1024, not `0`"
        );
        assert_eq!(
            parse_err(&["serve", "--max-projects", "abc"]),
            "--max-projects needs a number from 1 to 1024, not `abc`"
        );
        assert_eq!(
            parse_err(&["serve", "--jdk", "/a", "--no-jdk-helper"]),
            "give one of --jdk and --no-jdk-helper, once"
        );
        assert_eq!(
            parse_err(&["serve", "extra"]),
            "unexpected argument `extra` for serve"
        );
        assert!(USAGE.contains("serve [options]"));
        assert!(SERVE_USAGE.contains("--lsp-socket <path>"));
        assert!(SERVE_USAGE.contains("--mcp-socket <path>"));
        assert!(SERVE_USAGE.contains("--max-projects <N>"));
    }

    #[cfg(all(feature = "smart-naming", feature = "string-decrypt"))]
    #[test]
    fn lsp_and_mcp_resolve_plugin_options() {
        let Command::Lsp(lsp) = parse_ok(&[
            "lsp",
            "--plugins=string-decrypt,smart-naming",
            "-P",
            "string-decrypt.min-sdk=24",
            "-P",
            "smart-naming.number-duplicates=no",
        ]) else {
            panic!("lsp");
        };
        assert_eq!(lsp.plugins, vec!["string-decrypt", "smart-naming"]);
        assert_eq!(
            lsp.plugin_options,
            vec![
                ("string-decrypt.min-sdk".to_owned(), "24".to_owned()),
                ("smart-naming.number-duplicates".to_owned(), "no".to_owned()),
            ]
        );

        let Command::Mcp(mcp) = parse_ok(&[
            "mcp",
            "--plugins",
            "smart-naming",
            "-P",
            "smart-naming.impl-naming=false",
        ]) else {
            panic!("mcp");
        };
        assert_eq!(mcp.plugins, vec!["smart-naming"]);
        assert_eq!(
            mcp.plugin_options,
            vec![("smart-naming.impl-naming".to_owned(), "false".to_owned())]
        );

        assert_eq!(
            parse_err(&["lsp", "--plugins", "nope"]),
            "unknown plugin `nope`"
        );
        assert!(
            parse_err(&["mcp", "-P", "smart-naming.impl-naming=false"])
                .contains("which is not enabled")
        );
    }

    #[test]
    fn eval_arguments() {
        assert_eq!(parse_ok(&["eval", "--help"]), Command::Help(EVAL_USAGE));
        assert_eq!(parse_ok(&["eval", "-h"]), Command::Help(EVAL_USAGE));
        assert!(USAGE.contains("eval <file> --method <ref>"));

        let Command::Eval(e) = parse_ok(&[
            "eval",
            "app.apk",
            "--method",
            "La/b;->foo(I)Ljava/lang/String;",
            "--arg",
            "42",
            "--arg=str:hi",
            "--mock",
            "La/b;->key()I=7",
            "--fuel",
            "99999999999",
            "--depth=128",
            "--trace",
            "--json",
            "--no-jdk-helper",
            "--min-sdk",
            "26",
            "--caller",
            "com.example.Main:onCreate:19",
            "--ignore-checksum",
        ]) else {
            panic!("eval");
        };
        assert_eq!(e.path, PathBuf::from("app.apk"));
        assert_eq!(e.method.as_deref(), Some("La/b;->foo(I)Ljava/lang/String;"));
        assert_eq!(e.args, vec!["42", "str:hi"]);
        assert_eq!(e.mocks.len(), 1);
        // `--fuel` is honored as given (99999999999), no upper cap.
        assert_eq!(e.fuel, 99_999_999_999);
        assert_eq!(e.depth, MAX_DEPTH);
        assert!(e.trace && e.json && e.ignore_checksum);
        assert_eq!(e.jdk, JdkChoice::Off);
        assert_eq!(e.min_sdk, Some(26));
        assert_eq!(e.caller.as_ref().unwrap().line_number, 19);
        assert!(e.silent_logging);
        assert!(e.wires.is_empty());
        assert!(e.overlays.is_empty());
        assert!(e.dump_artifacts.is_none());

        let Command::Eval(wired) = parse_ok(&[
            "eval",
            "app.apk",
            "--method",
            "La/b;->foo()I",
            "--overlay",
            "probe.dex",
            "--overlay=Hook.java",
            "--wire",
            "La/b;->bad()I=Lprobe/Hook;->good()I",
            "--dump-artifacts",
            "dumped_out",
            "--no-silent-logging",
        ]) else {
            panic!("eval wired");
        };
        assert!(!wired.silent_logging);
        assert_eq!(wired.overlays.len(), 2);
        assert_eq!(wired.wires.len(), 1);
        assert_eq!(wired.wires[0].target_class, "La/b;");
        assert_eq!(wired.wires[0].replacement_class, "Lprobe/Hook;");
        assert_eq!(wired.dump_artifacts, Some(PathBuf::from("dumped_out")));
        assert!(
            parse_err(&[
                "eval",
                "app.apk",
                "--method",
                "La/b;->f()I",
                "--dump-artifacts",
                ""
            ])
            .contains("--dump-artifacts")
        );
        assert!(
            parse_err(&[
                "eval",
                "app.apk",
                "--method",
                "La/b;->f()I",
                "--dump-artifacts",
                "a",
                "--dump-artifacts=b"
            ])
            .contains("once")
        );
        assert!(
            parse_err(&[
                "eval",
                "app.apk",
                "--method",
                "La/b;->f()I",
                "--overlay",
                "bad.txt"
            ])
            .contains(".dex")
        );
        assert!(
            parse_err(&[
                "eval",
                "app.apk",
                "--method",
                "La/b;->f()I",
                "--wire",
                "bad"
            ])
            .contains("--wire")
        );

        let Command::Eval(bare_typed) = parse_ok(&[
            "eval",
            "app.dex",
            "--method",
            "La/b;->f(FJC)V",
            "--arg",
            "1.5",
            "--arg",
            "3000000000",
            "--arg",
            "'A'",
        ]) else {
            panic!("eval bare typed args");
        };
        assert_eq!(bare_typed.args, vec!["1.5", "3000000000", "'A'"]);

        let Command::Eval(shorthand) = parse_ok(&[
            "eval", "app.dex", "--class", "a.b", "--name", "foo", "--sig", "(I)I",
        ]) else {
            panic!("eval shorthand");
        };
        assert!(shorthand.method.is_none());
        assert_eq!(shorthand.class.as_deref(), Some("a.b"));
        assert_eq!(shorthand.name.as_deref(), Some("foo"));
        assert_eq!(shorthand.sig.as_deref(), Some("(I)I"));
        assert_eq!(shorthand.fuel, DEFAULT_FUEL);
        assert_eq!(shorthand.depth, DEFAULT_DEPTH);

        assert_eq!(parse_err(&["eval"]), "eval needs a file");
        assert_eq!(
            parse_err(&["eval", "a.dex"]),
            "eval needs `--method <ref>`, `--java '<snippet>'`, `--script <file.js>`, or `--class <name> --name <method>`"
        );
        assert_eq!(
            parse_err(&["eval", "a.dex", "--class", "a.B"]),
            "eval with `--class` also needs `--name <method>`"
        );
        assert_eq!(
            parse_err(&["eval", "a.dex", "--name", "foo"]),
            "eval with `--name` also needs `--class <name>`"
        );
        assert_eq!(
            parse_err(&[
                "eval",
                "a.dex",
                "--method",
                "La/B;->foo()V",
                "--class",
                "a.B"
            ]),
            "cannot combine `--method` with `--class`, `--name`, or `--sig`"
        );
        assert!(
            parse_err(&["eval", "a.dex", "--method", "La/B;->f()V", "--fuel", "0"])
                .contains("--fuel")
        );
        assert!(
            parse_err(&["eval", "a.dex", "--method", "La/B;->f()V", "--depth", "0"])
                .contains("--depth")
        );
        assert!(
            parse_err(&[
                "eval",
                "a.dex",
                "--method",
                "La/B;->f()V",
                "--arg",
                "bad_literal"
            ])
            .contains("cannot parse value")
        );
        assert!(
            parse_err(&["eval", "a.dex", "--method", "La/B;->f()V", "--mock", "bad"])
                .contains("--mock")
        );
        assert!(
            parse_err(&[
                "eval",
                "a.dex",
                "--method",
                "La/B;->f()V",
                "--caller",
                "bad"
            ])
            .contains("--caller")
        );
        assert_eq!(
            parse_err(&[
                "eval",
                "a.dex",
                "--method",
                "La/B;->f()V",
                "--jdk",
                "/a",
                "--no-jdk-helper"
            ]),
            "give one of --jdk and --no-jdk-helper, once"
        );

        let Command::Eval(w12) = parse_ok(&[
            "eval",
            "app.apk",
            "--method",
            "Lpkg/Sdk;->info()Ljava/lang/String;",
            "--device",
            "s24ultra",
            "--runidbg-path",
            "/opt/runidbg-cli",
            "--setup-call",
            "Lpkg/Sdk;->init()V",
            "--setup-call=Lpkg/Sdk;->warm()V",
        ]) else {
            panic!("eval w12 flags");
        };
        assert_eq!(w12.device.as_deref(), Some("s24ultra"));
        assert!(w12.use_runidbg);
        assert_eq!(w12.runidbg_path, Some(PathBuf::from("/opt/runidbg-cli")));
        assert_eq!(w12.setup_calls.len(), 2);

        let Command::Eval(runidbg_only) = parse_ok(&[
            "eval",
            "app.apk",
            "--method",
            "Lpkg/Demo;->run()V",
            "--runidbg",
        ]) else {
            panic!("eval --runidbg");
        };
        assert!(runidbg_only.use_runidbg);
        assert!(runidbg_only.runidbg_path.is_none());

        assert!(
            parse_err(&[
                "eval",
                "app.apk",
                "--method",
                "Lpkg/Sdk;->info()V",
                "--device",
                "iphone16"
            ])
            .contains("--device")
        );
        assert_eq!(
            parse_err(&[
                "eval",
                "app.apk",
                "--method",
                "Lpkg/Sdk;->info()V",
                "--runidbg=1"
            ]),
            "option `--runidbg` takes no value"
        );
        assert!(
            parse_err(&[
                "eval",
                "app.apk",
                "--method",
                "Lpkg/Sdk;->info()V",
                "--setup-call",
                "bad"
            ])
            .contains("--setup-call")
        );
        for flag in [
            "--device",
            "--runidbg",
            "--runidbg-path",
            "--setup-call",
            "--trace-limit",
            "--trace-program-only",
            "--trace-include",
            "--trace-exclude",
            "longs:",
            "shorts:",
            "chars:",
            "chars:codes:",
            "booleans:",
            "floats:",
            "doubles:",
            "strings:",
        ] {
            assert!(EVAL_USAGE.contains(flag), "EVAL_USAGE missing {flag}");
        }

        // Trace filter & limit flags imply `--trace`.
        let Command::Eval(tl) = parse_ok(&[
            "eval",
            "app.apk",
            "--method",
            "Lpkg/Sdk;->info()V",
            "--trace-limit",
            "unlimited",
            "--trace-program-only",
            "--trace-include",
            "pkg.Sdk",
            "--trace-include=Lpkg/Other;",
            "--trace-exclude",
            "noise",
        ]) else {
            panic!("eval trace opts");
        };
        assert!(tl.trace);
        assert_eq!(tl.trace_limit, None);
        assert!(tl.trace_program_only);
        assert_eq!(tl.trace_include, vec!["pkg.Sdk", "Lpkg/Other;"]);
        assert_eq!(tl.trace_exclude, vec!["noise"]);

        let Command::Eval(tl0) = parse_ok(&[
            "eval",
            "app.apk",
            "--method",
            "Lpkg/Sdk;->info()V",
            "--trace-limit=0",
        ]) else {
            panic!("eval trace limit 0");
        };
        assert!(tl0.trace);
        assert_eq!(tl0.trace_limit, None);

        let Command::Eval(tl_num) = parse_ok(&[
            "eval",
            "app.apk",
            "--method",
            "Lpkg/Sdk;->info()V",
            "--trace-limit",
            "12000",
        ]) else {
            panic!("eval trace limit num");
        };
        assert!(tl_num.trace);
        assert_eq!(tl_num.trace_limit, Some(12_000));

        assert!(
            parse_err(&[
                "eval",
                "app.apk",
                "--method",
                "Lpkg/Sdk;->info()V",
                "--trace-limit",
                "bogus"
            ])
            .contains("--trace-limit")
        );
        assert!(
            parse_err(&[
                "eval",
                "app.apk",
                "--method",
                "Lpkg/Sdk;->info()V",
                "--trace-include",
                "   "
            ])
            .contains("--trace-include")
        );
        assert!(
            parse_err(&[
                "eval",
                "app.apk",
                "--method",
                "Lpkg/Sdk;->info()V",
                "--trace-exclude",
                ""
            ])
            .contains("--trace-exclude")
        );

        // Single-pass `\uXXXX` unescaping: `\u005cu0041` decodes once to literal `\u0041` (not `A`).
        let Command::Eval(once_m) =
            parse_ok(&["eval", "app.dex", "--method", r"Lpkg/T;->\u005cu0041()I"])
        else {
            panic!("eval single unescape method");
        };
        assert_eq!(once_m.method.as_deref(), Some(r"Lpkg/T;->\u0041()I"));

        let Command::Eval(once_cn) = parse_ok(&[
            "eval",
            "app.dex",
            "--class",
            r"pkg.\u005cu0041",
            "--name",
            r"\u005cu0041",
            "--sig",
            r"()Lpkg/\u005cu0041;",
        ]) else {
            panic!("eval single unescape class/name/sig");
        };
        assert_eq!(once_cn.class.as_deref(), Some(r"pkg.\u0041"));
        assert_eq!(once_cn.name.as_deref(), Some(r"\u0041"));
        assert_eq!(once_cn.sig.as_deref(), Some(r"()Lpkg/\u0041;"));
    }

    #[test]
    fn resolve_resources_flag_for_decompile_and_export() {
        let Command::Decompile(d) = parse_ok(&["decompile", "--resolve-resources", "app.apk"])
        else {
            panic!("decompile");
        };
        assert!(d.resolve_resources);

        let Command::Decompile(d_default) = parse_ok(&["decompile", "app.apk"]) else {
            panic!("decompile");
        };
        assert!(!d_default.resolve_resources);

        let Command::Export(e) =
            parse_ok(&["export", "--resolve-resources", "-o", "out", "app.apk"])
        else {
            panic!("export");
        };
        assert!(e.resolve_resources);

        let Command::Export(e_default) = parse_ok(&["export", "-o", "out", "app.apk"]) else {
            panic!("export");
        };
        assert!(!e_default.resolve_resources);

        assert_eq!(
            parse_err(&["decompile", "--resolve-resources=1", "app.apk"]),
            "option `--resolve-resources` takes no value"
        );
        assert_eq!(
            parse_err(&["export", "--resolve-resources=1", "-o", "out", "app.apk"]),
            "option `--resolve-resources` takes no value"
        );
        assert!(DECOMPILE_USAGE.contains("--resolve-resources"));
        assert!(EXPORT_USAGE.contains("--resolve-resources"));
    }

    #[test]
    fn eval_wave15_flags_and_unpack_arguments() {
        let Command::Eval(e) = parse_ok(&[
            "eval",
            "app.apk",
            "--method",
            "Lpkg/Bot;->run(Landroid/content/Context;)Ljava/lang/String;",
            "--arg",
            "new:Lpkg/Bot;",
            "--arg",
            "context:",
            "--arg",
            "ctx:",
            "--arg",
            "new:pkg.Helper",
            "--capture-call",
            "Base64.decode",
            "--capture-call=Cipher.doFinal",
            "--mock-http",
            r#"https://c2.test/cmd={"ok":true}"#,
            "--mock-http=https://c2.test/bin=201:b64:SGVsbG8=",
        ]) else {
            panic!("eval w15");
        };
        assert_eq!(
            e.args,
            vec!["new:Lpkg/Bot;", "context:", "ctx:", "new:pkg.Helper"]
        );
        assert_eq!(e.capture_calls, vec!["Base64.decode", "Cipher.doFinal"]);
        assert_eq!(e.http_mocks.len(), 2);
        assert_eq!(e.http_mocks[0].url_prefix.as_ref(), "https://c2.test/cmd");
        assert_eq!(e.http_mocks[0].status, 200);
        assert_eq!(e.http_mocks[0].body, br#"{"ok":true}"#);
        assert_eq!(e.http_mocks[1].url_prefix.as_ref(), "https://c2.test/bin");
        assert_eq!(e.http_mocks[1].status, 201);
        assert_eq!(e.http_mocks[1].body, b"Hello");

        assert!(EVAL_USAGE.contains("--capture-call"));
        assert!(EVAL_USAGE.contains("--mock-http"));
        assert!(EVAL_USAGE.contains("context:"));
        assert!(EVAL_USAGE.contains("new:<Lpkg/Cls;>"));

        assert_eq!(parse_ok(&["unpack", "--help"]), Command::Help(UNPACK_USAGE));
        assert_eq!(parse_ok(&["unpack", "-h"]), Command::Help(UNPACK_USAGE));
        assert!(USAGE.contains("unpack <apk> -o <dir>"));

        let Command::Unpack(u) = parse_ok(&["unpack", "packed.apk", "-o", "out"]) else {
            panic!("unpack defaults");
        };
        assert_eq!(u, UnpackArgs::new("packed.apk", "out"));
        assert_eq!(u.fuel, DEFAULT_UNPACK_FUEL);
        assert_eq!(u.depth, MAX_DEPTH);
        assert!(!u.run_on_create);
        assert!(u.silent_logging);
        assert!(!u.json);

        let Command::Unpack(full) = parse_ok(&[
            "unpack",
            "packed.apk",
            "--output=stage2_out",
            "--app-class",
            "pkg.PackerApp",
            "--run-on-create",
            "--fuel",
            "99999999999",
            "--depth=32",
            "--no-jdk-helper",
            "--min-sdk",
            "28",
            "--device",
            "xiaomi14",
            "--runidbg-path",
            "/opt/runidbg-cli",
            "--mock",
            "Lpkg/A;->f()I=1",
            "--wire",
            "Lpkg/A;->x()V=Lprobe/B;->y()V",
            "--overlay",
            "extra.dex",
            "--capture-call",
            "Base64.decode",
            "--mock-http",
            "https://c2.test/cfg=ok",
            "--no-silent-logging",
            "--ignore-checksum",
            "--json",
        ]) else {
            panic!("unpack full");
        };
        assert_eq!(full.path, PathBuf::from("packed.apk"));
        assert_eq!(full.out_dir, PathBuf::from("stage2_out"));
        assert_eq!(full.app_class.as_deref(), Some("Lpkg/PackerApp;"));
        assert!(full.run_on_create);
        // `--fuel` is honored as given (99999999999), no upper cap.
        assert_eq!(full.fuel, 99_999_999_999);
        assert_eq!(full.depth, 32);
        assert_eq!(full.jdk, JdkChoice::Off);
        assert_eq!(full.min_sdk, Some(28));
        assert_eq!(full.device.as_deref(), Some("xiaomi14"));
        assert!(full.use_runidbg);
        assert_eq!(full.runidbg_path, Some(PathBuf::from("/opt/runidbg-cli")));
        assert_eq!(full.mocks.len(), 1);
        assert_eq!(full.wires.len(), 1);
        assert_eq!(full.overlays.len(), 1);
        assert_eq!(full.capture_calls, vec!["Base64.decode"]);
        assert_eq!(full.http_mocks.len(), 1);
        assert!(!full.silent_logging);
        assert!(full.ignore_checksum);
        assert!(full.json);

        let Command::Unpack(entry) = parse_ok(&[
            "unpack",
            "packed.apk",
            "-o",
            "out",
            "--entry",
            "provider",
        ]) else {
            panic!("unpack entry");
        };
        assert_eq!(entry.entry, UnpackEntry::Provider);
        assert_eq!(UnpackEntry::default(), UnpackEntry::Auto);
        let err = parse_err(&["unpack", "packed.apk", "-o", "out", "--entry", "nonsense"]);
        assert!(err.contains("--entry"), "{err}");

        assert_eq!(parse_err(&["unpack"]), "unpack needs an APK or DEX file");
        assert_eq!(
            parse_err(&["unpack", "packed.apk"]),
            "unpack needs -o <dir>"
        );
        assert_eq!(
            parse_err(&["unpack", "packed.apk", "-o", "out", "--run-on-create=1"]),
            "option `--run-on-create` takes no value"
        );
        assert!(
            parse_err(&["unpack", "packed.apk", "-o", "out", "--app-class", ""])
                .contains("--app-class")
        );

        let Command::Unpack(scripted) = parse_ok(&[
            "unpack",
            "packed.apk",
            "-o",
            "out",
            "--script",
            "hooks.js",
            "--preset",
            "dexguard",
        ]) else {
            panic!("unpack scripted");
        };
        assert_eq!(scripted.script, Some(PathBuf::from("hooks.js")));
        assert!(scripted.use_runidbg);
        assert!(!scripted.mocks.is_empty());
        assert!(!scripted.wildcard_mocks.is_empty());
    }

    #[test]
    fn vm_classes_arguments() {
        let Command::VmClasses { filter, all, json } = parse_ok(&["vm", "classes"]) else {
            panic!("vm classes");
        };
        assert!(filter.is_none());
        assert!(!all);
        assert!(!json);

        let Command::VmClasses { filter, all, json } =
            parse_ok(&["vm", "classes", "--filter", "Concurrent", "--all", "--json"])
        else {
            panic!("vm classes json");
        };
        assert_eq!(filter.as_deref(), Some("Concurrent"));
        assert!(all);
        assert!(json);

        assert_eq!(
            parse_err(&["vm", "classes", "--json=1"]),
            "option `--json` takes no value"
        );
    }
}
