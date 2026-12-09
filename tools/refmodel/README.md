# refmodel

The reference model for `dexrs-model`. For an APK, a DEX file or a DEX 041
container it prints every class definition with its superclass and interfaces,
and for every method, field, string and type that instructions reference, the
number of instructions that reference it. The numbers come from the per-DEX
symbol and reverse-reference index of the `dex-mcp` engine
(`github.com/arsylk/dex-mcp/index` via a local `replace` directive in `go.mod`, over
[`github.com/arsylk/dexfile`](https://github.com/arsylk/dexfile) v0.2.1), the
index this project validated against jadx. `dexrs-model` prints the same
listing from its own program model and compares the two
(`crates/dexrs-model/tests/refmodel_diff.rs`): on the fixtures against the
committed listings, on real applications by running this tool at test time.

```
cd tools/refmodel
GOWORK=off GOFLAGS=-mod=readonly GOPROXY=off go build -o bin/refmodel .   # bin/ is ignored by git
bin/refmodel [-o file] [-q] path
```

`path` is one DEX file, DEX 041 container or ZIP archive (APK, JAR). The
listing goes to standard output (or `-o file`); a summary with counts and the
elapsed time goes to standard error unless `-q` is given. The build needs no
network: `dex-mcp` is resolved from a local checkout through a `replace`
directive in `go.mod`, and `dexfile` from the module cache.

The exit status is 2 for a usage error and 1 when the listing cannot be
produced in full:

- the input is neither a DEX file nor a ZIP archive;
- an archive's DEX entries are past the limits of *Reading the input*, or one
  cannot be read;
- a header fails the checks of *Reading the input*, or a logical DEX file
  cannot be parsed;
- a class's `class_data_item`, an interface list or a code item cannot be
  read, or an instruction cannot be decoded;
- an instruction names an index outside its table (the index would count a
  site under no table entry, so the counts would not add up);
- the methods of a logical DEX file list more code than refmodel sweeps (see
  *Reading the input*);
- a referenced string is not well-formed MUTF-8 (see *Strings*);
- the listing cannot be written (a write or, for `-o file`, closing the file
  fails).

An incomplete `-o` file is removed. Unlike `tools/refdump`, refmodel prints no
error lines: a count over an artifact of which a part could not be read would
be wrong, not partial.

`go test` (with `GOWORK=off GOFLAGS=-mod=readonly`, as everywhere here) checks
the escaping and the string literals, the selection of an archive's DEX
entries, the header checks, the archive limits and the code budget, that a
failed write or close is the result and leaves no file behind, and, on every
fixture under `fixtures/dex`: that the class lines name the classes of the
fixture's `tools/refdump` listing in the same order; that every class line,
superclass and interfaces included, equals the one built from the
`Class descriptor`, `Superclass` and `Interfaces` entries that the fixture's
`dexdump -d -f` references (`fixtures/ref`) print; and that every count equals
the number of instructions those references print with that symbol, the key
built from the symbol's text as dexdump prints it rather than from the index.

## Format

The listing is ASCII text, one record per line, every line ending in `\n`,
fields separated by one space. No field contains a space. Integers are decimal
without leading zeros. There are two kinds of line: first every `class` line,
then every `xref` line.

```
class <descriptor> super=<descriptor>|- ifaces=<descriptor>[,<descriptor>...]|-
xref <kind> <key> <count>
```

### Class lines

One line per `class_def_item` of every logical DEX file. The logical files come
in load order, the order of `dexrs_container::Artifact::dex_entries` and of
`tools/refdump`: a DEX file given as `path` is one logical file; an archive
contributes its top-level `classes.dex`, `classes2.dex`, ... in numeric order
(`classesN.dex` for `N` of 2 or more without a leading zero; `classes10.dex`
follows `classes9.dex`), or, only when there is none at the top level, the same
names in subdirectories, ordered by directory and then number; a DEX 041
container (given as `path` or inside an archive) contributes every logical file
it holds, in order. Within a logical file the lines follow the `class_defs`
table. A class defined in several DEX files has a line in each.

`<descriptor>` is the class's type descriptor. `super=` is followed by the
descriptor of `superclass_idx`, or `-` when it is `NO_INDEX`. `ifaces=` is
followed by the descriptors of the `interfaces` type list in its order,
separated by commas, or `-` when `interfaces_off` is 0 or the list is empty.
A valid descriptor holds no comma, so the list is unambiguous.

The subclass and implementer sets of `docs/MODEL.md` §8 are not printed
separately. They are the first class line of each descriptor read the other
way round: the classes whose first line's `super=` or `ifaces=` names a type.
The first line is the definition that wins, the first in load order, as ART
loads it and as `docs/MODEL.md` §3 says; a later definition of the same
descriptor adds no edge, whatever supertypes its own line names. That is the
rule `crates/dexrs-model/tests/refmodel_diff.rs` applies.

### Xref lines

One line per referenced symbol whose count is not zero. `<kind>` is `field`,
`method`, `string` or `type`. The lines are ordered by kind, in that order,
and then by key, both compared byte by byte; since no key contains a space,
this is the plain byte order of the lines (`LC_ALL=C sort`).

| kind | key | counted instructions (opcode bytes) |
|---|---|---|
| `method` | `Lclass;->name(parameters)return` | `invoke-virtual`, `invoke-super`, `invoke-direct`, `invoke-static`, `invoke-interface` and their `/range` forms, `invoke-polymorphic` and `invoke-polymorphic/range` (`6e`..`72`, `74`..`78`, `fa`, `fb`) |
| `field` | `Lclass;->name:type` | every `iget*`, `iput*`, `sget*` and `sput*` (`52`..`6d`) |
| `type` | the type descriptor, such as `Ljava/lang/String;` or `[I` | `const-class`, `check-cast`, `instance-of`, `new-instance`, `new-array`, `filled-new-array`, `filled-new-array/range` (`1c`, `1f`, `20`, `22`..`25`) |
| `string` | the string as a JSON string literal (see *Strings*) | `const-string`, `const-string/jumbo` (`1a`, `1b`) |

The method key is built from the `method_id_item` and its prototype, the field
key from the `field_id_item`; `new-array` and `filled-new-array` count under the
array type they create (`[I`, `[[Ljava/lang/String;`). For `invoke-polymorphic`
the method index counts and its prototype index does not. Not counted at all:
`invoke-custom` and `invoke-custom/range` (call sites), `const-method-handle`,
`const-method-type`, and every reference that is not an instruction operand
(superclasses and interfaces, which the class lines give, annotations, encoded
values, debug information).

`<count>` is the number of referencing instructions in the whole artifact. A
key that several logical files reference has one line with the sum. The
instructions are those of the linear sweep, from code unit 0, over the code of
every method with code (`code_off` not zero) in the `class_data_item` of every
class definition, payload pseudo-instructions skipped. That is the engine's
reverse-reference index, and three rules follow from it: a code item that
several methods share counts once per method; a method listed twice in a
`class_data_item` (through a zero delta, which ART accepts) counts once per
listing; a class defined in several DEX files counts in each.

### Descriptors

Method, field and type keys and the descriptors of class lines are the bytes of
the file (the MUTF-8 bytes of the strings, never decoded), written exactly as
`tools/refdump` writes them: a byte from `0x21` to `0x7e` other than `\`
stands for itself, and every other byte (space, control bytes, `\`, `0x7f` and
every byte of `0x80` or more) is written `\xNN` with two lower-case hex digits.
`Lfx/smali/v040/Names;->a\x20b:I` is the field `a b` of the DEX 040 fixture.

### Strings

A string key is a JSON string literal of the string's UTF-16 code units, in
plain ASCII. The MUTF-8 bytes of the `string_data_item` (up to its terminating
zero byte) are decoded unit by unit: a byte `0x01`..`0x7f` is one unit, a byte
`110xxxxx` followed by one `10xxxxxx` byte is a unit of their 11 bits (`c0 80`
is `U+0000`), and a byte `1110xxxx` followed by two `10xxxxxx` bytes is a unit
of their 16 bits. A supplementary character is the two surrogate units MUTF-8
stores, and a lone surrogate stays what it is. Every unit is then written as
follows: `"` as `\"`, `\` as `\\`, any other unit from `0x21` to `0x7e` as
itself, and every other unit (`0x00`..`0x20`, the space included, and
`0x7f`..`0xffff`) as `\u` followed by four lower-case hex digits.

```
xref string "Hello,\u0020world" 2
xref string "\u00e9t\u00e9" 1
xref string "\ud83d\ude00\u0000\udc00" 1
```

are the strings `Hello, world`, `été` and U+1F600 followed by U+0000 and a
lone low surrogate.

Decoding the literal with a JSON parser gives back the units (JSON allows a
lone surrogate in a `\u` escape). Any other byte sequence is not MUTF-8, and
refmodel exits with an error naming the string when an instruction references
one; ART's verifier refuses such a file, so no loadable DEX file holds one.

### Example

`fixtures/dex/external-multidex.apk`, a part of the listing (`...` stands for
lines left out here):

```
class Lfixtures/Arith; super=Ljava/lang/Object; ifaces=-
class Lfixtures/ArrayOps; super=Ljava/lang/Object; ifaces=-
...
class Lfixtures/multidex/Dup; super=Ljava/lang/Object; ifaces=-
class Lfixtures/shapes/Shape; super=Ljava/lang/Object; ifaces=-
class Lfixtures/shapes/BaseShape; super=Ljava/lang/Object; ifaces=Lfixtures/shapes/Shape;
class Lfixtures/shapes/Circle; super=Lfixtures/shapes/BaseShape; ifaces=-
...
class Lfixtures/multidex/Callee; super=Ljava/lang/Object; ifaces=-
class Lfixtures/multidex/Dup; super=Ljava/lang/Object; ifaces=-
xref field Lfixtures/ArrayOps;->LONG_TABLE:[J 1
...
xref method Lfixtures/multidex/Callee;->compute(I)I 1
...
xref method Ljava/lang/Object;-><init>()V 37
...
xref string "emoji:\u0020\ud83d\ude00\u0020\ud83e\udd14\u0020\ud83d\ude80\u0020done" 1
xref string "hello\u0020constants" 1
...
xref type [I 23
...
```

The last two class lines are those of `classes2.dex`; `Lfixtures/multidex/Dup;`
is defined in both DEX files and has a line in each. `classes.dex` invokes
`Ljava/lang/Object;-><init>()V` 35 times and `classes2.dex` twice, so the
archive's listing has one line with 37.

## How the counts are made

refmodel reads its input as *Reading the input* below describes and builds
the `dex-mcp` index of every logical file with `index.Build`; it then
runs `BuildXrefs`, the engine's sweep over all code, and prints, for every
entry of the `method_ids`, `field_ids`, `string_ids` and `type_ids` tables, the
number of sites `Xrefs(kind, index)` returns. It does not open its input with
`engine.OpenArtifact`: the engine's artifact loader reads only the first
logical file of a DEX 041 container (`dexfile.Parse`), and it takes the
archive entries named `classes<digits>.dex` at the top level, so it would also
load `classes1.dex` and `classes02.dex`, which ART ignores, and never looks
into subdirectories. Neither the engine's `Xrefs` query is used: it looks a
method or field of a class defined in the DEX file up among that class's own
definitions, so a reference to an inherited member through a subclass would be
missed.

## Reading the input

refmodel finds the logical DEX files the way `dexrs-container` does and
refuses, with exit status 1, the inputs that it refuses for the reasons
below. The tool is an oracle for the fixtures and the real applications; on
other damaged input it reads what `dexfile` reads, and the differences that
remain are listed at the end of this section.

**Headers.** Every header is checked as `dexrs_format::Header::parse` checks
it, before `dexfile` parses the file: the magic `dex\n`, three digits and a
zero byte, with one of the versions 035, 037, 038, 039, 040 and 041; the whole
header inside the input; `header_size` 0x70, or 0x78 for version 041;
`endian_tag` 0x12345678; a `file_size` of at least `header_size` and at most
the bytes from the header to the end of the input (trailing bytes are
allowed). A file of a version before 041 is one logical file. In a version 041
container the headers are walked as `dexrs_format::container_sections` walks
them: the first `container_size` must lie within the input and hold the first
logical file, every next header follows the end of the previous logical file
until `container_size` is reached, and each must be a version 041 header that
passes the same checks, names its own offset as `header_offset` and names the
first header's `container_size`. Each logical file is then parsed with
`dexfile.ParseAt` over the whole buffer.

**Archives.** The DEX entries an archive contributes are held to the default
limits of `dexrs-container` (`ZipLimits::DEFAULT`) from the sizes its central
directory declares, before any of them is inflated: an entry holds at most
512 MiB; a deflated entry of more than 1 MiB inflates to at most 100 times its
compressed size; the deflated entries together inflate to at most 1 MiB plus
100 times their compressed bytes, bytes that several entries share counted
once; and all of them hold at most 4 GiB. While an entry is read it is held
to its declared size, so data that would inflate further cannot make refmodel
allocate more.

**Code.** The index keeps one site per referencing instruction per method
that lists the code, so a code item that thousands of methods list (through
zero-delta repeats, which ART accepts) would cost memory for every listing.
Before the sweep refmodel adds up the `insns_size` of the code item of every
method with code, once per listing, and refuses the logical file when the sum
passes twice the size in bytes of the buffer it is read from (the DEX file,
the container or the archive entry) plus 1,048,576 code units. Without shared
code items a file holds at most half a code unit per byte; the fixtures hold
at most 0.49, `pl.nask.mobywatel.apk` at most 0.20 and `com.hddoc.hink.apk`
0.23.

What still differs from `dexrs-container` on damaged input: Go's
`archive/zip` reads the archive, so refmodel refuses an entry whose CRC-32 does
not match or whose stored sizes differ, which `dexrs-container` accepts by
default as Android does, and it does not apply `dexrs-container`'s other
Android parity rules for damaged archives. Past the header checks refmodel
reads what `dexfile` reads and does not run a verifier, so a file that
`dexrs_format::Dex::verify` refuses can still be listed. `tools/refdump`, which
makes the same `dexfile` calls, applies none of the checks of this section.

## Regenerating the fixture references

The committed listings `fixtures/ref/<name>.refmodel.txt` (gzipped with
`gzip -n -9` as `<name>.refmodel.txt.gz` for the `external-*` set, like their
other references) are this tool's output for `fixtures/dex/<name>.dex` or
`.apk`. `scripts/build-fixtures.sh` rewrites the listings of the fixtures it
builds when `go vet` passes on this tool offline, which compiles it and its
tests against the `dex-mcp` checkout that `go.mod` names. Otherwise it keeps
the existing listings, warns, and reports a listing that no longer matches its
fixture's `refdump` listing as stale instead of failing. When the rewrite
fails, a full run puts back the listings it had set aside, warns that they may
be stale and fails. To rewrite them by hand, run

```
tools/refmodel/regen-fixtures.sh                    # every fixture
tools/refmodel/regen-fixtures.sh java-arith.dex ... # only these fixture files
```

It vets, tests and builds the tool into `tools/refmodel/bin`, then rewrites the
listings; `EXTERNAL_REF_GZIP=0` writes the external ones plain. The tests read
the fixtures' `refdump` listings and `dexdump` references, so regenerate those
first when a fixture changed (`scripts/build-fixtures.sh` does). The output is
deterministic, so an unchanged fixture gives an unchanged listing.
