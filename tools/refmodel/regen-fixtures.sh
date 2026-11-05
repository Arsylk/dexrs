#!/usr/bin/env bash
# Regenerates fixtures/ref/<name>.refmodel.txt with the reference model in
# this directory, for every fixture under fixtures/dex, or only for the fixture
# files named on the command line (java-arith.dex, fixtures/dex/external-multidex.apk,
# ...). The external-* listings are gzipped (gzip -n -9, so reruns are
# byte-identical) unless EXTERNAL_REF_GZIP=0. The tool is vetted and tested
# before it writes anything; its tests read the fixtures' refdump listings and
# dexdump references, so those must be current. scripts/build-fixtures.sh runs
# this for the fixtures it rebuilds. See README.md for the format.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
gzip_external=${EXTERNAL_REF_GZIP:-1}

(
    cd "$here"
    export GOWORK=off GOFLAGS=-mod=readonly GOPROXY=off
    go vet .
    go test -count=1 .
    go build -o bin/refmodel .
)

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
    out=fixtures/ref/$name.refmodel.txt
    rm -f "$out" "$out.gz"
    "$here/bin/refmodel" -q -o "$out" "$input"
    if [ "$gzip_external" = 1 ] && [[ $name == external-* ]]; then
        gzip -n -9 "$out"
    fi
done
echo "regen-fixtures: wrote ${#inputs[@]} refmodel listings to fixtures/ref"
