#!/usr/bin/env bash
# Builds every fixture under fixtures/src into fixtures/dex and records
# reference output under fixtures/ref. The output directories are wiped and
# rebuilt, nothing machine specific (absolute paths, timestamps) ends up in
# the result, so running the script twice yields identical trees.
#
# Needs: javac, kotlinc, d8, dexdump, java, gzip, unzip, and the
# smali/baksmali, r8 and kotlin-stdlib jars of a jadx distribution (override
# with SMALI_CP, R8_JAR, KOTLIN_STDLIB). An android.jar is picked from the
# Android SDK when one is installed and used as the --lib of d8 and R8;
# otherwise the JDK is used. Go 1.27.1 or newer (the version
# tools/refdump/go.mod names) is needed to rebuild the refdump listings; without
# a go on PATH the script keeps the listings it finds and warns that those of
# the rebuilt fixtures may be stale. The same holds for the two oracles of
# Phase 2: Go and the dex-mcp checkout that tools/refmodel/go.mod names for the
# refmodel listings, which the script checks by running go vet on the tool
# offline (it compiles the tool and its tests), and one each of the
# smali-dexlib2, guava, kotlin-metadata-jvm and kotlin-stdlib jars under
# JADX_LIB (or KMDUMP_CP) for the Kotlin metadata files of tools/kmdump; without
# them the outputs found are kept, with a warning, and the final verification
# reports the ones that no longer fit their fixture as stale instead of
# failing. While a tool rewrites its outputs the old ones are set aside, and
# when it fails, or the run stops early, those of the fixtures in fixtures/dex
# that are left without one are put back, with a warning that they may be
# stale.
#
# Inputs and outputs:
#   fixtures/src/java/<set>/**/*.java    javac -g -parameters --release 17, then
#     (except harness/**)                d8 --debug   -> fixtures/dex/java-<set>.dex
#                                        d8 --release -> fixtures/dex/java-<set>.release.dex
#                                        R8 --release -> fixtures/dex/java-<set>.r8.dex
#                                        (keep-everything config: fixtures/src/java/r8-default.cfg)
#   fixtures/src/kotlin/<set>/**/*.kt    kotlinc -jvm-target 17, then
#                                        d8 --debug   -> fixtures/dex/kotlin-<set>.dex
#                                        R8 --release -> fixtures/dex/kotlin-<set>.r8.dex
#                                        (keep-everything config: fixtures/src/kotlin/r8-default.cfg;
#                                         stdlib and classpath libraries on the class path only)
#                                        R8 --release (obfuscated, libraries as program input,
#                                         r8o-default.cfg + <set>/keep.cfg):
#                                          -keepkotlinmetadata -> fixtures/dex/kotlin-<set>.r8o.dex
#                                                                 fixtures/ref/kotlin-<set>.r8o.mapping.txt
#                                          without metadata    -> fixtures/dex/kotlin-<set>.r8s.dex
#                                          --classfile -applymapping -> fixtures/dex/kotlin-<set>.r8o.jar
#                                        fixtures/ref/kotlin-<set>.classpath (Maven coordinates and SHA-256)
#   fixtures/src/smali/<set>/**/*.smali  smali assemble -> fixtures/dex/smali-<set>.dex
#   fixtures/src/deobf/<set>/**/*.java   as a Java set, at --min-api $DEOBF_MIN_API (21):
#     (except harness/**, stubs/**,      d8 --debug   -> fixtures/dex/deobf-<set>.dex
#      stubs-low/**, stubs-high/**)      d8 --release -> fixtures/dex/deobf-<set>.release.dex
#                                        R8 --release -> fixtures/dex/deobf-<set>.r8.dex
#                                        (keep-everything config: fixtures/src/java/r8-default.cfg)
#   fixtures/src/deobf/<set>/stubs/**    javac -g -parameters --release 17 first, on
#                                        the class path of the set's javac; never dexed
#   fixtures/external/*.dex, *.apk       copied as fixtures/dex/external-<name>
# The harness/ directory of a Java set holds drivers of the execution oracle
# (docs/DECOMPILE.md section 13.3), which are compiled against the set's classes
# at test time and are not part of the fixture.
# The deobfuscation sets (docs/DEOBF.md section 13.1) are the jadx-string-decrypt
# plugin's test samples. Their stubs/ directory holds oracle-only android.*
# classes that compile and run the originals; the DEX files reference the real
# framework classes, which d8 and R8 resolve in the platform library. The
# stubs-low/ and stubs-high/ sets of docs/DEOBF.md section 13.4 are oracle
# inputs only and are never compiled here. fixtures/src/deobf/manifest.tsv
# lists the plugin's assertions on these sets (fixtures/src/deobf/README.md).
#
# Optional per-set files in fixtures/src/<lang>/<set>/:
#   api            API level: d8/R8 --min-api or smali --api (default: $MIN_API)
#   javac.flags    extra javac arguments, one per line
#   kotlinc.flags  extra kotlinc arguments, one per line
#   d8.flags       extra d8 arguments, one per line (Java: both d8 variants and
#                  R8, as docs/DECOMPILE.md section 13.1 builds them; Kotlin:
#                  the d8 variant)
#   jvm.flags      options of the JVM that runs d8 and R8, one per line (every
#                  variant; passed to d8 through the -J prefix of the SDK's d8
#                  launcher, so a D8 replacement must accept that too)
#   proguard.cfg   R8 configuration used instead of fixtures/src/<lang>/r8-default.cfg
#   keep.cfg       Kotlin sets only: entry-point keep rules for the .r8o and .r8s variants
#                  (given alongside fixtures/src/kotlin/r8o-default.cfg)
#   classpath      Kotlin sets only: extra library Maven coordinates (group:artifact:version[@aar]),
#                  one per line, added after kotlin-stdlib to kotlinc/d8/R8 and as program input
#                  of .r8o and .r8s
#   plugins        Kotlin sets only: compiler plugin jar names under $KOTLIN_HOME/lib, one per
#                  line, passed to kotlinc as -Xplugin=<path>
#   synthetic      deobfuscation sets only: binary class names, one per line, whose
#                  class files get ACC_SYNTHETIC after javac and before d8 and R8
#                  (the obfuscators' synthetic wrapper classes of docs/DEOBF.md
#                  section 9, which javac cannot write); the oracles run the
#                  classes as javac wrote them, which behave alike
#
# References, for every produced DEX and every DEX entry of a produced APK
# (the entries dexrs-container loads, see apk_dex_entries; named
# <apk-stem>.<entry path without .dex, with every / replaced by .>, as
# Fixture::entry_ref_name in dexrs-testkit names them):
#   fixtures/ref/<name>.dexdump.txt      dexdump -d -f
#   fixtures/ref/<name>.baksmali/        baksmali d --sequential-labels, one .smali per class
# and for every produced DEX or APK as a whole:
#   fixtures/ref/<name>.refdump.txt      tools/refdump listing, written by
#                                        tools/refdump/regen-fixtures.sh
#   fixtures/ref/<name>.refmodel.txt     tools/refmodel listing (classes and
#                                        reference counts), written by
#                                        tools/refmodel/regen-fixtures.sh
#   fixtures/ref/<name>.kotlin-metadata.json
#                                        tools/kmdump JSON ({} without Kotlin
#                                        classes), written by
#                                        tools/kmdump/regen-fixtures.sh
# The references of the external set are stored gzip-compressed
# (<name>.dexdump.txt.gz, <name>.baksmali/**/*.smali.gz, <name>.refdump.txt.gz,
# <name>.refmodel.txt.gz and <name>.kotlin-metadata.json.gz): plain they are
# about 70 MB. EXTERNAL_REF_GZIP=0 writes them plain.
#
# Usage:
#   scripts/build-fixtures.sh                     rebuild everything
#   ONLY="java/arith smali" scripts/build-fixtures.sh
#                                                 rebuild only the named sets
#                                                 (lang or lang/set or external;
#                                                 lang is java, kotlin, smali or deobf),
#                                                 leaving the other outputs alone
#   scripts/build-fixtures.sh --self-test         check the script's own oracle
#                                                 steps (the refmodel probe, the
#                                                 verification of the oracle
#                                                 outputs, setting them aside
#                                                 and putting them back) in a
#                                                 scratch directory; needs no
#                                                 toolchain but go for the probe
set -euo pipefail
cd "$(dirname "$0")/.."

