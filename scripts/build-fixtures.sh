#!/usr/bin/env bash
# Builds every fixture under fixtures/src into fixtures/dex and records
# reference output under fixtures/ref. The output directories are wiped and
# rebuilt, nothing machine specific (absolute paths, timestamps) ends up in
# the result, so running the script twice yields identical trees.
#
# Needs: javac, kotlinc, d8, dexdump, java, gzip, unzip, and the
# smali/baksmali, r8 and kotlin-stdlib jars of a jadx distribution (override
# with SMALI_CP, R8_JAR, KOTLIN_STDLIB). An android.jar is picked from the
# Android SDK when one is installed and used as the --lib of d8 and R8;
# otherwise the JDK is used. Go 1.27.1 or newer (the version
# tools/refdump/go.mod names) is needed to rebuild the refdump listings; without
# a go on PATH the script keeps the listings it finds and warns that those of
# the rebuilt fixtures may be stale.
#
# Inputs and outputs:
#   fixtures/src/java/<set>/**/*.java    javac -g -parameters --release 17, then
#                                        d8 --debug   -> fixtures/dex/java-<set>.dex
#                                        d8 --release -> fixtures/dex/java-<set>.release.dex
#   fixtures/src/kotlin/<set>/**/*.kt    kotlinc -jvm-target 17, then
#                                        d8 --debug   -> fixtures/dex/kotlin-<set>.dex
#                                        R8 --release -> fixtures/dex/kotlin-<set>.r8.dex
#                                        (keep-everything config: fixtures/src/kotlin/r8-default.cfg)
#   fixtures/src/smali/<set>/**/*.smali  smali assemble -> fixtures/dex/smali-<set>.dex
#   fixtures/external/*.dex, *.apk       copied as fixtures/dex/external-<name>
#
# Optional per-set files in fixtures/src/<lang>/<set>/:
#   api            API level: d8/R8 --min-api or smali --api (default: $MIN_API)
#   javac.flags    extra javac arguments, one per line
#   kotlinc.flags  extra kotlinc arguments, one per line
#   d8.flags       extra d8 arguments, one per line (both variants)
#   proguard.cfg   R8 configuration used instead of fixtures/src/kotlin/r8-default.cfg
#
# References, for every produced DEX and every DEX entry of a produced APK
# (the entries dexrs-container loads, see apk_dex_entries; named
# <apk-stem>.<entry path without .dex, with every / replaced by .>, as
# Fixture::entry_ref_name in dexrs-testkit names them):
#   fixtures/ref/<name>.dexdump.txt      dexdump -d -f
#   fixtures/ref/<name>.baksmali/        baksmali d --sequential-labels, one .smali per class
# and for every produced DEX or APK as a whole:
#   fixtures/ref/<name>.refdump.txt      tools/refdump listing, written by
#                                        tools/refdump/regen-fixtures.sh
# The references of the external set are stored gzip-compressed
# (<name>.dexdump.txt.gz, <name>.baksmali/**/*.smali.gz and
# <name>.refdump.txt.gz): plain they are about 70 MB. EXTERNAL_REF_GZIP=0
# writes them plain.
#
# Usage:
#   scripts/build-fixtures.sh                     rebuild everything
#   ONLY="java/arith smali" scripts/build-fixtures.sh
#                                                 rebuild only the named sets
#                                                 (lang or lang/set or external),
#                                                 leaving the other outputs alone
set -euo pipefail
cd "$(dirname "$0")/.."

JAVAC=${JAVAC:-javac}
KOTLINC=${KOTLINC:-kotlinc}
D8=${D8:-d8}
DEXDUMP=${DEXDUMP:-dexdump}
JAVA=${JAVA:-java}
JADX_LIB=${JADX_LIB:-/opt/github/jadx/jadx-cli/build/install/jadx/lib}
MIN_API=${MIN_API:-26}
EXTERNAL_REF_GZIP=${EXTERNAL_REF_GZIP:-1}

log() { printf '%s\n' "$*" >&2; }
die() { log "error: $*"; exit 1; }

