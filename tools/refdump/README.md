# refdump

The reference dumper for the dex-rs instruction decoder. It decodes every
instruction of every method with code in an APK, a DEX file or a DEX 041
container with the Go decoder of
[`github.com/arsylk/dexfile`](https://github.com/arsylk/dexfile) v0.2.1, whose
decoder was validated against `dexdump` on a Play Store application, and prints
one line per instruction in a canonical format that depends on no decoder's text
output: positions, opcodes, widths and operands as plain integers. dex-rs prints
the same format from `dexrs-insn` and diffs the two listings
(`crates/dexrs-insn/tests/refdump_diff.rs`), on the fixtures against committed
listings and on real applications by running this tool at test time.

```
cd tools/refdump
go build -o bin/refdump .        # bin/ is ignored by git
bin/refdump [-o file] [-q] path...
```

Each `path` is a DEX file, a DEX 041 container or a ZIP archive (APK, JAR). The
listing goes to standard output (or `-o file`); a summary with counts and the
elapsed time goes to standard error unless `-q` is given. The exit status is 1
when an input cannot be read as a DEX file or a ZIP archive, an archive entry
cannot be read, or the listing cannot be written in full (a write or, for
`-o file`, closing the file fails); an incomplete `-o` file is removed.
Problems inside a DEX file are reported in the listing (see *Error lines*) and
dumping goes on.

`go test` (with `GOWORK=off GOFLAGS=-mod=readonly`, as everywhere here) checks
that a failed write or close is the result and leaves no file behind, and pins
the selection of an archive's DEX entries described below.

## Format

The listing is ASCII text, one record per line, every line ending in `\n`,
fields separated by one space. Integers are decimal without leading zeros,
negative values with a leading `-`. There are four kinds of line, in this
nesting:

```
dex <label>
class <class_def_idx> <descriptor>
method <method_idx> <descriptor> <code_off> <registers> <ins> <outs> <insns_size> <tries_size>
<offset> <opcode> <width> [<operand> ...]
```

**`dex`**: one line per logical DEX file, in load order. `<label>` is the file
name (without directories) of a DEX file given on the command line, or the
archive entry name of a DEX file in an archive. An archive contributes its
top-level `classes.dex`, `classes2.dex`, ... in numeric order (`classesN.dex`
for `N` of 2 or more without a leading zero; `classes10.dex` follows
`classes9.dex`); only when there is none at the top level, the same names in
subdirectories, ordered by directory and then number. This is the order of
`dexrs_container::Artifact::dex_entries`. A DEX 041 container that holds more
than one logical file contributes one `dex` line per logical file, labelled
`<name>#<n>` with `n` counting from 0.

**`class`**: one line per `class_def_item`, in `class_defs` order, whether or
not the class has methods with code. `<class_def_idx>` is its index and
`<descriptor>` the descriptor of its type, such as `Lfx/smali/payloads/Payloads;`.

**`method`**: one line per method with code (`code_off` not zero) of the class
above it: the direct methods, then the virtual methods, each in `class_data_item`
order. `<method_idx>` is the `method_ids` index, `<descriptor>` is
`Lclass;->name(parameters)return` built from the method's `method_id_item` and
prototype, and the numbers after it are the code item's offset and its
`registers_size`, `ins_size`, `outs_size`, `insns_size` (in code units) and
`tries_size`.

**Instructions**: the linear sweep over the method's `insns` from code unit 0,
one line per instruction or payload pseudo-instruction, each starting where the
previous one ends, until `insns_size` code units are covered. `<offset>` is the
position in code units, `<opcode>` the opcode byte as two lower-case hex digits
(`00` to `ff`; an undefined opcode byte is printed as it is and is one code
unit wide, a `nop` whose high byte is not a payload identifier is `00`), and
`<width>` the size in code units. For a payload, `<opcode>` is instead the whole
identifying code unit as four hex digits: `0100` (packed-switch), `0200`
(sparse-switch), `0300` (fill-array-data).

### Strings in header lines

Labels and descriptors are the bytes of the file (the MUTF-8 bytes of the
strings, without decoding them), written so that every field is one token of
plain ASCII: a byte from `0x21` to `0x7e` other than `\` stands for itself, and
every other byte (space, control bytes, `\`, `0x7f` and every byte of `0x80`
or more) is written `\xNN` with two lower-case hex digits. `L\xc3\xa9t;` is the
descriptor `Lét;`.

### Operands

The operands follow the format of the opcode in a fixed order: registers first,
then the literal, then the index, then the second index, then the branch or
payload offset. Only the operands the format has are printed.

| format | operands | meaning |
|---|---|---|
| `10x` | none | also every undefined opcode |
| `12x`, `22x`, `32x` | `A B` | registers vA, vB |
| `11x` | `A` | register vAA |
| `11n`, `21s`, `21h`, `31i`, `51l` | `A literal` | register, literal |
| `23x` | `A B C` | registers vAA, vBB, vCC |
| `22b`, `22s` | `A B literal` | registers, literal |
| `10t`, `20t`, `30t` | `offset` | branch offset |
| `21t`, `31t` | `A offset` | register, branch or payload offset |
| `22t` | `A B offset` | registers, branch offset |
| `21c`, `31c` | `A index` | register, string/type/field/method handle/proto index |
| `22c` | `A B index` | registers, type or field index |
| `35c` | `count r1 .. rN index` | `count` (0 to 5) registers vC, vD, vE, vF, vG in order, then the index |
| `45cc` | `count r1 .. rN index proto` | as `35c`, then the prototype index |
| `3rc` | `count first index` | the range of `count` registers from `first` |
| `4rcc` | `count first index proto` | as `3rc`, then the prototype index |

Literals are the value the instruction uses, sign-extended to 64 bits and
printed signed: the 4, 8, 16 or 32 bits of `11n`, `22b`, `21s`/`22s` and `31i`
sign-extended (`const-wide/16` and `const-wide/32` included), `BBBB << 16` for
`const/high16` (sign-extended from 32 bits), `BBBB << 48` for
`const-wide/high16`, and the 64 bits of `51l`. Branch and payload offsets are
the signed offsets in code units relative to the instruction, as stored.
Indices are unsigned, as stored.

### Payloads

| payload | operands after `<width>` |
|---|---|
| `0100` packed-switch | `size first_key target1 .. targetN` |
| `0200` sparse-switch | `size key1 .. keyN target1 .. targetN` |
| `0300` fill-array-data | `element_width element_count element1 ..` |

Keys and first keys are signed 32-bit values; switch targets are signed
offsets in code units relative to the switch instruction that uses the payload,
as stored. A fill-array-data element is an unsigned little-endian integer of
`element_width` bytes when the width is 1, 2, 4 or 8, and for any other width
every data byte is printed on its own. The padding byte of an odd-length table
is not printed.

### Error lines

What cannot be read is reported in place and does not stop the listing:

```
dex <label> error                  the logical DEX file cannot be opened
class <class_def_idx> error        the class descriptor cannot be read
class <class_def_idx> <descriptor> error   the class_data_item cannot be read
method <method_idx> error          the method descriptor cannot be built
method <method_idx> <descriptor> error     the code item cannot be read
<offset> error                     no instruction can be decoded at offset; the method ends here
```

Neither decoder's error message is part of the format, so two listings agree
exactly when both decoders stop at the same place.

### Example

`fixtures/dex/smali-payloads.dex`, the start of the listing:

```
dex smali-payloads.dex
class 0 Lfx/smali/payloads/Payloads;
method 0 Lfx/smali/payloads/Payloads;->fills()V 584 8 0 0 148 0
0 12 1 0 3
1 23 2 1 0 4
3 26 3 1 53
...
55 0e 1
56 0300 6 1 3 1 254 127
```

`0 12 1 0 3` is `const/4 v0, #int 3`; `1 23 2 1 0 4` is
`new-array v1, v0, type@0004`; `3 26 3 1 53` is `fill-array-data v1` with its
payload 53 code units ahead, at 56: a table of 3 one-byte elements 1, 254, 127.

## Regenerating the fixture references

The committed listings `fixtures/ref/<name>.refdump.txt` (gzipped with
`gzip -n -9` as `<name>.refdump.txt.gz` for the `external-*` set, like their
other references) are this tool's output for `fixtures/dex/<name>.dex` or
`.apk`. `scripts/build-fixtures.sh` rewrites the listings of the fixtures it
builds when a `go` is on `PATH` (and otherwise keeps the existing ones and
warns); to rewrite them by hand, run

```
tools/refdump/regen-fixtures.sh                    # every fixture
tools/refdump/regen-fixtures.sh java-arith.dex ... # only these fixture files
```

It vets, tests and builds the tool into `tools/refdump/bin`, then rewrites the
listings; `EXTERNAL_REF_GZIP=0` writes the external ones plain. The output is
deterministic, so an unchanged fixture gives an unchanged listing.