JAVAC=${JAVAC:-javac}
KOTLINC=${KOTLINC:-kotlinc}
D8=${D8:-d8}
DEXDUMP=${DEXDUMP:-dexdump}
JAVA=${JAVA:-java}
JADX_LIB=${JADX_LIB:-/opt/github/jadx/jadx-cli/build/install/jadx/lib}
MIN_API=${MIN_API:-26}
# The deobfuscation sets run at the min-api of the plugin's samples (their
# READMEs; docs/DEOBF.md section 13.1).
DEOBF_MIN_API=${DEOBF_MIN_API:-21}
EXTERNAL_REF_GZIP=${EXTERNAL_REF_GZIP:-1}

log() { printf '%s\n' "$*" >&2; }
die() { log "error: $*"; exit 1; }

MODE=build
case ${1:-} in
    "") ;;
    --self-test) MODE=self-test ;;
    *) die "unknown argument $1 (usage: [ONLY=...] scripts/build-fixtures.sh [--self-test])" ;;
esac

HAVE_GO=0
command -v go >/dev/null 2>&1 && HAVE_GO=1

# Sets HAVE_REFMODEL to 1 when go vets the Go module in <dir> offline, as
# tools/refmodel/regen-fixtures.sh does before anything else. That compiles
# the tool and its tests, so it needs the dex-mcp checkout that its go.mod
# names, compatible with the tool, and github.com/arsylk/dexfile in the module
# cache; merely loading the packages (go list) would pass with a checkout whose
# API the tool no longer compiles against. REFMODEL_PROBLEM says why not.
probe_refmodel() { # <dir>
    local out
    HAVE_REFMODEL=0
    REFMODEL_PROBLEM="no go on PATH"
    [ "$HAVE_GO" = 1 ] || return 0
    if out=$(cd "$1" && GOWORK=off GOFLAGS=-mod=readonly GOPROXY=off go vet . 2>&1); then
        HAVE_REFMODEL=1
    else
        # The first line that is not go's "# package" header.
        out=$(printf '%s\n' "$out" | grep -v '^#' | head -1 || true)
        REFMODEL_PROBLEM="go vet fails on $1: ${out:-no message}"
    fi
}

