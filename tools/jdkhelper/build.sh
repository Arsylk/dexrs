#!/usr/bin/env bash
# Builds the JVM helper (docs/DEOBF.md section 3.4) with the javac on PATH (or $JAVAC) into
# build/classes, or into the directory given as the only argument. It needs nothing but a JDK 17
# or newer: compiled with --release 17 and uses only java.base. The dexrs binary embeds the same
# sources and compiles them with the same flags into its cache; dexrs-testkit builds them with this
# script.
#
#   tools/jdkhelper/build.sh              -> tools/jdkhelper/build/classes
#   tools/jdkhelper/build.sh <dir>        -> <dir>
#   java -cp tools/jdkhelper/build/classes jdkhelper.Main self-test
#
# build/ is ignored by git. See README.md for the protocol and the whitelist.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$here/build/classes}
JAVAC=${JAVAC:-javac}

rm -rf "$out"
mkdir -p "$out"
"$JAVAC" --release 17 -Xlint:all -Werror -encoding UTF-8 -d "$out" "$here"/src/jdkhelper/*.java
