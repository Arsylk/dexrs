#!/usr/bin/env bash
# Checks the golden files of src/cases.rs against baksmali 3.0.10.
#
# The case tests write each hand-built DEX file, the baksmali flags for its
# options and dex-rs's text to a scratch directory; baksmali disassembles
# every file there, and its text is compared with the golden file. Every
# case must be equal, except `spaces`, where dex-rs puts backticks around
# names with spaces that baksmali writes bare, and `debug_extra_names`,
# where dex-rs starts the debug events after every parameter name the item
# declares (see the crate docs).
#   crates/dexrs-smali/tests/data/cases/check-with-baksmali.sh
# SMALI_CP overrides the classpath; JADX_LIB the jadx distribution it is
# taken from, as in scripts/build-fixtures.sh.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../../../.." && pwd)
JADX_LIB=${JADX_LIB:-/opt/github/jadx/jadx-cli/build/install/jadx/lib}
if [ -z "${SMALI_CP:-}" ]; then
    SMALI_CP=$(ls "$JADX_LIB"/smali-*.jar "$JADX_LIB"/guava-*.jar "$JADX_LIB"/antlr*.jar \
        "$JADX_LIB"/stringtemplate*.jar "$JADX_LIB"/jcommander*.jar | paste -sd:)
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(cd "$root" && DEXRS_SMALI_CASES_OUT="$work/out" cargo test -q -p dexrs-smali --lib cases >/dev/null)
status=0
for dex in "$work"/out/*.dex; do
    name=$(basename "$dex" .dex)
    # shellcheck disable=SC2046
    java -cp "$SMALI_CP" com.android.tools.smali.baksmali.Main d $(cat "$work/out/$name.flags") \
        -o "$work/bak/$name" "$dex"
    theirs=$(find "$work/bak/$name" -name '*.smali' | head -1)
    if diff -q "$theirs" "$here/$name.smali" >/dev/null; then
        echo "$name: equal"
    elif [ "$name" = spaces ] || [ "$name" = debug_extra_names ]; then
        echo "$name: differs where intended:"
        diff "$theirs" "$here/$name.smali" || true
    else
        echo "$name: DIFFERS"
        diff "$theirs" "$here/$name.smali" || true
        status=1
    fi
done
exit $status
