#!/usr/bin/env bash
# Builds javacheck with the javac on PATH (or $JAVAC) into build/classes, or into the
# directory given as the only argument. The tool needs nothing but a JDK 17 or newer: it is
# compiled with --release 17 and uses only the java.base and jdk.compiler modules.
#
#   tools/javacheck/build.sh              -> tools/javacheck/build/classes
#   tools/javacheck/build.sh <dir>        -> <dir>
#   java -cp tools/javacheck/build/classes javacheck.Main self-test
#
# build/ is ignored by git. See README.md for the commands and their JSON.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$here/build/classes}
JAVAC=${JAVAC:-javac}

rm -rf "$out"
mkdir -p "$out"
"$JAVAC" --release 17 -Xlint:all -Werror -encoding UTF-8 -d "$out" "$here"/src/javacheck/*.java
