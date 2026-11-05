# kmdump

The Kotlin metadata oracle for `dexrs-kotlin`. For an APK, a DEX file or a DEX
041 container it finds every class that carries a `kotlin.Metadata`
annotation, reads the annotation's elements with dexlib2 (smali-dexlib2
3.0.10), decodes them with JetBrains' `kotlin-metadata-jvm` 2.4.21
(`KotlinClassMetadata.readStrict`, and `readLenient` when the strict read
fails) and prints what it decoded as one JSON object keyed by class descriptor.
`dexrs-kotlin` decodes the same annotations with its own protobuf reader, and
its oracle test compares its structures with these files.

kmdump is one Java source file, `KmDump.java`, built against the jars of a jadx
distribution:

```
J=/opt/github/jadx/jadx-cli/build/install/jadx/lib
CP=$J/smali-dexlib2-3.0.10.jar:$J/guava-33.6.0-jre.jar:$J/kotlin-metadata-jvm-2.4.21.jar:$J/kotlin-stdlib-2.4.21.jar
javac --release 17 -Xlint:all -Werror -cp "$CP" -d tools/kmdump/build tools/kmdump/KmDump.java   # build/ is ignored by git
java -cp "tools/kmdump/build:$CP" KmDump [-o file] [-q] path
java -cp "tools/kmdump/build:$CP" KmDump --self-test
```

`path` is one DEX file, DEX 041 container or ZIP archive (APK, JAR). The JSON
goes to standard output (or `-o file`); a summary with counts and the elapsed
time goes to standard error unless `-q` is given. `--self-test` runs the tool's
own checks (escaping, layout and the measure of the JSON, type and annotation
rendering, flag lists, the selection of archive entries and their limits, the
header checks and the walk over the logical files of a container, the reading
of the annotation's elements, the error entries of hostile metadata and of the
limits on an entry, and a class written with `kotlin-metadata-jvm` and read
back through an annotation) and exits 0 when they pass. The exit status is 2
for a usage error and 1 when the input is neither a DEX file nor a ZIP archive,
an archive's DEX entries are past the limits of *Which classes* or one cannot
be read, a header fails the checks of *Which classes*, a logical DEX file
cannot be read, the heap runs out outside the decoding of a class (`kmdump:
<path>: out of memory: ...`), or the output cannot be written; an incomplete
`-o` file is removed. A class whose metadata cannot be decoded does not fail
the run: its entry says so (see `lenient` and `error`).

## Which classes

The logical DEX files are read in load order, the order of
`dexrs_container::Artifact::dex_entries` and `tools/refdump`: a DEX file given
as `path` is one logical file; an archive contributes its top-level
`classes.dex`, `classes2.dex`, ... in numeric order (`classesN.dex` for `N` of
2 or more without a leading zero), or, only when there is none at the top
level, the same names in subdirectories, ordered by directory and then number;
a DEX 041 container contributes every logical file it holds. Every header is
checked as `dexrs_format::Header::parse` checks it, before dexlib2 opens the
file: the magic `dex\n`, three digits and a zero byte, with one of the
versions 035, 037, 038, 039, 040 and 041; the whole header inside the input;
`header_size` 0x70, or 0x78 for version 041; `endian_tag` 0x12345678; a
`file_size` of at least `header_size` and at most the bytes from the header to
the end of the input (trailing bytes are allowed). A file of a version before
041 is one logical file. The headers of a version 041 container are walked as
`dexrs_format::container_sections` walks them: the first `container_size` must
lie within the input and hold the first logical file, the next header follows
the end of the previous logical file until `container_size` is reached, and
each must be a version 041 header that passes the same checks, names its own
offset as `header_offset` and names the first header's `container_size`. A
header that fails is an error naming its offset and field, and the run exits
1. Each logical file is opened over the whole buffer at its header offset with
the `DexBackedDexFile` constructor that dexlib2's own `ZipDexContainer` uses
for containers, so its offsets resolve from the start of the container. Every class definition whose class annotations include one of
type `Lkotlin/Metadata;` is reported. A descriptor defined more than once is
reported for its first definition in load order only, as ART loads it; the
later definitions are skipped and counted in the summary, whether or not they
carry metadata.

