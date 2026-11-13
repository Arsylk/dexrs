#!/usr/bin/env bash
# Full quality gate. Every phase must pass this before it is committed.
#   scripts/check.sh               fmt, clippy, tests, docs, plugin neutrality
#   scripts/check.sh --apk         also the env-gated real-application tests
#   scripts/check.sh --neutrality  only the plugin neutrality build
# Builds go to $CARGO_TARGET_DIR (default target/).
set -euo pipefail
cd "$(dirname "$0")/.."

APK=0
NEUTRALITY_ONLY=0
for a in "$@"; do
    case "$a" in
        --apk) APK=1 ;;
        --neutrality) NEUTRALITY_ONLY=1 ;;
        *) echo "unknown flag $a" >&2; exit 2 ;;
    esac
done

# docs/PLUGINS.md §7: the default build (every plugin crate compiled in, none enabled) and a
# build of the binary without the plugin features export every fixture, each Phase 3 fixture
# and variant among them, byte-identically. Only the binary target is built without the
# features, since feature unification turns them back on in any test build. report.json is
# compared without its timings, the one part that varies from run to run; the exit status of
# every export is compared too.
neutrality() {
    echo "== neutrality"
    local target="${CARGO_TARGET_DIR:-target}"
    cargo build --release -p dexrs --bin dexrs
    cargo build --release -p dexrs --bin dexrs --no-default-features \
        --target-dir "$target/no-plugins"
    local out="$target/neutrality"
    rm -rf "$out"
    mkdir -p "$out/plugins" "$out/no-plugins"
    local count=0 f name build bin status
    for f in fixtures/dex/*.dex fixtures/dex/*.apk; do
        [ -e "$f" ] || continue
        name="$(basename "$f")"
        for build in plugins no-plugins; do
            if [ "$build" = plugins ]; then
                bin="$target/release/dexrs"
            else
                bin="$target/no-plugins/release/dexrs"
            fi
            status=0
            "$bin" export "$f" -o "$out/$build/$name" >/dev/null 2>&1 || status=$?
            echo "$status" >"$out/$build/$name.status"
            if [ -f "$out/$build/$name/report.json" ]; then
                sed -i '/^  "timings": {$/,$d' "$out/$build/$name/report.json"
            fi
        done
        count=$((count + 1))
    done
    if [ "$count" = 0 ]; then
        echo "neutrality: no fixture under fixtures/dex" >&2
        exit 1
    fi
    if ! diff -r "$out/plugins" "$out/no-plugins" >"$out/diff.txt"; then
        echo "neutrality: the exports differ with the plugin crates compiled in:" >&2
        head -n 50 "$out/diff.txt" >&2
        exit 1
    fi
    echo "neutrality: $count fixtures export identically with and without the plugin crates"
}

if [ "$NEUTRALITY_ONLY" = 1 ]; then
    neutrality
    echo "== ok"
    exit 0
fi

echo "== fmt"
cargo fmt --all -- --check
echo "== clippy"
cargo clippy --workspace --all-targets -- -D warnings
echo "== test"
cargo test --workspace
# The evaluator's arithmetic must not depend on the optimiser (P2: LLVM folded away a NaN
# canonicalisation that only a release build lost), so its tests also run optimised.
echo "== test (release: dexrs-deobf)"
cargo test --release -p dexrs-deobf
echo "== doc"
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
neutrality
if [ "$APK" = 1 ]; then
    : "${DEXRS_APKS:=/opt/github/jadx/com.hddoc.hink.apk:/home/arsylk/pl.nask.mobywatel.apk}"
    export DEXRS_APKS
    export DEXRS_DEOBF_SAMPLES="${DEXRS_DEOBF_SAMPLES:-/opt/github/dex-rs-samples}"
    echo "== apk tests ($DEXRS_APKS)"
    cargo test --workspace --release -- --ignored apk
fi
echo "== ok"