# tools/kmdump is built from KMDUMP_CP, or from the jars its regen-fixtures.sh
# takes from JADX_LIB, which must hold exactly one jar of each kind.
one_jar() { # <pattern>  -> 0 when exactly one file under JADX_LIB matches
    local found=("$JADX_LIB"/$1)
    [ ${#found[@]} -eq 1 ] && [ -f "${found[0]}" ]
}

# Checks the tools a build needs and finds the jars, the platform library and
# which oracle tools can run.
check_toolchain() {
    local tool sdk
    for tool in "$JAVAC" "$KOTLINC" "$D8" "$DEXDUMP" "$JAVA" gzip unzip; do
        command -v "$tool" >/dev/null 2>&1 || die "$tool not found"
    done
    probe_refmodel tools/refmodel

    if [ -z "${SMALI_CP:-}" ]; then
        SMALI_CP=$(ls "$JADX_LIB"/smali-*.jar "$JADX_LIB"/guava-*.jar "$JADX_LIB"/antlr*.jar \
            "$JADX_LIB"/stringtemplate*.jar "$JADX_LIB"/jcommander*.jar 2>/dev/null | paste -sd:)
        [ -n "$SMALI_CP" ] || die "smali jars not found under $JADX_LIB (set SMALI_CP)"
    fi
    KOTLIN_STDLIB=${KOTLIN_STDLIB:-$(ls "$JADX_LIB"/kotlin-stdlib-*.jar 2>/dev/null | head -1)}
    [ -f "${KOTLIN_STDLIB:-}" ] || die "kotlin-stdlib jar not found (set KOTLIN_STDLIB)"
    # The stdlib's version, from its file name, names it in the Kotlin sets' class paths.
    KOTLIN_STDLIB_VERSION=$(basename "$KOTLIN_STDLIB" .jar)
    KOTLIN_STDLIB_VERSION=${KOTLIN_STDLIB_VERSION#kotlin-stdlib-}
    [[ $KOTLIN_STDLIB_VERSION =~ ^[0-9][0-9A-Za-z.-]*$ ]] \
        || die "cannot read the stdlib version from $KOTLIN_STDLIB (want kotlin-stdlib-<version>.jar)"
    # The kotlinc installation whose lib directory holds the compiler plugins of the Kotlin
    # sets' plugins files: the one around the kotlinc on PATH, or /usr/share/kotlin, where
    # distribution packages put it behind a copy of the launcher in /usr/bin.
    if [ -z "${KOTLIN_HOME:-}" ]; then
        KOTLIN_HOME=$(dirname "$(dirname "$(readlink -f "$(command -v "$KOTLINC")")")")
        [ -f "$KOTLIN_HOME/lib/kotlin-compiler.jar" ] || KOTLIN_HOME=/usr/share/kotlin
    fi
    [ -f "$KOTLIN_HOME/lib/kotlin-compiler.jar" ] \
        || die "no lib/kotlin-compiler.jar under $KOTLIN_HOME (set KOTLIN_HOME to kotlinc's installation)"
    GRADLE_CACHE=${GRADLE_CACHE:-$HOME/.gradle/caches/modules-2/files-2.1}
    command -v sha256sum >/dev/null 2>&1 || die "sha256sum not found"
    R8_JAR=${R8_JAR:-$(ls "$JADX_LIB"/r8-*.jar 2>/dev/null | head -1)}
    [ -f "${R8_JAR:-}" ] || die "r8 jar not found (set R8_JAR)"
    HAVE_KMDUMP=0
    if [ -n "${KMDUMP_CP:-}" ]; then
        HAVE_KMDUMP=1
    elif one_jar 'smali-dexlib2-[0-9]*.jar' && one_jar 'guava-[0-9]*.jar' \
        && one_jar 'kotlin-metadata-jvm-[0-9]*.jar' && one_jar 'kotlin-stdlib-[0-9]*.jar'; then
        HAVE_KMDUMP=1
    fi

    # Library used by d8 and R8 to resolve platform types: the newest android.jar
    # of an installed SDK, or the JDK that owns javac.
    if [ -z "${ANDROID_JAR:-}" ]; then
        for sdk in "${ANDROID_HOME:-}" "${ANDROID_SDK_ROOT:-}" /opt/android-sdk; do
            [ -n "$sdk" ] && [ -d "$sdk/platforms" ] || continue
            ANDROID_JAR=$(ls "$sdk"/platforms/android-*/android.jar 2>/dev/null | sort -V | tail -1)
            [ -n "$ANDROID_JAR" ] && break
        done
    fi
    JDK_HOME=$(dirname "$(dirname "$(readlink -f "$(command -v "$JAVAC")")")")
    PLATFORM_LIB=${ANDROID_JAR:-$JDK_HOME}
}

BUILD=fixtures/build
OUT=fixtures/dex
REF=fixtures/ref
# The fixture files this run wrote, for the refdump listings and the oracles.
BUILT=()

# ---------------------------------------------------------------------------
# Set selection

ONLY=${ONLY:-}
wanted() { # <lang> [<set>]  -> 0 when this set is selected by $ONLY
    [ -z "$ONLY" ] && return 0
    local token
    for token in $ONLY; do
        if [ "$token" = "$1" ] || { [ $# -ge 2 ] && [ "$token" = "$1/$2" ]; }; then
            return 0
        fi
    done
    return 1
}

# ---------------------------------------------------------------------------
# Per-set options

# Reads the api file of a set, if any.
set_api() { # <src-dir> [<default>]
    if [ -f "$1/api" ]; then
        local api
        api=$(tr -d '[:space:]' < "$1/api")
        [[ "$api" =~ ^[0-9]+$ ]] || die "$1/api must contain a number"
        printf '%s' "$api"
    else
        printf '%s' "${2:-$MIN_API}"
    fi
}

# Prints the extra flags of a set, one per line, skipping blanks and comments.
set_flags() { # <src-dir> <file-name>
    [ -f "$1/$2" ] || return 0
    grep -vE '^\s*(#|$)' "$1/$2" || true
}

# Sets JVM_FLAGS to the jvm.flags of a set, for the java that runs R8, and
# D8_JVM_FLAGS to the same options as the SDK's d8 launcher takes them: with a
# -J prefix in place of the leading -, ahead of every other argument.
set_jvm_flags() { # <src-dir>
    local flag
    D8_JVM_FLAGS=()
    mapfile -t JVM_FLAGS < <(set_flags "$1" jvm.flags)
    for flag in "${JVM_FLAGS[@]}"; do
        [[ $flag == -?* ]] || die "$1/jvm.flags: $flag is not a JVM option"
        D8_JVM_FLAGS+=("-J${flag#-}")
    done
}

# The R8 configuration of a set: its proguard.cfg, or the default of its
# language.
r8_config() { # <src-dir> <lang>
    local pg="$1/proguard.cfg"
    [ -f "$pg" ] || pg="fixtures/src/$2/r8-default.cfg"
    [ -f "$pg" ] || die "missing $pg"
    printf '%s' "$pg"
}

sources() { # <src-dir> <extension>
    find "$1" -type f -name "*.$2" | LC_ALL=C sort
}

# The sources of a Java set, without its harness/ directory.
java_sources() { # <src-dir>
    find "$1" -path "$1/harness" -prune -o -type f -name '*.java' -print | LC_ALL=C sort
}

# The sources of a deobfuscation set, without its harness/ and stub
# directories.
deobf_sources() { # <src-dir>
    find "$1" \( -path "$1/harness" -o -path "$1/stubs" -o -path "$1/stubs-low" -o -path "$1/stubs-high" \) \
        -prune -o -type f -name '*.java' -print | LC_ALL=C sort
}

# ---------------------------------------------------------------------------
# References

# Records dexdump and baksmali references for one DEX.
record_refs() { # <name> <dex-path> <gzip:0|1>
    local name=$1 dex=$2 gz=$3
    local dump="$REF/$name.dexdump.txt" bak="$REF/$name.baksmali"
    rm -rf "$dump" "$dump.gz" "$bak"
    "$DEXDUMP" -d -f "$dex" > "$dump" || die "dexdump failed on $name"
    grep -q "^Opened '" "$dump" || die "dexdump produced no output for $name"
    mkdir -p "$bak"
    "$JAVA" -cp "$SMALI_CP" com.android.tools.smali.baksmali.Main d --sequential-labels \
        -o "$bak" "$dex" > /dev/null || die "baksmali failed on $name"
    [ -n "$(find "$bak" -name '*.smali' -print -quit)" ] || die "baksmali wrote no classes for $name"
    if [ "$gz" = 1 ]; then
        gzip -n -9 "$dump"
        find "$bak" -name '*.smali' -exec gzip -n -9 {} +
    fi
}

# ---------------------------------------------------------------------------
# Builders

build_java() { # <set>
    local set=$1
    local name="java-$set" src="fixtures/src/java/$set"
    local work="$BUILD/$name" cls="$BUILD/$name/classes"
    local api javac_flags d8_flags pg variant
    api=$(set_api "$src")
    mapfile -t javac_flags < <(set_flags "$src" javac.flags)
    mapfile -t d8_flags < <(set_flags "$src" d8.flags)
    set_jvm_flags "$src"
    pg=$(r8_config "$src" java)
    log "== java/$set (api $api)"
    rm -rf "$work"
    mkdir -p "$cls" "$work/debug" "$work/release" "$work/r8"
    java_sources "$src" > "$work/sources.txt"
    [ -s "$work/sources.txt" ] || die "no .java files in $src"
    "$JAVAC" -g -parameters --release 17 -encoding UTF-8 -Xlint:none "${javac_flags[@]}" \
        -d "$cls" @"$work/sources.txt"
    mapfile -t classes < <(sources "$cls" class)
    "$D8" "${D8_JVM_FLAGS[@]}" --debug --min-api "$api" --lib "$PLATFORM_LIB" "${d8_flags[@]}" \
        --output "$work/debug" "${classes[@]}"
    "$D8" "${D8_JVM_FLAGS[@]}" --release --min-api "$api" --lib "$PLATFORM_LIB" "${d8_flags[@]}" \
        --output "$work/release" "${classes[@]}"
    "$JAVA" "${JVM_FLAGS[@]}" -cp "$R8_JAR" com.android.tools.r8.R8 --release --min-api "$api" \
        --no-minification --lib "$PLATFORM_LIB" --pg-conf "$pg" "${d8_flags[@]}" \
        --output "$work/r8" "${classes[@]}"
    [ -f "$work/debug/classes.dex" ] && [ -f "$work/release/classes.dex" ] \
        && [ -f "$work/r8/classes.dex" ] || die "d8/R8 produced no classes.dex for $name"
    for variant in debug release r8; do
        [ ! -f "$work/$variant/classes2.dex" ] || die "$name spilled into several DEX files; shrink it"
    done
    cp "$work/debug/classes.dex" "$OUT/$name.dex"
    cp "$work/release/classes.dex" "$OUT/$name.release.dex"
    cp "$work/r8/classes.dex" "$OUT/$name.r8.dex"
    BUILT+=("$OUT/$name.dex" "$OUT/$name.release.dex" "$OUT/$name.r8.dex")
    record_refs "$name" "$OUT/$name.dex" 0
    record_refs "$name.release" "$OUT/$name.release.dex" 0
    record_refs "$name.r8" "$OUT/$name.r8.dex" 0
}

# Sets ACC_SYNTHETIC (0x1000) in the access flags of the named classes' class
# files under <classes-dir>, changing no other byte: a single-file Java program
# (the JDK's source launcher) that walks the constant pool to the class's
# access_flags. The deobfuscation sets' synthetic file lists the classes.
mark_synthetic() { # <work-dir> <classes-dir> <binary-name>...
    local work=$1 classes=$2
    shift 2
    [ $# -gt 0 ] || return 0
    cat > "$work/MarkSynthetic.java" <<'EOF'
import java.nio.file.Files;
import java.nio.file.Path;

/** Sets ACC_SYNTHETIC in the access flags of the named classes' class files. */
public class MarkSynthetic {
    static int u2(byte[] b, int at) {
        return ((b[at] & 0xff) << 8) | (b[at + 1] & 0xff);
    }

    public static void main(String[] args) throws Exception {
        Path dir = Path.of(args[0]);
        for (int k = 1; k < args.length; k++) {
            Path file = dir.resolve(args[k].replace('.', '/') + ".class");
            byte[] b = Files.readAllBytes(file);
            if (b.length < 10 || u2(b, 0) != 0xCAFE || u2(b, 2) != 0xBABE) {
                throw new IllegalArgumentException(file + ": not a class file");
            }
            int at = 10;
            int count = u2(b, 8);
            for (int i = 1; i < count; i++) {
                int tag = b[at++] & 0xff;
                switch (tag) {
                    case 1 -> at += 2 + u2(b, at);
                    case 3, 4 -> at += 4;
                    case 5, 6 -> { at += 8; i++; }
                    case 7, 8, 16, 19, 20 -> at += 2;
                    case 9, 10, 11, 12, 17, 18 -> at += 4;
                    case 15 -> at += 3;
                    default -> throw new IllegalArgumentException(file + ": constant tag " + tag);
                }
            }
            int flags = u2(b, at) | 0x1000;
            b[at] = (byte) (flags >> 8);
            b[at + 1] = (byte) flags;
            Files.write(file, b);
        }
    }
}
EOF
    "$JAVA" "$work/MarkSynthetic.java" "$classes" "$@" || die "cannot mark $* synthetic"
}

# A deobfuscation set: its stubs/ compiled first (never dexed) and put on the
# class path of the set's javac, then dexed like a Java set; the classes its
# synthetic file names are marked synthetic before dexing.
build_deobf() { # <set>
    local set=$1
    local name="deobf-$set" src="fixtures/src/deobf/$set"
    local work="$BUILD/$name" cls="$BUILD/$name/classes" stubs="$BUILD/$name/stubs"
    local api javac_flags d8_flags pg variant cp=() synthetic
    api=$(set_api "$src" "$DEOBF_MIN_API")
    mapfile -t javac_flags < <(set_flags "$src" javac.flags)
    mapfile -t d8_flags < <(set_flags "$src" d8.flags)
    set_jvm_flags "$src"
    pg=$(r8_config "$src" java)
    log "== deobf/$set (api $api)"
    rm -rf "$work"
    mkdir -p "$cls" "$work/debug" "$work/release" "$work/r8"
    if [ -d "$src/stubs" ]; then
        mkdir -p "$stubs"
        find "$src/stubs" -type f -name '*.java' | LC_ALL=C sort > "$work/stubs.txt"
        [ -s "$work/stubs.txt" ] || die "no .java files in $src/stubs"
        "$JAVAC" -g -parameters --release 17 -encoding UTF-8 -Xlint:none -d "$stubs" @"$work/stubs.txt"
        cp=(-cp "$stubs")
    fi
    deobf_sources "$src" > "$work/sources.txt"
    [ -s "$work/sources.txt" ] || die "no .java files in $src"
    "$JAVAC" -g -parameters --release 17 -encoding UTF-8 -Xlint:none "${cp[@]}" "${javac_flags[@]}" \
        -d "$cls" @"$work/sources.txt"
    mapfile -t synthetic < <(set_flags "$src" synthetic)
    mark_synthetic "$work" "$cls" "${synthetic[@]}"
    mapfile -t classes < <(sources "$cls" class)
    "$D8" "${D8_JVM_FLAGS[@]}" --debug --min-api "$api" --lib "$PLATFORM_LIB" "${d8_flags[@]}" \
        --output "$work/debug" "${classes[@]}"
    "$D8" "${D8_JVM_FLAGS[@]}" --release --min-api "$api" --lib "$PLATFORM_LIB" "${d8_flags[@]}" \
        --output "$work/release" "${classes[@]}"
    "$JAVA" "${JVM_FLAGS[@]}" -cp "$R8_JAR" com.android.tools.r8.R8 --release --min-api "$api" \
        --no-minification --lib "$PLATFORM_LIB" --pg-conf "$pg" "${d8_flags[@]}" \
        --output "$work/r8" "${classes[@]}"
    [ -f "$work/debug/classes.dex" ] && [ -f "$work/release/classes.dex" ] \
        && [ -f "$work/r8/classes.dex" ] || die "d8/R8 produced no classes.dex for $name"
    for variant in debug release r8; do
        [ ! -f "$work/$variant/classes2.dex" ] || die "$name spilled into several DEX files; shrink it"
    done
    cp "$work/debug/classes.dex" "$OUT/$name.dex"
    cp "$work/release/classes.dex" "$OUT/$name.release.dex"
    cp "$work/r8/classes.dex" "$OUT/$name.r8.dex"
    BUILT+=("$OUT/$name.dex" "$OUT/$name.release.dex" "$OUT/$name.r8.dex")
    record_refs "$name" "$OUT/$name.dex" 0
    record_refs "$name.release" "$OUT/$name.release.dex" 0
    record_refs "$name.r8" "$OUT/$name.r8.dex" 0
}

# The Kotlin sets' libraries are named by Maven coordinates, group:artifact:version, with
# @aar for the classes.jar of an Android archive. A coordinate resolves to the jar of that
# name under JADX_LIB, or else to the one in the Gradle cache (GRADLE_CACHE, by default
# ~/.gradle/caches/modules-2/files-2.1/<group>/<artifact>/<version>/<hash>/); an archive's
# classes.jar is extracted once per run into fixtures/build/lib/<artifact>-<version>.jar.
# The stdlib coordinate resolves to KOTLIN_STDLIB. Prints the path.
resolve_coord() { # <coordinate>
    local coord=$1 spec packaging=jar group artifact version file found dir
    spec=${coord%@*}
    [ "$spec" = "$coord" ] || packaging=${coord##*@}
    IFS=: read -r group artifact version <<< "$spec"
    [ -n "$group" ] && [ -n "$artifact" ] && [ -n "$version" ] && [[ $spec != *:*:*:* ]] \
        || die "bad library coordinate $coord (group:artifact:version[@aar])"
    if [ "$group:$artifact" = org.jetbrains.kotlin:kotlin-stdlib ] && [ "$version" = "$KOTLIN_STDLIB_VERSION" ]; then
        printf '%s' "$KOTLIN_STDLIB"
        return
    fi
    dir="$GRADLE_CACHE/$group/$artifact/$version"
    case $packaging in
        jar)
            file="$artifact-$version.jar"
            if [ -f "$JADX_LIB/$file" ]; then
                printf '%s' "$JADX_LIB/$file"
                return
            fi
            found=$(ls "$dir"/*/"$file" 2>/dev/null | LC_ALL=C sort | head -1)
            ;;
        aar)
            file="$BUILD/lib/$artifact-$version.jar"
            if [ ! -f "$file" ]; then
                found=$(ls "$dir"/*/*.aar 2>/dev/null | LC_ALL=C sort | head -1)
                [ -n "$found" ] || die "no archive for $coord under $dir (set GRADLE_CACHE)"
                mkdir -p "$BUILD/lib"
                unzip -p "$found" classes.jar > "$file.tmp" && [ -s "$file.tmp" ] \
                    || die "no classes.jar in $found"
                mv "$file.tmp" "$file"
            fi
            printf '%s' "$file"
            return
            ;;
        *) die "bad library coordinate $coord: packaging $packaging is not jar or aar" ;;
    esac
    [ -n "$found" ] || die "no jar for $coord under $JADX_LIB or $dir (set JADX_LIB or GRADLE_CACHE)"
    printf '%s' "$found"
}

# Sets KT_COORDS to the class path of a Kotlin set as coordinates, the stdlib first and then
# the lines of its classpath file, KT_JARS to their jars, KT_CP to those joined with :, and
# KT_PLUGINS to the -Xplugin options of its plugins file (jar names under kotlinc's lib
# directory).
kotlin_classpath() { # <src-dir>
    local coord name extra
    KT_COORDS=("org.jetbrains.kotlin:kotlin-stdlib:$KOTLIN_STDLIB_VERSION")
    mapfile -t extra < <(set_flags "$1" classpath)
    KT_COORDS+=("${extra[@]}")
    KT_JARS=()
    for coord in "${KT_COORDS[@]}"; do
        KT_JARS+=("$(resolve_coord "$coord")")
    done
    KT_CP=$(IFS=:; printf '%s' "${KT_JARS[*]}")
    KT_PLUGINS=()
    while IFS= read -r name; do
        [ -f "$KOTLIN_HOME/lib/$name" ] || die "$1/plugins: no $name under $KOTLIN_HOME/lib"
        KT_PLUGINS+=("-Xplugin=$KOTLIN_HOME/lib/$name")
    done < <(set_flags "$1" plugins)
}

# Records the class path of a Kotlin set beside its fixture files: one line per jar, its
# coordinate and the SHA-256 of the jar, so that a test can find the same jars and check them.
record_classpath() { # <name> <src-dir>
    local out="$REF/$1.classpath" i
    {
        printf '# The class path kotlinc, d8 and R8 were given for %s (the stdlib first), as Maven\n' "$1"
        printf '# coordinates (@aar: the classes.jar of the Android archive) with the SHA-256 of each jar.\n'
        printf '# The .r8o and .r8s variants took these jars as program input.\n'
        for i in "${!KT_COORDS[@]}"; do
            printf '%s %s\n' "${KT_COORDS[$i]}" "$(sha256sum "${KT_JARS[$i]}" | cut -d' ' -f1)"
        done
    } > "$out"
}

# Runs R8 on a Kotlin set with the stdlib and the class-path libraries as program input, keeping
# only the entry points of the set's keep.cfg (docs/KOTLIN.md section 10.1): the .r8o variant
# with -keepkotlinmetadata and its mapping file, the .r8s variant without metadata, and the
# .r8o.jar of R8's class-file mode under -applymapping of the .r8o mapping.
build_kotlin_r8o() { # <name> <src-dir> <api> <work> <class>...
    local name=$1 src=$2 api=$3 work=$4
    shift 4
    local keep="$src/keep.cfg" common=fixtures/src/kotlin/r8o-default.cfg cf_lib
    [ -f "$keep" ] || die "missing $keep"
    mkdir -p "$work/r8o" "$work/r8s"
    printf -- '-keepkotlinmetadata\n' > "$work/metadata.cfg"
    "$JAVA" "${JVM_FLAGS[@]}" -cp "$R8_JAR" com.android.tools.r8.R8 --release --min-api "$api" \
        --lib "$PLATFORM_LIB" --pg-conf "$common" --pg-conf "$keep" --pg-conf "$work/metadata.cfg" \
        --pg-map-output "$work/r8o.mapping.txt" --output "$work/r8o" "$@" "${KT_JARS[@]}"
    "$JAVA" "${JVM_FLAGS[@]}" -cp "$R8_JAR" com.android.tools.r8.R8 --release --min-api "$api" \
        --lib "$PLATFORM_LIB" --pg-conf "$common" --pg-conf "$keep" \
        --pg-map-output "$work/r8s.mapping.txt" --output "$work/r8s" "$@" "${KT_JARS[@]}"
    printf -- '-applymapping %s\n' "$(pwd)/$work/r8o.mapping.txt" > "$work/applymapping.cfg"
    # Class files run on a JVM and are not desugared: the JDK resolves the platform types first
    # (LambdaMetafactory, StringConcatFactory), android.jar the Android ones the libraries use.
    cf_lib=(--lib "$JDK_HOME")
    [ "$PLATFORM_LIB" = "$JDK_HOME" ] || cf_lib+=(--lib "$PLATFORM_LIB")
    rm -f "$work/r8o.jar"
    "$JAVA" "${JVM_FLAGS[@]}" -cp "$R8_JAR" com.android.tools.r8.R8 --release --classfile \
        "${cf_lib[@]}" --pg-conf "$common" --pg-conf "$keep" --pg-conf "$work/metadata.cfg" \
        --pg-conf "$work/applymapping.cfg" --pg-map-output "$work/r8o.jar.mapping.txt" \
        --output "$work/r8o.jar" "$@" "${KT_JARS[@]}"
    [ -f "$work/r8o/classes.dex" ] && [ -f "$work/r8s/classes.dex" ] && [ -f "$work/r8o.jar" ] \
        || die "R8 produced no classes.dex or class-file jar for $name.r8o/.r8s"
    [ ! -f "$work/r8o/classes2.dex" ] && [ ! -f "$work/r8s/classes2.dex" ] \
        || die "$name.r8o or .r8s spilled into several DEX files; shrink the set or its keep.cfg"
    cp "$work/r8o/classes.dex" "$OUT/$name.r8o.dex"
    cp "$work/r8s/classes.dex" "$OUT/$name.r8s.dex"
    cp "$work/r8o.jar" "$OUT/$name.r8o.jar"
    cp "$work/r8o.mapping.txt" "$REF/$name.r8o.mapping.txt"
    BUILT+=("$OUT/$name.r8o.dex" "$OUT/$name.r8s.dex")
    record_refs "$name.r8o" "$OUT/$name.r8o.dex" 0
    record_refs "$name.r8s" "$OUT/$name.r8s.dex" 0
}

build_kotlin() { # <set>
    local set=$1
    local name="kotlin-$set" src="fixtures/src/kotlin/$set"
    local work="$BUILD/$name" cls="$BUILD/$name/classes"
    local api kotlinc_flags d8_flags pg jar d8_cp=()
    api=$(set_api "$src")
    mapfile -t kotlinc_flags < <(set_flags "$src" kotlinc.flags)
    mapfile -t d8_flags < <(set_flags "$src" d8.flags)
    set_jvm_flags "$src"
    pg=$(r8_config "$src" kotlin)
    kotlin_classpath "$src"
    for jar in "${KT_JARS[@]}"; do
        d8_cp+=(--classpath "$jar")
    done
    log "== kotlin/$set (api $api)"
    rm -rf "$work"
    mkdir -p "$cls" "$work/debug" "$work/r8"
    mapfile -t kt_sources < <(sources "$src" kt)
    [ ${#kt_sources[@]} -gt 0 ] || die "no .kt files in $src"
    "$KOTLINC" -jvm-target 17 -nowarn -no-stdlib -classpath "$KT_CP" "${KT_PLUGINS[@]}" "${kotlinc_flags[@]}" \
        -d "$cls" "${kt_sources[@]}"
    mapfile -t classes < <(sources "$cls" class)
    "$D8" "${D8_JVM_FLAGS[@]}" --debug --min-api "$api" --lib "$PLATFORM_LIB" \
        "${d8_cp[@]}" "${d8_flags[@]}" --output "$work/debug" "${classes[@]}"
    "$JAVA" "${JVM_FLAGS[@]}" -cp "$R8_JAR" com.android.tools.r8.R8 --release --min-api "$api" \
        --no-minification --lib "$PLATFORM_LIB" "${d8_cp[@]}" --pg-conf "$pg" \
        --output "$work/r8" "${classes[@]}"
    [ -f "$work/debug/classes.dex" ] && [ -f "$work/r8/classes.dex" ] \
        || die "d8/R8 produced no classes.dex for $name"
    [ ! -f "$work/debug/classes2.dex" ] || die "$name spilled into several DEX files; shrink it"
    cp "$work/debug/classes.dex" "$OUT/$name.dex"
    cp "$work/r8/classes.dex" "$OUT/$name.r8.dex"
    BUILT+=("$OUT/$name.dex" "$OUT/$name.r8.dex")
    record_refs "$name" "$OUT/$name.dex" 0
    record_refs "$name.r8" "$OUT/$name.r8.dex" 0
    build_kotlin_r8o "$name" "$src" "$api" "$work" "${classes[@]}"
    record_classpath "$name" "$src"
}

build_smali() { # <set>
    local set=$1
    local name="smali-$set" src="fixtures/src/smali/$set"
    local api
    api=$(set_api "$src")
    log "== smali/$set (api $api)"
    mapfile -t smali_sources < <(sources "$src" smali)
    [ ${#smali_sources[@]} -gt 0 ] || die "no .smali files in $src"
    rm -f "$OUT/$name.dex"
    # smali reports errors but still exits 0, so the output file is the success signal.
    "$JAVA" -cp "$SMALI_CP" com.android.tools.smali.smali.Main assemble --api "$api" \
        -o "$OUT/$name.dex" "${smali_sources[@]}"
    [ -f "$OUT/$name.dex" ] || die "smali failed on $name"
    BUILT+=("$OUT/$name.dex")
    record_refs "$name" "$OUT/$name.dex" 0
}

# Sets DEX_ENTRIES to the DEX entries of an archive in the order
# dexrs_container::Artifact::dex_entries loads them, which tools/refdump
# mirrors: the top-level classes.dex, classes2.dex, ... in numeric order
# (classesN.dex for N of 2 or more without a leading zero that fits in 32 bits,
# so classes1.dex and classes02.dex are not among them), or, only when there is
# none at the top level, the same names in subdirectories, ordered by directory
# (byte by byte, with its trailing slash) and then by number. Two entries with
# one name are an error, as they are for dex_entries. verify() checks the
# result against the dex lines of the archive's refdump listing.
apk_dex_entries() { # <apk>
    local listing chosen dup tab=$'\t'
    DEX_ENTRIES=()
    listing=$(unzip -Z1 "$1") || die "unzip cannot list $1"
    chosen=$(printf '%s\n' "$listing" | LC_ALL=C awk '
        /\t/ { exit 3 }
        /\/$/ { next }
        {
            n = split($0, part, "/")
            base = part[n]
            dir = substr($0, 1, length($0) - length(base))
            if (base == "classes.dex") {
                number = 1
            } else if (base ~ /^classes[1-9][0-9]*\.dex$/) {
                digits = substr(base, 8, length(base) - 11)
                if (length(digits) > 10 || (length(digits) == 10 && digits > "4294967295"))
                    next
                number = digits + 0
                if (number < 2)
                    next
            } else {
                next
            }
            line = dir "\t" number "\t" $0
            if (dir == "") top[++tops] = line; else nested[++nesteds] = line
        }
        END {
            if (tops > 0) for (i = 1; i <= tops; i++) print top[i]
            else for (i = 1; i <= nesteds; i++) print nested[i]
        }') || die "$1 has an entry name with a tab in it, which this script cannot handle"
    [ -n "$chosen" ] || return 0
    chosen=$(printf '%s\n' "$chosen" | LC_ALL=C sort -t "$tab" -k1,1 -k2,2n)
    dup=$(printf '%s\n' "$chosen" | awk -F '\t' '$1 FS $2 == prev { print $3; exit } { prev = $1 FS $2 }')
    [ -z "$dup" ] || die "$1 holds two entries named $dup"
    mapfile -t DEX_ENTRIES < <(printf '%s\n' "$chosen" | cut -f3)
}

# The name the references of the DEX entry <entry> of an archive are recorded
# under, as Fixture::entry_ref_name in dexrs-testkit gives it:
# <archive-stem>.<entry without .dex, with every / replaced by .>.
entry_ref_name() { # <archive-stem> <entry>
    local path=${2%.dex}
    printf '%s.%s' "$1" "${path//\//.}"
}

build_external() {
    local f name entry stem work
    [ -d fixtures/external ] || return 0
    log "== external"
    for f in fixtures/external/*.dex fixtures/external/*.apk; do
        [ -f "$f" ] || continue
        name="external-$(basename "$f")"
        cp "$f" "$OUT/$name"
        BUILT+=("$OUT/$name")
        case "$f" in
            *.dex)
                record_refs "${name%.dex}" "$OUT/$name" "$EXTERNAL_REF_GZIP"
                ;;
            *.apk)
                stem=${name%.apk}
                work="$BUILD/$stem"
                rm -rf "$work"
                mkdir -p "$work"
                apk_dex_entries "$OUT/$name"
                for entry in "${DEX_ENTRIES[@]}"; do
                    # unzip takes its name arguments as patterns.
                    case $entry in
                        *[\[*?\\]*) die "$f: cannot extract $entry, whose name unzip reads as a pattern" ;;
                    esac
                    mkdir -p "$work/$(dirname "$entry")"
                    unzip -p "$OUT/$name" "$entry" > "$work/$entry"
                    record_refs "$(entry_ref_name "$stem" "$entry")" "$work/$entry" "$EXTERNAL_REF_GZIP"
                done
                ;;
        esac
    done
}

# Writes the refdump listings of the fixtures this run built, or, without a go
# to build tools/refdump with, warns that the ones kept may be stale.
record_refdump() {
    [ ${#BUILT[@]} -gt 0 ] || return 0
    if [ "$HAVE_GO" = 1 ]; then
        log "== refdump listings"
        EXTERNAL_REF_GZIP=$EXTERNAL_REF_GZIP tools/refdump/regen-fixtures.sh "${BUILT[@]}"
    else
        log "warning: no go on PATH, so the refdump listings of the ${#BUILT[@]} fixture files" \
            "built here were not rewritten and may be stale; install Go 1.27.1 or newer and run" \
            "tools/refdump/regen-fixtures.sh"
    fi
}

# The oracle outputs that a tool is about to rewrite are moved here first, and
# restore_set_aside puts back those it leaves missing.
ASIDE=""

# Moves the files of $REF with one of the given names (find -name patterns)
# into $ASIDE.
set_aside() { # <pattern>...
    local pattern
    [ -d "$REF" ] || return 0
    [ -n "$ASIDE" ] || ASIDE=$(mktemp -d)
    for pattern in "$@"; do
        find "$REF" -maxdepth 1 -type f -name "$pattern" -exec mv -t "$ASIDE" {} +
    done
}

# Puts every set-aside oracle output back whose fixture is in $OUT and has no
# output of that kind in $REF, which happens when a tool failed or the run
# stopped before the tool ran, warns that those may be stale, and removes
# $ASIDE. A rewritten output is never replaced, and the outputs of fixtures
# that no longer exist are dropped.
restore_set_aside() {
    local f base stem kind restored=()
    [ -n "$ASIDE" ] && [ -d "$ASIDE" ] || return 0
    for f in "$ASIDE"/*; do
        [ -f "$f" ] || continue
        base=$(basename "$f")
        case $base in
            *.refmodel.txt | *.refmodel.txt.gz) kind=.refmodel.txt ;;
            *.kotlin-metadata.json | *.kotlin-metadata.json.gz) kind=.kotlin-metadata.json ;;
            *) continue ;;
        esac
        stem=${base%"$kind"*}
        if { [ -f "$OUT/$stem.dex" ] || [ -f "$OUT/$stem.apk" ]; } \
            && [ ! -e "$REF/$stem$kind" ] && [ ! -e "$REF/$stem$kind.gz" ]; then
            mkdir -p "$REF"
            mv "$f" "$REF/"
            restored+=("$base")
        fi
    done
    rm -rf "$ASIDE"
    ASIDE=""
    [ ${#restored[@]} -eq 0 ] || log "warning: put back ${#restored[@]} oracle outputs that this run" \
        "set aside and did not rewrite; they may be stale: ${restored[*]}"
}

# Writes the refmodel listings and the Kotlin metadata files of the fixtures
# this run built, or, without the toolchain of a tool, warns that the ones kept
# may be stale. The refmodel tests read the refdump listings, so this follows
# record_refdump. A tool that fails does not stop the other one; the run fails
# once both have had their turn, after the outputs a failed tool left missing
# are put back.
record_oracles() {
    [ ${#BUILT[@]} -gt 0 ] || return 0
    local failed=() listings=() metadata=() f stem
    for f in "${BUILT[@]}"; do
        stem=$(basename "$f")
        stem=${stem%.*}
        listings+=("$stem.refmodel.txt" "$stem.refmodel.txt.gz")
        metadata+=("$stem.kotlin-metadata.json" "$stem.kotlin-metadata.json.gz")
    done
    if [ "$HAVE_REFMODEL" = 1 ]; then
        log "== refmodel listings"
        set_aside "${listings[@]}"
        EXTERNAL_REF_GZIP=$EXTERNAL_REF_GZIP tools/refmodel/regen-fixtures.sh "${BUILT[@]}" \
            || failed+=(tools/refmodel/regen-fixtures.sh)
    else
        log "warning: $REFMODEL_PROBLEM, so the refmodel listings of the ${#BUILT[@]} fixture" \
            "files built here were not rewritten and may be stale; tools/refmodel needs Go 1.27.1" \
            "or newer, the dex-mcp checkout that tools/refmodel/go.mod names and" \
            "github.com/arsylk/dexfile v0.2.1 in the module cache; then run" \
            "tools/refmodel/regen-fixtures.sh"
    fi
    if [ "$HAVE_KMDUMP" = 1 ]; then
        log "== Kotlin metadata"
        set_aside "${metadata[@]}"
        EXTERNAL_REF_GZIP=$EXTERNAL_REF_GZIP JADX_LIB=$JADX_LIB JAVAC=$JAVAC JAVA=$JAVA \
            tools/kmdump/regen-fixtures.sh "${BUILT[@]}" || failed+=(tools/kmdump/regen-fixtures.sh)
    else
        log "warning: the jars of tools/kmdump are not under $JADX_LIB, one of each kind (set" \
            "JADX_LIB or KMDUMP_CP), so the Kotlin metadata files of the ${#BUILT[@]} fixture files" \
            "built here were not rewritten and may be stale; run tools/kmdump/regen-fixtures.sh"
    fi
    restore_set_aside
    [ ${#failed[@]} -eq 0 ] || die "${failed[*]} failed"
}

# ---------------------------------------------------------------------------
# Verification: every DEX (and every DEX entry of an APK) has both references,
# and every fixture has its refdump listing.

has_refs() { # <name>
    local dump="$REF/$1.dexdump.txt" bak="$REF/$1.baksmali"
    { [ -s "$dump" ] || [ -s "$dump.gz" ]; } || { log "missing $dump"; return 1; }
    [ -d "$bak" ] || { log "missing $bak/"; return 1; }
    [ -n "$(find "$bak" \( -name '*.smali' -o -name '*.smali.gz' \) -print -quit)" ] \
        || { log "no classes in $bak/"; return 1; }
}

# The refdump listing of a fixture file, plain or gzipped; fails when there is
# none.
refdump_listing() { # <fixture-stem>
    local listing="$REF/$1.refdump.txt"
    if [ -s "$listing" ]; then
        printf '%s' "$listing"
    elif [ -s "$listing.gz" ]; then
        printf '%s' "$listing.gz"
    else
        log "missing $listing"
        return 1
    fi
}

# The DEX files a refdump listing names, once each and in order, without the
# #n of a container's sections.
refdump_dex_labels() { # <listing>
    local read=cat
    [[ $1 != *.gz ]] || read="gzip -dc"
    $read "$1" | LC_ALL=C awk '/^dex / {
        label = substr($0, 5); sub(/ error$/, "", label); sub(/#[0-9]+$/, "", label)
        if (label != prev) print label
        prev = label
    }'
}

# The lines of standard input written as refdump writes names: printable ASCII
# other than the backslash as it is, every other byte as \xNN.
refdump_escape() {
    LC_ALL=C awk 'BEGIN { for (i = 1; i < 256; i++) ord[sprintf("%c", i)] = i }
    {
        out = ""
        for (i = 1; i <= length($0); i++) {
            c = substr($0, i, 1)
            if (ord[c] > 32 && ord[c] < 127 && c != "\\") out = out c
            else out = out sprintf("\\x%02x", ord[c])
        }
        print out
    }'
}

# A reference of a fixture file, plain or gzipped; fails when there is none.
oracle_ref() { # <fixture-stem> <suffix>
    local file="$REF/$1$2"
    if [ -s "$file" ]; then
        printf '%s' "$file"
    elif [ -s "$file.gz" ]; then
        printf '%s' "$file.gz"
    else
        log "missing $file"
        return 1
    fi
}

# Writes a reference file to standard output, inflated when it is gzipped.
cat_ref() { # <file>
    if [[ $1 == *.gz ]]; then gzip -dc "$1"; else cat "$1"; fi
}

# The oracle outputs that verify reported as stale.
STALE=0

# Reports a problem with an oracle output. When the tool's toolchain is
# missing (<have> is not 1), this run could not rewrite the output, so the
# problem is a warning that names it as stale; otherwise it is an error and the
# function fails.
oracle_problem() { # <have> <message>
    if [ "$1" = 1 ]; then
        log "$2"
        return 1
    fi
    log "warning: $2; this run could not rewrite it, so it may be stale"
    STALE=$((STALE + 1))
}

# Checks the oracle outputs of a fixture file: its refmodel listing names the
# classes of its refdump listing in the same order (both tools read the same
# DEX files and escape names alike), and its Kotlin metadata file is a JSON
# object, one with classes for every kotlin-* fixture. A missing or
# mismatched output of a tool whose toolchain is missing is reported as stale
# instead (see oracle_problem).
check_oracles() { # <fixture-stem>
    local model meta listing start
    if model=$(oracle_ref "$1" .refmodel.txt 2>/dev/null); then
        if listing=$(refdump_listing "$1" 2>/dev/null) \
            && [ "$(cat_ref "$model" | LC_ALL=C awk '$1 == "class" { print $2 }')" != \
                "$(cat_ref "$listing" | LC_ALL=C awk '$1 == "class" { print $3 }')" ]; then
            oracle_problem "$HAVE_REFMODEL" "$model: the class lines do not name the classes of $listing" \
                || return 1
        fi
    else
        oracle_problem "$HAVE_REFMODEL" "missing $REF/$1.refmodel.txt" || return 1
    fi
    if meta=$(oracle_ref "$1" .kotlin-metadata.json 2>/dev/null); then
        start=$(cat_ref "$meta" | head -c 2 || true)
        if [ "$start" = "{}" ]; then
            [[ $1 != kotlin-* || $1 == kotlin-*.r8s ]] \
                || oracle_problem "$HAVE_KMDUMP" "$meta: no Kotlin classes for a Kotlin fixture" || return 1
        elif [[ $1 == kotlin-*.r8s ]]; then
            # The .r8s variants are built without -keepkotlinmetadata (docs/KOTLIN.md 10.1).
            oracle_problem "$HAVE_KMDUMP" "$meta: Kotlin classes in a fixture built without metadata" || return 1
        elif [ "$start" != "{" ]; then
            oracle_problem "$HAVE_KMDUMP" "$meta: not a JSON object" || return 1
        fi
    else
        oracle_problem "$HAVE_KMDUMP" "missing $REF/$1.kotlin-metadata.json" || return 1
    fi
}

verify() {
    local ok=1 dex_count=0 apk_count=0 ref_count=0 listing_count=0 oracle_count=0 f d entry name listing
    # Every source set and every external input must have produced its outputs.
    for d in fixtures/src/java/*/; do
        [ -d "$d" ] || continue
        name="java-$(basename "$d")"
        [ -f "$OUT/$name.dex" ] && [ -f "$OUT/$name.release.dex" ] && [ -f "$OUT/$name.r8.dex" ] \
            || { log "missing output for $d"; ok=0; }
    done
    for d in fixtures/src/kotlin/*/; do
        [ -d "$d" ] || continue
        name="kotlin-$(basename "$d")"
        [ -f "$OUT/$name.dex" ] && [ -f "$OUT/$name.r8.dex" ] && [ -f "$OUT/$name.r8o.dex" ] \
            && [ -f "$OUT/$name.r8s.dex" ] && [ -s "$OUT/$name.r8o.jar" ] \
            || { log "missing output for $d"; ok=0; }
        [ -s "$REF/$name.r8o.mapping.txt" ] && [ -s "$REF/$name.classpath" ] \
            || { log "missing $REF/$name.r8o.mapping.txt or $REF/$name.classpath"; ok=0; }
    done
    for d in fixtures/src/deobf/*/; do
        [ -d "$d" ] || continue
        name="deobf-$(basename "$d")"
        [ -f "$OUT/$name.dex" ] && [ -f "$OUT/$name.release.dex" ] && [ -f "$OUT/$name.r8.dex" ] \
            || { log "missing output for $d"; ok=0; }
    done
    for d in fixtures/src/smali/*/; do
        [ -d "$d" ] || continue
        [ -f "$OUT/smali-$(basename "$d").dex" ] || { log "missing output for $d"; ok=0; }
    done
    for f in fixtures/external/*.dex fixtures/external/*.apk; do
        [ -f "$f" ] || continue
        [ -f "$OUT/external-$(basename "$f")" ] || { log "missing output for $f"; ok=0; }
    done
    for f in "$OUT"/*.dex; do
        [ -f "$f" ] || continue
        dex_count=$((dex_count + 1))
        name=$(basename "$f" .dex)
        has_refs "$name" && ref_count=$((ref_count + 1)) || ok=0
        refdump_listing "$name" > /dev/null && listing_count=$((listing_count + 1)) || ok=0
        check_oracles "$name" && oracle_count=$((oracle_count + 1)) || ok=0
    done
    for f in "$OUT"/*.apk; do
        [ -f "$f" ] || continue
        apk_count=$((apk_count + 1))
        name=$(basename "$f" .apk)
        apk_dex_entries "$f"
        for entry in "${DEX_ENTRIES[@]}"; do
            has_refs "$(entry_ref_name "$name" "$entry")" && ref_count=$((ref_count + 1)) || ok=0
        done
        # The entries taken here must be the DEX files refdump lists, which the
        # refdump_diff test compares with those dexrs-container lists.
        if listing=$(refdump_listing "$name"); then
            listing_count=$((listing_count + 1))
            if [ "$(printf '%s\n' "${DEX_ENTRIES[@]}" | refdump_escape)" != "$(refdump_dex_labels "$listing")" ]; then
                log "$f: the DEX entries taken here (${DEX_ENTRIES[*]}) are not the ones $listing lists"
                ok=0
            fi
        else
            ok=0
        fi
        check_oracles "$name" && oracle_count=$((oracle_count + 1)) || ok=0
    done
    [ "$ok" = 1 ] || die "reference output is incomplete"
    local stale=""
    [ "$STALE" = 0 ] || stale=" ($STALE oracle outputs may be stale, see the warnings above)"
    log "built: $dex_count DEX files and $apk_count APK files in $OUT, $ref_count reference pairs, $listing_count refdump listings and $oracle_count refmodel listings and Kotlin metadata files in $REF$stale"
    log "size:  $(du -sh "$OUT" | cut -f1) $OUT, $(du -sh "$REF" | cut -f1) $REF, $(du -shc "$OUT" "$REF" | tail -1 | cut -f1) total"
}

# ---------------------------------------------------------------------------
# Self-test (--self-test): the oracle steps above, in a scratch directory.

self_test() {
    local scratch checks=0 failures=0 status stale dir
    scratch=$(mktemp -d)
    REF=$scratch/ref OUT=$scratch/dex
    mkdir -p "$REF" "$OUT"

    expect() { # <what> <want> <got>
        checks=$((checks + 1))
        if [ "$2" != "$3" ]; then
            failures=$((failures + 1))
            log "FAIL $1" "  got:  $3" "  want: $2"
        fi
    }

    # The probe compiles: a module whose packages load but do not compile,
    # as the tool does against a dex-mcp checkout whose API changed, fails it.
    if [ "$HAVE_GO" = 1 ]; then
        for dir in good bad; do
            mkdir -p "$scratch/$dir"
            printf 'module probe\n\ngo 1.22\n' > "$scratch/$dir/go.mod"
        done
        printf 'package main\n\nfunc main() {}\n' > "$scratch/good/main.go"
        printf 'package main\n\nfunc main() { undefinedInTheCheckout() }\n' > "$scratch/bad/main.go"
        status=0
        (cd "$scratch/bad" && GOWORK=off GOFLAGS=-mod=readonly GOPROXY=off go list -deps . >/dev/null 2>&1) || status=$?
        expect "go list loads a module that does not compile" 0 "$status"
        probe_refmodel "$scratch/bad"
        expect "the probe refuses a module that does not compile" 0 "$HAVE_REFMODEL"
        case $REFMODEL_PROBLEM in
            *undefinedInTheCheckout*) status=named ;;
            *) status="$REFMODEL_PROBLEM" ;;
        esac
        expect "the probe names the compile error" named "$status"
        probe_refmodel "$scratch/good"
        expect "the probe accepts a module that compiles" 1 "$HAVE_REFMODEL"
    else
        log "build-fixtures: self-test: no go on PATH, so the refmodel probe is not checked"
    fi

    # check_oracles: a problem is an error when the tool could run and a
    # warning about a stale output when it could not.
    oracle_case() { # <have-refmodel> <have-kmdump> <stem>  -> "<status> <stale count>"
        local s=0
        HAVE_REFMODEL=$1 HAVE_KMDUMP=$2 STALE=0
        check_oracles "$3" 2>/dev/null || s=$?
        printf '%s %s' "$s" "$STALE"
    }
    cp fixtures/ref/java-inner.refdump.txt fixtures/ref/java-inner.refmodel.txt \
        fixtures/ref/java-inner.kotlin-metadata.json "$REF/"
    cp fixtures/ref/kotlin-basics.refdump.txt fixtures/ref/kotlin-basics.refmodel.txt \
        fixtures/ref/kotlin-basics.kotlin-metadata.json "$REF/"
    expect "consistent outputs" "0 0" "$(oracle_case 1 1 java-inner)"
    expect "consistent outputs without the toolchains" "0 0" "$(oracle_case 0 0 java-inner)"
    printf 'class 99 Lfx/java/inner/Added;\n' >> "$REF/java-inner.refdump.txt"
    expect "a listing that misses a class the refmodel tool wrote" "1 0" "$(oracle_case 1 1 java-inner)"
    expect "a listing that misses a class, kept without the tool" "0 1" "$(oracle_case 0 1 java-inner)"
    rm "$REF/java-inner.refmodel.txt"
    expect "a missing listing the refmodel tool should have written" "1 0" "$(oracle_case 1 1 java-inner)"
    expect "a missing listing without the tool" "0 1" "$(oracle_case 0 1 java-inner)"
    printf '{}\n' > "$REF/kotlin-basics.kotlin-metadata.json"
    expect "an empty Kotlin metadata file kmdump wrote" "1 0" "$(oracle_case 1 1 kotlin-basics)"
    expect "an empty Kotlin metadata file kept without kmdump" "0 1" "$(oracle_case 1 0 kotlin-basics)"
    rm "$REF/kotlin-basics.kotlin-metadata.json"
    expect "a missing Kotlin metadata file kmdump should have written" "1 0" "$(oracle_case 1 1 kotlin-basics)"
    expect "a missing Kotlin metadata file without kmdump" "0 1" "$(oracle_case 1 0 kotlin-basics)"
    printf 'not json\n' > "$REF/kotlin-basics.kotlin-metadata.json"
    expect "a Kotlin metadata file that is not JSON" "1 0" "$(oracle_case 1 1 kotlin-basics)"
    rm "$REF/java-inner.kotlin-metadata.json"
    expect "two problems without either tool" "0 2" "$(oracle_case 0 0 java-inner)"

    # Set-aside outputs come back only where a fixture in $OUT lacks one.
    rm -rf "$REF" "$OUT"
    mkdir -p "$REF" "$OUT"
    touch "$OUT/a.dex" "$OUT/b.apk" "$OUT/d.dex"
    for f in a.refmodel.txt b.refmodel.txt.gz c.refmodel.txt a.kotlin-metadata.json d.kotlin-metadata.json.gz \
        a.refdump.txt; do
        printf 'old %s\n' "$f" > "$REF/$f"
    done
    ASIDE=""
    set_aside '*.refmodel.txt*' '*.kotlin-metadata.json*'
    expect "set aside" "a.refdump.txt" "$(ls "$REF" | paste -sd' ')"
    printf 'new\n' > "$REF/a.refmodel.txt"
    printf 'new\n' > "$REF/d.kotlin-metadata.json"
    restore_set_aside 2>/dev/null
    expect "put back where missing" "a.kotlin-metadata.json a.refdump.txt a.refmodel.txt b.refmodel.txt.gz d.kotlin-metadata.json" \
        "$(ls "$REF" | paste -sd' ')"
    expect "a rewritten output stays" "new" "$(cat "$REF/a.refmodel.txt")"
    expect "a rewritten output stays" "new" "$(cat "$REF/d.kotlin-metadata.json")"
    expect "an output put back is the old one" "old b.refmodel.txt.gz" "$(cat "$REF/b.refmodel.txt.gz")"
    expect "the set-aside directory is removed" "" "$ASIDE"

    rm -rf "$scratch"
    if [ "$failures" -gt 0 ]; then
        log "build-fixtures: self-test: $failures of $checks checks failed"
        exit 1
    fi
    log "build-fixtures: self-test: $checks checks passed"
}

# ---------------------------------------------------------------------------

if [ "$MODE" = self-test ]; then
    self_test
    exit
fi

check_toolchain
trap restore_set_aside EXIT
if [ -z "$ONLY" ]; then
    # Without a go to rebuild them with, the refdump listings survive the
    # wipe, and so do the refmodel listings and the Kotlin metadata files
    # without the toolchain of their tool. With it, those are set aside and
    # put back where the tool fails to rewrite them.
    keep=()
    [ "$HAVE_GO" = 1 ] || keep+=('*.refdump.txt*')
    if [ "$HAVE_REFMODEL" = 1 ]; then set_aside '*.refmodel.txt*'; else keep+=('*.refmodel.txt*'); fi
    if [ "$HAVE_KMDUMP" = 1 ]; then set_aside '*.kotlin-metadata.json*'; else keep+=('*.kotlin-metadata.json*'); fi
    kept=""
    if [ ${#keep[@]} -gt 0 ] && [ -d "$REF" ]; then
        kept=$(mktemp -d)
        for pattern in "${keep[@]}"; do
            find "$REF" -maxdepth 1 -type f -name "$pattern" -exec mv -t "$kept" {} +
        done
    fi
    rm -rf "$BUILD" "$OUT" "$REF"
    if [ -n "$kept" ]; then
        mkdir -p "$REF"
        find "$kept" -maxdepth 1 -type f -exec mv -t "$REF" {} +
        rmdir "$kept"
    fi
fi
mkdir -p "$BUILD" "$OUT" "$REF"

for d in fixtures/src/java/*/; do
    [ -d "$d" ] || continue
    wanted java "$(basename "$d")" && build_java "$(basename "$d")"
done
for d in fixtures/src/deobf/*/; do
    [ -d "$d" ] || continue
    wanted deobf "$(basename "$d")" && build_deobf "$(basename "$d")"
done
for d in fixtures/src/kotlin/*/; do
    [ -d "$d" ] || continue
    wanted kotlin "$(basename "$d")" && build_kotlin "$(basename "$d")"
done
for d in fixtures/src/smali/*/; do
    [ -d "$d" ] || continue
    wanted smali "$(basename "$d")" && build_smali "$(basename "$d")"
done
wanted external && build_external
record_refdump
record_oracles

verify