for tool in "$JAVAC" "$KOTLINC" "$D8" "$DEXDUMP" "$JAVA" gzip unzip; do
    command -v "$tool" >/dev/null 2>&1 || die "$tool not found"
done
HAVE_GO=0
command -v go >/dev/null 2>&1 && HAVE_GO=1

if [ -z "${SMALI_CP:-}" ]; then
    SMALI_CP=$(ls "$JADX_LIB"/smali-*.jar "$JADX_LIB"/guava-*.jar "$JADX_LIB"/antlr*.jar \
        "$JADX_LIB"/stringtemplate*.jar "$JADX_LIB"/jcommander*.jar 2>/dev/null | paste -sd:)
    [ -n "$SMALI_CP" ] || die "smali jars not found under $JADX_LIB (set SMALI_CP)"
fi
KOTLIN_STDLIB=${KOTLIN_STDLIB:-$(ls "$JADX_LIB"/kotlin-stdlib-*.jar 2>/dev/null | head -1)}
[ -f "${KOTLIN_STDLIB:-}" ] || die "kotlin-stdlib jar not found (set KOTLIN_STDLIB)"
R8_JAR=${R8_JAR:-$(ls "$JADX_LIB"/r8-*.jar 2>/dev/null | head -1)}
[ -f "${R8_JAR:-}" ] || die "r8 jar not found (set R8_JAR)"

# Library used by d8 and R8 to resolve platform types: the newest android.jar
# of an installed SDK, or the JDK that owns javac.
if [ -z "${ANDROID_JAR:-}" ]; then
    for sdk in "${ANDROID_HOME:-}" "${ANDROID_SDK_ROOT:-}" /opt/android-sdk; do
        [ -n "$sdk" ] && [ -d "$sdk/platforms" ] || continue
        ANDROID_JAR=$(ls "$sdk"/platforms/android-*/android.jar 2>/dev/null | sort -V | tail -1)
        [ -n "$ANDROID_JAR" ] && break
    done
fi
JDK_HOME=$(dirname "$(dirname "$(readlink -f "$(command -v "$JAVAC")")")")
PLATFORM_LIB=${ANDROID_JAR:-$JDK_HOME}

BUILD=fixtures/build
OUT=fixtures/dex
REF=fixtures/ref
# The fixture files this run wrote, for the refdump listings.
BUILT=()

# ---------------------------------------------------------------------------
# Set selection

