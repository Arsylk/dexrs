#!/usr/bin/env bash
# Rebuilds the committed class files under classes/ from src/ with the javac
# on PATH (javac 25 built the committed set). Deterministic for one javac.
set -euo pipefail
cd "$(dirname "$0")"
rm -rf classes
mkdir -p classes/plain classes/module classes/equality/one classes/equality/two
javac -g -parameters --release 17 -encoding UTF-8 -Xlint:none -d classes/plain \
    src/plain/demo/*.java
javac -g -parameters --release 17 -encoding UTF-8 -Xlint:none -d classes/module \
    src/module/module-info.java src/module/demo/api/*.java
# Two builds of the same declarations with different pools and layouts, for
# the equality tests; both use the annotation types of the plain set.
for build in one two; do
    javac -g -parameters --release 17 -encoding UTF-8 -Xlint:none -cp classes/plain \
        -d "classes/equality/$build" "src/equality/$build"/demo/*.java
done
find classes -name '*.class' | LC_ALL=C sort
