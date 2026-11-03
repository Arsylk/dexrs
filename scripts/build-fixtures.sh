#!/usr/bin/env bash
# Builds every fixture under fixtures/src into fixtures/dex and records
# reference output under fixtures/ref. Idempotent. Needs: javac, kotlinc, d8,
# dexdump, and the smali/baksmali jars (found in the jadx distribution or the
# gradle cache; override with SMALI_CP).
#
#   fixtures/src/java/<set>/**/*.java    -> fixtures/dex/java-<set>.dex (+ .release.dex)
#   fixtures/src/kotlin/<set>/**/*.kt    -> fixtures/dex/kotlin-<set>.dex (+ .r8.dex)
#   fixtures/src/smali/<set>/**/*.smali  -> fixtures/dex/smali-<set>.dex
#   fixtures/external/*.dex|*.apk        -> copied as-is (Go dexfile fixture set)
#
# For every produced DEX:
#   fixtures/ref/<name>.dexdump.txt      dexdump -d -f
#   fixtures/ref/<name>.baksmali/        baksmali d
set -euo pipefail
cd "$(dirname "$0")/.."

JAVAC=${JAVAC:-javac}
KOTLINC=${KOTLINC:-kotlinc}
D8=${D8:-d8}
DEXDUMP=${DEXDUMP:-dexdump}
JAVA=${JAVA:-java}
JADX_LIB=${JADX_LIB:-/opt/github/jadx/jadx-cli/build/install/jadx/lib}
if [ -z "${SMALI_CP:-}" ]; then
    SMALI_CP=$(ls "$JADX_LIB"/smali-*.jar "$JADX_LIB"/guava-*.jar "$JADX_LIB"/antlr*.jar \
        "$JADX_LIB"/stringtemplate*.jar "$JADX_LIB"/jcommander*.jar 2>/dev/null | paste -sd:)
fi
KOTLIN_STDLIB=${KOTLIN_STDLIB:-$(ls "$JADX_LIB"/kotlin-stdlib-*.jar | head -1)}
R8_JAR=${R8_JAR:-$(ls "$JADX_LIB"/r8-*.jar | head -1)}
MIN_API=${MIN_API:-26}

BUILD=fixtures/build
OUT=fixtures/dex
REF=fixtures/ref
rm -rf "$BUILD" "$OUT" "$REF"
mkdir -p "$BUILD" "$OUT" "$REF"

log() { printf '%s\n' "$*" >&2; }

record_refs() { # <name> <dex>
    local name=$1 dex=$2
    "$DEXDUMP" -d -f "$dex" > "$REF/$name.dexdump.txt" 2>/dev/null || log "dexdump failed on $name"
    rm -rf "$REF/$name.baksmali"
    "$JAVA" -cp "$SMALI_CP" com.android.tools.smali.baksmali.Main d --sequential-labels \
        -o "$REF/$name.baksmali" "$dex" >/dev/null 2>&1 || log "baksmali failed on $name"
}

build_java() { # <set>
    local set=$1 name="java-$set" cls="$BUILD/$name/classes"
    mkdir -p "$cls"
    find "fixtures/src/java/$set" -name '*.java' > "$BUILD/$name.sources"
    "$JAVAC" -g -parameters --release 17 -encoding UTF-8 -d "$cls" @"$BUILD/$name.sources"
    "$D8" --debug --min-api "$MIN_API" --output "$BUILD/$name/debug" $(find "$cls" -name '*.class')
    cp "$BUILD/$name/debug/classes.dex" "$OUT/$name.dex"
    "$D8" --release --min-api "$MIN_API" --output "$BUILD/$name/release" $(find "$cls" -name '*.class')
    cp "$BUILD/$name/release/classes.dex" "$OUT/$name.release.dex"
    record_refs "$name" "$OUT/$name.dex"
    record_refs "$name.release" "$OUT/$name.release.dex"
}

build_kotlin() { # <set>
    local set=$1 name="kotlin-$set" cls="$BUILD/$name/classes"
    mkdir -p "$cls"
    "$KOTLINC" -jvm-target 17 -d "$cls" $(find "fixtures/src/kotlin/$set" -name '*.kt') 2> >(grep -v '^warning' >&2 || true)
    "$D8" --debug --min-api "$MIN_API" --classpath "$KOTLIN_STDLIB" --output "$BUILD/$name/debug" \
        $(find "$cls" -name '*.class')
    cp "$BUILD/$name/debug/classes.dex" "$OUT/$name.dex"
    if [ -f "fixtures/src/kotlin/$set/proguard.cfg" ]; then
        local pg="fixtures/src/kotlin/$set/proguard.cfg"
    else
        local pg="fixtures/src/kotlin/r8-default.cfg"
    fi
    mkdir -p "$BUILD/$name/r8"
    "$JAVA" -cp "$R8_JAR" com.android.tools.r8.R8 --release --min-api "$MIN_API" --no-minification \
        --lib "$(dirname "$(dirname "$(readlink -f "$(command -v "$JAVAC")")")")/lib/jrt-fs.jar" \
        --classpath "$KOTLIN_STDLIB" --pg-conf "$pg" --output "$BUILD/$name/r8" "$cls" \
        2> >(grep -vE '^(Warning|Info)' >&2 || true) || log "r8 failed on $name (skipping r8 variant)"
    if [ -f "$BUILD/$name/r8/classes.dex" ]; then
        cp "$BUILD/$name/r8/classes.dex" "$OUT/$name.r8.dex"
        record_refs "$name.r8" "$OUT/$name.r8.dex"
    fi
    record_refs "$name" "$OUT/$name.dex"
}

build_smali() { # <set>
    local set=$1 name="smali-$set"
    "$JAVA" -cp "$SMALI_CP" com.android.tools.smali.smali.Main assemble --api "$MIN_API" \
        -o "$OUT/$name.dex" $(find "fixtures/src/smali/$set" -name '*.smali')
    record_refs "$name" "$OUT/$name.dex"
}

for d in fixtures/src/java/*/; do [ -d "$d" ] && build_java "$(basename "$d")"; done
for d in fixtures/src/kotlin/*/; do [ -d "$d" ] && build_kotlin "$(basename "$d")"; done
for d in fixtures/src/smali/*/; do [ -d "$d" ] && build_smali "$(basename "$d")"; done

if [ -d fixtures/external ]; then
    for f in fixtures/external/*.dex fixtures/external/*.apk; do
        [ -f "$f" ] || continue
        cp "$f" "$OUT/external-$(basename "$f")"
        case "$f" in
            *.dex) record_refs "external-$(basename "$f" .dex)" "$f" ;;
        esac
    done
fi

log "built: $(ls "$OUT" | wc -l) files in $OUT"