kmdump reads archives with `java.util.zip.ZipFile`, without the Android parity
rules of `dexrs-container`. The chosen DEX entries are held to the default
limits of `dexrs-container` (`ZipLimits::DEFAULT`) from the sizes the central
directory declares, before any of them is read: an entry holds at most
512 MiB; a deflated entry of more than 1 MiB inflates to at most 100 times its
compressed size; the deflated entries together inflate to at most 1 MiB plus
100 times their compressed sizes; and all of them hold at most 4 GiB. While an
entry is read it is held to its declared size (512 MiB when it declares none),
so data that would inflate further cannot make kmdump allocate more. `ZipFile`
does not say where an entry's data lies, so where `dexrs-container` counts the
compressed bytes that several entries share once, kmdump counts them once per
entry. It is an oracle for the fixtures and the real applications, not a
reader of hostile archives.

The annotation's elements `k` (int), `mv` (int array), `d1` and `d2` (string
arrays), `xs` and `pn` (strings) and `xi` (int) are read as the DEX file
stores them; any other element (such as the old `bv`) is ignored. They are
handed to `kotlin.metadata.jvm.JvmMetadataUtil.Metadata(k, mv, d1, d2, xs, pn,
xi)`, which supplies `kotlin.Metadata`'s defaults (`k` 1, `xi` 0, empty arrays
and strings) for the absent ones, and then to `KotlinClassMetadata.readStrict`;
if that throws, to `readLenient`. dexlib2 decodes MUTF-8 into Java strings
unit for unit, so `d1` reaches `kotlin-metadata-jvm` exactly as the file stores
it.

## Format

The output is one JSON object in plain ASCII with a final newline. It is
always written the same way: two spaces of indentation per level, one object
member per line, `"name": value`; an array whose elements are all strings,
numbers, booleans or `null` is written on one line (`["PUBLIC", "FINAL"]`,
`[2, 4, 0]`), any other array one element per line; empty objects and arrays
are `{}` and `[]`. In strings, `"` is written `\"`, `\` is written `\\`, every
other UTF-16 unit from `0x20` to `0x7e` stands for itself, and every other unit
is `\u` and four lower-case hex digits. A fixture without Kotlin classes gives
`{}`.

The top-level members are the reported classes, keyed by class descriptor
(`Lfx/kotlin/basics/BasicsKt;`) and sorted by descriptor in UTF-16 unit order.
Every member of every object below is always present, in the order shown;
`T | null` marks the ones that may be `null`. A JSON reader should not rely on
the order, but the files keep it so that they diff well.

### Class entry

```
{
  "header": {
    "k": int | null,                 the annotation's elements as stored,
    "mv": [int, ...] | null,         null when the element is absent
    "xi": int | null,
    "xs": string | null,
    "pn": string | null
  },
  "kind": string | null,             "Class", "FileFacade", "SyntheticClass",
                                     "MultiFileClassFacade", "MultiFileClassPart"
                                     or "Unknown": the KotlinClassMetadata subclass
  "metadataVersion": string | null,  KotlinClassMetadata.getVersion().toString(): "2.4.0"
  "lenient": bool,                   true when readStrict threw and readLenient was used
  ...                                the members of the kind, below
}
```

When `readLenient` throws as well, `kind` and `metadataVersion` are `null`,
`lenient` is `true`, and the only member after them is
`"error": "<exception class>: <message>"` with the exception `readLenient`
threw (the class name alone when it has no message). An element of another
type than `kotlin.Metadata` gives it (`k` as a string, say) is an error of the
same shape with `lenient` `false`: `"error": "element k is not an int"`; the
header shows that element as `null`.

`kotlin-metadata-jvm` decodes some flags only when kmdump asks for them, so
metadata that reads without error can still throw while kmdump writes its
members. A visibility or class kind of 7 has no enum constant and throws a
`java.lang.NullPointerException` there. kmdump then drops the members it wrote
and gives the entry the same shape, with `lenient` naming the read it used and
`error` naming the exception. Errors count too. The library follows type table
ids by plain recursion, so a type whose outer type is itself overflows the
stack in both reads, and the entry gets `"lenient": true` and
`"error": "java.lang.StackOverflowError"`. The library also expands every
reference to a type table entry into a new tree, so a table whose entries name
the previous entry twice grows exponentially: a class of under 1 KB can stand
for millions of types. Two limits keep such a class from swamping the output,
and the entry of a class past either one gets the same shape, with `lenient`
naming the read used and an `error` that is the limit alone:

- at most 262,144 types per class, the bound of `dexrs_kotlin::MAX_TYPES`:
  every type kmdump writes counts, nested ones (arguments, outer, abbreviated
  and flexible upper bound types) included, and the 262,145th gives
  `"error": "kmdump: more than 262144 types"`;
- at most 4,194,304 characters of JSON per entry, measured as kmdump would
  write the entry on its own (without indentation around it or a final
  newline): a longer entry gives
  `"error": "kmdump: the entry is longer than 4194304 characters"`. kmdump
  stops writing type strings as soon as they alone pass the limit, since each
  one appears in the entry between quotes.

The largest class of `pl.nask.mobywatel.apk` writes 127,650 characters, and
its longest type string has 294. When both limits are passed, the error names
the first one kmdump reaches, so a consumer should check that `error` is
present. The library's own expansion comes before either limit: a table of 22
such levels makes it build some 16 million types (about 4 GB), and deeper ones
fill the heap. Running out of memory while one class is decoded or written is
that class's error too (`"error": "java.lang.OutOfMemoryError: Java heap
space"`); unlike the other entries it depends on the heap size. Only a linkage
error, or a virtual machine error other than a stack overflow or running out of
memory, ends the run, because those are faults of the tool rather than of the
class. No fixture class needs any of these error entries. The self-test covers
each of them, except that for running out of memory it checks only that this is
the class's error.

