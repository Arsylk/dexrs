#!/usr/bin/env bash
# Full quality gate. Every phase must pass this before it is committed.
#   scripts/check.sh                     preflight, fmt, clippy, doc, neutrality, tests
#   scripts/check.sh --apk               also the env-gated real-application tests
#   scripts/check.sh --preflight [--apk] only the prerequisites (seconds, before any build)
#   scripts/check.sh --neutrality        only the plugin neutrality build
#   scripts/check.sh --skip-if-unchanged skip when a passing receipt matches the current tree
#   scripts/check.sh --receipt <path>    receipt path (default: $CARGO_TARGET_DIR/check-receipt.json)
#   scripts/check.sh --help              this text
# Tests whose binary and inputs did not change since they passed are not run again. No option turns
# that off, and nobody deletes the cache to get around it unless the operator asks for exactly that.
# Needs cargo-nextest (the version .config/nextest.toml requires) and python3; the preflight
# says what else is missing. Builds go to $CARGO_TARGET_DIR (default target/), the test-result
# cache to $CARGO_TARGET_DIR/test-cache/. Every test step ends with one line
#   == result (<step>): <P> passed, <F> failed, <S> skipped; <runner>, exit <N>; reused ...
# and a failing step stops the script with the runner's exit status (nextest 100).
# docs/TESTING.md, "Running".
set -euo pipefail
cd "$(dirname "$0")/.."
# Keep CI/check runs immune to any personal ~/.config/dexrs/default.toml on the host.
export DEXRS_NO_DEFAULTS=1

# Prevent leaked shell profile overrides from invalidating warm target/ caches or weakening
# dev stack-overflow tests (docs/TESTING.md, "Profiles").
for _v in CARGO_PROFILE_DEV_OPT_LEVEL CARGO_PROFILE_DEV_DEBUG CARGO_PROFILE_RELEASE_TEST_OPT_LEVEL CARGO_PROFILE_RELEASE_TEST_LTO; do
    if [ -n "${!_v:-}" ]; then
        echo "check.sh: ignoring $_v=${!_v} (Cargo.toml profiles are authoritative)" >&2
        unset "$_v"
    fi
done
if [ "${CARGO_INCREMENTAL:-}" = 0 ]; then
    unset CARGO_INCREMENTAL
fi

# Auto-cap CARGO_BUILD_JOBS when unset so Cargo never spawns 16 concurrent rustc jobs on a
# memory-constrained host.
if [ -z "${CARGO_BUILD_JOBS:-}" ] && [ -r /proc/meminfo ]; then
    _mem_gib="$(awk '/^MemTotal:/ { print int($2 / 1048576) }' /proc/meminfo)"
    _half_cpu=$(($(nproc) / 2))
    _cap=$((_mem_gib / 5))
    if [ "$_cap" -gt "$_half_cpu" ]; then _cap=$_half_cpu; fi
    if [ "$_cap" -gt 6 ]; then _cap=6; fi
    if [ "$_cap" -lt 2 ]; then _cap=2; fi
    export CARGO_BUILD_JOBS="$_cap"
fi

# Fall back to target-shared/gradle when GRADLE_CACHE is unset and ~/.gradle lacks the archives.
if [ -z "${GRADLE_CACHE:-}" ] && [ ! -d "${HOME:-}/.gradle/caches/modules-2/files-2.1/androidx.compose.runtime" ] && [ -d "$PWD/target-shared/gradle" ]; then
    export GRADLE_CACHE="$PWD/target-shared/gradle"
fi

APK=0
PREFLIGHT_ONLY=0
NEUTRALITY_ONLY=0
SKIP_IF_UNCHANGED=0
TARGET="${CARGO_TARGET_DIR:-target}"
RECEIPT_PATH="$TARGET/check-receipt.json"
while [ "$#" -gt 0 ]; do
    case "$1" in
        --apk) APK=1 ;;
        --preflight) PREFLIGHT_ONLY=1 ;;
        --neutrality) NEUTRALITY_ONLY=1 ;;
        -h | --help)
            sed -n '2,/^set /{/^#/s/^# \{0,1\}//p}' scripts/check.sh
            exit 0
            ;;
        --skip-if-unchanged) SKIP_IF_UNCHANGED=1 ;;
        --receipt)
            if [ "$#" -lt 2 ]; then
                echo "missing argument for --receipt" >&2
                exit 2
            fi
            shift
            RECEIPT_PATH="$1"
            ;;
        --receipt=*)
            RECEIPT_PATH="${1#--receipt=}"
            ;;
        *)
            echo "unknown flag $1" >&2
            exit 2
            ;;
    esac
    shift
