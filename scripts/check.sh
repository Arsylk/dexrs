#!/usr/bin/env bash
# Full quality gate. Every phase must pass this before it is committed.
#   scripts/check.sh          fmt, clippy, tests, docs
#   scripts/check.sh --apk    also the env-gated real-application tests
set -euo pipefail
cd "$(dirname "$0")/.."

APK=0
for a in "$@"; do
    case "$a" in
        --apk) APK=1 ;;
        *) echo "unknown flag $a" >&2; exit 2 ;;
    esac
done

echo "== fmt"
cargo fmt --all -- --check
echo "== clippy"
cargo clippy --workspace --all-targets -- -D warnings
echo "== test"
cargo test --workspace
echo "== doc"
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
if [ "$APK" = 1 ]; then
    : "${DEXRS_APKS:=/opt/github/jadx/com.hddoc.hink.apk:/home/arsylk/pl.nask.mobywatel.apk}"
    export DEXRS_APKS
    echo "== apk tests ($DEXRS_APKS)"
    cargo test --workspace --release -- --ignored apk
fi
echo "== ok"