Members by kind, after `lenient`:

| kind | members |
|---|---|
| `Class` | `name`, `flags`, `typeParameters`, `supertypes`, `constructors`, `functions`, `properties`, `typeAliases`, `nestedClasses`, `companionObject`, `sealedSubclasses`, `enumEntries`, `inlineClassUnderlyingPropertyName`, `inlineClassUnderlyingType`, `moduleName`, `anonymousObjectOriginName`, `localDelegatedProperties` |
| `FileFacade` | `functions`, `properties`, `typeAliases`, `moduleName`, `localDelegatedProperties` |
| `MultiFileClassPart` | `facadeClassName`, `functions`, `properties`, `typeAliases`, `moduleName`, `localDelegatedProperties` |
| `MultiFileClassFacade` | `partClassNames` |
| `SyntheticClass` | `isLambda`, `function` |
| `Unknown` | none |

- `name`: the `KmClass` name, a Kotlin class name as the API writes it:
  packages separated by `/`, nested classes by `.` (`fx/kotlin/classes/Shape.Circle`),
  a local class's name starting with `.`.
- `flags`: a list of flag names, see *Flags*.
- `typeParameters`: a list of type parameter objects.
- `supertypes`, `inlineClassUnderlyingType`: type strings, see *Types*
  (`inlineClassUnderlyingType` is `string | null`).
- `constructors`, `functions`, `properties`, `typeAliases`,
  `localDelegatedProperties`: lists of the objects below, in metadata order.
