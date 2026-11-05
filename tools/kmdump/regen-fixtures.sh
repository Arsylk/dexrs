#!/usr/bin/env bash
# Regenerates fixtures/ref/<name>.kotlin-metadata.json with kmdump, for every
# fixture under fixtures/dex, or only for the fixture files named on the
# command line (kotlin-basics.dex, fixtures/dex/external-multidex.apk, ...).
# Fixtures without Kotlin classes get {}. The external-* files are gzipped
# (gzip -n -9, so reruns are byte-identical) unless EXTERNAL_REF_GZIP=0. The
# tool is compiled into build/ and passes its --self-test before it writes
# anything. The jars come from JADX_LIB, or KMDUMP_CP is the whole classpath.
# scripts/build-fixtures.sh runs this for the fixtures it rebuilds. See
# README.md for the format.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
gzip_external=${EXTERNAL_REF_GZIP:-1}
JAVAC=${JAVAC:-javac}
JAVA=${JAVA:-java}
JADX_LIB=${JADX_LIB:-/opt/github/jadx/jadx-cli/build/install/jadx/lib}

# The one jar under JADX_LIB that matches the pattern.
jar() { # <pattern>
    local found=("$JADX_LIB"/$1)
    if [ ${#found[@]} -ne 1 ] || [ ! -f "${found[0]}" ]; then
        echo "regen-fixtures: no single $1 under $JADX_LIB (set JADX_LIB or KMDUMP_CP)" >&2
        return 1
    fi
    printf '%s' "${found[0]}"
}

if [ -n "${KMDUMP_CP:-}" ]; then
    cp=$KMDUMP_CP
else
    dexlib2=$(jar 'smali-dexlib2-[0-9]*.jar')
    guava=$(jar 'guava-[0-9]*.jar')
    metadata=$(jar 'kotlin-metadata-jvm-[0-9]*.jar')
    stdlib=$(jar 'kotlin-stdlib-[0-9]*.jar')
    cp=$dexlib2:$guava:$metadata:$stdlib
fi

build=$here/build
rm -rf "$build"
"$JAVAC" --release 17 -Xlint:all -Werror -cp "$cp" -d "$build" "$here/KmDump.java"
"$JAVA" -cp "$build:$cp" KmDump --self-test

cd "$root"
inputs=()
if [ $# -eq 0 ]; then
    shopt -s nullglob
    inputs=(fixtures/dex/*.dex fixtures/dex/*.apk)
    shopt -u nullglob
    [ ${#inputs[@]} -gt 0 ] || { echo "regen-fixtures: no fixtures under fixtures/dex" >&2; exit 1; }
else
    for arg in "$@"; do
        input=fixtures/dex/$(basename "$arg")
        [ -f "$input" ] || { echo "regen-fixtures: no fixture $input" >&2; exit 1; }
        inputs+=("$input")
    done
fi
for input in "${inputs[@]}"; do
    name=$(basename "$input")
    name=${name%.*}
    out=fixtures/ref/$name.kotlin-metadata.json
    rm -f "$out" "$out.gz"
    "$JAVA" -XX:TieredStopAtLevel=1 -cp "$build:$cp" KmDump -q -o "$out" "$input"
    if [ "$gzip_external" = 1 ] && [[ $name == external-* ]]; then
        gzip -n -9 "$out"
    fi
done
echo "regen-fixtures: wrote ${#inputs[@]} Kotlin metadata files to fixtures/ref"