ONLY=${ONLY:-}
wanted() { # <lang> [<set>]  -> 0 when this set is selected by $ONLY
    [ -z "$ONLY" ] && return 0
    local token
    for token in $ONLY; do
        if [ "$token" = "$1" ] || { [ $# -ge 2 ] && [ "$token" = "$1/$2" ]; }; then
            return 0
        fi
    done
    return 1
}

# ---------------------------------------------------------------------------
# Per-set options

# Reads the api file of a set, if any.
set_api() { # <src-dir>
    if [ -f "$1/api" ]; then
        local api
        api=$(tr -d '[:space:]' < "$1/api")
        [[ "$api" =~ ^[0-9]+$ ]] || die "$1/api must contain a number"
        printf '%s' "$api"
    else
        printf '%s' "$MIN_API"
    fi
}

# Prints the extra flags of a set, one per line, skipping blanks and comments.
set_flags() { # <src-dir> <file-name>
    [ -f "$1/$2" ] || return 0
    grep -vE '^\s*(#|$)' "$1/$2" || true
}

sources() { # <src-dir> <extension>
    find "$1" -type f -name "*.$2" | LC_ALL=C sort
}

# ---------------------------------------------------------------------------
# References

# Records dexdump and baksmali references for one DEX.
record_refs() { # <name> <dex-path> <gzip:0|1>
    local name=$1 dex=$2 gz=$3
    local dump="$REF/$name.dexdump.txt" bak="$REF/$name.baksmali"
    rm -rf "$dump" "$dump.gz" "$bak"
    "$DEXDUMP" -d -f "$dex" > "$dump" || die "dexdump failed on $name"
    grep -q "^Opened '" "$dump" || die "dexdump produced no output for $name"
    mkdir -p "$bak"
    "$JAVA" -cp "$SMALI_CP" com.android.tools.smali.baksmali.Main d --sequential-labels \
        -o "$bak" "$dex" > /dev/null || die "baksmali failed on $name"
    [ -n "$(find "$bak" -name '*.smali' -print -quit)" ] || die "baksmali wrote no classes for $name"
    if [ "$gz" = 1 ]; then
        gzip -n -9 "$dump"
        find "$bak" -name '*.smali' -exec gzip -n -9 {} +
    fi
}

# ---------------------------------------------------------------------------
# Builders

build_java() { # <set>
    local set=$1
    local name="java-$set" src="fixtures/src/java/$set"
    local work="$BUILD/$name" cls="$BUILD/$name/classes"
    local api javac_flags d8_flags
    api=$(set_api "$src")
    mapfile -t javac_flags < <(set_flags "$src" javac.flags)
    mapfile -t d8_flags < <(set_flags "$src" d8.flags)
    log "== java/$set (api $api)"
    rm -rf "$work"
    mkdir -p "$cls" "$work/debug" "$work/release"
    sources "$src" java > "$work/sources.txt"
    [ -s "$work/sources.txt" ] || die "no .java files in $src"
    "$JAVAC" -g -parameters --release 17 -encoding UTF-8 -Xlint:none "${javac_flags[@]}" \
        -d "$cls" @"$work/sources.txt"
    mapfile -t classes < <(sources "$cls" class)
    "$D8" --debug --min-api "$api" --lib "$PLATFORM_LIB" "${d8_flags[@]}" \
        --output "$work/debug" "${classes[@]}"
    "$D8" --release --min-api "$api" --lib "$PLATFORM_LIB" "${d8_flags[@]}" \
        --output "$work/release" "${classes[@]}"
    [ -f "$work/debug/classes.dex" ] && [ -f "$work/release/classes.dex" ] \
        || die "d8 produced no classes.dex for $name"
    [ ! -f "$work/debug/classes2.dex" ] || die "$name spilled into several DEX files; shrink it"
    cp "$work/debug/classes.dex" "$OUT/$name.dex"
    cp "$work/release/classes.dex" "$OUT/$name.release.dex"
    BUILT+=("$OUT/$name.dex" "$OUT/$name.release.dex")
    record_refs "$name" "$OUT/$name.dex" 0
    record_refs "$name.release" "$OUT/$name.release.dex" 0
}

build_kotlin() { # <set>
    local set=$1
    local name="kotlin-$set" src="fixtures/src/kotlin/$set"
    local work="$BUILD/$name" cls="$BUILD/$name/classes"
    local api kotlinc_flags d8_flags pg
    api=$(set_api "$src")
    mapfile -t kotlinc_flags < <(set_flags "$src" kotlinc.flags)
    mapfile -t d8_flags < <(set_flags "$src" d8.flags)
    pg="$src/proguard.cfg"
    [ -f "$pg" ] || pg=fixtures/src/kotlin/r8-default.cfg
    [ -f "$pg" ] || die "missing $pg"
    log "== kotlin/$set (api $api)"
    rm -rf "$work"
    mkdir -p "$cls" "$work/debug" "$work/r8"
    mapfile -t kt_sources < <(sources "$src" kt)
    [ ${#kt_sources[@]} -gt 0 ] || die "no .kt files in $src"
    "$KOTLINC" -jvm-target 17 -nowarn -no-stdlib -classpath "$KOTLIN_STDLIB" "${kotlinc_flags[@]}" \
        -d "$cls" "${kt_sources[@]}"
    mapfile -t classes < <(sources "$cls" class)
    "$D8" --debug --min-api "$api" --lib "$PLATFORM_LIB" --classpath "$KOTLIN_STDLIB" \
        "${d8_flags[@]}" --output "$work/debug" "${classes[@]}"
    "$JAVA" -cp "$R8_JAR" com.android.tools.r8.R8 --release --min-api "$api" --no-minification \
        --lib "$PLATFORM_LIB" --classpath "$KOTLIN_STDLIB" --pg-conf "$pg" \
        --output "$work/r8" "${classes[@]}"
    [ -f "$work/debug/classes.dex" ] && [ -f "$work/r8/classes.dex" ] \
        || die "d8/R8 produced no classes.dex for $name"
    [ ! -f "$work/debug/classes2.dex" ] || die "$name spilled into several DEX files; shrink it"
    cp "$work/debug/classes.dex" "$OUT/$name.dex"
    cp "$work/r8/classes.dex" "$OUT/$name.r8.dex"
    BUILT+=("$OUT/$name.dex" "$OUT/$name.r8.dex")
    record_refs "$name" "$OUT/$name.dex" 0
    record_refs "$name.r8" "$OUT/$name.r8.dex" 0
}

build_smali() { # <set>
    local set=$1
    local name="smali-$set" src="fixtures/src/smali/$set"
    local api
    api=$(set_api "$src")
    log "== smali/$set (api $api)"
    mapfile -t smali_sources < <(sources "$src" smali)
    [ ${#smali_sources[@]} -gt 0 ] || die "no .smali files in $src"
    rm -f "$OUT/$name.dex"
    # smali reports errors but still exits 0, so the output file is the success signal.
    "$JAVA" -cp "$SMALI_CP" com.android.tools.smali.smali.Main assemble --api "$api" \
        -o "$OUT/$name.dex" "${smali_sources[@]}"
    [ -f "$OUT/$name.dex" ] || die "smali failed on $name"
    BUILT+=("$OUT/$name.dex")
    record_refs "$name" "$OUT/$name.dex" 0
}

# Sets DEX_ENTRIES to the DEX entries of an archive in the order
# dexrs_container::Artifact::dex_entries loads them, which tools/refdump
# mirrors: the top-level classes.dex, classes2.dex, ... in numeric order
# (classesN.dex for N of 2 or more without a leading zero that fits in 32 bits,
# so classes1.dex and classes02.dex are not among them), or, only when there is
# none at the top level, the same names in subdirectories, ordered by directory
# (byte by byte, with its trailing slash) and then by number. Two entries with
# one name are an error, as they are for dex_entries. verify() checks the
# result against the dex lines of the archive's refdump listing.
apk_dex_entries() { # <apk>
    local listing chosen dup tab=$'\t'
    DEX_ENTRIES=()
    listing=$(unzip -Z1 "$1") || die "unzip cannot list $1"
    chosen=$(printf '%s\n' "$listing" | LC_ALL=C awk '
        /\t/ { exit 3 }
        /\/$/ { next }
        {
            n = split($0, part, "/")
            base = part[n]
            dir = substr($0, 1, length($0) - length(base))
            if (base == "classes.dex") {
                number = 1
            } else if (base ~ /^classes[1-9][0-9]*\.dex$/) {
                digits = substr(base, 8, length(base) - 11)
                if (length(digits) > 10 || (length(digits) == 10 && digits > "4294967295"))
                    next
                number = digits + 0
                if (number < 2)
                    next
            } else {
                next
            }
            line = dir "\t" number "\t" $0
            if (dir == "") top[++tops] = line; else nested[++nesteds] = line
        }
        END {
            if (tops > 0) for (i = 1; i <= tops; i++) print top[i]
            else for (i = 1; i <= nesteds; i++) print nested[i]
        }') || die "$1 has an entry name with a tab in it, which this script cannot handle"
    [ -n "$chosen" ] || return 0
    chosen=$(printf '%s\n' "$chosen" | LC_ALL=C sort -t "$tab" -k1,1 -k2,2n)
    dup=$(printf '%s\n' "$chosen" | awk -F '\t' '$1 FS $2 == prev { print $3; exit } { prev = $1 FS $2 }')
    [ -z "$dup" ] || die "$1 holds two entries named $dup"
    mapfile -t DEX_ENTRIES < <(printf '%s\n' "$chosen" | cut -f3)
}

# The name the references of the DEX entry <entry> of an archive are recorded
# under, as Fixture::entry_ref_name in dexrs-testkit gives it:
# <archive-stem>.<entry without .dex, with every / replaced by .>.
entry_ref_name() { # <archive-stem> <entry>
    local path=${2%.dex}
    printf '%s.%s' "$1" "${path//\//.}"
}

build_external() {
    local f name entry stem work
    [ -d fixtures/external ] || return 0
    log "== external"
    for f in fixtures/external/*.dex fixtures/external/*.apk; do
        [ -f "$f" ] || continue
        name="external-$(basename "$f")"
        cp "$f" "$OUT/$name"
        BUILT+=("$OUT/$name")
        case "$f" in
            *.dex)
                record_refs "${name%.dex}" "$OUT/$name" "$EXTERNAL_REF_GZIP"
                ;;
            *.apk)
                stem=${name%.apk}
                work="$BUILD/$stem"
                rm -rf "$work"
                mkdir -p "$work"
                apk_dex_entries "$OUT/$name"
                for entry in "${DEX_ENTRIES[@]}"; do
                    # unzip takes its name arguments as patterns.
                    case $entry in
                        *[\[*?\\]*) die "$f: cannot extract $entry, whose name unzip reads as a pattern" ;;
                    esac
                    mkdir -p "$work/$(dirname "$entry")"
                    unzip -p "$OUT/$name" "$entry" > "$work/$entry"
                    record_refs "$(entry_ref_name "$stem" "$entry")" "$work/$entry" "$EXTERNAL_REF_GZIP"
                done
                ;;
        esac
    done
}

# Writes the refdump listings of the fixtures this run built, or, without a go
# to build tools/refdump with, warns that the ones kept may be stale.
record_refdump() {
    [ ${#BUILT[@]} -gt 0 ] || return 0
    if [ "$HAVE_GO" = 1 ]; then
        log "== refdump listings"
        EXTERNAL_REF_GZIP=$EXTERNAL_REF_GZIP tools/refdump/regen-fixtures.sh "${BUILT[@]}"
    else
        log "warning: no go on PATH, so the refdump listings of the ${#BUILT[@]} fixture files" \
            "built here were not rewritten and may be stale; install Go 1.27.1 or newer and run" \
            "tools/refdump/regen-fixtures.sh"
    fi
}

# ---------------------------------------------------------------------------
# Verification: every DEX (and every DEX entry of an APK) has both references,
# and every fixture has its refdump listing.

has_refs() { # <name>
    local dump="$REF/$1.dexdump.txt" bak="$REF/$1.baksmali"
    { [ -s "$dump" ] || [ -s "$dump.gz" ]; } || { log "missing $dump"; return 1; }
    [ -d "$bak" ] || { log "missing $bak/"; return 1; }
    [ -n "$(find "$bak" \( -name '*.smali' -o -name '*.smali.gz' \) -print -quit)" ] \
        || { log "no classes in $bak/"; return 1; }
}

# The refdump listing of a fixture file, plain or gzipped; fails when there is
# none.
refdump_listing() { # <fixture-stem>
    local listing="$REF/$1.refdump.txt"
    if [ -s "$listing" ]; then
        printf '%s' "$listing"
    elif [ -s "$listing.gz" ]; then
        printf '%s' "$listing.gz"
    else
        log "missing $listing"
        return 1
    fi
}

# The DEX files a refdump listing names, once each and in order, without the
# #n of a container's sections.
refdump_dex_labels() { # <listing>
    local read=cat
    [[ $1 != *.gz ]] || read="gzip -dc"
    $read "$1" | LC_ALL=C awk '/^dex / {
        label = substr($0, 5); sub(/ error$/, "", label); sub(/#[0-9]+$/, "", label)
        if (label != prev) print label
        prev = label
    }'
}

# The lines of standard input written as refdump writes names: printable ASCII
# other than the backslash as it is, every other byte as \xNN.
refdump_escape() {
    LC_ALL=C awk 'BEGIN { for (i = 1; i < 256; i++) ord[sprintf("%c", i)] = i }
    {
        out = ""
        for (i = 1; i <= length($0); i++) {
            c = substr($0, i, 1)
            if (ord[c] > 32 && ord[c] < 127 && c != "\\") out = out c
            else out = out sprintf("\\x%02x", ord[c])
        }
        print out
    }'
}

verify() {
    local ok=1 dex_count=0 apk_count=0 ref_count=0 listing_count=0 f d entry name listing
    # Every source set and every external input must have produced its outputs.
    for d in fixtures/src/java/*/; do
        [ -d "$d" ] || continue
        name="java-$(basename "$d")"
        [ -f "$OUT/$name.dex" ] && [ -f "$OUT/$name.release.dex" ] || { log "missing output for $d"; ok=0; }
    done
    for d in fixtures/src/kotlin/*/; do
        [ -d "$d" ] || continue
        name="kotlin-$(basename "$d")"
        [ -f "$OUT/$name.dex" ] && [ -f "$OUT/$name.r8.dex" ] || { log "missing output for $d"; ok=0; }
    done
    for d in fixtures/src/smali/*/; do
        [ -d "$d" ] || continue
        [ -f "$OUT/smali-$(basename "$d").dex" ] || { log "missing output for $d"; ok=0; }
    done
    for f in fixtures/external/*.dex fixtures/external/*.apk; do
        [ -f "$f" ] || continue
        [ -f "$OUT/external-$(basename "$f")" ] || { log "missing output for $f"; ok=0; }
    done
    for f in "$OUT"/*.dex; do
        [ -f "$f" ] || continue
        dex_count=$((dex_count + 1))
        name=$(basename "$f" .dex)
        has_refs "$name" && ref_count=$((ref_count + 1)) || ok=0
        refdump_listing "$name" > /dev/null && listing_count=$((listing_count + 1)) || ok=0
    done
    for f in "$OUT"/*.apk; do
        [ -f "$f" ] || continue
        apk_count=$((apk_count + 1))
        name=$(basename "$f" .apk)
        apk_dex_entries "$f"
        for entry in "${DEX_ENTRIES[@]}"; do
            has_refs "$(entry_ref_name "$name" "$entry")" && ref_count=$((ref_count + 1)) || ok=0
        done
        # The entries taken here must be the DEX files refdump lists, which the
        # refdump_diff test compares with those dexrs-container lists.
        if listing=$(refdump_listing "$name"); then
            listing_count=$((listing_count + 1))
            if [ "$(printf '%s\n' "${DEX_ENTRIES[@]}" | refdump_escape)" != "$(refdump_dex_labels "$listing")" ]; then
                log "$f: the DEX entries taken here (${DEX_ENTRIES[*]}) are not the ones $listing lists"
                ok=0
            fi
        else
            ok=0
        fi
    done
    [ "$ok" = 1 ] || die "reference output is incomplete"
    log "built: $dex_count DEX files and $apk_count APK files in $OUT, $ref_count reference pairs and $listing_count refdump listings in $REF"
    log "size:  $(du -sh "$OUT" | cut -f1) $OUT, $(du -sh "$REF" | cut -f1) $REF, $(du -shc "$OUT" "$REF" | tail -1 | cut -f1) total"
}

# ---------------------------------------------------------------------------

if [ -z "$ONLY" ]; then
    # Without a go to rebuild them with, the refdump listings survive the wipe.
    kept=""
    if [ "$HAVE_GO" = 0 ] && [ -d "$REF" ]; then
        kept=$(mktemp -d)
        find "$REF" -maxdepth 1 -type f -name '*.refdump.txt*' -exec mv -t "$kept" {} +
    fi
    rm -rf "$BUILD" "$OUT" "$REF"
    if [ -n "$kept" ]; then
        mkdir -p "$REF"
        find "$kept" -maxdepth 1 -type f -exec mv -t "$REF" {} +
        rmdir "$kept"
    fi
fi
mkdir -p "$BUILD" "$OUT" "$REF"

for d in fixtures/src/java/*/; do
    [ -d "$d" ] || continue
    wanted java "$(basename "$d")" && build_java "$(basename "$d")"
done
for d in fixtures/src/kotlin/*/; do
    [ -d "$d" ] || continue
    wanted kotlin "$(basename "$d")" && build_kotlin "$(basename "$d")"
done
for d in fixtures/src/smali/*/; do
    [ -d "$d" ] || continue
    wanted smali "$(basename "$d")" && build_smali "$(basename "$d")"
done
wanted external && build_external
record_refdump

verify
