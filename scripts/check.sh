#!/usr/bin/env bash
# Full quality gate. Every phase must pass this before it is committed.
#   scripts/check.sh                     fmt, clippy, tests, docs, plugin neutrality
#   scripts/check.sh --apk               also the env-gated real-application tests
#   scripts/check.sh --neutrality        only the plugin neutrality build
#   scripts/check.sh --skip-if-unchanged skip when a passing receipt matches the current tree
#   scripts/check.sh --receipt <path>    receipt path (default: $CARGO_TARGET_DIR/check-receipt.json)
# Builds go to $CARGO_TARGET_DIR (default target/). Tests run under cargo-nextest when it is
# installed (DEXRS_NEXTEST=0 forces cargo test); every test step ends with one line
#   == result (<step>): <P> passed, <F> failed, <S> skipped; <runner>, exit <N>
# and a failing step stops the script with the runner's exit status (nextest 100, cargo
# test 101). docs/TESTING.md, "Running".
set -euo pipefail
cd "$(dirname "$0")/.."

APK=0
NEUTRALITY_ONLY=0
SKIP_IF_UNCHANGED=0
RECEIPT_PATH="${CARGO_TARGET_DIR:-target}/check-receipt.json"
while [ "$#" -gt 0 ]; do
    case "$1" in
        --apk) APK=1 ;;
        --neutrality) NEUTRALITY_ONLY=1 ;;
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

# Heavy whole-corpus integration oracle, fuzz, and scale binaries that spend minutes running
# the full decompiler, verifier, smali, or JVM oracle pipeline. Under nextest these run in the
# `release-test` step (`opt-level = 3`) instead of `dev` (`opt-level = 0`), while all unit
# tests, stack-depth overflow tests (`dexrs-deobf::budget`, `dexrs-ast`, `dexrs-idioms::tidy*`,
# etc.), and non-oracle `dexrs-deobf` tests continue to run in `dev`. Every `dexrs-deobf`
# binary also runs in `release-test` via `| package(dexrs-deobf)`.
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
binary_id(dexrs-decompile::rename_short) | \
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

hash_stdin() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum | awk '{print $1}'
    else
        shasum -a 256 | awk '{print $1}'
    fi
}

hash_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum -- "$1" | awk '{print $1}'
    else
        shasum -a 256 -- "$1" | awk '{print $1}'
    fi
}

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
                printf 'F %s %s\n' "$(hash_file "$p")" "$p"
            fi
        done < <(git ls-files --others --exclude-standard -z | LC_ALL=C sort -z)
    } | hash_stdin
}

json_escape() {
    local s=$1
    s="${s//\\/\\\\}"
    s="${s//\"/\\\"}"
    s="${s//$'\n'/\\n}"
    s="${s//$'\r'/\\r}"
    s="${s//$'\t'/\\t}"
    printf '%s' "$s"
}

write_receipt() {
    local path=$1 hash=$2 apk=$3 rc=$4 elapsed=$5 ts=$6
    shift 6
    mkdir -p "$(dirname "$path")"
    local tmp="${path}.tmp.$$"
    {
        printf '{\n'
        printf '  "tree_hash": "%s",\n' "$(json_escape "$hash")"
        printf '  "apk": %d,\n' "$apk"
        printf '  "exit": %d,\n' "$rc"
        printf '  "elapsed_s": %d,\n' "$elapsed"
        printf '  "timestamp": "%s",\n' "$(json_escape "$ts")"
        printf '  "results": ['
        local first=1 r
        for r in "$@"; do
            if [ "$first" = 1 ]; then
                printf '\n'
                first=0
            else
                printf ',\n'
            fi
            printf '    "%s"' "$(json_escape "$r")"
        done
        if [ "$first" = 0 ]; then
            printf '\n  ]\n'
        else
            printf ']\n'
        fi
        printf '}\n'
    } >"$tmp"
    mv -f "$tmp" "$path"
}

