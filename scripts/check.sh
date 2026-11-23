#!/usr/bin/env bash
# Full quality gate. Every phase must pass this before it is committed.
#   scripts/check.sh               fmt, clippy, tests, docs, plugin neutrality
#   scripts/check.sh --apk         also the env-gated real-application tests
#   scripts/check.sh --neutrality  only the plugin neutrality build
# Builds go to $CARGO_TARGET_DIR (default target/). Tests run under cargo-nextest when it is
# installed (DEXRS_NEXTEST=0 forces cargo test); every test step ends with one line
#   == result (<step>): <P> passed, <F> failed, <S> skipped; <runner>, exit <N>
# and a failing step stops the script with the runner's exit status (nextest 100, cargo
# test 101). docs/TESTING.md, "Running".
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
    mkdir -p "$out/plugins/kotlin" "$out/no-plugins/kotlin"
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
        case "$name" in
            kotlin-*.dex)
                for build in plugins no-plugins; do
                    if [ "$build" = plugins ]; then
                        bin="$target/release/dexrs"
                    else
                        bin="$target/no-plugins/release/dexrs"
                    fi
                    status=0
                    "$bin" export --target kotlin "$f" -o "$out/$build/kotlin/$name" >/dev/null 2>&1 || status=$?
                    echo "$status" >"$out/$build/kotlin/$name.status"
                    if [ -f "$out/$build/kotlin/$name/report.json" ]; then
                        sed -i '/^  "timings": {$/,$d' "$out/$build/kotlin/$name/report.json"
                    fi
                done
                ;;
        esac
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

# The tests run under cargo-nextest when it is installed (.config/nextest.toml: every test in a
# process of its own, the binaries side by side), else under cargo test, one binary after
# another. DEXRS_NEXTEST=0 (or false, no, off) forces cargo test, and so does a nextest that
# cannot use .config/nextest.toml (exit status 96 or 92, before it builds anything). nextest
# does not run doctests, so those run under cargo test --doc. The pass/fail sets are the same
# either way (docs/TESTING.md, "Running").
NEXTEST=0
case "$(printf '%s' "${DEXRS_NEXTEST:-1}" | tr '[:upper:]' '[:lower:]')" in
    0 | false | no | off) ;;
    *) if cargo nextest --version >/dev/null 2>&1; then NEXTEST=1; fi ;;
esac
# nextest reads NEXTEST_TEST_THREADS, not RUST_TEST_THREADS, which the memory rule of a shared
# machine sets: carry the latter over when only it is set.
if [ -n "${RUST_TEST_THREADS:-}" ] && [ -z "${NEXTEST_TEST_THREADS:-}" ]; then
    export NEXTEST_TEST_THREADS="$RUST_TEST_THREADS"
fi

LOGS="$(mktemp -d "${TMPDIR:-/tmp}/check-sh.XXXXXX")"
trap 'rm -rf "$LOGS"' EXIT

# run_logged <log> <command...>: the command, its output (standard error included) also
# appended to <log>; returns its exit status.
run_logged() {
    local log=$1 rc=0
    shift
    "$@" 2>&1 | tee -a "$log" || rc=${PIPESTATUS[0]}
    return "$rc"
}