done

if ! command -v python3 >/dev/null 2>&1; then
    echo "check.sh needs python3 (scripts/check_helper.py: preflight, test-result cache, receipt)" >&2
    exit 2
fi
HELPER=(python3 -I scripts/check_helper.py)
CACHE_DIR="$TARGET/test-cache"
# The apk step's inputs; exported only for that step, as the other steps never saw them.
APKS="${DEXRS_APKS:-}"
SAMPLES="${DEXRS_DEOBF_SAMPLES:-}"

# Heavy whole-corpus integration oracle, fuzz, and scale binaries that spend minutes running
# the full decompiler, verifier, smali, or JVM oracle pipeline. They run in the `release-test`
# step (`opt-level = 2`) instead of `dev` (`opt-level = 0`), while all unit tests, stack-depth
# overflow tests (`dexrs-deobf::budget`, `dexrs-ast`, `dexrs-idioms::tidy*`, etc.), and
# non-oracle `dexrs-deobf` tests run in `dev`. The evaluator's binaries (DEOBF_ARITH below)
# also run in `release-test`. This list is the only place the split is
# written down. It cannot drift silently: the release step stops when an entry names no test
# binary, and the dev step stops when one of its tests runs longer than
# DEXRS_DEV_TEST_BUDGET_S (default 300 s; the longest dev test takes about 72 s).
HEAVY_ORACLES="\
binary_id(dexrs::deobf_oracle) | \
binary_id(dexrs-deobf::oracle) | \
binary_id(dexrs-deobf::neutrality) | \
binary_id(dexrs-deobf::mutation) | \
binary_id(dexrs-deobf::stubs) | \
binary_id(dexrs-naming::oracle) | \
binary_id(dexrs-naming::determinism) | \
binary_id(dexrs-decompile::exec) | \
binary_id(dexrs-decompile::profile) | \
binary_id(dexrs-decompile::recompile) | \
binary_id(dexrs-decompile::determinism) | \
binary_id(dexrs-decompile::declarations) | \
binary_id(dexrs-decompile::naming_hooks) | \
binary_id(dexrs-decompile::pipeline) | \
binary_id(dexrs-decompile::kotlin_pipeline) | \
binary_id(dexrs-decompile::kotlin_recompile) | \
binary_id(dexrs-decompile::kotlin_exec) | \
binary_id(dexrs-decompile::stubs) | \
binary_id(dexrs-decompile::hostile) | \
binary_id(dexrs-smali::roundtrip) | \
binary_id(dexrs-smali::write_method) | \
binary_id(dexrs-smali::baksmali) | \
binary_id(dexrs-smali::mutation) | \
binary_id(dexrs-verify::java_fixtures) | \
binary_id(dexrs-verify::mutation) | \
binary_id(dexrs-types::fixtures) | \
binary_id(dexrs-types::kotlin) | \
binary_id(dexrs-types::oracle) | \
binary_id(dexrs-idioms::anon_scale) | \
binary_id(dexrs-idioms::class_fixtures) | \
binary_id(dexrs-structure::fixtures) | \
binary_id(dexrs-model::mutation) | \
binary_id(dexrs-format::mutation)"
# dexrs-deobf's evaluator and arithmetic binaries, which run in both steps: P2's NaN
# canonicalisation was folded away only by the optimiser, overflow checks exist only in dev.
# Every other dexrs-deobf binary runs once, in dev (or in release when it is a heavy oracle).
DEOBF_ARITH="\
binary_id(dexrs-vm) | \
binary_id(dexrs-deobf) | \
binary_id(dexrs-deobf::eval) | \
binary_id(dexrs-deobf::fuel_memo) | \
binary_id(dexrs-deobf::ranges) | \
binary_id(dexrs-deobf::jdk_diff)"
HEAVY_REQUIRE=()
while IFS= read -r id; do
    HEAVY_REQUIRE+=(--require "$id")
done < <(grep -o 'binary_id([^)]*)' <<<"$HEAVY_ORACLES $DEOBF_ARITH" | sed 's/^binary_id(\(.*\))$/\1/')

# preflight: every prerequisite of the run (docs/TESTING.md, "Running"), in about a second.
preflight() {
    local -a flags=(--cache-dir "$CACHE_DIR" --target-dir "$TARGET")
    if [ "$APK" = 1 ]; then
        flags+=(--apk)
    fi
    DEXRS_APKS="$APKS" DEXRS_DEOBF_SAMPLES="$SAMPLES" "${HELPER[@]}" preflight "${flags[@]}"
}

