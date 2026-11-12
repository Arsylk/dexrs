#!/usr/bin/env bash
# The regex check of the JVM helper (docs/DEOBF.md section 3.6, P9): random patterns and inputs
# that Regex.java accepts, answered by OpenJDK's engine (the java on PATH) and by ICU4C, the
# engine under libcore's java.util.regex, through uregex as libcore's MatcherNative calls it
# (no flags, ICU's default backtrack stack limit). Compared: whether the whole input matches,
# and every match of the find loop with the spans of the groups outside quantifiers; then each
# deep pattern at the longest input the helper's stack bounds accept. Prints a JSON summary and
# exits with status 1 when the engines differ on a case the helper accepts.
#
#   gen/icu_regex_check.sh [cases] [seed] [work dir]
#
# Needs a C compiler (cc, or $CC), ICU4C's headers and libraries (pkg-config icu-i18n icu-uc,
# or $ICU_CFLAGS and $ICU_LIBS), javac and java (on PATH, or $JAVAC and $JAVA). ICU's own
# build of another release can be pointed at with ICU_CFLAGS, ICU_LIBS and LD_LIBRARY_PATH.
# Measured 2026-11-12 against ICU4C 78.3 (the ICU of API 37, Unicode.ICU_BY_API) and OpenJDK
# 25.0.3: 0 differences with 200,000 generated cases for each of the seeds 1, 2 and 3 (about
# 140,000 compared per seed, the rest refused by Regex.java) and the 72 deep cases. With ':'
# let into classes, or with ICU's stack bound relaxed eightfold, the same run reports
# differences (`[:ab:]`, U_REGEX_STACK_OVERFLOW).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cases=${1:-20000}
seed=${2:-1}
work=${3:-$(mktemp -d)}
mkdir -p "$work"
CC=${CC:-cc}
JAVAC=${JAVAC:-javac}
JAVA=${JAVA:-java}
export JAVAC
if [ -z "${ICU_LIBS:-}" ]; then
    ICU_CFLAGS=$(pkg-config --cflags icu-i18n icu-uc)
    ICU_LIBS=$(pkg-config --libs icu-i18n icu-uc)
fi
# shellcheck disable=SC2086
"$CC" -O2 -std=c11 -D_POSIX_C_SOURCE=200809L -Wall -Wextra -Werror ${ICU_CFLAGS:-} \
    -o "$work/icu_regex" "$here/icu/icu_regex.c" $ICU_LIBS
"$here/../build.sh" "$work/classes" >/dev/null
"$JAVAC" --release 17 -Xlint:all -Werror -encoding UTF-8 -cp "$work/classes" -d "$work/diff" \
    "$here/icu/RegexDiff.java"
"$JAVA" -Xss512m -cp "$work/classes:$work/diff" jdkhelper.RegexDiff "$work/icu_regex" "$cases" "$seed"