- `nestedClasses`: the simple names of the nested classes (`KmClass.getNestedClasses()`).
- `companionObject`: `string | null`, the companion's simple name.
- `sealedSubclasses`, `partClassNames`: class names. `facadeClassName`: a class name.
- `enumEntries`: the names of the enum entries (`KmClass.getKmEnumEntries()`).
- `inlineClassUnderlyingPropertyName`: `string | null`.
- `moduleName`: `string | null`, the JVM module name: `main` for the fixtures'
  own classes, `kotlin-stdlib` for the anonymous objects that inline functions
  of the standard library copy into them (`Delegates.observable`'s).
- `anonymousObjectOriginName`: `string | null` (JVM extension).
- `isLambda`: `KotlinClassMetadata.SyntheticClass.isLambda()`. `function`: the
  lambda's function object, or `null` when the class is not a lambda.

### Declarations

```
constructor:     { "flags": [...], "valueParameters": [...], "signature": string | null }
function:        { "name": string, "flags": [...], "typeParameters": [...],
                   "receiverParameterType": type | null, "valueParameters": [...],
                   "returnType": type, "signature": string | null,
                   "lambdaClassOriginName": string | null }
property:        { "name": string, "flags": [...], "getterFlags": [...],
                   "setterFlags": [...] | null, "typeParameters": [...],
                   "receiverParameterType": type | null, "returnType": type,
                   "setterParameter": valueParameter | null,
                   "fieldSignature": string | null, "getterSignature": string | null,
                   "setterSignature": string | null,
                   "syntheticMethodForAnnotations": string | null,
                   "syntheticMethodForDelegate": string | null }
valueParameter:  { "name": string, "flags": [...], "type": type, "varargElementType": type | null }
typeParameter:   { "id": int, "name": string, "variance": "INVARIANT" | "IN" | "OUT",
                   "flags": [...], "upperBounds": [type, ...] }
typeAlias:       { "name": string, "flags": [...], "typeParameters": [...],
                   "underlyingType": type, "expandedType": type }
```

`returnType` of a property is its type, as the API names it. `setterFlags` is
`null` for a property without a setter (`KmProperty.getSetter()`), and
`setterParameter` is `null` when the metadata names no setter parameter.
Signatures are the JVM extension's, as `JvmMethodSignature.toString()` writes
them (`getX()I`, `<init>(Ljava/lang/String;)V`) and `JvmFieldSignature.toString()`
(`x:I`). `receiverParameterType` is the receiver of an extension function or
property.

### Flags

A `flags` list holds the enum-valued attributes as their constant names, then,
in this order, the name of every boolean attribute that is true:

| declaration | enum attributes | boolean attributes |
|---|---|---|
| class | `Visibility`, `Modality`, `ClassKind` | `isInner`, `isData`, `isExternal`, `isExpect`, `isValue`, `isFunInterface`, `hasEnumEntries`, `hasAnnotations`, `hasMethodBodiesInInterface`, `isCompiledInCompatibilityMode` |
| constructor | `Visibility` | `isSecondary`, `hasNonStableParameterNames`, `hasAnnotations` |
| function | `Visibility`, `Modality`, `MemberKind` | `isOperator`, `isInfix`, `isInline`, `isTailrec`, `isExternal`, `isSuspend`, `isExpect`, `hasNonStableParameterNames`, `hasAnnotations` |
| property | `Visibility`, `Modality`, `MemberKind` | `isVar`, `isConst`, `isLateinit`, `hasConstant`, `isExternal`, `isDelegated`, `isExpect`, `hasAnnotations`, `isMovedFromInterfaceCompanion` |
| getter, setter (`getterFlags`, `setterFlags`) | `Visibility`, `Modality` | `isNotDefault`, `isExternal`, `isInline`, `hasAnnotations` |
| value parameter | | `declaresDefaultValue`, `isCrossinline`, `isNoinline`, `hasAnnotations` |
| type parameter | | `isReified` |
| type alias | `Visibility` | `hasAnnotations` |

The constant names are those of `kotlin.metadata`: `Visibility` is `INTERNAL`,
`PRIVATE`, `PROTECTED`, `PUBLIC`, `PRIVATE_TO_THIS` or `LOCAL`; `Modality` is
`FINAL`, `OPEN`, `ABSTRACT` or `SEALED`; `ClassKind` is `CLASS`, `INTERFACE`,
`ENUM_CLASS`, `ENUM_ENTRY`, `ANNOTATION_CLASS`, `OBJECT` or `COMPANION_OBJECT`;
`MemberKind` is `DECLARATION`, `FAKE_OVERRIDE`, `DELEGATION` or `SYNTHESIZED`.
The boolean names are the API's attribute names (`Attributes`, and
`JvmAttributes` for `hasMethodBodiesInInterface`,
`isCompiledInCompatibilityMode` and `isMovedFromInterfaceCompanion`);
`hasAnnotations` is the `HAS_ANNOTATIONS` bit of the declaration's flags (read
through `JvmAttributes.getHasAnnotationsInBytecode`, and for a type alias
through `Attributes.getHasAnnotations`). Every value is the one the API
reports, the defaults it applies to absent flag fields included.

```
"flags": ["PUBLIC", "FINAL", "CLASS", "isData"]
```

### Types

A type is a string built from the `KmType`, in this order:

1. every type annotation of the JVM extension (`JvmExtensionsKt.getAnnotations`),
   each followed by a space: `@`, the class name, `(`, the arguments in the
   order of the annotation's argument map separated by `, `, each as its name,
   ` = ` and its value, and `)`: `@kotlin/ExtensionFunctionType() `,
   `@kotlin/ParameterName(name = StringValue("x")) `. A value is written as
   `KmAnnotationArgument.toString()` writes it, except that a string or char
   value is quoted and escaped:
   - `StringValue(<s>)` and `CharValue(<s>)`, where `<s>` is the string, or
     the one char, as a JSON string literal escaped as the strings of this
     file are (`"`, `\`, the units `0x20`..`0x7e`, `\u` and four hex digits
     for the rest): `StringValue("a\"b")`, `CharValue("x")`,
     `StringValue("l1\u000al2")`;
   - `ByteValue(-3)`, `ShortValue(-7)`, `IntValue(42)`, `LongValue(-5)`,
     `BooleanValue(true)`, and the unsigned `UByteValue(255)`,
     `UShortValue(65535)`, `UIntValue(4294967295)` and
     `ULongValue(18446744073709551615)` in decimal;
   - `FloatValue(<f>)` and `DoubleValue(<d>)` as Java's `Float.toString` and
     `Double.toString` write them: `FloatValue(1.5E-5)`, `FloatValue(NaN)`,
     `DoubleValue(1.0E7)`, `DoubleValue(-0.0)`;
   - `KClassValue(<class name>)`; for an array class literal of n
     dimensions, `ArrayKClassValue(`, then `kotlin/Array<` n times, the class
     name, `>` n times and `)`:
     `ArrayKClassValue(kotlin/Array<kotlin/Array<kotlin/String>>)`;
   - `EnumValue(<enum class name>.<entry name>)`;
   - `AnnotationValue(<annotation>)`, the nested annotation as in this step;
   - `ArrayValue([<value>, ...])`.

   Class, argument and entry names are written as they are, as everywhere in
   a type string. Before kmdump wrote string arguments this way it used the
   library's `toString()`, which puts them between quotes without escaping
   them, so `s = "a\", q = \"b"` and the two arguments `s = "a"`, `q = "b"`
   were written alike;
2. `/* raw */ ` when the JVM extension marks the type raw;
3. `suspend ` when the type is a suspend function type;
4. the classifier: for a class, its class name (`kotlin/collections/List`); for
   a type alias, its name followed by `^` (`fx/kotlin/special/Callback^`); for a
   type parameter, its name (`T`), found by its id among the type parameters of
   the declaration being written (the function, property, type alias or
   lambda function) and then of the class whose metadata this is (the class's
   own type parameter bounds and its supertypes, constructors and members),
   or `T#<id>` when neither declares that id. When the type has an outer type
   (`Outer<A>.Inner<B>`), the outer type is written first, then `.`, then the
   part of the class name after its last `.`;
5. the arguments, when there are any: `<`, the projections separated by `, `,
   `>`; a projection is `*` for a star projection, else `in ` or `out ` for
   that variance (nothing for an invariant one) followed by the type;
6. `?` when the type is nullable;
7. ` & Any` when it is definitely non-null;
8. ` /* = ` the abbreviated type ` */` when the type is the expansion of a type
   alias (`kotlin/Function1<kotlin/Int, kotlin/Unit> /* = fx/kotlin/special/Callback^ */`);
9. `..` and the upper bound when the type is flexible (a platform type,
   `kotlin/String..kotlin/String?`); the flexibility id is not written.

```
"type": "@kotlin/ExtensionFunctionType() kotlin/Function1<java/lang/StringBuilder /* = kotlin/text/StringBuilder^ */, kotlin/Unit>"
"type": "suspend kotlin/Function2<kotlin/Int, kotlin/coroutines/Continuation<kotlin/Int>, kotlin/Any?>"
"returnType": "kotlin/Function1<kotlin/Int, kotlin/Unit> /* = fx/kotlin/special/Callback^ */"
```

The fixtures use every step but 2, 7 and 9, and no type with an outer type.
Their type annotations, and those of `pl.nask.mobywatel.apk`, have no
arguments (`@kotlin/ExtensionFunctionType()`,
`@kotlin/jvm/internal/EnhancedNullability()`).
They do hold `T#<id>`: `fx/kotlin/generics/Box.Peek`, an inner class, returns
its outer class's `T` (`T#0`), and local and anonymous classes such as
`CoroutinesKt$drive$1` and the copies of `Delegates.observable`'s object name the
type parameters of the function around them.

## Regenerating the fixture references

The committed files `fixtures/ref/<name>.kotlin-metadata.json` (gzipped with
`gzip -n -9` as `<name>.kotlin-metadata.json.gz` for the `external-*` set, like
their other references) are this tool's output for `fixtures/dex/<name>.dex`
or `.apk`, `{}` for the fixtures without Kotlin classes.
`scripts/build-fixtures.sh` rewrites the files of the fixtures it builds when
the jars are present (and otherwise keeps the existing ones and warns); to
rewrite them by hand, run

```
tools/kmdump/regen-fixtures.sh                       # every fixture
tools/kmdump/regen-fixtures.sh kotlin-basics.dex ... # only these fixture files
```

It compiles the tool into `tools/kmdump/build`, runs `--self-test`, then
rewrites the files. The jars are found in `JADX_LIB` (default
`/opt/github/jadx/jadx-cli/build/install/jadx/lib`), or `KMDUMP_CP` gives the
whole classpath; `EXTERNAL_REF_GZIP=0` writes the external files plain. The
output is deterministic, so an unchanged fixture gives an unchanged file.
