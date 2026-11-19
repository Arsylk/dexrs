#!/bin/sh
# Rebuilds the DEX files of tests/anon.rs. Run from this directory; needs javac, d8 and java on
# PATH and the jadx distribution's r8 and smali jars (JADX_LIB overrides their directory). The
# outputs are committed: the tests read them and do not run this script. The scratch
# directory is made under $TMPDIR when set.
#   anon.dex          src/ with javac --release 17 -g and d8 --debug   (min-api 26)
#   anon.release.dex  the same classes, d8 --release
#   anon.r8.dex       the same classes, R8 --release keeping every class and member
#   anon_neg.dex      smali/: the shapes no compiler writes (two creation sites, a cast and
#                     a class literal naming the class, a capture of a variable its loop
#                     assigns created in the loop's condition, a store before the
#                     superclass call, an ignored constructor parameter with a pure and
#                     with an impure argument, a literal stored into a final field, a
#                     class nested in an anonymous class reading its instance, a
#                     declared method called through a local of the class's type, a
#                     captured value of the enclosing type that is not `this`, an outer
#                     field written outside the constructor before a chain read, a chain
#                     read through an outer field holding another instance)
set -eu
lib=${JADX_LIB:-/opt/github/jadx/jadx-cli/build/install/jadx/lib}
r8=$(ls "$lib"/r8-*.jar | head -1)
android=$(ls /opt/android-sdk/platforms/android-*/android.jar 2>/dev/null | sort -V | tail -1)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
mkdir -p "$out/classes" "$out/dbg" "$out/rel" "$out/r8"
javac -g -parameters --release 17 -encoding UTF-8 -Xlint:none -d "$out/classes" src/an/*.java
classes=$(find "$out/classes" -name '*.class' | sort)
# shellcheck disable=SC2086
d8 --debug --min-api 26 --lib "$android" --output "$out/dbg" $classes
# shellcheck disable=SC2086
d8 --release --min-api 26 --lib "$android" --output "$out/rel" $classes
printf -- '-keep class ** { *; }\n-dontobfuscate\n-keepattributes *\n' > "$out/keep.cfg"
# shellcheck disable=SC2086
java -cp "$r8" com.android.tools.r8.R8 --release --min-api 26 --no-minification \
    --lib "$android" --pg-conf "$out/keep.cfg" --output "$out/r8" $classes
cp "$out/dbg/classes.dex" anon.dex
cp "$out/rel/classes.dex" anon.release.dex
cp "$out/r8/classes.dex" anon.r8.dex
java -cp "$lib/*" com.android.tools.smali.smali.Main a --api 26 -o anon_neg.dex smali
