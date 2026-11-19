#!/bin/sh
# Rebuilds tidy_charlit.dex (d8 release: no local names) and tidy_charlit.debug.dex (d8
# debug) from src/, and tidy_charlit_hand.dex (d8 release) from hand/ (the host of the
# hand-built bodies, never recompiled; without cl/Gone.class), with javac (--release 8)
# and d8 (min-api 26). Run from this directory; needs javac and d8 on PATH. The outputs
# are committed: the tests read them and do not run this script. The scratch directory is
# made under $TMPDIR when set.
set -eu
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
mkdir -p "$out/classes" "$out/rel" "$out/dbg" "$out/hand" "$out/handrel"
javac --release 8 -g -nowarn -encoding UTF-8 -d "$out/classes" src/cl/*.java
d8 --release --min-api 26 --output "$out/rel" "$out"/classes/cl/*.class
d8 --debug --min-api 26 --output "$out/dbg" "$out"/classes/cl/*.class
cp "$out/rel/classes.dex" tidy_charlit.dex
cp "$out/dbg/classes.dex" tidy_charlit.debug.dex
javac --release 8 -nowarn -encoding UTF-8 -d "$out/hand" hand/cl/*.java
# cl/Gone.class stays out: cl.Sub's superclass is then missing, its overload sets incomplete.
rm "$out/hand/cl/Gone.class"
d8 --release --min-api 26 --output "$out/handrel" "$out"/hand/cl/*.class
cp "$out/handrel/classes.dex" tidy_charlit_hand.dex