# check_receipt <path> <expected_hash> <need_apk>: prints the cached receipt summary and
# returns 0 if the receipt matches the tree hash, exited 0, and covers --apk when requested;
# returns 1 otherwise.
check_receipt() {
    local path=$1 expected_hash=$2 need_apk=$3
    [ -f "$path" ] || return 1
    if command -v python3 >/dev/null 2>&1; then
        python3 -I - "$path" "$expected_hash" "$need_apk" <<'PY'
import json, sys
path, expected_hash, need_apk = sys.argv[1], sys.argv[2], int(sys.argv[3])
try:
    with open(path, "r", encoding="utf-8") as f:
        data = json.load(f)
except Exception:
    sys.exit(1)
if not isinstance(data, dict):
    sys.exit(1)
if data.get("tree_hash") != expected_hash:
    sys.exit(1)
if data.get("exit") != 0:
    sys.exit(1)
if need_apk and data.get("apk") != 1:
    sys.exit(1)
short = expected_hash[:12]
elapsed = data.get("elapsed_s", "?")
ts = data.get("timestamp", "?")
apk_flag = " --apk" if data.get("apk") == 1 else ""
print(f"== skipped (unchanged tree {short}; cached{apk_flag} receipt {path}, {elapsed}s at {ts})")
for line in data.get("results", []):
    print(line)
print("== ok")
PY
    else
        # Minimal pure-awk fallback for the exact JSON layout write_receipt emits.
        awk -v exp_hash="$expected_hash" -v need_apk="$need_apk" -v rpath="$path" '
            /"tree_hash":/ { gsub(/^.*": *"|",?$/, ""); th = $0 }
            /"apk":/ { gsub(/^.*": *|,?$/, ""); apk = $0 + 0 }
            /"exit":/ { gsub(/^.*": *|,?$/, ""); rc = $0 + 0 }
            /"elapsed_s":/ { gsub(/^.*": *|,?$/, ""); el = $0 }
            /"timestamp":/ { gsub(/^.*": *"|",?$/, ""); ts = $0 }
            /"== result / { gsub(/^ *"|",?$/, ""); res[++n] = $0 }
            END {
                if (th != exp_hash || rc != 0 || (need_apk == 1 && apk != 1)) exit 1
                apk_flag = (apk == 1) ? " --apk" : ""
                printf "== skipped (unchanged tree %s; cached%s receipt %s, %ss at %s)\n", \
                    substr(exp_hash, 1, 12), apk_flag, rpath, el, ts
                for (i = 1; i <= n; i++) print res[i]
                print "== ok"
            }
        ' "$path"
    fi
}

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

START_EPOCH="$(date +%s)"
START_HASH="$(tree_hash)"
if [ "$SKIP_IF_UNCHANGED" = 1 ]; then
    if check_receipt "$RECEIPT_PATH" "$START_HASH" "$APK"; then
        exit 0
    fi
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

RESULTS=()

# run_logged <log> <command...>: the command, its output (standard error included) also
# appended to <log>; returns its exit status.
run_logged() {
    local log=$1 rc=0
    shift
    "$@" 2>&1 | tee -a "$log" || rc=${PIPESTATUS[0]}
    return "$rc"
}

# summarize <step> <log> <runner> <exit status>: prints and records the step's one-line result,
#   == result (<step>): <P> passed, <F> failed, <S> skipped; <runner>, exit <N>
# from nextest's Summary lines (failed counts failed, exec failed and timed out; skipped
# counts ignored and filtered-out tests) and cargo test's "test result:" lines (skipped =
# ignored + filtered out). A run that reported no counts at all (a build failure) says so.
summarize() {
    local step=$1 log=$2 runner=$3 rc=$4 counts line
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
        line="== result ($step): no test counts reported (the build or the runner failed); $runner, exit $rc"
    else
        line="== result ($step): $p passed, $f failed, $s skipped; $runner, exit $rc"
    fi
    echo "$line"
    RESULTS+=("$line")
}

# run_tests <step> <cargo profile> <all|apk> <rayon_default> <nextest_filter> <doc_args> -- <cargo_args...>
# Runs the tests selected by <cargo_args> (and <nextest_filter> when non-empty under nextest)
# under <cargo profile> (`dev`: default test profile). Doctests run for `all` using <doc_args>
# (split on whitespace, e.g. "--workspace" or "-p dexrs-deobf"). Sets RAYON_NUM_THREADS to
# <rayon_default> unless already set by the caller, preventing nested rayon oversubscription
# across parallel nextest slots while leaving explicit ThreadPoolBuilder pools untouched.
run_tests() {
    local step=$1 profile=$2 kind=$3 rayon_default=$4 nextest_filter=$5 doc_args_str=$6
    shift 6
    if [ "${1:-}" = "--" ]; then
        shift
    fi
    local log="$LOGS/$(printf '%s' "$step" | tr ' /:' '___').log" rc=0 runner
    local step_rayon="${RAYON_NUM_THREADS:-$rayon_default}"
    local -a cargo_profile=() nextest_profile=() filter_args=() doc_args=()
    if [ "$profile" != dev ]; then
        cargo_profile=(--profile "$profile")
        nextest_profile=(--cargo-profile "$profile")
    fi
    if [ -n "$nextest_filter" ]; then
        filter_args=(-E "$nextest_filter")
    fi
    if [ -n "$doc_args_str" ]; then
        read -r -a doc_args <<<"$doc_args_str"
    fi
    : >"$log"
    if [ "$NEXTEST" = 1 ]; then
        runner="nextest (NEXTEST_TEST_THREADS=${NEXTEST_TEST_THREADS:-config}, RAYON_NUM_THREADS=$step_rayon)"
        if [ "$kind" = apk ]; then
            run_logged "$log" env RAYON_NUM_THREADS="$step_rayon" \
                cargo nextest run --no-fail-fast --profile apk "${nextest_profile[@]}" "$@" \
                --run-ignored only -E 'test(apk)' || rc=$?
        else
            run_logged "$log" env RAYON_NUM_THREADS="$step_rayon" \
                cargo nextest run --no-fail-fast "${nextest_profile[@]}" "$@" "${filter_args[@]}" || rc=$?
        fi
        if [ "$rc" = 96 ] || [ "$rc" = 92 ]; then
            echo "== nextest cannot run with .config/nextest.toml (exit $rc, above): cargo test from here on"
            NEXTEST=0
            rc=0
            : >"$log"
        elif [ "$kind" = all ]; then
            runner="$runner and cargo test --doc"
            local doc_rc=0
            run_logged "$log" env RAYON_NUM_THREADS="$step_rayon" \
                cargo test --doc "${cargo_profile[@]}" "${doc_args[@]}" || doc_rc=$?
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
            run_logged "$log" cargo test "${cargo_profile[@]}" "${doc_args[@]}" || rc=$?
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
if [ "$NEXTEST" = 1 ]; then
    echo "== test (dev)"
    run_tests "test (dev)" dev all 2 "not ($HEAVY_ORACLES)" "--workspace" -- --workspace
    # Heavy whole-corpus oracles run at opt-level 3 without LTO (Cargo.toml, profile
    # release-test), combined with `package(dexrs-deobf)` so the evaluator's arithmetic is
    # also checked optimised (P2: LLVM folded away a NaN canonicalisation that only a release
    # build lost).
    if [ "$NEXTEST" = 1 ]; then
        echo "== test (release: oracles & deobf)"
        run_tests "test (release: oracles & deobf)" release-test all 2 \
            "($HEAVY_ORACLES) | package(dexrs-deobf)" "-p dexrs-deobf" -- \
            -p dexrs -p dexrs-deobf -p dexrs-naming -p dexrs-decompile -p dexrs-smali \
            -p dexrs-verify -p dexrs-types -p dexrs-idioms -p dexrs-structure \
            -p dexrs-model -p dexrs-format
    else
        echo "== test (release: dexrs-deobf)"
        run_tests "test (release: dexrs-deobf)" release-test all 2 "" "-p dexrs-deobf" -- -p dexrs-deobf
    fi
else
    echo "== test"
    run_tests test dev all 2 "" "--workspace" -- --workspace
    # The evaluator's arithmetic must not depend on the optimiser (P2: LLVM folded away a NaN
    # canonicalisation that only a release build lost), so its tests also run optimised: at
    # opt-level 3 without LTO (Cargo.toml, profile release-test).
    echo "== test (release: dexrs-deobf)"
    run_tests "test (release: dexrs-deobf)" release-test all 2 "" "-p dexrs-deobf" -- -p dexrs-deobf
fi
echo "== doc"
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
neutrality
if [ "$APK" = 1 ]; then
    : "${DEXRS_APKS:=/opt/github/jadx/com.hddoc.hink.apk:/home/arsylk/pl.nask.mobywatel.apk}"
    export DEXRS_APKS
    export DEXRS_DEOBF_SAMPLES="${DEXRS_DEOBF_SAMPLES:-/opt/github/dex-rs-samples}"
    echo "== apk tests ($DEXRS_APKS)"
    run_tests "apk tests" release-test apk 4 "" "" -- --workspace
fi

END_HASH="$(tree_hash)"
ELAPSED_S=$(( $(date +%s) - START_EPOCH ))
if [ "$END_HASH" = "$START_HASH" ]; then
    write_receipt "$RECEIPT_PATH" "$START_HASH" "$APK" 0 "$ELAPSED_S" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
        "${RESULTS[@]}"
else
    echo "== receipt skipped: working tree changed during run"
fi
echo "== ok"
