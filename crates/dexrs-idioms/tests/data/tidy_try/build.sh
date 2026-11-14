#!/bin/sh
# Rebuilds the DEX files of tests/tidy_try.rs with the jadx distribution's smali jar
# (smali 3.0.10; SMALI_LIB overrides its directory). Run from this directory; needs java on
# PATH. The outputs are committed: the tests read them and do not run this script.
#   tidy_try.dex       smali/: the shapes the pipeline test exports, recompiles and runs
#   tidy_try_hand.dex  hand/:  the host of the hand-built bodies (names an undefined class,
#                              so it is never recompiled)
set -eu
lib=${SMALI_LIB:-/opt/github/jadx/jadx-cli/build/install/jadx/lib}
java -cp "$lib/*" com.android.tools.smali.smali.Main a --api 26 -o tidy_try.dex smali
java -cp "$lib/*" com.android.tools.smali.smali.Main a --api 26 -o tidy_try_hand.dex hand
