# ktcheck

In-process Kotlin parser and compiler tool for the Kotlin recompile oracle (`docs/KOTLIN.md` §10.2).

Built and run against kotlinc's own `/usr/share/kotlin/lib/kotlin-compiler.jar` (never `kotlin-compiler-embeddable`, which relocates IntelliJ PSI classes and cannot load the bundled `compose-compiler-plugin.jar`). The jars beside `kotlin-compiler.jar` are the compiler's runtime class path only; every `compile` invocation passes `-no-stdlib -no-reflect` so only the request's `classpath` joins compilation.

## Build

```sh
tools/ktcheck/build.sh              # -> tools/ktcheck/build/classes
tools/ktcheck/build.sh <out-dir>    # -> <out-dir>
```

Environment overrides: `JAVAC`, `KOTLINC`, `KOTLIN_HOME`, `KOTLIN_COMPILER_JAR`.

## Invocation

On JDK 24 and newer, pass the two JVM options the `kotlinc` launcher uses to silence warnings:

```sh
java --enable-native-access=ALL-UNNAMED --sun-misc-unsafe-memory-access=allow \
    -cp tools/ktcheck/build/classes:/usr/share/kotlin/lib/kotlin-compiler.jar \
    ktcheck.Main <command> [args]
```

Commands:

- `version` — prints the Kotlin compiler version, compiler jar path, and JDK version object.
- `parse <input.json|-> [-o output.json]` — parses every Kotlin source with `KotlinLightParser` (K2's LightTree parser) and reports syntax errors per file with exact 0-based UTF-16 `start`/`end` offsets and 1-based `line`/`column`.
- `compile <input.json|-> [-o output.json]` — runs `K2JVMCompiler.exec` once with `-no-stdlib -no-reflect -Xrender-internal-diagnostic-names` plus the request's options, returning every diagnostic (with `factory`, `severity`, `source`, UTF-16 `start`/`end`, `line`, `column`, `message`) and the sorted binary names of `.class` files written to `output`.
- `self-test` — runs internal checks covering JSON, `version`, `parse` (with UTF-16 surrogate pairs), `compile` (success, diagnostic factory names and UTF-16 ranges, `-Xstring-concat=inline`, mixed `.kt`/`.java`), and two `@Composable` compilations in one JVM with `compose-compiler-plugin.jar`.
- `serve` — long-lived line-oriented JSON server amortising kotlinc's JVM start-up across all rounds.

Exit status: `0` when the command ran (kotlinc compile/parse errors are reported in JSON), `1` for unreadable or malformed input, `2` for bad CLI usage, `3` for failed `self-test` or an internal compiler error.

## JSON schemas

### `parse`

Input:

```json
{
  "sources": ["/path/to/File.kt"]
}
```

Output:

```json
{
  "kotlin": "2.4.21",
  "java": { "version": "...", "feature": 25, "vendor": "...", "vm": "...", "home": "..." },
  "units": [
    {
      "source": "/path/to/File.kt",
      "ok": true,
      "errors": []
    }
  ],
  "other": []
}
```

### `compile`

Input:

```json
{
  "sources": ["/path/to/File.kt", "/path/to/Helper.java"],
  "output": "/path/to/out/classes",
  "classpath": ["/path/to/android.jar", "/path/to/kotlin-stdlib-2.4.21.jar"],
  "plugins": ["/usr/share/kotlin/lib/compose-compiler-plugin.jar"],
  "flags": ["-nowarn", "-Xstring-concat=inline"],
  "module_name": "main",
  "jvm_target": "17",
  "jvm_default": "no-compatibility",
  "string_concat": "inline",
  "assertions": "jvm"
}
```

All fields except `sources` and `output` are optional. `flags` are passed verbatim to `K2JVMCompiler` (including `-Xplugin=...`, `-Xstring-concat=...`, `-jvm-target`, `-language-version`, `-api-version`, `-Xlambdas=class`, `-Xsam-conversions=class`). If neither `jvm_target` nor `flags` specifies `-jvm-target`, `-jvm-target 17` is added.

Output:

```json
{
  "kotlin": "2.4.21",
  "java": { ... },
  "options": ["-no-stdlib", "-no-reflect", "-Xrender-internal-diagnostic-names", ...],
  "exit_code": "OK",
  "success": true,
  "errors": 0,
  "warnings": 0,
  "classes_written": true,
  "classes": ["pkg.FileKt"],
  "diagnostics": [
    {
      "factory": "UNRESOLVED_REFERENCE",
      "code": "UNRESOLVED_REFERENCE",
      "severity": "ERROR",
      "kind": "ERROR",
      "source": "/path/to/File.kt",
      "start": 42,
      "end": 52,
      "position": 42,
      "line": 4,
      "column": 19,
      "line_end": 4,
      "column_end": 29,
      "column_utf16": 19,
      "message": "Unresolved reference 'unknownSym'."
    }
  ]
}
```

### `serve`

Identical line protocol to `tools/javacheck`:

1. Server prints `{"ready":true}` on stdout.
2. Client writes one JSON line per request: `{"command":"parse"|"compile","input":"<path>","stdout":"<path>","stderr":"<path>"}`.
3. Server writes command output to `stdout`, appends stderr to `stderr`, and prints `{"status":<code>}` on stdout.
4. EOF on stdin halts the server immediately. An internal error (`status == 3`) causes the server to exit after replying.