if [ "$PREFLIGHT_ONLY" = 1 ]; then
    preflight
    exit 0
fi

# Deterministic SHA-256 over HEAD, tracked diffs (staged and unstaged, binary-safe), and
# sorted paths + SHA-256 of all untracked non-ignored files.
tree_hash() {
    local receipt_rel="${RECEIPT_PATH#./}"
    {
        printf 'HEAD %s\n' "$(git rev-parse HEAD)"
        printf 'DIFF\n'
        git diff --binary HEAD
        printf '\nUNTRACKED\n'
        while IFS= read -r -d '' p; do
            if [ "$p" = "$receipt_rel" ]; then
                continue
            fi
            if [ -L "$p" ]; then
                printf 'L %s %s\n' "$(readlink -- "$p")" "$p"
            elif [ -f "$p" ]; then
                printf 'F %s %s\n' "$(sha256sum -- "$p" | awk '{print $1}')" "$p"
            fi
        done < <(git ls-files --others --exclude-standard -z | LC_ALL=C sort -z)
    } | sha256sum | awk '{print $1}'
}

# docs/PLUGINS.md §7: the default build (every plugin crate compiled in, none enabled) and a
# build of the binary without the plugin features export every fixture, each Phase 3 fixture
# and variant among them, byte-identically. Only the binary target is built without the
# features, since feature unification turns them back on in any test build. Both binaries are
# built in the same `$TARGET/release-test` directory (no-plugins first, copied aside, then
# default features) so all 17 core crates are compiled once and `$TARGET/release-test/dexrs`
# stays on default features for the following test steps. report.json is compared without its
# timings, the one part that varies from run to run; the exit status of every export is
# compared too. CI builds the shipped `--release` binary.
neutrality() {
    echo "== neutrality"
    local target="$TARGET"
    local out="$target/neutrality"
    rm -rf "$out"
    mkdir -p "$out/plugins/kotlin" "$out/no-plugins/kotlin"
    cargo build --profile release-test -p dexrs --bin dexrs --no-default-features
    local bin_no_plugins="$out/dexrs-no-plugins"
    cp -f "$target/release-test/dexrs" "$bin_no_plugins"
    cargo build --profile release-test -p dexrs --bin dexrs
    local bin_plugins="$target/release-test/dexrs"
    local count=0 f name build bin status
    for f in fixtures/dex/*.dex fixtures/dex/*.apk; do
        [ -e "$f" ] || continue
        name="$(basename "$f")"
        for build in plugins no-plugins; do
            if [ "$build" = plugins ]; then
                bin="$bin_plugins"
            else
                bin="$bin_no_plugins"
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
                        bin="$bin_plugins"
                    else
                        bin="$bin_no_plugins"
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
    rm -f "$bin_no_plugins"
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

START_EPOCH="$(date +%s)"
START_HASH="$(tree_hash)"
if [ "$SKIP_IF_UNCHANGED" = 1 ]; then
    if "${HELPER[@]}" receipt-check --path "$RECEIPT_PATH" --tree-hash "$START_HASH" --apk "$APK"; then
        exit 0
    fi
fi

preflight

# nextest reads NEXTEST_TEST_THREADS, not RUST_TEST_THREADS, which the memory rule of a shared
# machine sets: carry the latter over when only it is set.
if [ -n "${RUST_TEST_THREADS:-}" ] && [ -z "${NEXTEST_TEST_THREADS:-}" ]; then
    export NEXTEST_TEST_THREADS="$RUST_TEST_THREADS"
fi

# The dev step's test threads: DEXRS_DEV_TEST_THREADS=<n>, or `auto` for one per 2 GiB of
# available memory up to half the CPUs, never below NEXTEST_TEST_THREADS. The `jvm` test group
# stays at 3 (.config/nextest.toml), so the extra threads go to the Rust-only tests. Unset, the
# dev step runs at NEXTEST_TEST_THREADS like the others.
dev_test_threads() {
    local want="${DEXRS_DEV_TEST_THREADS:-}" n half base avail_mb
    if [ "$want" != auto ]; then
        printf '%s' "$want"
        return
    fi
    avail_mb="$(awk '/^MemAvailable:/ { print int($2 / 1024) }' /proc/meminfo)"
    n=$((avail_mb / 2048))
    half=$(($(nproc) / 2))
    base="${NEXTEST_TEST_THREADS:-3}"
    if [ "$n" -gt "$half" ]; then n=$half; fi
    if [ "$n" -lt "$base" ]; then n=$base; fi
    printf '%s' "$n"
}

LOGS="$(mktemp -d "${TMPDIR:-/tmp}/check-sh.XXXXXX")"
trap 'rm -rf "$LOGS"' EXIT

# nextest keeps its store (the JUnit report the cache records from) under the workspace's
# target/nextest whatever CARGO_TARGET_DIR says; this tool configuration moves it to
# $CARGO_TARGET_DIR/nextest, so that check.sh runs on different target directories do not
# read each other's reports.
mkdir -p "$TARGET"
NEXTEST_STORE="$(cd "$TARGET" && pwd)/nextest"
NEXTEST_TOOL_CONFIG="$LOGS/nextest-store.toml"
printf "[store]\ndir = '%s'\n" "$NEXTEST_STORE" >"$NEXTEST_TOOL_CONFIG"

RESULTS=()

# run_tests [options] -- <cargo args...>: one nextest step.
#   --step <name>            the name in its result line
#   --cargo-profile <p>      cargo profile (default dev)
#   --nextest-profile <p>    nextest profile (default default; `apk` also runs ignored tests only)
#   --rayon <n>              RAYON_NUM_THREADS unless the caller set it (no nested
#                            oversubscription across parallel nextest slots)
#   --threads <n>            NEXTEST_TEST_THREADS for this step
#   --filter <expr>          nextest filterset of the step
#   --doc <args>             also cargo test --doc <args> (nextest runs no doctests)
#   --budget <s>             fail when a test of the step runs longer than <s> seconds
#   --require <binary id>    fail when the build has no such test binary
# It lists the step's tests (building them), asks check_helper.py which binaries have a
# recorded pass for the same binary hash, inputs hash and test selection, runs the others,
# and records the binaries whose selected tests all passed (nextest's JUnit report).
run_tests() {
    local step="" profile=dev nprofile=default rayon_default=2 threads="" filter="" doc_str="" budget=0 prune_profile=""
    local -a require=()
    while [ "$#" -gt 0 ] && [ "$1" != -- ]; do
        case "$1" in
            --step) step=$2 ;;
            --cargo-profile) profile=$2 ;;
            --nextest-profile) nprofile=$2 ;;
            --rayon) rayon_default=$2 ;;
            --threads) threads=$2 ;;
            --filter) filter=$2 ;;
            --doc) doc_str=$2 ;;
            --budget) budget=$2 ;;
            --prune-profile) prune_profile=$2 ;;
            --require) require+=(--require-binary "$2") ;;
            *)
                echo "run_tests: unknown option $1" >&2
                exit 2
                ;;
        esac
        shift 2
    done
    shift
    local slug
    slug="$(printf '%s' "$step" | tr -c 'A-Za-z0-9' '_')"
    local list="$LOGS/$slug.list.json" plan="$LOGS/$slug.plan.json" expr_file="$LOGS/$slug.filter"
    local doc_log="$LOGS/$slug.doc.log"
    local step_rayon="${RAYON_NUM_THREADS:-$rayon_default}"
    local step_threads="${threads:-${NEXTEST_TEST_THREADS:-}}"
    local -a sel=(--profile "$nprofile") cargo_profile=() filter_args=() doc_args=()
    local -a run_env=(RAYON_NUM_THREADS="$step_rayon")
    if [ "$profile" != dev ]; then
        sel+=(--cargo-profile "$profile")
        cargo_profile=(--profile "$profile")
    fi
    if [ "$nprofile" = apk ]; then
        sel+=(--run-ignored only)
    fi
    if [ -n "$filter" ]; then
        filter_args=(-E "$filter")
    fi
    if [ -n "$doc_str" ]; then
        read -r -a doc_args <<<"$doc_str"
    fi
    if [ -n "$step_threads" ]; then
        run_env+=(NEXTEST_TEST_THREADS="$step_threads")
    fi
    local runner="nextest (NEXTEST_TEST_THREADS=${step_threads:-config}, RAYON_NUM_THREADS=$step_rayon)"
    local rc=0 ran=0 line

    # Build and list. A build failure stops the step here.
    cargo nextest list "${sel[@]}" "$@" "${filter_args[@]}" --message-format json >"$list" || rc=$?
    if [ "$rc" != 0 ]; then
        line="== result ($step): no test counts reported (the build or the runner failed); $runner, exit $rc"
        echo "$line"
        RESULTS+=("$line")
        exit "$rc"
    fi

    local -a prune_args=()
    if [ -n "$prune_profile" ]; then
        prune_args=(--prune-profile "$prune_profile")
    fi
    local action
    action="$("${HELPER[@]}" plan --step "$step" --list "$list" --cache-dir "$CACHE_DIR" \
        --filter "$filter" --setting "cargo_profile=$profile" --setting "nextest_profile=$nprofile" \
        --setting "RAYON_NUM_THREADS=$step_rayon" "${require[@]}" "${prune_args[@]}" \
        --out-plan "$plan" --out-filter "$expr_file")" || rc=$?
    if [ "$rc" != 0 ]; then
        line="== result ($step): no tests run (check.sh could not plan the step, above); $runner, exit $rc"
        echo "$line"
        RESULTS+=("$line")
        exit "$rc"
    fi

    local junit="$NEXTEST_STORE/$nprofile/junit.xml" expr
    rm -f "$junit"
    if [ "$action" = run ]; then
        ran=1
        expr="$(<"$expr_file")"
        local -a expr_args=()
        if [ -n "$expr" ]; then
            expr_args=(-E "$expr")
        fi
        env "${run_env[@]}" cargo nextest run --no-fail-fast \
            --tool-config-file "check:$NEXTEST_TOOL_CONFIG" "${sel[@]}" "$@" "${expr_args[@]}" || rc=$?
    fi
    if [ "${#doc_args[@]}" -gt 0 ]; then
        runner="$runner and cargo test --doc"
        local doc_rc=0
        env RAYON_NUM_THREADS="$step_rayon" cargo test --doc "${cargo_profile[@]}" "${doc_args[@]}" 2>&1 |
            tee "$doc_log" || doc_rc=${PIPESTATUS[0]}
        if [ "$rc" = 0 ]; then
            rc=$doc_rc
        fi
    fi

    local record_rc=0
    line="$("${HELPER[@]}" record --step "$step" --plan "$plan" --junit "$junit" --ran "$ran" \
        --rc "$rc" --runner "$runner" --doc-log "$doc_log" --max-test-seconds "$budget")" ||
        record_rc=$?
    echo "$line"
    RESULTS+=("$line")
    if [ "$rc" != 0 ]; then
        exit "$rc"
    fi
    if [ "$record_rc" != 0 ]; then
        exit "$record_rc"
    fi
}

# The fast checks first, so that a formatting, lint, rustdoc or neutrality failure stops the
# run before the tests.
echo "== fmt"
cargo fmt --all -- --check
echo "== clippy"
cargo clippy --workspace --all-targets -- -D warnings
echo "== doc"
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
neutrality

echo "== test (dev)"
run_tests --step "test (dev)" --rayon 2 --threads "$(dev_test_threads)" \
    --filter "not ($HEAVY_ORACLES)" --doc "--workspace" --prune-profile debug \
    --budget "${DEXRS_DEV_TEST_BUDGET_S:-300}" -- --workspace
# Heavy whole-corpus oracles run at opt-level 2 without LTO (Cargo.toml, profile
# release-test), with the evaluator's binaries (DEOBF_ARITH) so its arithmetic is also
# checked optimised (P2: LLVM folded away a NaN canonicalisation that only a release build
# lost).
echo "== test (release: oracles & deobf)"
run_tests --step "test (release: oracles & deobf)" --cargo-profile release-test --rayon 2 \
    --filter "($HEAVY_ORACLES) | $DEOBF_ARITH" \
    "${HEAVY_REQUIRE[@]}" -- \
    -p dexrs -p dexrs-vm -p dexrs-deobf -p dexrs-naming -p dexrs-decompile -p dexrs-smali \
    -p dexrs-verify -p dexrs-types -p dexrs-idioms -p dexrs-structure \
    -p dexrs-model -p dexrs-format
if [ "$APK" = 1 ]; then
    export DEXRS_APKS="$APKS" DEXRS_DEOBF_SAMPLES="$SAMPLES"
    echo "== apk tests ($DEXRS_APKS)"
    run_tests --step "apk tests" --cargo-profile release-test --nextest-profile apk --rayon 4 \
        --filter "test(apk)" -- --workspace
fi

END_HASH="$(tree_hash)"
ELAPSED_S=$(($(date +%s) - START_EPOCH))
if [ "$END_HASH" = "$START_HASH" ]; then
    RECEIPT_ARGS=()
    for r in "${RESULTS[@]}"; do
        RECEIPT_ARGS+=(--result "$r")
    done
    "${HELPER[@]}" receipt-write --path "$RECEIPT_PATH" --tree-hash "$START_HASH" --apk "$APK" \
        --exit 0 --elapsed "$ELAPSED_S" --timestamp "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
        "${RECEIPT_ARGS[@]}"
else
    echo "== receipt skipped: working tree changed during run"
fi
echo "== ok"
