#!/bin/sh
# Rebuilds tidy_expr.dex (d8 release: no local names) and tidy_expr.debug.dex (d8
# debug) from src/ with javac (--release 8, so that string concatenation is StringBuilder
# code) and d8 (min-api 26). Run from this directory; needs javac and d8 on PATH. The
# outputs are committed: the tests read them and do not run this script.
set -eu
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
mkdir -p "$out/classes" "$out/rel" "$out/dbg"
javac --release 8 -g -nowarn -d "$out/classes" src/tx/*.java
d8 --release --min-api 26 --output "$out/rel" "$out"/classes/tx/*.class
d8 --debug --min-api 26 --output "$out/dbg" "$out"/classes/tx/*.class
cp "$out/rel/classes.dex" tidy_expr.dex
cp "$out/dbg/classes.dex" tidy_expr.debug.dex
