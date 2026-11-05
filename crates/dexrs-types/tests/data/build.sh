#!/usr/bin/env bash
# Rebuilds the DEX files of the dexrs-types integration tests from their sources here:
#   generics/**/*.java -> javac --release 17 -> d8 --release --min-api 26 -> generics.dex
# Run from the repository root: crates/dexrs-types/tests/data/build.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
lib=${ANDROID_JAR:-$(ls /opt/android-sdk/platforms/android-*/android.jar | sort -V | tail -1)}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mapfile -t sources < <(find "$here/generics" -name '*.java' | sort)
javac --release 17 -d "$work/classes" "${sources[@]}"
mapfile -t classes < <(find "$work/classes" -name '*.class' | sort)
d8 --release --min-api 26 --lib "$lib" --output "$work" "${classes[@]}"
cp "$work/classes.dex" "$here/generics.dex"