# summarize <step> <log> <runner> <exit status>: prints the step's one-line result,
#   == result (<step>): <P> passed, <F> failed, <S> skipped; <runner>, exit <N>
# from nextest's Summary lines (failed counts failed, exec failed and timed out; skipped
# counts ignored and filtered-out tests) and cargo test's "test result:" lines (skipped =
# ignored + filtered out). A run that reported no counts at all (a build failure) says so.
summarize() {
    local step=$1 log=$2 runner=$3 rc=$4 counts
    counts="$(sed 's/\x1b\[[0-9;]*m//g' "$log" | awk '
        function num(pattern) { return match($0, pattern) ? substr($0, RSTART, RLENGTH) + 0 : 0 }
        /^ *Summary \[/ {
            n++
            p += num("[0-9]+ passed"); f += num("[0-9]+ failed") + num("[0-9]+ exec failed")
            f += num("[0-9]+ timed out"); s += num("[0-9]+ skipped")
        }
        /^test result: / {
            n++
            p += num("[0-9]+ passed"); f += num("[0-9]+ failed")
            s += num("[0-9]+ ignored") + num("[0-9]+ filtered out")
        }
        END { printf "%d %d %d %d", n, p, f, s }')"
    local n p f s
    read -r n p f s <<<"$counts"
    if [ "$n" = 0 ]; then
        echo "== result ($step): no test counts reported (the build or the runner failed); $runner, exit $rc"
    else
        echo "== result ($step): $p passed, $f failed, $s skipped; $runner, exit $rc"
    fi
}

# run_tests <step> <cargo profile> <all|apk> <cargo arguments...>: the tests those arguments
# select under the profile (dev: the default test profile), doctests included for `all`; for
# `apk`, the ignored tests whose names contain apk (cargo test's `-- --ignored apk`), in
# nextest's `apk` profile. Prints the step's result line and exits with the runner's status
# when a test failed (nextest 100, cargo test 101).
run_tests() {
    local step=$1 profile=$2 kind=$3
    shift 3
    local log="$LOGS/$step.log" rc=0 runner
    local -a cargo_profile=() nextest_profile=()
    if [ "$profile" != dev ]; then
        cargo_profile=(--profile "$profile")
        nextest_profile=(--cargo-profile "$profile")
    fi
    : >"$log"
    if [ "$NEXTEST" = 1 ]; then
        runner="nextest (NEXTEST_TEST_THREADS=${NEXTEST_TEST_THREADS:-config})"
        if [ "$kind" = apk ]; then
            run_logged "$log" cargo nextest run --no-fail-fast --profile apk "${nextest_profile[@]}" "$@" \
                --run-ignored only -E 'test(apk)' || rc=$?
        else
            run_logged "$log" cargo nextest run --no-fail-fast "${nextest_profile[@]}" "$@" || rc=$?
        fi
        if [ "$rc" = 96 ] || [ "$rc" = 92 ]; then
            echo "== nextest cannot run with .config/nextest.toml (exit $rc, above): cargo test from here on"
            NEXTEST=0
            rc=0
            : >"$log"
        elif [ "$kind" = all ]; then
            runner="$runner and cargo test --doc"
            local doc_rc=0
            run_logged "$log" cargo test --doc "${cargo_profile[@]}" "$@" || doc_rc=$?
            if [ "$rc" = 0 ]; then
                rc=$doc_rc
            fi
        fi
    fi
    if [ "$NEXTEST" = 0 ]; then
        runner="cargo test"
        if [ "$kind" = apk ]; then
            run_logged "$log" cargo test "${cargo_profile[@]}" "$@" -- --ignored apk || rc=$?
        else
            run_logged "$log" cargo test "${cargo_profile[@]}" "$@" || rc=$?
        fi
    fi
    summarize "$step" "$log" "$runner" "$rc"
    if [ "$rc" != 0 ]; then
        exit "$rc"
    fi
}

echo "== fmt"
cargo fmt --all -- --check
echo "== clippy"
cargo clippy --workspace --all-targets -- -D warnings
echo "== test"
run_tests test dev all --workspace
# The evaluator's arithmetic must not depend on the optimiser (P2: LLVM folded away a NaN
# canonicalisation that only a release build lost), so its tests also run optimised: at
# opt-level 3 without LTO (Cargo.toml, profile release-test).
echo "== test (release: dexrs-deobf)"
run_tests "test (release: dexrs-deobf)" release-test all -p dexrs-deobf
echo "== doc"
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
neutrality
if [ "$APK" = 1 ]; then
    : "${DEXRS_APKS:=/opt/github/jadx/com.hddoc.hink.apk:/home/arsylk/pl.nask.mobywatel.apk}"
    export DEXRS_APKS
    export DEXRS_DEOBF_SAMPLES="${DEXRS_DEOBF_SAMPLES:-/opt/github/dex-rs-samples}"
    echo "== apk tests ($DEXRS_APKS)"
    run_tests "apk tests" release-test apk --workspace
fi
echo "== ok"
