#!/usr/bin/env bash
# Builds ktcheck with the javac on PATH (or $JAVAC) against kotlinc's own
# kotlin-compiler.jar (never kotlin-compiler-embeddable; see docs/KOTLIN.md section 10.2),
# into build/classes or the directory given as the only argument.
#
#   tools/ktcheck/build.sh              -> tools/ktcheck/build/classes
#   tools/ktcheck/build.sh <dir>        -> <dir>
#   java --enable-native-access=ALL-UNNAMED --sun-misc-unsafe-memory-access=allow \
#       -cp tools/ktcheck/build/classes:/usr/share/kotlin/lib/kotlin-compiler.jar \
#       ktcheck.Main self-test
#
# build/ is ignored by git. See README.md for the commands and their JSON.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$here/build/classes}
JAVAC=${JAVAC:-javac}
KOTLINC=${KOTLINC:-kotlinc}

if [ -z "${KOTLIN_HOME:-}" ]; then
    if command -v "$KOTLINC" >/dev/null 2>&1; then
        KOTLIN_HOME=$(dirname "$(dirname "$(readlink -f "$(command -v "$KOTLINC")")")")
    fi
    if [ -z "${KOTLIN_HOME:-}" ] || [ ! -f "$KOTLIN_HOME/lib/kotlin-compiler.jar" ]; then
        KOTLIN_HOME=/usr/share/kotlin
    fi
fi

COMPILER_JAR=${KOTLIN_COMPILER_JAR:-$KOTLIN_HOME/lib/kotlin-compiler.jar}
if [ ! -f "$COMPILER_JAR" ]; then
    printf 'ktcheck/build.sh: %s not found (set KOTLIN_HOME or KOTLIN_COMPILER_JAR)\n' "$COMPILER_JAR" >&2
    exit 1
fi

rm -rf "$out"
mkdir -p "$out"
"$JAVAC" --release 17 -Xlint:all -Werror -encoding UTF-8 \
    -cp "$COMPILER_JAR" \
    -d "$out" "$here"/src/ktcheck/*.java
